mod assembly;
mod eval;
mod partial;
mod shapes;
mod syntax;
mod text;
mod value;

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use manifold_rust::cancel::CancelToken;

use crate::mesh::TriMesh;
use crate::models::Library;
use crate::stop::Stop;
pub use assembly::{assemble, Assembly, Clash, Part};
pub use partial::{compile_partial, Partial};
use shapes::Geo;
pub use syntax::{parse, Expr, Stmt};

const TIME_LIMIT: Duration = Duration::from_secs(60);
/// Recursive modules and long expressions need more than a thread's usual stack.
const STACK_BYTES: usize = 256 << 20;

#[derive(Debug, Clone, thiserror::Error)]
pub enum CadError {
    #[error("Line {line}: {message}")]
    At { line: usize, message: String },
    #[error("{0}")]
    Eval(String),
    #[error("Stopped")]
    Stopped,
}

impl CadError {
    fn parse(line: usize, message: impl Into<String>) -> Self {
        Self::At {
            line,
            message: message.into(),
        }
    }

    fn eval(message: impl Into<String>) -> Self {
        Self::Eval(message.into())
    }

    /// Says which step the error belongs to.
    pub fn within(self, step: &str) -> Self {
        match self {
            Self::Stopped => Self::Stopped,
            other => Self::Eval(format!("{step} {other}")),
        }
    }

    /// Adds a line number, unless a more precise one is already known.
    fn at(self, line: usize) -> Self {
        match self {
            Self::Eval(message) => Self::At { line, message },
            known => known,
        }
    }
}

/// What a source is built with.
pub struct Scene<'a> {
    pub library: &'a Library,
    /// Value of `$assembled`: parts put together instead of laid out for printing.
    assembled: bool,
    /// Value of `$t`, the progress of a motion from 0 to 1.
    time: f64,
    /// The source is still being written, so what fails is left out.
    unfinished: bool,
}

impl<'a> Scene<'a> {
    pub fn new(library: &'a Library) -> Self {
        Self {
            library,
            assembled: false,
            time: 0.0,
            unfinished: false,
        }
    }

    fn assembled(library: &'a Library, time: f64) -> Self {
        Self {
            library,
            assembled: true,
            time,
            unfinished: false,
        }
    }
}

/// Compiles OpenSCAD source that uses no model files.
pub fn compile(source: &str) -> Result<TriMesh, CadError> {
    compile_with(source, &Scene::new(&Library::default()), &Stop::default())
}

/// Compiles OpenSCAD source into a closed mesh that rests on the bed. Gives up
/// when `stop` is set or the time limit passes.
pub fn compile_with(source: &str, scene: &Scene, stop: &Stop) -> Result<TriMesh, CadError> {
    let stmts = parse(source)?;
    guard(stop, TIME_LIMIT, |token| build(&stmts, scene, token))
}

/// Whether a source describes how its parts go together or move.
pub fn has_assembly(source: &str) -> bool {
    source.lines().any(|line| {
        let code = line.split("//").next().unwrap_or_default();
        code.contains("$assembled") || code.match_indices("$t").any(|(at, _)| {
            !code[at + 2..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
        })
    })
}

/// Runs geometry work on a thread of its own that can be stopped.
fn guard<T: Send>(
    stop: &Stop,
    limit: Duration,
    work: impl FnOnce(CancelToken) -> Result<T, CadError> + Send,
) -> Result<T, CadError> {
    let token = CancelToken::new();
    let started = Instant::now();
    let mut late = false;
    let result = thread::scope(|scope| {
        let (done, result) = mpsc::channel();
        let inner = token.clone();
        thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn_scoped(scope, move || {
                let _ = done.send(work(inner));
            })
            .map_err(|e| CadError::eval(format!("the builder could not start: {e}")))?;
        loop {
            match result.recv_timeout(Duration::from_millis(50)) {
                Ok(result) => return result,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(CadError::eval("the geometry engine failed on this shape"))
                }
                Err(RecvTimeoutError::Timeout) => {
                    late = started.elapsed() > limit;
                    if late || stop.is_set() {
                        token.cancel();
                    }
                }
            }
        }
    });
    match result {
        Err(CadError::Stopped) if late => Err(CadError::eval(format!(
            "this took longer than {} seconds to build; use fewer pieces or a lower $fn",
            limit.as_secs()
        ))),
        result => result,
    }
}

