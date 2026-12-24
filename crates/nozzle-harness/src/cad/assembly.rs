use std::time::{Duration, Instant};

use manifold_rust::cancel::CancelToken;
use manifold_rust::linalg::{Mat3x4, Vec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{Error, OpType};
use serde::{Deserialize, Serialize};

use super::eval::{run_parts, Piece};
use super::syntax::{parse, Stmt};
use super::{guard, CadError, Scene, TIME_LIMIT};
use crate::color::Palette;
use crate::mesh::{place, MeshBuffers, TriMesh};
use crate::models::Library;
use crate::stop::Stop;

const MAX_STEPS: usize = 24;
const MIN_STEPS: usize = 6;
/// Time to spend on the frames of a motion, which decides how many there are.
const MOTION_BUDGET: Duration = Duration::from_secs(12);
/// Parts that touch share a sliver of volume through rounding.
const CLASH_MM3: f64 = 0.5;

/// The parts put together, with where each one is during the motion.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Assembly {
    pub parts: Vec<Part>,
    /// Moments of the motion from start to end. A single one when nothing moves.
    pub frames: usize,
    pub clashes: Vec<Clash>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub mesh: MeshBuffers,
    /// Column-major 4 by 4 matrix for every frame.
    pub poses: Vec<[f64; 16]>,
    /// The part's mesh in every frame, when it changes shape and not just place.
    pub shapes: Vec<MeshBuffers>,
}

/// Two parts that occupy the same space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clash {
    /// Positions in `Assembly::parts`.
    pub parts: [usize; 2],
    /// The largest shared volume.
    pub volume_mm3: f64,
    /// Frames in which the parts overlap.
    pub frames: Vec<usize>,
    /// The frame with the largest overlap.
    pub worst: usize,
}

impl Assembly {
    pub fn moves(&self) -> bool {
        self.frames > 1
    }

    /// Everything in its place at one moment of the motion.
    pub fn at(&self, time: f64) -> TriMesh {
        let frame = (time * (self.frames - 1) as f64).round() as usize;
        let mut out = TriMesh::default();
        for part in &self.parts {
            let shape = part.shapes.get(frame).unwrap_or(&part.mesh);
            let m = &part.poses[frame];
            let column = |i: usize| Vec3::new(m[i], m[i + 1], m[i + 2]);
            let pose = Mat3x4 {
                x: column(0),
                y: column(4),
                z: column(8),
                w: column(12),
            };
            if let Ok(mesh) = TriMesh::from_buffers(shape) {
                out.append(&mesh, &pose);
            }
        }
        out
    }

    /// Says which parts run into each other, and when.
    pub fn describe_clashes(&self) -> Vec<String> {
        let last = (self.frames - 1).max(1) as f64;
        let percent = |frame: usize| (frame as f64 / last * 100.0).round();
        let sentence = |clash: &Clash| {
            let [a, b] = clash.parts.map(|i| self.parts[i].name.as_str());
            let volume = clash.volume_mm3.round().max(1.0);
            let spans = clash.frames.chunk_by(|a, b| a + 1 == *b).map(|span| {
                match (percent(span[0]), percent(span[span.len() - 1])) {
                    (from, to) if from == to => format!("at {from}%"),
                    (from, to) => format!("from {from}% to {to}%"),
                }
            });
            let when = if !self.moves() {
                String::new()
            } else if clash.frames.len() == self.frames {
                " during the whole motion".into()
            } else {
                format!(" {} of the motion", spans.collect::<Vec<_>>().join(" and "))
            };
            format!("{a} and {b} overlap by {volume} mm³{when}.")
        };
        self.clashes.iter().map(sentence).collect()
    }
}

/// One moment of the assembly.
struct Frame {
    parts: Vec<Piece>,
    meshes: Vec<TriMesh>,
}

/// Puts the parts of a source together, follows their motion, and looks for
/// parts that run into each other.
pub fn assemble(source: &str, library: &Library, stop: &Stop) -> Result<Assembly, CadError> {
    let stmts = parse(source)?;
    guard(stop, TIME_LIMIT, |token| build(&stmts, library, &token))
}

