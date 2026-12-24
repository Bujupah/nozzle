use std::cell::RefCell;
use std::f64::consts::PI;

use manifold_rust::cancel::CancelToken;
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Mat3x4, Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{Error, OpType};

use super::eval::Args;
use super::text;
use super::value::Value;
use super::CadError;
use crate::color::{self, Color, Palette};
use crate::mesh::TriMesh;
use crate::models::Library;
use crate::threemf::{compose, IDENTITY};

const EVEN_ODD: i32 = 0;
const JOIN_ROUND: i32 = 1;
const JOIN_MITER: i32 = 2;
const JOIN_BEVEL: i32 = 3;
const MAX_SEGMENTS: f64 = 256.0;

pub enum Geo {
    Empty,
    Solid(Manifold),
    Flat(CrossSection),
}

/// What building a shape needs besides its arguments.
pub struct Bench<'a> {
    pub token: CancelToken,
    pub library: &'a Library,
    pub palette: RefCell<Palette>,
}

impl Bench<'_> {
    pub fn paint(&self, solid: &Manifold, color: Color) -> Manifold {
        let solid = solid.as_original();
        self.palette.borrow_mut().insert(solid.original_id(), color);
        solid
    }

    /// The colour of a solid that has the same one everywhere.
    fn only_color(&self, solid: &Manifold) -> Option<Color> {
        let palette = self.palette.borrow();
        if palette.is_empty() {
            return None;
        }
        let mesh = TriMesh::from_manifold(solid, &palette);
        let first = mesh.color(0)?;
        mesh.colors.iter().all(|c| *c == Some(first)).then_some(first)
    }
}

/// The `$fn`, `$fa` and `$fs` in force where a round shape is made.
#[derive(Clone, Copy)]
pub struct Detail {
    pub count: f64,
    pub angle: f64,
    pub size: f64,
}

impl Detail {
    fn segments(self, radius: f64) -> i32 {
        let wanted = if self.count > 0.0 {
            self.count.max(3.0)
        } else {
            let by_angle = 360.0 / self.angle.max(0.01);
            let by_size = 2.0 * PI * radius.abs() / self.size.max(0.01);
            by_angle.min(by_size).max(5.0).ceil()
        };
        wanted.min(MAX_SEGMENTS) as i32
    }
}

pub fn union(parts: Vec<Geo>, token: &CancelToken) -> Result<Geo, CadError> {
    let (solids, flats) = split(parts)?;
    if !flats.is_empty() {
        return Ok(Geo::Flat(CrossSection::batch_boolean(&flats, OpType::Add)));
    }
    Ok(add_up(solids, token)?.map_or(Geo::Empty, Geo::Solid))
}

pub fn intersection(parts: Vec<Geo>, token: &CancelToken) -> Result<Geo, CadError> {
    if parts.iter().any(|p| matches!(p, Geo::Empty)) {
        return Ok(Geo::Empty);
    }
    let (solids, flats) = split(parts)?;
    if !flats.is_empty() {
        return Ok(Geo::Flat(CrossSection::batch_boolean(&flats, OpType::Intersect)));
    }
    let mut solids = solids.into_iter();
    let Some(first) = solids.next() else {
        return Ok(Geo::Empty);
    };
    solids
        .try_fold(first, |all, next| {
            checked(all.boolean_with_token(&next, OpType::Intersect, Some(token)), token)
        })
        .map(Geo::Solid)
}

/// The first child minus all the others.
fn difference(mut parts: Vec<Geo>, bench: &Bench) -> Result<Geo, CadError> {
    let token = &bench.token;
    if parts.is_empty() {
        return Ok(Geo::Empty);
    }
    let cuts = parts.split_off(1);
    let Some(body) = parts.pop() else {
        return Ok(Geo::Empty);
    };
    match (body, union(cuts, token)?) {
        (Geo::Empty, _) => Ok(Geo::Empty),
        (body, Geo::Empty) => Ok(body),
        (Geo::Solid(a), Geo::Solid(b)) => {
            // A hole shows the material it was cut into, unless the cutter has colours.
            let plain = TriMesh::from_manifold(&b, &bench.palette.borrow()).colors.is_empty();
            let b = match bench.only_color(&a).filter(|_| plain) {
                Some(color) => bench.paint(&b, color),
                None => b,
            };
            checked(a.boolean_with_token(&b, OpType::Subtract, Some(token)), token).map(Geo::Solid)
        }
        (Geo::Flat(a), Geo::Flat(b)) => Ok(Geo::Flat(a.difference(&b))),
        _ => Err(mixed()),
    }
}

