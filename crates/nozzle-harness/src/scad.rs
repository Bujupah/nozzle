use crate::spec::{Face, Shape, Spec, LID_GAP_MM, STAND_ANGLE, STAND_SLOT};

/// Writes the part as OpenSCAD source. The output also opens in OpenSCAD itself.
pub fn generate_source(spec: &Spec) -> String {
    let mut out = Writer::default();
    out.line(&format!("// {}", spec.describe()));
    out.line("$fn = 96;");
    out.line("");
    if spec.turned {
        out.open("rotate([0, 0, 90])");
    }
    let cuts = cutters(spec);
    if cuts.is_empty() {
        body(&mut out, spec);
    } else {
        out.open("difference()");
        body(&mut out, spec);
        for cut in cuts {
            out.line(&cut);
        }
        out.close();
    }
    if spec.lid {
        lid(&mut out, spec);
    }
    if spec.turned {
        out.close();
    }
    out.text
}

#[derive(Default)]
struct Writer {
    text: String,
    depth: usize,
}

impl Writer {
    fn line(&mut self, line: &str) {
        if !line.is_empty() {
            self.text.push_str(&"  ".repeat(self.depth));
            self.text.push_str(line);
        }
        self.text.push('\n');
    }

    fn open(&mut self, call: &str) {
        self.line(&format!("{call} {{"));
        self.depth += 1;
    }

    fn close(&mut self) {
        self.depth -= 1;
        self.line("}");
    }
}

fn body(out: &mut Writer, spec: &Spec) {
    let (w, d, h) = (spec.width, spec.depth, spec.height);
    let r = w / 2.0;
    match spec.shape {
        Shape::Box | Shape::Plate | Shape::Enclosure => {
            slab(out, [0.0, 0.0, 0.0], [w, d, h], spec.corner_radius, spec.chamfer);
        }
        Shape::Cylinder if spec.chamfer > 0.0 => {
            let c = spec.chamfer;
            out.open("hull()");
            out.line(&at([r, r, 0.0], &cylinder(h, r - c, r - c)));
            out.line(&at([r, r, c], &cylinder(h - 2.0 * c, r, r)));
            out.close();
        }
        Shape::Cylinder | Shape::Tube | Shape::Cup | Shape::Washer | Shape::Spacer => {
            out.line(&at([r, r, 0.0], &cylinder(h, r, r)));
        }
        Shape::Cone => {
            out.line(&at([r, r, 0.0], &cylinder(h, r, spec.top_diameter / 2.0)));
        }
        Shape::Hex => {
            let corner = r / 30f64.to_radians().cos();
            out.line(&at(
                [r, r, 0.0],
                &format!("cylinder(h={}, r={}, $fn=6);", n(h), n(corner)),
            ));
        }
        Shape::Sphere if spec.flat_base > 0.0 => {
            out.open("intersection()");
            out.line(&at([r, r, r - spec.flat_base], &format!("sphere(r={});", n(r))));
            out.line(&cube([w, d, w]));
            out.close();
        }
        Shape::Sphere => out.line(&at([r, r, r], &format!("sphere(r={});", n(r)))),
        Shape::Bracket => {
            let t = spec.wall;
            extrude(
                out,
                d,
                &[(0.0, 0.0), (w, 0.0), (w, t), (t, t), (t, h), (0.0, h)],
                "rotate([90, 0, 0])",
                [0.0, d, 0.0],
            );
        }
        Shape::PhoneStand => {
            let t = spec.wall;
            let a = STAND_ANGLE.to_radians();
            let lip = 12.0 + t;
            let foot = t + STAND_SLOT;
            let lean = (h - t) / a.tan();
            let thick = t / a.sin();
            extrude(
                out,
                w,
                &[
                    (0.0, 0.0),
                    (d, 0.0),
                    (d, t),
                    (foot + thick, t),
                    (foot + thick + lean, h),
                    (foot + lean, h),
                    (foot, t),
                    (t, t),
                    (t, lip),
                    (0.0, lip),
                ],
                "rotate([90, 0, 90])",
                [0.0, 0.0, 0.0],
            );
        }
    }
}

