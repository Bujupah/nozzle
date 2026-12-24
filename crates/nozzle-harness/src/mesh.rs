use std::collections::HashMap;

use manifold_rust::manifold::Manifold;
use manifold_rust::linalg::Mat3x4;
use manifold_rust::types::{Error, MeshGL64};
use serde::{Deserialize, Serialize};

use crate::bvh::Tree;
use crate::color::{hex, parse, Color, Palette};
use crate::spec::Bed;

pub type Point = [f64; 3];

/// Faces leaning further out than this from vertical need support.
const OVERHANG_NZ: f64 = -0.72;
const BED_EPS: f64 = 0.05;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
    pub size: Vec3,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshReport {
    pub triangles: usize,
    pub vertices: usize,
    pub bounds: Bounds,
    pub volume_mm3: f64,
    pub manifold: bool,
    pub open_edges: usize,
    /// Thinnest material found in any direction.
    pub min_wall_mm: f64,
    /// Thinnest material measured sideways, where nozzle width sets the limit.
    pub side_wall_mm: f64,
    /// Thinnest material measured vertically, where layer height sets the limit.
    pub floor_mm: f64,
    pub overhang_area_mm2: f64,
    pub bed_contact_mm2: f64,
    pub fits_bed: bool,
    /// How far the part can lean before it falls over by itself. Zero when it
    /// does not stand at all.
    #[serde(default)]
    pub tips_at_deg: f64,
}

/// A mesh in the form the window draws.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MeshBuffers {
    pub positions: Vec<f32>,
    pub indices: Vec<u32>,
    /// Colours of consecutive triangles. Empty when the part has none.
    pub colors: Vec<ColorRun>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorRun {
    pub triangles: u32,
    pub color: Option<String>,
}

/// Triangle mesh with shared vertices.
#[derive(Debug, Clone, Default)]
pub struct TriMesh {
    pub vertices: Vec<Point>,
    pub triangles: Vec<[u32; 3]>,
    /// One entry per triangle, or none at all when the part has no colours.
    pub colors: Vec<Option<Color>>,
}

fn extent(points: &[Point]) -> Bounds {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in points {
        for axis in 0..3 {
            min[axis] = min[axis].min(p[axis]);
            max[axis] = max[axis].max(p[axis]);
        }
    }
    if points.is_empty() {
        min = [0.0; 3];
        max = [0.0; 3];
    }
    let vec = |[x, y, z]: Point| Vec3 { x, y, z };
    Bounds {
        min: vec(min),
        max: vec(max),
        size: vec(sub(max, min)),
    }
}

impl TriMesh {
    pub fn from_manifold(solid: &Manifold, palette: &Palette) -> Self {
        let gl = solid.get_mesh_gl64(-1);
        let stride = gl.num_prop as usize;
        let mut target: Vec<u32> = (0..(gl.vert_properties.len() / stride.max(1)) as u32).collect();
        for (from, to) in gl.merge_from_vert.iter().zip(&gl.merge_to_vert) {
            target[*from as usize] = *to as u32;
        }
        let mut index: HashMap<u32, u32> = HashMap::new();
        let mut mesh = Self::default();
        for tri in gl.tri_verts.chunks_exact(3) {
            let corners = [tri[0], tri[1], tri[2]].map(|v| {
                let v = target[v as usize];
                *index.entry(v).or_insert_with(|| {
                    let at = v as usize * stride;
                    mesh.vertices.push([
                        gl.vert_properties[at],
                        gl.vert_properties[at + 1],
                        gl.vert_properties[at + 2],
                    ]);
                    mesh.vertices.len() as u32 - 1
                })
            });
            mesh.triangles.push(corners);
        }
        let run_colors = gl.run_original_id.iter().map(|id| palette.get(&(*id as i32)).copied());
        let run_colors: Vec<Option<Color>> = run_colors.collect();
        if run_colors.iter().any(Option::is_some) {
            for (ends, color) in gl.run_index.windows(2).zip(run_colors) {
                let count = (ends[1] - ends[0]) as usize / 3;
                mesh.colors.extend(std::iter::repeat_n(color, count));
            }
            mesh.colors.resize(mesh.triangles.len(), None);
        }
        mesh
    }