fn split(parts: Vec<Geo>) -> Result<(Vec<Manifold>, Vec<CrossSection>), CadError> {
    let (mut solids, mut flats) = (Vec::new(), Vec::new());
    for part in parts {
        match part {
            Geo::Empty => {}
            Geo::Solid(s) => solids.push(s),
            Geo::Flat(f) => flats.push(f),
        }
    }
    if !solids.is_empty() && !flats.is_empty() {
        return Err(mixed());
    }
    Ok((solids, flats))
}

fn mixed() -> CadError {
    CadError::eval("flat and solid shapes cannot be combined; extrude the flat one first")
}

/// Joins neighbours in pairs, which stays fast for long rows of parts.
fn add_up(mut solids: Vec<Manifold>, token: &CancelToken) -> Result<Option<Manifold>, CadError> {
    while solids.len() > 1 {
        let mut next = Vec::with_capacity(solids.len().div_ceil(2));
        for pair in solids.chunks(2) {
            next.push(match pair {
                [a, b] => checked(a.boolean_with_token(b, OpType::Add, Some(token)), token)?,
                rest => rest[0].clone(),
            });
        }
        solids = next;
    }
    Ok(solids.pop())
}

fn checked(solid: Manifold, token: &CancelToken) -> Result<Manifold, CadError> {
    if token.is_cancelled() {
        return Err(CadError::Stopped);
    }
    match solid.status() {
        Error::NoError => Ok(solid),
        other => Err(CadError::eval(format!("the geometry failed ({other:?})"))),
    }
}

