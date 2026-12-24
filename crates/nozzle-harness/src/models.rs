use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use manifold_rust::manifold::Manifold;

use crate::color::Palette;
use crate::mesh::{Point, TriMesh};
use crate::{stl, threemf};

const MAX_TRIANGLES: usize = 1_000_000;
/// Corners closer together than this count as one, in millimetres.
const WELD: f64 = 1e-4;

/// A model file as it is used in a part.
pub struct Model {
    pub mesh: TriMesh,
    /// Missing when the surface has gaps that could not be closed.
    pub solid: Option<(Manifold, Palette)>,
    /// Holes in the surface that were closed while reading the file.
    pub closed_holes: usize,
}

/// The model files a part may import, kept in one folder. Files are read once.
#[derive(Default)]
pub struct Library {
    dir: Option<PathBuf>,
    read: Mutex<HashMap<String, Arc<Model>>>,
}

impl Library {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: Some(data_dir.join("models")),
            read: Mutex::default(),
        }
    }

    /// Keeps a copy of a file and returns the name it is imported by. The same
    /// file added twice keeps its name.
    pub fn add(&self, name: &str, bytes: &[u8]) -> Result<String, String> {
        let failed = |e: io::Error| format!("{name} could not be kept: {e}");
        read(name, bytes)?;
        let dir = self.dir.as_ref().ok_or("There is no folder for models.")?;
        fs::create_dir_all(dir).map_err(failed)?;
        let (stem, extension) = tidy(name);
        for number in 1.. {
            let candidate = match number {
                1 => format!("{stem}.{extension}"),
                n => format!("{stem}-{n}.{extension}"),
            };
            let path = dir.join(&candidate);
            if !path.exists() {
                fs::write(&path, bytes).map_err(failed)?;
                return Ok(candidate);
            }
            if fs::read(&path).is_ok_and(|kept| kept == bytes) {
                return Ok(candidate);
            }
        }
        unreachable!("a free number always exists")
    }

    pub fn get(&self, name: &str) -> Result<Arc<Model>, String> {
        let missing = || format!("there is no model file called “{name}”");
        let mut read_models = self.read.lock().map_err(|e| e.to_string())?;
        if let Some(model) = read_models.get(name) {
            return Ok(model.clone());
        }
        // Only plain names, so a part cannot read files outside the folder.
        if Path::new(name).file_name().is_none_or(|plain| plain != name) {
            return Err(missing());
        }
        let dir = self.dir.as_ref().ok_or_else(missing)?;
        let bytes = fs::read(dir.join(name)).map_err(|_| missing())?;
        let model = Arc::new(prepare(read(name, &bytes)?));
        read_models.insert(name.to_string(), model.clone());
        Ok(model)
    }
}

/// Splits a file name into a stem that is safe to put in quotes, and its extension.
fn tidy(name: &str) -> (String, String) {
    let path = Path::new(name);
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let stem: String = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let words: Vec<&str> = stem.split('-').filter(|w| !w.is_empty()).collect();
    let stem: String = words.join("-").chars().take(60).collect();
    let stem = match stem.as_str() {
        "" => "model".into(),
        name if is_device(name) => format!("model-{name}"),
        _ => stem,
    };
    (stem, extension)
}

/// Windows keeps these names for devices, whatever ending follows.
fn is_device(name: &str) -> bool {
    let name = name.to_lowercase();
    let numbered = |kind: &str| {
        name.strip_prefix(kind).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
    };
    matches!(name.as_str(), "con" | "prn" | "aux" | "nul") || numbered("com") || numbered("lpt")
}

/// Reads a model file into its separate objects.
fn read(name: &str, bytes: &[u8]) -> Result<Vec<TriMesh>, String> {
    let extension = tidy(name).1;
    let objects = match extension.as_str() {
        "3mf" => threemf::read(bytes),
        "stl" => stl::read(bytes).map(|mesh| vec![mesh]),
        _ => return Err(format!("{name} is not a 3MF or STL file.")),
    }
    .map_err(|why| format!("{name} could not be read: {why}"))?;
    let triangles: usize = objects.iter().map(|o| o.triangles.len()).sum();
    if triangles == 0 {
        return Err(format!("{name} has no shapes in it."));
    }
    if triangles > MAX_TRIANGLES {
        return Err(format!("{name} has {triangles} triangles. The limit is {MAX_TRIANGLES}."));
    }
    Ok(objects)
}

