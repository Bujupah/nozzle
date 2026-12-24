use std::fmt::Write as _;
use std::fs;
use std::io::{self, Cursor, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::color::{hex, Color};
use crate::mesh::{Face, TriMesh};

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>
"#;

const RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>
"#;

/// Stands for surfaces without a colour in a part that has some.
const DEFAULT_COLOR: Color = [0xC3, 0xC6, 0xCC];

pub fn stl_bytes(mesh: &TriMesh) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(84 + mesh.triangles.len() * 50);
    bytes.extend_from_slice(&[0u8; 80]);
    bytes.extend_from_slice(&(mesh.triangles.len() as u32).to_le_bytes());
    for tri in &mesh.triangles {
        let corners = mesh.corners(tri);
        let normal = Face::new(corners).normal;
        for point in [normal].iter().chain(&corners) {
            for value in point {
                bytes.extend_from_slice(&(*value as f32).to_le_bytes());
            }
        }
        bytes.extend_from_slice(&[0, 0]);
    }
    bytes
}

pub fn threemf_bytes(mesh: &TriMesh) -> io::Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in [
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", RELATIONSHIPS),
        ("3D/3dmodel.model", &model_xml(mesh)),
    ] {
        zip.start_file(name, options)?;
        zip.write_all(text.as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

fn model_xml(mesh: &TriMesh) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <metadata name="Application">Nozzle</metadata>
  <resources>
"#,
    );
    let palette = mesh.palette();
    if palette.is_empty() {
        xml.push_str("    <object id=\"1\" type=\"model\">\n");
    } else {
        xml.push_str("    <basematerials id=\"2\">\n");
        for color in [DEFAULT_COLOR].iter().chain(&palette) {
            let code = hex(*color).to_uppercase();
            let _ = writeln!(xml, r#"      <base name="{code}" displaycolor="{code}FF"/>"#);
        }
        xml.push_str("    </basematerials>\n");
        xml.push_str("    <object id=\"1\" type=\"model\" pid=\"2\" pindex=\"0\">\n");
    }
    xml.push_str("      <mesh>\n        <vertices>\n");
    for [x, y, z] in &mesh.vertices {
        let _ = writeln!(xml, r#"          <vertex x="{x:.6}" y="{y:.6}" z="{z:.6}"/>"#);
    }
    xml.push_str("        </vertices>\n        <triangles>\n");
    for (i, [a, b, c]) in mesh.triangles.iter().enumerate() {
        let color = mesh.color(i).and_then(|own| palette.iter().position(|p| *p == own));
        let _ = match color {
            Some(at) => writeln!(
                xml,
                r#"          <triangle v1="{a}" v2="{b}" v3="{c}" pid="2" p1="{}"/>"#,
                at + 1
            ),
            None => writeln!(xml, r#"          <triangle v1="{a}" v2="{b}" v3="{c}"/>"#),
        };
    }
    xml.push_str(
        r#"        </triangles>
      </mesh>
    </object>
  </resources>
  <build>
    <item objectid="1"/>
  </build>
</model>
"#,
    );
    xml
}

/// Writes the mesh as 3MF or STL, chosen by the file extension.
pub fn write_mesh(path: &Path, mesh: &TriMesh) -> io::Result<u64> {
    let stl = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("stl"));
    let bytes = if stl {
        stl_bytes(mesh)
    } else {
        threemf_bytes(mesh)?
    };
    write_bytes(path, &bytes)
}

pub fn write_json(path: &Path, value: &impl serde::Serialize) -> io::Result<u64> {
    write_bytes(path, &serde_json::to_vec_pretty(value).map_err(io::Error::other)?)
}

pub fn write_bytes(path: &Path, bytes: &[u8]) -> io::Result<u64> {
    fs::write(path, bytes)?;
    Ok(bytes.len() as u64)
}
