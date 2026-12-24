use std::collections::HashMap;
use std::io::{Cursor, Read};

use manifold_rust::linalg::{Mat3x4, Vec3};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use zip::ZipArchive;

use crate::color::{self, Color};
use crate::mesh::TriMesh;

const MAX_BYTES: u64 = 1 << 30;
const MAX_DEPTH: usize = 16;

pub const IDENTITY: Mat3x4 = Mat3x4 {
    x: Vec3::new(1.0, 0.0, 0.0),
    y: Vec3::new(0.0, 1.0, 0.0),
    z: Vec3::new(0.0, 0.0, 1.0),
    w: Vec3::new(0.0, 0.0, 0.0),
};

/// How slicers based on Bambu Studio mark a whole triangle with a filament.
const PAINT_CODES: [&str; 16] = [
    "4", "8", "0C", "1C", "2C", "3C", "4C", "5C", "6C", "7C", "8C", "9C", "AC", "BC", "CC", "DC",
];

/// An object of the file, or a use of one.
#[derive(Clone)]
struct Use {
    /// The model file inside the package that holds the object.
    file: Option<String>,
    id: String,
    pose: Mat3x4,
}

#[derive(Default)]
struct Object {
    mesh: TriMesh,
    parts: Vec<Use>,
}

#[derive(Default)]
struct ModelFile {
    scale: f64,
    objects: HashMap<String, Object>,
    items: Vec<Use>,
}

/// Colours that a slicer keeps outside the model itself.
#[derive(Default)]
struct Filaments {
    colors: Vec<Color>,
    /// Filament number of an object or a part of one.
    used_by: HashMap<String, usize>,
}

impl Filaments {
    fn color(&self, number: usize) -> Option<Color> {
        self.colors.get(number.checked_sub(1)?).copied()
    }

    fn of(&self, id: &str) -> Option<Color> {
        self.color(*self.used_by.get(id)?)
    }
}

struct Package<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    files: HashMap<String, ModelFile>,
    filaments: Filaments,
}

/// Reads the objects on the plate, in millimetres and with their colours.
pub fn read(bytes: &[u8]) -> Result<Vec<TriMesh>, String> {
    let zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| "it is not a 3MF package.")?;
    let mut package = Package {
        zip,
        files: HashMap::new(),
        filaments: Filaments::default(),
    };
    package.filaments = package.read_filaments();
    let root = package.root()?;
    package.open(&root)?;
    let (scale, items) = {
        let file = &package.files[&root];
        (file.scale, file.items.clone())
    };
    let mut out = Vec::new();
    for item in items {
        let color = package.filaments.of(&item.id);
        package.place(&root, &item, &IDENTITY, color, 0, &mut out)?;
    }
    for mesh in &mut out {
        for v in &mut mesh.vertices {
            *v = v.map(|v| v * scale);
        }
        if mesh.colors.iter().all(Option::is_none) {
            mesh.colors.clear();
        }
    }
    Ok(out)
}

impl Package<'_> {
    fn text(&mut self, name: &str) -> Option<String> {
        let file = self.zip.by_name(name.trim_start_matches('/')).ok()?;
        let mut text = String::new();
        file.take(MAX_BYTES).read_to_string(&mut text).ok()?;
        Some(text)
    }

    fn root(&mut self) -> Result<String, String> {
        let mut target = None;
        if let Some(links) = self.text("_rels/.rels") {
            each_tag(&links, |tag, _| {
                if attr(tag, "Type").is_some_and(|t| t.ends_with("/3dmodel")) {
                    target = attr(tag, "Target");
                }
            })?;
        }
        Ok(target.unwrap_or_else(|| "3D/3dmodel.model".into()).trim_start_matches('/').to_string())
    }

    fn open(&mut self, name: &str) -> Result<(), String> {
        if !self.files.contains_key(name) {
            let text = self.text(name).ok_or("a model inside the package is missing.")?;
            let file = parse(&text, &self.filaments)?;
            self.files.insert(name.to_string(), file);
        }
        Ok(())
    }

    /// Collects the meshes of an object and of everything it is made from.
    fn place(
        &mut self,
        file: &str,
        what: &Use,
        outer: &Mat3x4,
        color: Option<Color>,
        depth: usize,
        out: &mut Vec<TriMesh>,
    ) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("its objects refer to each other in a circle.".into());
        }
        let file = what.file.as_deref().unwrap_or(file).to_string();
        self.open(&file)?;
        let pose = compose(outer, &what.pose);
        let object =
            self.files[&file].objects.get(&what.id).ok_or("it uses an object that is missing.")?;
        if !object.mesh.triangles.is_empty() {
            let mut mesh = TriMesh::default();
            mesh.append(&object.mesh, &pose);
            mesh.colors.resize(mesh.triangles.len(), None);
            for own in &mut mesh.colors {
                *own = own.or(color);
            }
            out.push(mesh);
        }
        for part in object.parts.clone() {
            let color = self.filaments.of(&part.id).or(color);
            self.place(&file, &part, &pose, color, depth + 1, out)?;
        }
        Ok(())
    }

    fn read_filaments(&mut self) -> Filaments {
        let mut out = Filaments::default();
        let settings = self
            .text("Metadata/project_settings.config")
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
        let colors = settings.as_ref().and_then(|s| s["filament_colour"].as_array());
        out.colors = colors
            .into_iter()
            .flatten()
            .map(|c| c.as_str().and_then(color::parse).unwrap_or([200; 3]))
            .collect();
        if let Some(text) = self.text("Metadata/model_settings.config") {
            let mut id = None;
            let read = each_tag(&text, |tag, _| match tag.local_name().as_ref() {
                "object" | "part" => id = attr(tag, "id"),
                "metadata" if attr(tag, "key").as_deref() == Some("extruder") => {
                    let number = attr(tag, "value").and_then(|v| v.parse().ok());
                    if let (Some(id), Some(number)) = (&id, number) {
                        out.used_by.insert(id.clone(), number);
                    }
                }
                _ => {}
            });
            if read.is_err() {
                out.used_by.clear();
            }
        }
        out
    }
}