/// Builds one shape or applies one operation to its children.
pub fn build(
    name: &str,
    args: &Args,
    detail: Detail,
    parts: Vec<Geo>,
    bench: &Bench,
) -> Result<Option<Geo>, CadError> {
    let token = &bench.token;
    let solid = |m: Manifold| checked(m, token).map(|m| Some(Geo::Solid(m)));
    let flat = |c: CrossSection| Ok(Some(Geo::Flat(c)));
    match name {
        "cube" => {
            let size = size3(args.get("size", 0), 1.0)
                .filter(|s| s.x > 0.0 && s.y > 0.0 && s.z > 0.0)
                .ok_or_else(|| CadError::eval("cube needs a size above 0"))?;
            solid(Manifold::cube(size, args.flag("center", 1)))
        }
        "sphere" => {
            let radius = radius(args, "r", "d", 0).unwrap_or(1.0);
            positive("sphere", "radius", radius)?;
            solid(Manifold::sphere(radius, detail.segments(radius)))
        }
        "cylinder" => {
            let height = args.num("h", 0).unwrap_or(1.0);
            positive("cylinder", "height", height)?;
            let both = radius(args, "r", "d", usize::MAX);
            let low = radius(args, "r1", "d1", 1).or(both).unwrap_or(1.0);
            let high = radius(args, "r2", "d2", 2).or(both).unwrap_or(low);
            if low < 0.0 || high < 0.0 || low + high == 0.0 {
                return Err(CadError::eval("cylinder needs a radius above 0"));
            }
            let segments = detail.segments(low.max(high));
            solid(Manifold::cylinder_centered(height, low, high, segments, args.flag("center", 3)))
        }
        "polyhedron" => polyhedron(args).and_then(solid),
        "square" => {
            let size = match args.get("size", 0) {
                None => Some(Vec2::new(1.0, 1.0)),
                Some(Value::Num(n)) => Some(Vec2::new(*n, *n)),
                Some(value) => point2(value),
            }
            .filter(|s| s.x > 0.0 && s.y > 0.0)
            .ok_or_else(|| CadError::eval("square needs a size above 0"))?;
            flat(CrossSection::square_vec2(size, args.flag("center", 1)))
        }
        "circle" => {
            let radius = radius(args, "r", "d", 0).unwrap_or(1.0);
            positive("circle", "radius", radius)?;
            flat(CrossSection::circle(radius, detail.segments(radius)))
        }
        "polygon" => polygon(args).and_then(flat),
        "text" => {
            let content = args.get("text", 0).map(Value::to_string).unwrap_or_default();
            let word = |name| args.named(name).map(Value::to_string).unwrap_or_default();
            text::outline(&text::Style {
                text: &content,
                size: args.num("size", 1).unwrap_or(10.0),
                spacing: args.num("spacing", usize::MAX).unwrap_or(1.0),
                bold: word("font").to_lowercase().contains("bold"),
                halign: &word("halign"),
                valign: &word("valign"),
            })
            .and_then(flat)
        }
        "linear_extrude" => {
            let Some(outline) = outline(name, parts, token)? else {
                return Ok(None);
            };
            extrude(&outline, args, detail).and_then(solid)
        }
        "rotate_extrude" => {
            let Some(outline) = outline(name, parts, token)? else {
                return Ok(None);
            };
            revolve(&outline, args, detail).and_then(solid)
        }
        "union" | "group" | "render" => union(parts, token).map(Some),
        "color" => {
            let color = paint(args)?;
            union(parts, token).map(|shape| match (shape, color) {
                (Geo::Solid(s), Some(color)) => Some(Geo::Solid(bench.paint(&s, color))),
                (shape, _) => Some(shape),
            })
        }
        "difference" => difference(parts, bench).map(Some),
        "intersection" => intersection(parts, token).map(Some),
        "hull" => hull(parts, token).map(Some),
        "minkowski" => minkowski(parts, token).map(Some),
        "offset" => {
            let Some(outline) = outline(name, parts, token)? else {
                return Ok(None);
            };
            let (by, join) = match (args.num("r", 0), args.num("delta", usize::MAX)) {
                (_, Some(delta)) if args.flag("chamfer", usize::MAX) => (delta, JOIN_BEVEL),
                (_, Some(delta)) => (delta, JOIN_MITER),
                (Some(r), None) => (r, JOIN_ROUND),
                (None, None) => return Err(CadError::eval("offset needs r or delta")),
            };
            let segments = detail.segments(by).max(16);
            flat(outline.offset_with_params(by, join, 2.0, segments))
        }
        "projection" => match union(parts, token)? {
            Geo::Solid(s) if args.flag("cut", 0) => flat(s.slice(0.0)),
            Geo::Solid(s) => flat(s.project()),
            Geo::Flat(_) => Err(CadError::eval("projection needs a solid shape")),
            Geo::Empty => Ok(None),
        },
        "translate" | "rotate" | "scale" | "mirror" | "resize" | "multmatrix" => {
            match union(parts, token)? {
                Geo::Empty => Ok(None),
                Geo::Solid(s) => move_solid(name, args, &s).and_then(solid),
                Geo::Flat(f) => move_flat(name, args, &f).and_then(flat),
            }
        }
        "import" => {
            let file = args.get("file", 0).map(Value::to_string).unwrap_or_default();
            let model = bench.library.get(&file).map_err(CadError::eval)?;
            let (shape, colors) = model.solid.as_ref().ok_or_else(|| {
                CadError::eval(format!(
                    "{file} has gaps in its surface that could not be closed, so it can be viewed \
                     but not changed"
                ))
            })?;
            bench.palette.borrow_mut().extend(colors);
            solid(shape.clone())
        }
        "surface" => Err(CadError::eval("surface is not available; model the shape instead")),
        other => Err(CadError::eval(format!("there is no module called “{other}”"))),
    }
}

/// Reads what `color()` was given. `None` means the default colour.
pub fn paint(args: &Args) -> Result<Option<Color>, CadError> {
    let bad = |what: &Value| CadError::eval(format!("color does not know {what}"));
    match args.get("c", 0) {
        None | Some(Value::Undef) => Ok(None),
        Some(Value::Str(name)) => {
            color::parse(name).map(Some).ok_or_else(|| bad(&Value::text(name)))
        }
        Some(list) => match list.nums().unwrap_or_default()[..] {
            [r, g, b] | [r, g, b, _] => {
                Ok(Some([r, g, b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)))
            }
            _ => Err(bad(list)),
        },
    }
}

/// The movement a transform makes, when it neither stretches nor mirrors.
pub fn movement(name: &str, args: &Args) -> Result<Option<Mat3x4>, CadError> {
    Ok(match name {
        "translate" => Some(Mat3x4 {
            w: need_vec3(name, args.get("v", 0), 0.0)?,
            ..IDENTITY
        }),
        "rotate" => Some(match (args.get("a", 0), args.get("v", 1)) {
            (Some(Value::Num(angle)), Some(axis)) => {
                turn(*angle, need_vec3(name, Some(axis), 0.0)?)?
            }
            (Some(Value::Num(angle)), None) => turn(*angle, IDENTITY.z)?,
            (list, _) => {
                let v = need_vec3(name, list, 0.0)?;
                let (x, y) = (turn(v.x, IDENTITY.x)?, turn(v.y, IDENTITY.y)?);
                compose(&turn(v.z, IDENTITY.z)?, &compose(&y, &x))
            }
        }),
        _ => None,
    })
}