    pub fn color(&self, triangle: usize) -> Option<Color> {
        self.colors.get(triangle).copied().flatten()
    }

    /// The different colours in use, in the order they first appear.
    pub fn palette(&self) -> Vec<Color> {
        let mut out = Vec::new();
        for color in self.colors.iter().flatten() {
            if !out.contains(color) {
                out.push(*color);
            }
        }
        out
    }

    /// Adds another mesh, moved into place, without joining the two.
    pub fn append(&mut self, other: &Self, pose: &Mat3x4) {
        let first = self.vertices.len() as u32;
        if !self.colors.is_empty() || !other.colors.is_empty() {
            self.colors.resize(self.triangles.len(), None);
            self.colors.extend((0..other.triangles.len()).map(|i| other.color(i)));
        }
        self.vertices.extend(other.vertices.iter().map(|v| place(pose, *v)));
        self.triangles.extend(other.triangles.iter().map(|t| t.map(|i| i + first)));
    }

    pub fn buffers(&self) -> MeshBuffers {
        let mut colors: Vec<ColorRun> = Vec::new();
        let mut last = None;
        for color in &self.colors {
            match colors.last_mut() {
                Some(run) if last == Some(*color) => run.triangles += 1,
                _ => colors.push(ColorRun {
                    triangles: 1,
                    color: color.map(hex),
                }),
            }
            last = Some(*color);
        }
        MeshBuffers {
            positions: self.vertices.iter().flatten().map(|v| *v as f32).collect(),
            indices: self.triangles.iter().flatten().copied().collect(),
            colors,
        }
    }

    /// Returns `None` when the triangles do not close up into a solid. The
    /// palette tells the kernel's shape numbers and this mesh's colours apart.
    pub fn to_manifold(&self) -> Option<(Manifold, Palette)> {
        let mut order: Vec<usize> = (0..self.triangles.len()).collect();
        order.sort_by_key(|i| self.color(*i));
        let mut starts: Vec<usize> =
            (1..order.len()).filter(|i| self.color(order[*i]) != self.color(order[*i - 1])).collect();
        starts.insert(0, 0);
        let first = Manifold::reserve_ids(starts.len() as u32);
        let ids = first..first + starts.len() as u32;
        let palette = ids
            .clone()
            .zip(&starts)
            .filter_map(|(id, at)| Some((id as i32, self.color(*order.get(*at)?)?)))
            .collect();
        let ends = starts.iter().skip(1).copied().chain([order.len()]);
        let solid = Manifold::from_mesh_gl64(&MeshGL64 {
            num_prop: 3,
            vert_properties: self.vertices.iter().flatten().copied().collect(),
            tri_verts: order.iter().flat_map(|i| self.triangles[*i]).map(u64::from).collect(),
            run_index: [0].into_iter().chain(ends.map(|i| i as u64 * 3)).collect(),
            run_original_id: ids.collect(),
            ..MeshGL64::default()
        });
        (solid.status() == Error::NoError && !solid.is_empty()).then_some((solid, palette))
    }

    pub fn from_buffers(buffers: &MeshBuffers) -> Result<Self, String> {
        let MeshBuffers {
            positions,
            indices,
            colors,
        } = buffers;
        let vertices: Vec<Point> = positions
            .chunks_exact(3)
            .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
            .collect();
        let triangles: Vec<[u32; 3]> = indices.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
        if triangles.is_empty() || indices.iter().any(|i| *i as usize >= vertices.len()) {
            return Err("The mesh data is incomplete.".into());
        }
        let mut out = Self {
            vertices,
            triangles,
            colors: Vec::new(),
        };
        for run in colors {
            let color = run.color.as_deref().and_then(parse);
            let room = out.triangles.len() - out.colors.len();
            let count = room.min(run.triangles as usize);
            out.colors.extend(std::iter::repeat_n(color, count));
        }
        Ok(out)
    }