fn cutters(spec: &Spec) -> Vec<String> {
    let mut out = Vec::new();
    let (w, d, h) = (spec.width, spec.depth, spec.height);
    let r = w / 2.0;
    let t = spec.wall;
    match spec.shape {
        Shape::Enclosure => {
            let mut inner = Writer::default();
            slab(
                &mut inner,
                [t, t, t],
                [w - 2.0 * t, d - 2.0 * t, h],
                (spec.corner_radius - t).max(0.0),
                0.0,
            );
            out.extend(inner.text.lines().map(str::to_string));
        }
        Shape::Cup => out.push(at([r, r, t], &cylinder(h, r - t, r - t))),
        shape if shape.has_bore() && spec.bore > 0.0 => {
            let b = spec.bore / 2.0;
            out.push(at([r, r, -1.0], &cylinder(h + 2.0, b, b)));
        }
        _ => {}
    }
    let through = if spec.shape.has_wall() { t } else { h };
    for (hole, diameter) in spec.placed_holes() {
        let b = diameter / 2.0;
        out.push(match hole.face {
            Face::Base => at([hole.u, hole.v, -1.0], &cylinder(through + 2.0, b, b)),
            Face::Upright => format!(
                "translate([-1, {}, {}]) rotate([0, 90, 0]) {}",
                n(hole.u),
                n(hole.v),
                cylinder(t + 2.0, b, b)
            ),
        });
    }
    out
}

/// A lid with a lip that drops inside the box, printed next to it upside down.
fn lid(out: &mut Writer, spec: &Spec) {
    let (w, d, t) = (spec.width, spec.depth, spec.wall);
    let x = w + LID_GAP_MM;
    let inset = t + 0.2;
    let lip = 4.0_f64.min(spec.height / 3.0);
    let (iw, id) = (w - 2.0 * inset, d - 2.0 * inset);
    let ri = (spec.corner_radius - inset).max(0.0);
    let rim = t.max(1.2);
    out.line("");
    out.line("// Lid");
    slab(out, [x, 0.0, 0.0], [w, d, t], spec.corner_radius, 0.0);
    if iw > 2.0 * rim + 1.0 && id > 2.0 * rim + 1.0 {
        out.open("difference()");
        slab(out, [x + inset, inset, t / 2.0], [iw, id, t / 2.0 + lip], ri, 0.0);
        slab(
            out,
            [x + inset + rim, inset + rim, t],
            [iw - 2.0 * rim, id - 2.0 * rim, lip + 1.0],
            (ri - rim).max(0.0),
            0.0,
        );
        out.close();
    }
}

/// A block with optional rounded vertical corners and chamfered edges.
fn slab(out: &mut Writer, p: [f64; 3], s: [f64; 3], radius: f64, chamfer: f64) {
    let [x, y, z] = p;
    let [w, d, h] = s;
    let c = chamfer;
    if radius <= 0.0 && c <= 0.0 {
        out.line(&at(p, &cube(s)));
        return;
    }
    out.open("hull()");
    if radius <= 0.0 {
        let c2 = 2.0 * c;
        out.line(&at([x + c, y + c, z], &cube([w - c2, d - c2, h])));
        out.line(&at([x, y + c, z + c], &cube([w, d - c2, h - c2])));
        out.line(&at([x + c, y, z + c], &cube([w - c2, d, h - c2])));
    } else {
        for (cx, cy) in [
            (x + radius, y + radius),
            (x + w - radius, y + radius),
            (x + w - radius, y + d - radius),
            (x + radius, y + d - radius),
        ] {
            if c > 0.0 {
                let small = (radius - c).max(0.01);
                out.line(&at([cx, cy, z], &cylinder(h, small, small)));
                out.line(&at([cx, cy, z + c], &cylinder(h - 2.0 * c, radius, radius)));
            } else {
                out.line(&at([cx, cy, z], &cylinder(h, radius, radius)));
            }
        }
    }
    out.close();
}

fn extrude(out: &mut Writer, length: f64, points: &[(f64, f64)], turn: &str, offset: [f64; 3]) {
    let list = points
        .iter()
        .map(|(x, y)| format!("[{}, {}]", n(*x), n(*y)))
        .collect::<Vec<_>>()
        .join(", ");
    out.open(at(offset, turn).trim_end());
    out.line(&format!("linear_extrude(height={})", n(length)));
    out.line(&format!("  polygon(points=[{list}]);"));
    out.close();
}

fn at(p: [f64; 3], solid: &str) -> String {
    if p == [0.0, 0.0, 0.0] {
        solid.to_string()
    } else {
        format!("translate([{}, {}, {}]) {solid}", n(p[0]), n(p[1]), n(p[2]))
    }
}

fn cube(s: [f64; 3]) -> String {
    format!("cube([{}, {}, {}]);", n(s[0]), n(s[1]), n(s[2]))
}

fn cylinder(h: f64, low: f64, high: f64) -> String {
    if low == high {
        format!("cylinder(h={}, r={});", n(h), n(low))
    } else {
        format!("cylinder(h={}, r1={}, r2={});", n(h), n(low), n(high))
    }
}

fn n(value: f64) -> String {
    let text = format!("{value:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}