fn build(stmts: &[Stmt], library: &Library, token: &CancelToken) -> Result<Assembly, CadError> {
    let at = |time| frame(stmts, &Scene::assembled(library, time), token);
    let started = Instant::now();
    let first = at(0.0)?;
    let took = started.elapsed().as_secs_f64().max(1e-3);
    if first.parts.is_empty() {
        return Err(CadError::eval("there is nothing in the assembled view"));
    }
    let moves = [0.37, 1.0].into_iter().try_fold(false, |moves, time| {
        Ok(moves || !same(&first, &at(time)?))
    })?;

    let mut frames = vec![first];
    if moves {
        let steps = ((MOTION_BUDGET.as_secs_f64() / took) as usize).clamp(MIN_STEPS, MAX_STEPS);
        for i in 1..=steps {
            let next = at(i as f64 / steps as f64)?;
            if next.parts.len() != frames[0].parts.len() {
                return Err(CadError::eval(
                    "the assembled view has a different number of parts at different values of $t; \
                     keep every part and only move it",
                ));
            }
            frames.push(next);
        }
    }
    let clashes = find_clashes(&frames, token)?;

    let low = frames[0].parts.iter().zip(&frames[0].meshes).flat_map(|(part, mesh)| {
        mesh.vertices.iter().map(|v| place(&part.pose, *v)[2])
    });
    let low = low.fold(f64::INFINITY, f64::min);
    let names = numbered(frames[0].parts.iter().map(|p| p.name.as_str()).collect());
    let parts = names
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let mesh = &frames[0].meshes[i];
            let rigid = frames.iter().all(|f| f.meshes[i].vertices == mesh.vertices);
            Part {
                name,
                mesh: mesh.buffers(),
                poses: frames.iter().map(|f| matrix(&f.parts[i].pose, low)).collect(),
                shapes: if rigid {
                    Vec::new()
                } else {
                    frames.iter().map(|f| f.meshes[i].buffers()).collect()
                },
            }
        })
        .collect();
    Ok(Assembly {
        parts,
        frames: frames.len(),
        clashes,
    })
}

fn frame(stmts: &[Stmt], scene: &Scene, token: &CancelToken) -> Result<Frame, CadError> {
    let (parts, palette): (Vec<Piece>, Palette) = run_parts(stmts, scene, token.clone())?;
    let meshes = parts.iter().map(|p| TriMesh::from_manifold(&p.solid, &palette)).collect();
    Ok(Frame { parts, meshes })
}

fn same(a: &Frame, b: &Frame) -> bool {
    let pose = |p: &Piece| matrix(&p.pose, 0.0);
    a.parts.len() == b.parts.len()
        && a.parts.iter().zip(&b.parts).all(|(a, b)| pose(a) == pose(b))
        && a.meshes.iter().zip(&b.meshes).all(|(a, b)| a.vertices == b.vertices)
}

fn find_clashes(frames: &[Frame], token: &CancelToken) -> Result<Vec<Clash>, CadError> {
    let mut out: Vec<Clash> = Vec::new();
    for (i, frame) in frames.iter().enumerate() {
        let placed: Vec<Manifold> =
            frame.parts.iter().map(|p| p.solid.transform(&p.pose)).collect();
        for a in 0..placed.len() {
            for b in a + 1..placed.len() {
                let volume = shared(&placed[a], &placed[b], token)?;
                if volume < CLASH_MM3 {
                    continue;
                }
                match out.iter_mut().find(|c| c.parts == [a, b]) {
                    Some(clash) => {
                        clash.frames.push(i);
                        if volume > clash.volume_mm3 {
                            clash.volume_mm3 = volume;
                            clash.worst = i;
                        }
                    }
                    None => out.push(Clash {
                        parts: [a, b],
                        volume_mm3: volume,
                        frames: vec![i],
                        worst: i,
                    }),
                }
            }
        }
    }
    Ok(out)
}

fn shared(a: &Manifold, b: &Manifold, token: &CancelToken) -> Result<f64, CadError> {
    let (one, two) = (a.bounding_box(), b.bounding_box());
    let apart = one.max.x <= two.min.x
        || two.max.x <= one.min.x
        || one.max.y <= two.min.y
        || two.max.y <= one.min.y
        || one.max.z <= two.min.z
        || two.max.z <= one.min.z;
    if apart {
        return Ok(0.0);
    }
    let both = a.boolean_with_token(b, OpType::Intersect, Some(token));
    if token.is_cancelled() {
        return Err(CadError::Stopped);
    }
    Ok(if both.status() == Error::NoError { both.volume().abs() } else { 0.0 })
}

/// Lowered so that the assembly stands on the plate at the start.
fn matrix(pose: &Mat3x4, low: f64) -> [f64; 16] {
    let Mat3x4 { x, y, z, w } = pose;
    [
        x.x, x.y, x.z, 0.0, y.x, y.y, y.z, 0.0, z.x, z.y, z.z, 0.0, w.x, w.y, w.z - low, 1.0,
    ]
}

