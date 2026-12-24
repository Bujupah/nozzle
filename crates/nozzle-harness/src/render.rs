use std::io;

use crate::color::Color;
use crate::mesh::{dot, sub, Face, Point, TriMesh};

/// Direction from the part towards the camera, and the camera's right and up axes.
struct Camera {
    right: Point,
    up: Point,
    towards: Point,
}

const ISO: Camera = Camera {
    right: [0.7071, 0.7071, 0.0],
    up: [-0.4082, 0.4082, 0.8165],
    towards: [0.5774, -0.5774, 0.5774],
};
const BEHIND_BELOW: Camera = Camera {
    right: [-0.7071, -0.7071, 0.0],
    up: [-0.4082, 0.4082, 0.8165],
    towards: [-0.5774, 0.5774, -0.5774],
};
const FRONT: Camera = Camera {
    right: [1.0, 0.0, 0.0],
    up: [0.0, 0.0, 1.0],
    towards: [0.0, -1.0, 0.0],
};
const TOP: Camera = Camera {
    right: [1.0, 0.0, 0.0],
    up: [0.0, 1.0, 0.0],
    towards: [0.0, 0.0, 1.0],
};

const LIGHT: Point = [0.25, -0.5, 0.83];
const SAMPLES: usize = 3;
const PLAIN: Color = [247, 245, 239];
const SHEET_BACKGROUND: usize = 34;

/// Renders an isometric picture with a transparent background, encoded as PNG.
pub fn thumbnail(mesh: &TriMesh, size: usize) -> io::Result<Vec<u8>> {
    encode(size as u32, &draw(mesh, size, &ISO))
}

/// Four views in one square picture, for an agent to look at: from the front
/// right, from behind and below, from the front, and from the top.
pub fn contact_sheet(mesh: &TriMesh, size: usize) -> io::Result<Vec<u8>> {
    sheet([(mesh, &ISO), (mesh, &BEHIND_BELOW), (mesh, &FRONT), (mesh, &TOP)], size)
}

/// Four moments of a motion in one square picture, all from the front right.
pub fn motion_sheet(moments: &[TriMesh; 4], size: usize) -> io::Result<Vec<u8>> {
    let [a, b, c, d] = moments;
    sheet([(a, &ISO), (b, &ISO), (c, &ISO), (d, &ISO)], size)
}

fn sheet(views: [(&TriMesh, &Camera); 4], size: usize) -> io::Result<Vec<u8>> {
    let half = size / 2;
    let side = half * 2;
    let mut sheet = vec![255u8; side * side * 4];
    for (at, (mesh, camera)) in views.into_iter().enumerate() {
        let (left, top) = (at % 2 * half, at / 2 * half);
        for (i, pixel) in draw(mesh, half, camera).chunks_exact(4).enumerate() {
            let alpha = usize::from(pixel[3]);
            let to = ((top + i / half) * side + left + i % half) * 4;
            for channel in 0..3 {
                let mixed = usize::from(pixel[channel]) * alpha + SHEET_BACKGROUND * (255 - alpha);
                sheet[to + channel] = (mixed / 255) as u8;
            }
        }
    }
    encode(side as u32, &sheet)
}

fn draw(mesh: &TriMesh, size: usize, camera: &Camera) -> Vec<u8> {
    let big = size * SAMPLES;
    let project = |p: Point| [dot(p, camera.right), dot(p, camera.up), dot(p, camera.towards)];
    let points: Vec<Point> = mesh.vertices.iter().map(|v| project(*v)).collect();
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in &points {
        for axis in 0..2 {
            min[axis] = min[axis].min(p[axis]);
            max[axis] = max[axis].max(p[axis]);
        }
    }
    let span = (max[0] - min[0]).max(max[1] - min[1]).max(1e-6);
    let scale = big as f64 * 0.88 / span;
    let center = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0];
    let half = big as f64 / 2.0;
    let screen = |p: Point| {
        [
            (p[0] - center[0]) * scale + half,
            half - (p[1] - center[1]) * scale,
            p[2],
        ]
    };

    let mut depth = vec![f64::NEG_INFINITY; big * big];
    let mut shade = vec![[0f32; 3]; big * big];
    for (i, tri) in mesh.triangles.iter().enumerate() {
        let face = Face::new(mesh.corners(tri));
        if dot(face.normal, camera.towards) <= 0.0 {
            continue;
        }
        // Surfaces facing away from the light still differ by how they face the camera.
        let light = 0.55
            + 0.54 * dot(face.normal, LIGHT).max(0.0)
            + 0.2 * dot(face.normal, LIGHT).min(0.0).abs() * dot(face.normal, camera.towards);
        let paint = mesh.color(i).unwrap_or(PLAIN).map(|v| (f64::from(v) * light) as f32);
        let [a, b, c] = tri.map(|i| screen(points[i as usize]));
        fill(big, [a, b, c], paint, &mut depth, &mut shade);
    }

    let mut rgba = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let mut hits = 0usize;
            let mut sum = [0f32; 3];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let at = (y * SAMPLES + sy) * big + x * SAMPLES + sx;
                    if depth[at].is_finite() {
                        hits += 1;
                        for (total, v) in sum.iter_mut().zip(shade[at]) {
                            *total += v;
                        }
                    }
                }
            }
            let alpha = 255 * hits / (SAMPLES * SAMPLES);
            rgba.extend(sum.map(|v| (v / hits.max(1) as f32).clamp(0.0, 255.0) as u8));
            rgba.push(alpha as u8);
        }
    }
    rgba
}

fn fill(
    size: usize,
    [a, b, c]: [Point; 3],
    paint: [f32; 3],
    depth: &mut [f64],
    shade: &mut [[f32; 3]],
) {
    let (ab, ac) = (sub(b, a), sub(c, a));
    let area = ab[0] * ac[1] - ab[1] * ac[0];
    if area.abs() < 1e-9 {
        return;
    }
    let limit = size as f64 - 1.0;
    let range = |i: usize| {
        let low = a[i].min(b[i]).min(c[i]).floor().clamp(0.0, limit) as usize;
        let high = a[i].max(b[i]).max(c[i]).ceil().clamp(0.0, limit) as usize;
        low..=high
    };
    for y in range(1) {
        for x in range(0) {
            let (px, py) = (x as f64 + 0.5 - a[0], y as f64 + 0.5 - a[1]);
            let v = (px * ac[1] - py * ac[0]) / area;
            let w = (ab[0] * py - ab[1] * px) / area;
            if v < 0.0 || w < 0.0 || v + w > 1.0 {
                continue;
            }
            let z = a[2] + v * ab[2] + w * ac[2];
            let at = y * size + x;
            if z > depth[at] {
                depth[at] = z;
                shade[at] = paint;
            }
        }
    }
}

fn encode(size: u32, rgba: &[u8]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, size, size);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(io::Error::other)?;
    writer.write_image_data(rgba).map_err(io::Error::other)?;
    writer.finish().map_err(io::Error::other)?;
    Ok(out)
}