fn parse(text: &str, filaments: &Filaments) -> Result<ModelFile, String> {
    let mut file = ModelFile {
        scale: 1.0,
        ..ModelFile::default()
    };
    let mut materials: HashMap<String, Vec<Color>> = HashMap::new();
    let mut group = String::new();
    let mut id = String::new();
    let mut object = Object::default();
    let mut own: (Option<String>, usize) = (None, 0);
    let mut bad = false;

    each_tag(text, |tag, end| {
        let number = |key: &str| attr(tag, key).and_then(|v| v.parse::<f64>().ok());
        let index = |key: &str| attr(tag, key).and_then(|v| v.parse::<usize>().ok());
        match (tag.local_name().as_ref(), end) {
            ("model", false) => {
                file.scale = match attr(tag, "unit").as_deref() {
                    Some("micron") => 0.001,
                    Some("centimeter") => 10.0,
                    Some("inch") => 25.4,
                    Some("foot") => 304.8,
                    Some("meter") => 1000.0,
                    _ => 1.0,
                };
            }
            ("basematerials" | "colorgroup", false) => {
                group = attr(tag, "id").unwrap_or_default();
                materials.insert(group.clone(), Vec::new());
            }
            ("base" | "color", false) => {
                let color = attr(tag, "displaycolor").or_else(|| attr(tag, "color"));
                let color = color.and_then(|c| color::parse(&c)).unwrap_or([200; 3]);
                materials.entry(group.clone()).or_default().push(color);
            }
            ("object", false) => {
                id = attr(tag, "id").unwrap_or_default();
                object = Object::default();
                own = (attr(tag, "pid"), index("pindex").unwrap_or(0));
            }
            ("object", true) => {
                let corners = object.mesh.vertices.len();
                bad |= object.mesh.triangles.iter().flatten().any(|i| *i as usize >= corners);
                file.objects.insert(std::mem::take(&mut id), std::mem::take(&mut object));
            }
            ("vertex", false) => match (number("x"), number("y"), number("z")) {
                (Some(x), Some(y), Some(z)) => object.mesh.vertices.push([x, y, z]),
                _ => bad = true,
            },
            ("triangle", false) => {
                let (Some(a), Some(b), Some(c)) = (index("v1"), index("v2"), index("v3")) else {
                    bad = true;
                    return;
                };
                object.mesh.triangles.push([a as u32, b as u32, c as u32]);
                let painted = attr(tag, "paint_color")
                    .and_then(|code| PAINT_CODES.iter().position(|c| *c == code))
                    .and_then(|i| filaments.color(i + 1));
                let group = attr(tag, "pid").or_else(|| own.0.clone());
                let at = index("p1").unwrap_or(own.1);
                let material = group.and_then(|g| materials.get(&g)?.get(at).copied());
                object.mesh.colors.push(painted.or(material));
            }
            ("component", false) => object.parts.push(use_of(tag)),
            ("item", false) => file.items.push(use_of(tag)),
            _ => {}
        }
    })?;
    if bad {
        return Err("one of its shapes is incomplete.".into());
    }
    Ok(file)
}

fn use_of(tag: &BytesStart) -> Use {
    let pose = attr(tag, "transform").and_then(|text| {
        let n: Vec<f64> = text.split_whitespace().map_while(|v| v.parse().ok()).collect();
        let column = |i: usize| Vec3::new(n[i], n[i + 1], n[i + 2]);
        (n.len() == 12).then(|| Mat3x4 {
            x: column(0),
            y: column(3),
            z: column(6),
            w: column(9),
        })
    });
    Use {
        file: attr(tag, "path").map(|p| p.trim_start_matches('/').to_string()),
        id: attr(tag, "objectid").unwrap_or_default(),
        pose: pose.unwrap_or(IDENTITY),
    }
}