/// Numbers the parts that share a name.
fn numbered(names: Vec<&str>) -> Vec<String> {
    let count = |name: &str, until: usize| names[..until].iter().filter(|n| **n == name).count();
    (0..names.len())
        .map(|i| match count(names[i], names.len()) {
            1 => names[i].to_string(),
            _ => format!("{} {}", names[i], count(names[i], i) + 1),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cad::{compile, has_assembly};

    const BOX: &str = "
        module tray() difference() { cube([40, 30, 20]); translate([2, 2, 2]) cube([36, 26, 20]); }
        module lid() color(\"orange\") cube([40, 30, 2]);
        module foot() cylinder(h = 3, d = 4);
        if ($assembled) {
            translate([0, 0, 3]) tray();
            translate([0, 30, 23]) rotate([-110 * $t, 0, 0]) translate([0, -30, 0]) lid();
            for (x = [5, 35]) translate([x, 15, 0]) foot();
        } else {
            tray();
            translate([45, 0, 0]) lid();
        }";

    fn put_together(source: &str) -> Assembly {
        assemble(source, &Library::default(), &Stop::default()).unwrap()
    }

    #[test]
    fn parts_are_named_and_follow_their_motion() {
        let made = put_together(BOX);
        let names: Vec<_> = made.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Tray", "Lid", "Foot 1", "Foot 2"]);
        assert_eq!(made.frames, MAX_STEPS + 1);
        let lid = &made.parts[1];
        assert!(lid.shapes.is_empty() && lid.poses[0] != lid.poses[24]);
        assert_eq!(lid.mesh.colors[0].color.as_deref(), Some("#ffa500"));
        assert!(made.parts[0].poses.iter().all(|p| p[14] == 3.0));
        assert_eq!(made.clashes, []);
        assert_eq!(made.at(0.0).triangles.len(), made.at(1.0).triangles.len());
        assert!(made.at(1.0).bounds().size.z > 40.0);
        // The print layout is a different arrangement of the same source.
        assert_eq!(compile(BOX).unwrap().bounds().size.x, 85.0);
    }

    #[test]
    fn repeated_collisions_are_told_apart() {
        let source = "module post() cube([5, 5, 20]); module arm() cube([10, 5, 5]);
            post(); rotate([0, 0, 720 * $t]) translate([4, 0, 10]) arm();";
        let text = &put_together(source).describe_clashes()[0];
        assert!(text.contains("% and from "), "{text}");
    }

    #[test]
    fn a_collision_on_the_way_is_found() {
        let source = "module post() cube([5, 5, 20]); module arm() cube([30, 5, 5]);
            post(); translate([40 - 60 * $t, 0, 10]) arm();";
        let made = put_together(source);
        assert_eq!(made.clashes.len(), 1);
        let clash = &made.clashes[0];
        assert_eq!(clash.parts, [0, 1]);
        assert_eq!(clash.frames.last(), Some(&(made.frames - 1)));
        assert!(clash.frames.len() > 8 && clash.frames.len() < 12, "{clash:?}");
        assert!(clash.frames.contains(&clash.worst));
        assert!((clash.volume_mm3 - 125.0).abs() < 1.0);
        let text = &made.describe_clashes()[0];
        assert!(text.starts_with("Post and Arm overlap by 125 mm³ from "), "{text}");
    }

    #[test]
    fn a_spring_changes_shape_and_a_still_assembly_has_one_frame() {
        let spring = put_together("module spring() cylinder(h = 20 - 10 * $t, r = 4); spring();");
        assert_eq!(spring.parts[0].shapes.len(), spring.frames);
        let still = put_together("a = $assembled; cube(5); translate([5, 0, 0]) cube(5);");
        assert_eq!((still.frames, still.parts.len(), still.clashes.len()), (1, 2, 0));
        assert_eq!(still.parts[1].name, "Part 2");
    }

    #[test]
    fn a_wrapped_assembly_is_opened_up() {
        let source = "module a() cube(5); module b() cube(3);
            module everything() { a(); translate([9, 0, 0]) b(); }
            if ($assembled) everything(); else a();";
        assert_eq!(put_together(source).parts.len(), 2);
    }

    #[test]
    fn only_sources_that_ask_for_it_have_an_assembly() {
        assert!(has_assembly("if ($assembled) cube(1);") && has_assembly("a = 5 * $t;"));
        assert!(!has_assembly("$tall = 5; // turns with $t\ncube(1);"));
    }
}