fn build(stmts: &[Stmt], scene: &Scene, token: CancelToken) -> Result<TriMesh, CadError> {
    let (shape, palette) = eval::run(stmts, scene, token)?;
    let solid = match shape {
        Geo::Solid(solid) => solid,
        Geo::Empty => return Err(CadError::eval("the result is empty")),
        Geo::Flat(_) => {
            return Err(CadError::eval("the result is flat; use linear_extrude to give it a height"))
        }
    };
    let mut mesh = TriMesh::from_manifold(&solid, &palette);
    if mesh.triangles.is_empty() {
        return Err(CadError::eval("the result is empty"));
    }
    mesh.ground_to_bed();
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_prompt;
    use crate::scad::generate_source;
    use crate::spec::Bed;

    fn build(prompt: &str) -> TriMesh {
        let spec = parse_prompt(prompt).unwrap_or_else(|e| panic!("{prompt}: {}", e.message));
        let source = generate_source(&spec);
        compile(&source).unwrap_or_else(|e| panic!("{prompt}: {e}\n{source}"))
    }

    #[test]
    fn box_volume_is_exact() {
        let mesh = build("40x20x10 box");
        assert_eq!(mesh.triangles.len(), 12);
        assert!((mesh.volume() - 8000.0).abs() < 1e-6);
    }

    #[test]
    fn holes_remove_the_right_volume() {
        let mesh = build("80x50x4 plate with 4 holes 4mm");
        let expected = 80.0 * 50.0 * 4.0 - 4.0 * std::f64::consts::PI * 4.0 * 4.0;
        assert!((mesh.volume() - expected).abs() < 1.0, "{}", mesh.volume());
    }

    #[test]
    fn open_box_is_hollow() {
        let mesh = build("60x40x30 open box with 2mm walls");
        let expected = 60.0 * 40.0 * 30.0 - 56.0 * 36.0 * 28.0;
        assert!((mesh.volume() - expected).abs() < 1e-6, "{}", mesh.volume());
    }

    #[test]
    fn every_shape_builds_a_closed_mesh_of_the_right_size() {
        for (prompt, size) in [
            ("40x20x10 box with 2mm rounded corners and a 1mm chamfer", [40.0, 20.0, 10.0]),
            ("40x20x10 box with a 1mm chamfer", [40.0, 20.0, 10.0]),
            ("60x40x30 open box with 2mm walls and 5mm rounded corners", [60.0, 40.0, 30.0]),
            ("60x40x30 open box with a lid", [128.0, 40.0, 30.0]),
            ("80x50x4 plate with 6 holes 3mm", [80.0, 50.0, 4.0]),
            ("cylinder 20mm diameter 30mm tall with a 1mm chamfer", [20.0, 20.0, 30.0]),
            ("tube 30mm diameter 50mm tall wall 2mm", [30.0, 30.0, 50.0]),
            ("cup 70mm diameter 80mm tall", [70.0, 70.0, 80.0]),
            ("cone 30mm diameter 40mm tall", [30.0, 30.0, 40.0]),
            ("cone 30mm diameter 40mm tall top diameter 10mm", [30.0, 30.0, 40.0]),
            ("sphere 30mm", [30.0, 30.0, 30.0]),
            ("M3 hex standoff 10mm tall", [9.24, 8.0, 10.0]),
            ("M8 washer", [16.0, 16.0, 1.6]),
            ("M3 spacer 10mm tall", [8.0, 8.0, 10.0]),
            ("L bracket 50x30x40 with 4 M4 holes", [50.0, 30.0, 40.0]),
            ("phone stand", [75.0, 75.0, 90.0]),
        ] {
            let report = build(prompt).report(Bed::default());
            assert!(report.manifold, "{prompt}: {} open edges", report.open_edges);
            assert!(report.volume_mm3 > 0.0, "{prompt}");
            let got = report.bounds.size;
            for (a, b) in [got.x, got.y, got.z].into_iter().zip(size) {
                assert!((a - b).abs() < 0.05, "{prompt}: {got:?}");
            }
        }
    }

    #[test]
    fn bad_source_is_an_error() {
        assert!(compile("cube([10,10,10]\nthis is not scad").is_err());
        assert!(compile("").is_err());
        assert!(compile("pyramid(3);").unwrap_err().to_string().contains("pyramid"));
    }

    fn size(source: &str) -> [f64; 3] {
        let mesh = compile(source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        assert_eq!(mesh.report(Bed::default()).open_edges, 0, "{source}");
        let s = mesh.bounds().size;
        [s.x, s.y, s.z].map(|v| (v * 100.0).round() / 100.0)
    }

    fn volume(source: &str) -> f64 {
        compile(source).unwrap_or_else(|e| panic!("{e}\n{source}")).volume()
    }

    fn error(source: &str) -> String {
        compile(source).unwrap_err().to_string()
    }

    #[test]
    fn variables_modules_and_loops_work() {
        let source = "
            // [10:100] Width
            width = 60; count = 4;
            gap = width / count;
            function half(x) = x / 2;
            module peg(h = 5, d) { cylinder(h = h, d = d, center = false, $fn = 24); }
            union() {
                cube([width, half(20), 2]);
                for (i = [0 : count - 1]) translate([gap * (i + 0.5), 5, 2]) peg(d = 4);
            }";
        assert_eq!(size(source), [60.0, 10.0, 7.0]);
    }

    #[test]
    fn the_last_assignment_wins() {
        assert_eq!(size("a = 5; cube(a); a = 8;"), [8.0; 3]);
    }

    #[test]
    fn dollar_variables_follow_the_call_chain() {
        let source = |n: u32| {
            format!("module m() cylinder(h = 1, r = 10); module outer() m(); outer($fn = {n});")
        };
        let triangles = |n| compile(&source(n)).unwrap().triangles.len();
        assert_eq!(triangles(6), 20);
        assert_eq!(triangles(12), 44);
    }

    #[test]
    fn children_can_be_placed_by_a_module() {
        let source = "
            module twice(gap) { children(0); translate([gap, 0, 0]) children(1); echo($children); }
            twice(20) { cube(5); cube(8); }";
        assert_eq!(size(source), [28.0, 8.0, 8.0]);
    }

    #[test]
    fn flat_shapes_can_be_extruded() {
        assert_eq!(size("linear_extrude(4) square([10, 20], center = true);"), [10.0, 20.0, 4.0]);
        let ring = "linear_extrude(2) difference() { offset(r = 2) square(10); square(10); }";
        assert_eq!(size(ring), [14.0, 14.0, 2.0]);
        let holed = "linear_extrude(1) polygon([[0,0],[10,0],[10,10],[0,10],[2,2],[8,2],[8,8],[2,8]],
            paths = [[0,1,2,3],[4,5,6,7]]);";
        assert!((volume(holed) - 64.0).abs() < 1e-6);
        let vase = "linear_extrude(height = 50, twist = 90, scale = 1.5) circle(d = 40, $fn = 6);";
        assert_eq!(size(vase)[2], 50.0);
        assert!(error("square(5);").contains("linear_extrude"));
    }

    #[test]
    fn twist_turns_clockwise_from_above() {
        let source = "linear_extrude(height = 10, twist = 90) translate([10, 0]) square(2);";
        let mesh = compile(source).unwrap();
        let top = mesh.vertices.iter().filter(|v| v[2] > 9.99);
        assert!(top.clone().count() > 0 && top.clone().all(|v| v[1] < 0.0));
    }

    #[test]
    fn profiles_can_be_revolved() {
        let ring = "rotate_extrude($fn = 64) translate([10, 0]) square([2, 5]);";
        assert_eq!(size(ring), [24.0, 24.0, 5.0]);
        let quarter = "rotate_extrude(angle = 90) translate([10, 0]) square(2);";
        assert_eq!(size(quarter), [12.0, 12.0, 2.0]);
        assert!(error("rotate_extrude() square(4, center = true);").contains("one side"));
    }

    #[test]
    fn transforms_match_openscad() {
        assert_eq!(size("rotate([90, 0, 0]) cube([1, 2, 3]);"), [1.0, 3.0, 2.0]);
        assert_eq!(size("rotate(90, [0, 1, 0]) cube([1, 2, 3]);"), [3.0, 2.0, 1.0]);
        assert_eq!(size("rotate(90) cube([1, 2, 3]);"), [2.0, 1.0, 3.0]);
        assert_eq!(size("scale(2) cube([1, 2, 3]);"), [2.0, 4.0, 6.0]);
        assert_eq!(size("resize([10, 0, 0]) cube([1, 2, 3]);"), [10.0, 2.0, 3.0]);
        assert_eq!(size("hull() { cube(1); translate([9, 0, 0]) cube(1); }"), [10.0, 1.0, 1.0]);
        assert_eq!(size("minkowski() { cube(10); cube(2); }"), [12.0; 3]);
        assert!(volume("mirror([1, 0, 0]) cube(2);") > 7.9);
        let cone = "cylinder(h = 10, d1 = 0, d2 = 20);";
        assert_eq!(size(cone), [20.0, 20.0, 10.0]);
    }

    #[test]
    fn hidden_parts_are_left_out() {
        assert_eq!(size("%cube(50); *cube(40); #cube(3);"), [3.0; 3]);
    }

    #[test]
    fn lists_and_functions_work() {
        let source = "
            points = [for (a = [0 : 60 : 300]) 10 * [cos(a), sin(a)]];
            function total(v, i = 0) = i == len(v) ? 0 : v[i] + total(v, i + 1);
            linear_extrude(total([1, 2, 3])) polygon(concat(points, []));";
        assert_eq!(size(source), [20.0, 17.32, 6.0]);
        let steps = "let (s = [for (i = [1:5]) if (i % 2 == 1) i]) cube([len(s), max(s), s.y]);";
        assert_eq!(size(steps), [3.0, 5.0, 3.0]);
    }

    #[test]
    fn polyhedra_are_checked() {
        let faces = "[[0,1,2],[0,3,1],[1,3,2],[2,3,0]]";
        let points = "[[0,0,0],[10,0,0],[0,10,0],[0,0,10]]";
        let solid = volume(&format!("polyhedron(points = {points}, faces = {faces});"));
        assert!((solid - 1000.0 / 6.0).abs() < 1e-3);
        assert!(error(&format!("polyhedron({points}, [[0,1,2]]);")).contains("not closed"));
    }

    #[test]
    fn colors_follow_their_shapes() {
        let colors = |source: &str| compile(source).unwrap().palette();
        let (red, blue) = ([255, 0, 0], [0, 0, 255]);
        let both = "color(\"red\") cube(10); color([0, 0, 1]) translate([5, 5, 5]) cube(10);";
        assert_eq!(colors(both).len(), 2);
        assert_eq!(colors("color(\"red\") { color(\"blue\") cube(3); sphere(4); }"), [red]);
        assert_eq!(colors("rotate([0, 90, 0]) scale(2) color(\"#00f\") cube(3);"), [blue]);
        assert!(colors("cube(3);").is_empty());
        assert!(error("color(\"reddish\") cube(3);").contains("reddish"));

        let drilled = "difference() { color(\"red\") cube(10); translate([5, 5, -1]) cylinder(12, 2); }";
        let mesh = compile(drilled).unwrap();
        assert!(mesh.colors.iter().all(|c| *c == Some(red)));
        let inlaid = "difference() { color(\"red\") cube(10); color(\"blue\") cube(5); }";
        assert_eq!(colors(inlaid).len(), 2);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn letters_have_holes_and_can_be_centred() {
        let source = "linear_extrude(2) text(\"Bo\", size = 10, halign = \"center\");";
        let [width, height, _] = size(source);
        assert!((12.0..20.0).contains(&width) && (9.0..11.0).contains(&height));
        let filled = "linear_extrude(2) hull() text(\"o\", size = 10);";
        assert!(volume("linear_extrude(2) text(\"o\", size = 10);") < 0.8 * volume(filled));
    }

    #[test]
    fn errors_name_the_line() {
        assert!(error("cube(5);\ncube(widht);").starts_with("Line 2: "));
        assert!(error("cube(5);\ncube(widht);").contains("widht"));
        assert!(error("cube(5)\nsphere(2").contains("Line 2"));
        assert!(error("\n\nmodule a() { cube(0); }\na();").starts_with("Line 3: "));
        assert!(error("use <other.scad>").contains("not available"));
        assert!(error("cube(5); linear_extrude(2) cube(5);").contains("flat shape"));
    }

    #[test]
    fn runaway_source_is_stopped() {
        assert!(error("module a() a(); a();").contains("too many times"));
        assert!(error("function f(x) = f(x + 1); cube(f(1));").contains("too many times"));
        assert!(error("for (i = [0:1e9]) cube(1);").contains("too many steps"));
        let stop = Stop::default();
        stop.set();
        let slow = "for (i = [0:3000]) translate([i, 0, 0]) sphere(3, $fn = 100);";
        let library = Library::default();
        let scene = Scene::new(&library);
        assert!(matches!(compile_with(slow, &scene, &stop), Err(CadError::Stopped)));
    }
}