fn positive(shape: &str, what: &str, value: f64) -> Result<(), CadError> {
    if value > 0.0 {
        Ok(())
    } else {
        Err(CadError::eval(format!("{shape} needs a {what} above 0")))
    }
}

/// A radius, or a diameter under its own name.
fn radius(args: &Args, r: &str, d: &str, index: usize) -> Option<f64> {
    args.named(d)
        .and_then(Value::num)
        .map(|d| d / 2.0)
        .or_else(|| args.num(r, index))
}

fn size3(value: Option<&Value>, default: f64) -> Option<Vec3> {
    match value {
        None => Some(Vec3::new(default, default, default)),
        Some(Value::Num(n)) => Some(Vec3::new(*n, *n, *n)),
        Some(value) => vec3(value, default),
    }
}

/// Reads a vector, filling a missing third number in.
fn vec3(value: &Value, fill: f64) -> Option<Vec3> {
    match value.nums()?[..] {
        [x, y] => Some(Vec3::new(x, y, fill)),
        [x, y, z] => Some(Vec3::new(x, y, z)),
        _ => None,
    }
}

fn point2(value: &Value) -> Option<Vec2> {
    match value.nums()?[..] {
        [x, y] => Some(Vec2::new(x, y)),
        _ => None,
    }
}

fn need_vec3(name: &str, value: Option<&Value>, fill: f64) -> Result<Vec3, CadError> {
    value
        .and_then(|v| vec3(v, fill))
        .ok_or_else(|| CadError::eval(format!("{name} needs a list of three numbers")))
}

fn outline(
    name: &str,
    parts: Vec<Geo>,
    token: &CancelToken,
) -> Result<Option<CrossSection>, CadError> {
    match union(parts, token)? {
        Geo::Flat(f) if f.is_empty() => Ok(None),
        Geo::Flat(f) => Ok(Some(f)),
        Geo::Empty => Ok(None),
        Geo::Solid(_) => Err(CadError::eval(format!("{name} needs a flat shape inside"))),
    }
}

fn extrude(outline: &CrossSection, args: &Args, detail: Detail) -> Result<Manifold, CadError> {
    let height = args.num("height", 0).or_else(|| args.num("h", usize::MAX)).unwrap_or(1.0);
    positive("linear_extrude", "height", height)?;
    let twist = args.num("twist", usize::MAX).unwrap_or(0.0);
    let top = match args.named("scale") {
        None => Vec2::new(1.0, 1.0),
        Some(Value::Num(n)) => Vec2::new(*n, *n),
        Some(value) => {
            point2(value).ok_or_else(|| CadError::eval("scale needs one or two numbers"))?
        }
    };
    if top.x < 0.0 || top.y < 0.0 {
        return Err(CadError::eval("linear_extrude needs a scale of 0 or more"));
    }
    let slices = args.num("slices", usize::MAX).unwrap_or_else(|| {
        let step = if detail.count > 0.0 { 360.0 / detail.count } else { detail.angle };
        (twist.abs() / step.max(0.5)).ceil()
    });
    let cuts = (slices.clamp(1.0, 1000.0) - 1.0) as i32;
    let solid = Manifold::extrude(&outline.to_polygons(), height, cuts, -twist, top);
    Ok(if args.flag("center", usize::MAX) {
        solid.translate(Vec3::new(0.0, 0.0, -height / 2.0))
    } else {
        solid
    })
}

fn revolve(outline: &CrossSection, args: &Args, detail: Detail) -> Result<Manifold, CadError> {
    let angle = args.num("angle", 0).unwrap_or(360.0).clamp(-360.0, 360.0);
    if angle == 0.0 {
        return Err(CadError::eval("rotate_extrude needs an angle other than 0"));
    }
    let bounds = outline.bounds();
    if bounds.min.x < -1e-6 && bounds.max.x > 1e-6 {
        return Err(CadError::eval(
            "rotate_extrude needs its shape on one side of the axis, with every x at 0 or more",
        ));
    }
    let outline = if bounds.max.x <= 1e-6 {
        outline.mirror(Vec2::new(1.0, 0.0))
    } else {
        outline.clone()
    };
    let reach = bounds.max.x.abs().max(bounds.min.x.abs());
    let solid = Manifold::revolve(&outline.to_polygons(), detail.segments(reach), angle.abs());
    let start = args.num("start", usize::MAX).unwrap_or(0.0) + angle.min(0.0);
    Ok(solid.rotate(0.0, 0.0, start))
}