fn prepare(objects: Vec<TriMesh>) -> Model {
    let mut closed_holes = 0;
    let mut solids = Vec::new();
    let mut meshes = Vec::new();
    for object in objects {
        let mut mesh = weld(&object);
        let mut solid = mesh.to_manifold();
        if solid.is_none() {
            let holes = close_holes(&mut mesh);
            solid = mesh.to_manifold();
            closed_holes += if solid.is_some() { holes } else { 0 };
        }
        if mesh.volume() < 0.0 {
            for t in &mut mesh.triangles {
                t.swap(1, 2);
            }
            solid = mesh.to_manifold();
        }
        solids.push(solid);
        meshes.push(mesh);
    }
    let solid = solids.into_iter().collect::<Option<Vec<_>>>().and_then(|parts| {
        let mut palette = Palette::new();
        let mut all: Option<Manifold> = None;
        for (solid, colors) in parts {
            palette.extend(colors);
            all = Some(match all {
                Some(all) => all.union(&solid),
                None => solid,
            });
        }
        all.filter(|s| !s.is_empty()).map(|s| (s, palette))
    });
    let mesh = match &solid {
        Some((solid, palette)) => TriMesh::from_manifold(solid, palette),
        None => {
            let mut all = TriMesh::default();
            for mesh in &meshes {
                all.append(mesh, &threemf::IDENTITY);
            }
            all
        }
    };
    Model {
        mesh,
        solid,
        closed_holes,
    }
}

/// Joins corners in the same place and drops triangles that collapse.
fn weld(mesh: &TriMesh) -> TriMesh {
    let key = |p: &Point| p.map(|v| (v / WELD).round() as i64);
    let mut index: HashMap<[i64; 3], u32> = HashMap::new();
    let mut out = TriMesh::default();
    let target: Vec<u32> = mesh
        .vertices
        .iter()
        .map(|p| {
            *index.entry(key(p)).or_insert_with(|| {
                out.vertices.push(*p);
                out.vertices.len() as u32 - 1
            })
        })
        .collect();
    for (i, tri) in mesh.triangles.iter().enumerate() {
        let [a, b, c] = tri.map(|i| target[i as usize]);
        if a == b || b == c || c == a {
            continue;
        }
        out.triangles.push([a, b, c]);
        if !mesh.colors.is_empty() {
            out.colors.push(mesh.color(i));
        }
    }
    out
}