    pub fn corners(&self, tri: &[u32; 3]) -> [Point; 3] {
        tri.map(|i| self.vertices[i as usize])
    }

    /// Number of separate bodies, counted by which triangles share vertices.
    pub fn pieces(&self) -> usize {
        self.piece_bounds().len()
    }

    /// Extents of every separate body, in the order they appear in the mesh.
    pub fn piece_bounds(&self) -> Vec<Bounds> {
        fn root(parent: &mut [usize], mut at: usize) -> usize {
            while parent[at] != at {
                parent[at] = parent[parent[at]];
                at = parent[at];
            }
            at
        }
        let mut parent: Vec<usize> = (0..self.vertices.len()).collect();
        for tri in &self.triangles {
            let [a, b, c] = tri.map(|i| root(&mut parent, i as usize));
            parent[b] = a;
            let c = root(&mut parent, c);
            parent[c] = a;
        }
        let mut place = HashMap::new();
        let mut bodies: Vec<Vec<Point>> = Vec::new();
        for tri in &self.triangles {
            let body = *place.entry(root(&mut parent, tri[0] as usize)).or_insert_with(|| {
                bodies.push(Vec::new());
                bodies.len() - 1
            });
            bodies[body].extend(self.corners(tri));
        }
        bodies.iter().map(|points| extent(points)).collect()
    }

    pub fn ground_to_bed(&mut self) {
        let dz = self.bounds().min.z;
        for v in &mut self.vertices {
            v[2] -= dz;
        }
    }

    pub fn report(&self, bed: Bed) -> MeshReport {
        let bounds = self.bounds();
        let open_edges = self.open_edges();
        let (side_wall, floor) = self.thickness();
        let (overhang, contact) = self.overhang_and_contact();
        let size = bounds.size;
        MeshReport {
            triangles: self.triangles.len(),
            vertices: self.vertices.len(),
            bounds,
            volume_mm3: self.volume().abs(),
            manifold: open_edges == 0 && !self.triangles.is_empty(),
            open_edges,
            min_wall_mm: side_wall.min(floor),
            side_wall_mm: side_wall,
            floor_mm: floor,
            overhang_area_mm2: overhang,
            bed_contact_mm2: contact,
            fits_bed: size.x <= bed.x + 1e-6 && size.y <= bed.y + 1e-6 && size.z <= bed.z + 1e-6,
            tips_at_deg: self.tips_at(),
        }
    }

    pub fn bounds(&self) -> Bounds {
        extent(&self.vertices)
    }

