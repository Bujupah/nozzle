use std::fs;

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;
use ttf_parser::{Face, OutlineBuilder};

use super::CadError;

/// Fonts that come with the operating system, regular and bold.
const FONTS: [(&str, &str); 3] = [
    (
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    ),
    ("C:/Windows/Fonts/arial.ttf", "C:/Windows/Fonts/arialbd.ttf"),
    (
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    ),
];
/// OpenSCAD's text size is about the height of a capital, not of a full line.
const POINTS_PER_SIZE: f64 = 100.0 / 72.0;
const CURVE_STEPS: usize = 8;
const EVEN_ODD: i32 = 0;

pub struct Style<'a> {
    pub text: &'a str,
    pub size: f64,
    pub spacing: f64,
    pub bold: bool,
    pub halign: &'a str,
    pub valign: &'a str,
}

pub fn outline(style: &Style) -> Result<CrossSection, CadError> {
    if style.size <= 0.0 {
        return Err(CadError::eval("text needs a size above 0"));
    }
    let data = FONTS
        .iter()
        .find_map(|(regular, bold)| fs::read(if style.bold { bold } else { regular }).ok())
        .ok_or_else(|| CadError::eval("text needs a font, and none was found on this computer"))?;
    let face = Face::parse(&data, 0).map_err(|e| CadError::eval(format!("bad font: {e}")))?;
    let scale = style.size * POINTS_PER_SIZE / f64::from(face.units_per_em());

    let mut pen = 0.0;
    let mut glyphs = Vec::new();
    for c in style.text.chars() {
        let Some(id) = face.glyph_index(c) else {
            return Err(CadError::eval(format!("the font has no “{c}”")));
        };
        let mut path = Path {
            scale,
            offset: pen,
            rings: Vec::new(),
        };
        if face.outline_glyph(id, &mut path).is_some() {
            glyphs.push(path.shape());
        }
        pen += f64::from(face.glyph_hor_advance(id).unwrap_or(0)) * scale * style.spacing;
    }
    if glyphs.is_empty() {
        return Err(CadError::eval("text needs at least one visible letter"));
    }
    let shape = CrossSection::compose(&glyphs);
    let bounds = shape.bounds();
    let x = match style.halign {
        "center" => -pen / 2.0,
        "right" => -pen,
        _ => 0.0,
    };
    let y = match style.valign {
        "center" => -(bounds.min.y + bounds.max.y) / 2.0,
        "top" => -bounds.max.y,
        "bottom" => -bounds.min.y,
        _ => 0.0,
    };
    Ok(shape.translate(Vec2::new(x, y)))
}

struct Path {
    scale: f64,
    offset: f64,
    rings: Vec<Vec<Vec2>>,
}

impl Path {
    fn point(&self, x: f32, y: f32) -> Vec2 {
        Vec2::new(f64::from(x) * self.scale + self.offset, f64::from(y) * self.scale)
    }

    fn last(&self) -> Vec2 {
        self.rings
            .last()
            .and_then(|r| r.last())
            .copied()
            .unwrap_or(Vec2::new(self.offset, 0.0))
    }

    fn push(&mut self, point: Vec2) {
        if let Some(ring) = self.rings.last_mut() {
            ring.push(point);
        }
    }

    /// Letters such as "o" hold a ring inside a ring, so overlaps cancel out.
    fn shape(self) -> CrossSection {
        self.rings
            .into_iter()
            .map(|ring| CrossSection::from_polygon_with_fill_rule(ring, EVEN_ODD))
            .reduce(|all, ring| all.difference(&ring).union(&ring.difference(&all)))
            .unwrap_or_default()
    }
}

impl OutlineBuilder for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        let start = self.point(x, y);
        self.rings.push(vec![start]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.point(x, y);
        self.push(to);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.last(), self.point(x1, y1), self.point(x, y));
        for i in 1..=CURVE_STEPS {
            let t = i as f64 / CURVE_STEPS as f64;
            let u = 1.0 - t;
            self.push(a * (u * u) + b * (2.0 * u * t) + c * (t * t));
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b) = (self.last(), self.point(x1, y1));
        let (c, d) = (self.point(x2, y2), self.point(x, y));
        for i in 1..=CURVE_STEPS {
            let t = i as f64 / CURVE_STEPS as f64;
            let u = 1.0 - t;
            self.push(
                a * (u * u * u) + b * (3.0 * u * u * t) + c * (3.0 * u * t * t) + d * (t * t * t),
            );
        }
    }

    fn close(&mut self) {}
}