/// Covers simple holes with a fan of triangles. Returns how many it covered.
fn close_holes(mesh: &mut TriMesh) -> usize {
    let mut edges: HashMap<(u32, u32), usize> = HashMap::new();
    for t in &mesh.triangles {
        for edge in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry(edge).or_default() += 1;
        }
    }
    // The rim of a hole runs against the edges around it.
    let mut open: Vec<(u32, u32)> = edges
        .keys()
        .filter(|(a, b)| !edges.contains_key(&(*b, *a)))
        .map(|(a, b)| (*b, *a))
        .collect();
    open.sort_unstable();
    let mut next: HashMap<u32, u32> = open.iter().copied().collect();
    if next.len() != open.len() {
        return 0;
    }
    let mut closed = 0;
    for (start, _) in open {
        let mut rim = Vec::new();
        let mut at = start;
        while let Some(to) = next.remove(&at) {
            rim.push(at);
            at = to;
        }
        if rim.len() < 3 || at != start {
            continue;
        }
        let mut center = [0.0; 3];
        for corner in &rim {
            for (sum, v) in center.iter_mut().zip(mesh.vertices[*corner as usize]) {
                *sum += v / rim.len() as f64;
            }
        }
        mesh.vertices.push(center);
        let middle = mesh.vertices.len() as u32 - 1;
        for i in 0..rim.len() {
            mesh.triangles.push([rim[i], rim[(i + 1) % rim.len()], middle]);
        }
        closed += 1;
    }
    if !mesh.colors.is_empty() {
        mesh.colors.resize(mesh.triangles.len(), None);
    }
    closed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifacts::{stl_bytes, threemf_bytes};
    use crate::cad::{compile, compile_with, Scene};
    use crate::stop::Stop;

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::new(dir.path());
        (dir, library)
    }

    fn compile_in(library: &Library, source: &str) -> Result<TriMesh, String> {
        compile_with(source, &Scene::new(library), &Stop::default()).map_err(|e| e.to_string())
    }

    #[test]
    fn names_that_windows_reserves_are_changed() {
        assert_eq!(tidy("CON.stl"), ("model-CON".into(), "stl".into()));
        assert_eq!(tidy("com1.3mf"), ("model-com1".into(), "3mf".into()));
        assert_eq!(tidy("console.stl"), ("console".into(), "stl".into()));
    }

    #[test]
    fn a_saved_part_can_be_opened_and_cut() {
        let source = "color(\"red\") cube(20); translate([30, 0, 0]) color(\"blue\") cube(10);";
        let mesh = compile(source).unwrap();
        let (_dir, library) = library();
        for (name, bytes, colors) in [
            ("My part (v2).3mf", threemf_bytes(&mesh).unwrap(), 2),
            ("My part (v2).stl", stl_bytes(&mesh), 0),
        ] {
            let kept = library.add(name, &bytes).unwrap();
            assert!(kept.starts_with("My-part-v2."), "{kept}");
            assert_eq!(library.add(name, &bytes).unwrap(), kept);
            let opened = compile_in(&library, &format!("import(\"{kept}\");")).unwrap();
            assert!((opened.volume() - 9000.0).abs() < 0.01);
            assert_eq!(opened.palette().len(), colors);
            let cut = format!("difference() {{ import(\"{kept}\"); cube([10, 50, 50]); }}");
            let cut = compile_in(&library, &cut).unwrap();
            assert!((cut.volume() - 5000.0).abs() < 0.01);
        }
    }

    #[test]
    fn different_files_with_one_name_are_kept_apart() {
        let (_dir, library) = library();
        let bytes = |source| stl_bytes(&compile(source).unwrap());
        assert_eq!(library.add("a.stl", &bytes("cube(1);")).unwrap(), "a.stl");
        assert_eq!(library.add("a.stl", &bytes("cube(2);")).unwrap(), "a-2.stl");
    }

    #[test]
    fn a_hole_in_the_surface_is_closed() {
        let mut mesh = compile("cube(10);").unwrap();
        mesh.triangles.pop();
        let (_dir, library) = library();
        let name = library.add("open.stl", &stl_bytes(&mesh)).unwrap();
        let model = library.get(&name).unwrap();
        assert_eq!(model.closed_holes, 1);
        assert!((model.mesh.volume() - 1000.0).abs() < 1e-3);
    }

    #[test]
    fn a_surface_that_cannot_be_closed_is_shown_but_not_changed() {
        let mut mesh = compile("cube(10);").unwrap();
        // A third triangle on one edge leaves no inside and outside.
        mesh.vertices.push([5.0, 5.0, 30.0]);
        let [a, b, _] = mesh.triangles[0];
        mesh.triangles.push([a, b, mesh.vertices.len() as u32 - 1]);
        let (_dir, library) = library();
        let name = library.add("bad.stl", &stl_bytes(&mesh)).unwrap();
        let model = library.get(&name).unwrap();
        assert!(model.solid.is_none() && model.mesh.triangles.len() >= 12);
        let error = compile_in(&library, "import(\"bad.stl\");").unwrap_err();
        assert!(error.contains("gaps"), "{error}");
    }

    #[test]
    fn only_kept_model_files_can_be_imported() {
        let (dir, library) = library();
        fs::write(dir.path().join("secret.stl"), "solid").unwrap();
        for name in ["../secret.stl", "/etc/passwd", "nothing.3mf", ""] {
            assert!(library.get(name).is_err_and(|e| e.contains("no model file")), "{name}");
        }
        assert!(library.add("notes.txt", b"hello").unwrap_err().contains("not a 3MF or STL"));
        assert!(library.add("a.3mf", b"hello").unwrap_err().contains("could not be read"));
        assert!(library.add("a.stl", b"solid a\nendsolid a").unwrap_err().contains("no shapes"));
    }
}