/// The pose of something placed by `inner` inside something placed by `outer`.
pub fn compose(outer: &Mat3x4, inner: &Mat3x4) -> Mat3x4 {
    let turn = |v: Vec3| {
        Vec3::new(
            outer.x.x * v.x + outer.y.x * v.y + outer.z.x * v.z,
            outer.x.y * v.x + outer.y.y * v.y + outer.z.y * v.z,
            outer.x.z * v.x + outer.y.z * v.y + outer.z.z * v.z,
        )
    };
    let at = turn(inner.w);
    Mat3x4 {
        x: turn(inner.x),
        y: turn(inner.y),
        z: turn(inner.z),
        w: Vec3::new(at.x + outer.w.x, at.y + outer.w.y, at.z + outer.w.z),
    }
}

/// Calls `visit` when a tag opens, and again with `true` when it closes.
fn each_tag(text: &str, mut visit: impl FnMut(&BytesStart, bool)) -> Result<(), String> {
    let mut reader = Reader::from_str(text);
    let mut open: Vec<BytesStart> = Vec::new();
    loop {
        match reader.read_event().map_err(|e| format!("its contents are damaged ({e})."))? {
            Event::Start(tag) => {
                visit(&tag, false);
                open.push(tag);
            }
            Event::Empty(tag) => {
                visit(&tag, false);
                visit(&tag, true);
            }
            Event::End(_) => {
                if let Some(tag) = open.pop() {
                    visit(&tag, true);
                }
            }
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

/// Reads an attribute by its name without the namespace.
fn attr(tag: &BytesStart, name: &str) -> Option<String> {
    tag.attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.local_name().as_ref() == name)
        .map(|a| a.value.into_owned())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    use super::*;

    const TETRA: &str = r#"<mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="10" y="0" z="0"/>
        <vertex x="0" y="10" z="0"/><vertex x="0" y="0" z="10"/></vertices><triangles>
        <triangle v1="0" v2="2" v3="1" paint_color="8"/><triangle v1="0" v2="1" v3="3"/>
        <triangle v1="1" v2="2" v3="3"/><triangle v1="0" v2="3" v3="2"/></triangles></mesh>"#;

    fn package(files: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_slicer_project_keeps_its_places_and_filaments() {
        let part = format!(
            r#"<model unit="millimeter"><resources><object id="1">{TETRA}</object></resources></model>"#
        );
        let root = r#"<model unit="millimeter" xmlns:p="x"><resources><object id="2"><components>
            <component p:path="/3D/Objects/a.model" objectid="1"
                transform="1 0 0 0 1 0 0 0 1 5 0 0"/></components></object></resources>
            <build><item objectid="2" transform="1 0 0 0 1 0 0 0 1 100 0 0"/></build></model>"#;
        let settings = r#"<config><object id="2"><metadata key="extruder" value="1"/>
            </object></config>"#;
        let bytes = package(&[
            ("3D/3dmodel.model", root),
            ("3D/Objects/a.model", &part),
            ("Metadata/model_settings.config", settings),
            ("Metadata/project_settings.config", r##"{"filament_colour":["#112233","#FF0000"]}"##),
        ]);
        let objects = read(&bytes).unwrap();
        assert_eq!(objects.len(), 1);
        assert_eq!(objects[0].bounds().min.x, 105.0);
        let first = Some([0x11, 0x22, 0x33]);
        assert_eq!(objects[0].colors, [Some([255, 0, 0]), first, first, first]);
    }

    #[test]
    fn units_and_materials_are_applied() {
        let model = format!(
            r##"<model unit="inch" xmlns:m="y"><resources><m:colorgroup id="7">
            <m:color color="#00FF00FF"/></m:colorgroup><object id="1" pid="7" pindex="0">{TETRA}
            </object></resources><build><item objectid="1"/></build></model>"##
        );
        let objects = read(&package(&[("3D/3dmodel.model", &model)])).unwrap();
        assert!((objects[0].bounds().size.x - 254.0).abs() < 1e-9);
        assert_eq!(objects[0].colors, [Some([0, 255, 0]); 4]);
    }

    #[test]
    fn broken_files_are_errors() {
        assert!(read(b"nothing").is_err());
        assert!(read(&package(&[("a.txt", "hi")])).is_err());
        let circle = r#"<model><resources><object id="1"><components><component objectid="1"/>
            </components></object></resources><build><item objectid="1"/></build></model>"#;
        assert!(read(&package(&[("3D/3dmodel.model", circle)])).unwrap_err().contains("circle"));
    }
}