fn polygon(args: &Args) -> Result<CrossSection, CadError> {
    let bad = || CadError::eval("polygon needs at least three [x, y] points");
    let Some(Value::List(list)) = args.get("points", 0) else {
        return Err(bad());
    };
    let points: Vec<Vec2> = list.iter().map(point2).collect::<Option<_>>().ok_or_else(bad)?;
    if points.len() < 3 {
        return Err(bad());
    }
    let paths: Vec<Vec<Vec2>> = match args.get("paths", 1) {
        Some(Value::List(paths)) => paths
            .iter()
            .map(|path| {
                path.nums()?
                    .into_iter()
                    .map(|i| points.get(i as usize).copied())
                    .collect::<Option<Vec<_>>>()
            })
            .collect::<Option<_>>()
            .ok_or_else(|| CadError::eval("polygon has a path to a point that does not exist"))?,
        _ => vec![points],
    };
    // Paths inside other paths are holes.
    let mut rings = paths
        .into_iter()
        .map(|p| CrossSection::from_polygon_with_fill_rule(p, EVEN_ODD));
    let first = rings.next().unwrap_or_default();
    let out = rings.fold(first, |all, ring| {
        all.difference(&ring).union(&ring.difference(&all))
    });
    if out.area().abs() < 1e-9 {
        return Err(CadError::eval("this polygon has no area"));
    }
    Ok(out)
}

fn polyhedron(args: &Args) -> Result<Manifold, CadError> {
    let bad = |why: &str| CadError::eval(format!("polyhedron {why}"));
    let Some(Value::List(points)) = args.get("points", 0) else {
        return Err(bad("needs points"));
    };
    let vertices: Vec<[f64; 3]> = points
        .iter()
        .map(|p| vec3(p, f64::NAN).filter(|v| !v.z.is_nan()).map(|v| [v.x, v.y, v.z]))
        .collect::<Option<_>>()
        .ok_or_else(|| bad("needs points with three numbers each"))?;
    let faces = args.named("faces").or_else(|| args.named("triangles"));
    let Some(Value::List(faces)) = faces.or_else(|| args.positional.get(1)) else {
        return Err(bad("needs faces"));
    };
    let mut triangles = Vec::new();
    for face in faces.iter() {
        let corners = face.nums().unwrap_or_default();
        if corners.len() < 3 || corners.iter().any(|i| *i < 0.0 || *i as usize >= vertices.len()) {
            return Err(bad("has a face that uses a point that does not exist"));
        }
        for i in 1..corners.len() - 1 {
            // OpenSCAD lists corners clockwise from outside; the kernel wants the opposite.
            triangles.push([corners[0] as u32, corners[i + 1] as u32, corners[i] as u32]);
        }
    }
    let mut mesh = TriMesh {
        vertices,
        triangles,
        ..TriMesh::default()
    };
    if mesh.volume() < 0.0 {
        for t in &mut mesh.triangles {
            t.swap(1, 2);
        }
    }
    mesh.to_manifold()
        .map(|(solid, _)| solid)
        .ok_or_else(|| bad("is not closed; check that every face lists its corners in the same order"))
}

fn hull(parts: Vec<Geo>, token: &CancelToken) -> Result<Geo, CadError> {
    let (solids, flats) = split(parts)?;
    if !flats.is_empty() {
        return Ok(Geo::Flat(CrossSection::hull_cross_sections(&flats)));
    }
    if solids.is_empty() {
        return Ok(Geo::Empty);
    }
    checked(Manifold::hull_manifolds(&solids), token).map(Geo::Solid)
}

fn minkowski(parts: Vec<Geo>, token: &CancelToken) -> Result<Geo, CadError> {
    let (solids, flats) = split(parts)?;
    if !flats.is_empty() {
        let mut flats = flats.into_iter();
        let first = flats.next().unwrap_or_default();
        return Ok(Geo::Flat(flats.fold(first, |a, b| a.minkowski_sum(&b))));
    }
    let mut solids = solids.into_iter();
    let Some(first) = solids.next() else {
        return Ok(Geo::Empty);
    };
    solids
        .try_fold(first, |a, b| {
            checked(a.minkowski_sum_with_progress(&b, Some(token), None), token)
        })
        .map(Geo::Solid)
}