    pub fn volume(&self) -> f64 {
        self.triangles
            .iter()
            .map(|t| {
                let [a, b, c] = self.corners(t);
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    }

    /// Counts edges that are not shared by exactly two faces running in opposite directions.
    fn open_edges(&self) -> usize {
        let mut edges: HashMap<(u32, u32), (i32, i32)> = HashMap::new();
        for t in &self.triangles {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let entry = edges.entry((a.min(b), a.max(b))).or_default();
                if a < b {
                    entry.0 += 1;
                } else {
                    entry.1 += 1;
                }
            }
        }
        edges.values().filter(|n| **n != (1, 1)).count()
    }

    /// Shoots rays into the material from points on every face and returns the
    /// shortest crossing (sideways, vertical).
    fn thickness(&self) -> (f64, f64) {
        const SAMPLES: [[f64; 3]; 4] = [
            [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0],
            [0.7, 0.15, 0.15],
            [0.15, 0.7, 0.15],
            [0.15, 0.15, 0.7],
        ];
        let size = self.bounds().size;
        let mut side = size.x.min(size.y);
        let mut vertical = size.z;
        let faces: Vec<Face> = self.triangles.iter().map(|t| Face::new(self.corners(t))).collect();
        let tree = Tree::new(&faces);
        let step = (faces.len() / 600).max(1);
        for (i, face) in faces.iter().enumerate().step_by(step) {
            if face.area < 1e-6 {
                continue;
            }
            let dir = scale(face.normal, -1.0);
            for w in SAMPLES {
                let origin = add(
                    add(scale(face.a, w[0]), scale(add(face.a, face.e1), w[1])),
                    scale(add(face.a, face.e2), w[2]),
                );
                let Some((best, hit)) = tree.first_hit(origin, dir, i) else {
                    continue;
                };
                // Only faces that roughly oppose each other form a wall; a sharp
                // edge or tip is not one.
                if dot(faces[hit].normal, face.normal) > -0.94 {
                    continue;
                }
                if face.normal[2].abs() > 0.7 {
                    vertical = vertical.min(best);
                } else {
                    side = side.min(best);
                }
            }
        }
        (side, vertical)
    }

    fn overhang_and_contact(&self) -> (f64, f64) {
        let mut overhang = 0.0;
        let mut contact = 0.0;
        for t in &self.triangles {
            let face = Face::new(self.corners(t));
            let on_bed = self.corners(t).iter().all(|p| p[2] < BED_EPS);
            if on_bed && face.normal[2] < -0.9 {
                contact += face.area;
            } else if face.normal[2] < OVERHANG_NZ {
                overhang += face.area;
            }
        }
        (overhang, contact)
    }

    /// The angle by which the part has to lean before its centre of mass leaves
    /// the area it stands on.
    fn tips_at(&self) -> f64 {
        let (mut volume, mut center) = (0.0, [0.0; 3]);
        for t in &self.triangles {
            let [a, b, c] = self.corners(t);
            let part = dot(a, cross(b, c)) / 6.0;
            volume += part;
            center = add(center, scale(add(add(a, b), c), part / 4.0));
        }
        if volume.abs() < 1e-9 {
            return 0.0;
        }
        let center = scale(center, 1.0 / volume);
        let feet = self.vertices.iter().filter(|v| v[2] < BED_EPS).map(|v| [v[0], v[1]]);
        let outline = hull(feet.collect());
        if outline.len() < 3 {
            return 0.0;
        }
        let inside = (0..outline.len())
            .map(|i| {
                let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                (dx * (center[1] - a[1]) - dy * (center[0] - a[0])) / dx.hypot(dy)
            })
            .fold(f64::INFINITY, f64::min);
        inside.max(0.0).atan2(center[2].max(1e-6)).to_degrees()
    }
}

/// Convex outline of points on the bed, counterclockwise.
fn hull(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let half = |points: &mut dyn Iterator<Item = [f64; 2]>| {
        let mut out: Vec<[f64; 2]> = Vec::new();
        for p in points {
            while let [.., a, b] = out[..] {
                if (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) > 1e-9 {
                    break;
                }
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut out = half(&mut points.iter().copied());
    out.extend(half(&mut points.iter().rev().copied()));
    out
}

/// Moves a point the way a pose moves a part.
pub fn place(pose: &Mat3x4, p: Point) -> Point {
    let Mat3x4 { x, y, z, w } = pose;
    [
        x.x * p[0] + y.x * p[1] + z.x * p[2] + w.x,
        x.y * p[0] + y.y * p[1] + z.y * p[2] + w.y,
        x.z * p[0] + y.z * p[1] + z.z * p[2] + w.z,
    ]
}

pub struct Face {
    a: Point,
    e1: Point,
    e2: Point,
    pub normal: Point,
    pub area: f64,
}

impl Face {
    pub fn new([a, b, c]: [Point; 3]) -> Self {
        let (e1, e2) = (sub(b, a), sub(c, a));
        let n = cross(e1, e2);
        let len = dot(n, n).sqrt();
        Self {
            a,
            e1,
            e2,
            normal: if len > 1e-12 {
                scale(n, 1.0 / len)
            } else {
                [0.0; 3]
            },
            area: len / 2.0,
        }
    }

    pub fn corners(&self) -> [Point; 3] {
        [self.a, add(self.a, self.e1), add(self.a, self.e2)]
    }

    pub fn hit(&self, origin: Point, dir: Point) -> Option<f64> {
        let p = cross(dir, self.e2);
        let det = dot(self.e1, p);
        if det.abs() < 1e-10 {
            return None;
        }
        let from = sub(origin, self.a);
        let u = dot(from, p) / det;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let q = cross(from, self.e1);
        let v = dot(dir, q) / det;
        (v >= 0.0 && u + v <= 1.0).then(|| dot(self.e2, q) / det)
    }
}

pub fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: Point, s: f64) -> Point {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cad::compile;

    fn report(source: &str) -> MeshReport {
        compile(source).unwrap().report(Bed::default())
    }

    #[test]
    fn wall_thickness_is_measured_per_direction() {
        let r = report("difference() { cube([60, 40, 30]); translate([2, 2, 3]) cube([56, 36, 30]); }");
        assert!((r.side_wall_mm - 2.0).abs() < 0.01, "{}", r.side_wall_mm);
        assert!((r.floor_mm - 3.0).abs() < 0.01, "{}", r.floor_mm);
    }

    #[test]
    fn round_walls_are_measured() {
        let r = report(
            "$fn = 96; difference() { cylinder(h=50, r=15); translate([0, 0, -1]) cylinder(h=52, r=13); }",
        );
        assert!((r.side_wall_mm - 2.0).abs() < 0.05, "{}", r.side_wall_mm);
    }

    #[test]
    fn overhang_counts_only_unsupported_faces() {
        assert_eq!(report("cube([10, 10, 10]);").overhang_area_mm2, 0.0);
        let table = "union() { cube([5, 5, 20]); translate([0, 0, 20]) cube([30, 5, 2]); }";
        assert!((report(table).overhang_area_mm2 - 125.0).abs() < 0.01);
        assert!((report(table).bed_contact_mm2 - 25.0).abs() < 0.01);
    }

    #[test]
    fn open_mesh_is_detected() {
        let mut mesh = compile("cube([10, 10, 10]);").unwrap();
        mesh.triangles.pop();
        assert_eq!(mesh.report(Bed::default()).open_edges, 3);
    }

    #[test]
    fn a_part_tips_when_its_mass_leaves_its_foot() {
        let tips = |source| report(source).tips_at_deg;
        assert!((tips("cube(10);") - 45.0).abs() < 1e-6);
        assert!((tips("cube([10, 40, 40]);") - 14.036).abs() < 0.01);
        assert_eq!(tips("cube([5, 5, 20]); translate([0, 0, 20]) cube([60, 5, 5]);"), 0.0);
        assert_eq!(tips("sphere(10);"), 0.0);
    }

    #[test]
    fn colors_survive_the_trip_to_the_window() {
        let source = "color(\"red\") cube(10); translate([20, 0, 0]) cube(5);";
        let mesh = compile(source).unwrap();
        assert_eq!(mesh.palette(), [[255, 0, 0]]);
        let buffers = mesh.buffers();
        assert_eq!(buffers.colors.len(), 2);
        let back = TriMesh::from_buffers(&buffers).unwrap();
        assert_eq!(back.colors, mesh.colors);
    }

    #[test]
    fn buffers_with_bad_indices_are_rejected() {
        let buffers = |positions: &[f32], indices: &[u32]| MeshBuffers {
            positions: positions.to_vec(),
            indices: indices.to_vec(),
            colors: Vec::new(),
        };
        assert!(TriMesh::from_buffers(&buffers(&[0.0; 9], &[0, 1, 9])).is_err());
        assert!(TriMesh::from_buffers(&buffers(&[], &[])).is_err());
    }
}
