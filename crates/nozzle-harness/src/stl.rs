use crate::mesh::{Point, TriMesh};

const HEADER: usize = 84;
const RECORD: usize = 50;

pub fn read(bytes: &[u8]) -> Result<TriMesh, String> {
    // Some binary files also begin with "solid", so the size decides.
    let count = bytes.get(80..HEADER).map(|n| u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize);
    let corners = match count {
        Some(count) if bytes.len() >= HEADER + count * RECORD && count > 0 => {
            binary(&bytes[HEADER..HEADER + count * RECORD])
        }
        _ if bytes.trim_ascii_start().starts_with(b"solid") => text(&String::from_utf8_lossy(bytes))?,
        _ => return Err("the file is damaged or incomplete.".into()),
    };
    if corners.iter().flatten().any(|v| !v.is_finite()) {
        return Err("it has corners without a position.".into());
    }
    let triangles = (0..corners.len() as u32 / 3).map(|i| [i * 3, i * 3 + 1, i * 3 + 2]).collect();
    Ok(TriMesh {
        vertices: corners,
        triangles,
        colors: Vec::new(),
    })
}

fn binary(bytes: &[u8]) -> Vec<Point> {
    let number = |b: &[u8]| f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    bytes
        .chunks_exact(RECORD)
        .flat_map(|record| record[12..48].chunks_exact(12))
        .map(|p| [number(&p[0..4]), number(&p[4..8]), number(&p[8..12])])
        .collect()
}

fn text(text: &str) -> Result<Vec<Point>, String> {
    let mut corners = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let mut words = line.split_whitespace();
        if !words.next().is_some_and(|w| w.eq_ignore_ascii_case("vertex")) {
            continue;
        }
        let numbers: Vec<f64> = words.map_while(|w| w.parse().ok()).collect();
        let [x, y, z] = numbers[..] else {
            return Err(format!("line {} is not a corner with three numbers.", i + 1));
        };
        corners.push([x, y, z]);
    }
    corners.truncate(corners.len() / 3 * 3);
    Ok(corners)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_files_are_read() {
        let source = "solid a\n facet normal 0 0 1\n outer loop\n vertex 0 0 0\n vertex 1e1 0 0\n \
                      vertex 0 10 0\n endloop\n endfacet\nendsolid a\n";
        let mesh = read(source.as_bytes()).unwrap();
        assert_eq!(mesh.triangles, [[0, 1, 2]]);
        assert_eq!(mesh.vertices[1], [10.0, 0.0, 0.0]);
        assert!(read(b"solid a\nvertex 1 2\n").is_err());
        assert!(read(b"\0\0\0").is_err());
    }
}