fn move_solid(name: &str, args: &Args, solid: &Manifold) -> Result<Manifold, CadError> {
    Ok(match name {
        "translate" => solid.translate(need_vec3(name, args.get("v", 0), 0.0)?),
        "scale" => {
            let by = size3(args.get("v", 0), 1.0)
                .filter(|s| s.x * s.y * s.z != 0.0)
                .ok_or_else(|| CadError::eval("scale needs numbers other than 0"))?;
            solid.scale(by)
        }
        "mirror" => solid.mirror(need_vec3(name, args.get("v", 0), 0.0)?),
        "rotate" => match (args.get("a", 0), args.get("v", 1)) {
            (Some(Value::Num(angle)), Some(axis)) => {
                solid.transform(&turn(*angle, need_vec3(name, Some(axis), 0.0)?)?)
            }
            (Some(Value::Num(angle)), None) => solid.rotate(0.0, 0.0, *angle),
            (list, _) => {
                let v = need_vec3(name, list, 0.0)?;
                solid.rotate(v.x, v.y, v.z)
            }
        },
        "resize" => {
            let want = need_vec3(name, args.get("newsize", 0), 0.0)?;
            let found = solid.bounding_box();
            let size = found.max - found.min;
            let ratio = |want: f64, have: f64| if want > 0.0 { want / have } else { 1.0 };
            let by = [ratio(want.x, size.x), ratio(want.y, size.y), ratio(want.z, size.z)];
            let auto = args.flag("auto", 1);
            let common = by.iter().copied().fold(1.0, f64::max);
            let pick = |want: f64, by: f64| if auto && want <= 0.0 { common } else { by };
            solid.scale(Vec3::new(
                pick(want.x, by[0]),
                pick(want.y, by[1]),
                pick(want.z, by[2]),
            ))
        }
        _ => {
            let rows: Vec<Vec<f64>> = match args.get("m", 0) {
                Some(Value::List(rows)) => rows.iter().filter_map(Value::nums).collect(),
                _ => Vec::new(),
            };
            if rows.len() < 3 || rows.iter().any(|r| r.len() != 4) {
                return Err(CadError::eval("multmatrix needs a 4 by 4 matrix"));
            }
            let column = |i: usize| Vec3::new(rows[0][i], rows[1][i], rows[2][i]);
            solid.transform(&Mat3x4 {
                x: column(0),
                y: column(1),
                z: column(2),
                w: column(3),
            })
        }
    })
}

fn move_flat(name: &str, args: &Args, flat: &CrossSection) -> Result<CrossSection, CadError> {
    Ok(match name {
        "translate" => {
            let v = need_vec3(name, args.get("v", 0), 0.0)?;
            flat.translate(Vec2::new(v.x, v.y))
        }
        "scale" => {
            let by = size3(args.get("v", 0), 1.0)
                .filter(|s| s.x * s.y != 0.0)
                .ok_or_else(|| CadError::eval("scale needs numbers other than 0"))?;
            flat.scale(Vec2::new(by.x, by.y))
        }
        "mirror" => {
            let v = need_vec3(name, args.get("v", 0), 0.0)?;
            flat.mirror(Vec2::new(v.x, v.y))
        }
        "rotate" => match args.get("a", 0) {
            Some(Value::Num(angle)) => flat.rotate(*angle),
            list => {
                let v = need_vec3(name, list, 0.0)?;
                if v.x != 0.0 || v.y != 0.0 {
                    return Err(CadError::eval("extrude a flat shape before tilting it"));
                }
                flat.rotate(v.z)
            }
        },
        other => {
            return Err(CadError::eval(format!(
                "{other} works on solid shapes here; extrude first"
            )))
        }
    })
}

fn turn(degrees: f64, axis: Vec3) -> Result<Mat3x4, CadError> {
    let length = (axis.x * axis.x + axis.y * axis.y + axis.z * axis.z).sqrt();
    if length == 0.0 {
        return Err(CadError::eval("rotate needs an axis with a length"));
    }
    let (x, y, z) = (axis.x / length, axis.y / length, axis.z / length);
    let (s, c) = degrees.to_radians().sin_cos();
    let t = 1.0 - c;
    Ok(Mat3x4 {
        x: Vec3::new(t * x * x + c, t * x * y + s * z, t * x * z - s * y),
        y: Vec3::new(t * x * y - s * z, t * y * y + c, t * y * z + s * x),
        z: Vec3::new(t * x * z + s * y, t * y * z - s * x, t * z * z + c),
        w: Vec3::new(0.0, 0.0, 0.0),
    })
}
