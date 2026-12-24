use serde::{Deserialize, Serialize};

pub const MIN_WALL_MM: f64 = 1.2;
pub const LID_GAP_MM: f64 = 8.0;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Bed {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Default for Bed {
    fn default() -> Self {
        Self {
            x: 220.0,
            y: 220.0,
            z: 250.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Box,
    Enclosure,
    Plate,
    Cylinder,
    Tube,
    Cup,
    Cone,
    Sphere,
    Hex,
    Washer,
    Spacer,
    Bracket,
    PhoneStand,
}

impl Shape {
    pub fn name(self) -> &'static str {
        match self {
            Self::Box => "box",
            Self::Enclosure => "open box",
            Self::Plate => "plate",
            Self::Cylinder => "cylinder",
            Self::Tube => "tube",
            Self::Cup => "cup",
            Self::Cone => "cone",
            Self::Sphere => "sphere",
            Self::Hex => "hex prism",
            Self::Washer => "washer",
            Self::Spacer => "spacer",
            Self::Bracket => "L bracket",
            Self::PhoneStand => "phone stand",
        }
    }

    /// One diameter describes the footprint, so `width` and `depth` stay equal.
    pub fn is_round(self) -> bool {
        matches!(
            self,
            Self::Cylinder
                | Self::Tube
                | Self::Cup
                | Self::Cone
                | Self::Sphere
                | Self::Hex
                | Self::Washer
                | Self::Spacer
        )
    }

    pub fn has_bore(self) -> bool {
        matches!(self, Self::Tube | Self::Washer | Self::Spacer | Self::Hex)
    }

    pub fn has_wall(self) -> bool {
        matches!(
            self,
            Self::Enclosure | Self::Tube | Self::Cup | Self::Bracket | Self::PhoneStand
        )
    }

    pub fn takes_holes(self) -> bool {
        matches!(
            self,
            Self::Box | Self::Enclosure | Self::Plate | Self::Cylinder | Self::Cup | Self::Bracket
        )
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    Auto,
    Center,
    Corners,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct HoleGroup {
    pub diameter: f64,
    pub count: u32,
    pub layout: Layout,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Spec {
    pub shape: Shape,
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub wall: f64,
    pub bore: f64,
    pub top_diameter: f64,
    pub corner_radius: f64,
    pub chamfer: f64,
    pub flat_base: f64,
    pub lid: bool,
    pub turned: bool,
    pub holes: Vec<HoleGroup>,
    /// Values filled in because the prompt did not give them.
    pub assumptions: Vec<String>,
    /// Words in the prompt that had no effect on the part.
    pub ignored: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Param {
    pub key: String,
    pub label: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub unit: String,
}

impl Spec {
    pub fn new(shape: Shape, width: f64, depth: f64, height: f64) -> Self {
        Self {
            shape,
            width,
            depth,
            height,
            wall: 0.0,
            bore: 0.0,
            top_diameter: 0.0,
            corner_radius: 0.0,
            chamfer: 0.0,
            flat_base: 0.0,
            lid: false,
            turned: false,
            holes: Vec::new(),
            assumptions: Vec::new(),
            ignored: Vec::new(),
        }
    }

    pub fn params(&self) -> Vec<Param> {
        let mut out = Vec::new();
        let mut mm = |key: &str, label: &str, value: f64, min: f64, max: f64, step: f64| {
            out.push(Param {
                key: key.into(),
                label: label.into(),
                value: round2(value),
                min: round2(min),
                max: round2(max.max(min)),
                step,
                unit: "mm".into(),
            });
        };
        let short = self.width.min(self.depth);

        if self.shape.is_round() {
            let label = if self.shape == Shape::Hex {
                "Across flats"
            } else {
                "Diameter"
            };
            mm("diameter", label, self.width, 2.0, 500.0, 1.0);
        } else {
            mm("width", "Width", self.width, 2.0, 500.0, 1.0);
            mm("depth", "Depth", self.depth, 2.0, 500.0, 1.0);
        }
        match self.shape {
            Shape::Sphere => {
                mm("flat_base", "Flat base", self.flat_base, 0.0, self.width * 0.45, 0.5);
            }
            Shape::Plate | Shape::Washer => {
                mm("height", "Thickness", self.height, 0.4, 500.0, 0.2);
            }
            _ => mm("height", "Height", self.height, 0.4, 500.0, 1.0),
        }
        if self.shape == Shape::Cone {
            mm("top_diameter", "Top diameter", self.top_diameter, 0.0, 500.0, 1.0);
        }
        if self.shape.has_wall() {
            let label = if matches!(self.shape, Shape::Bracket | Shape::PhoneStand) {
                "Thickness"
            } else {
                "Wall"
            };
            mm("wall", label, self.wall, 0.4, short / 2.0 - 0.5, 0.2);
        }
        if self.shape.has_bore() && self.shape != Shape::Tube {
            mm("bore", "Bore", self.bore, 0.0, self.width - 0.8, 0.5);
        }
        if matches!(self.shape, Shape::Box | Shape::Plate | Shape::Enclosure) {
            mm("corner_radius", "Corner radius", self.corner_radius, 0.0, short / 2.0 - 0.1, 0.5);
        }
        if matches!(self.shape, Shape::Box | Shape::Plate | Shape::Cylinder) {
            let limit = (self.height / 2.0 - 0.1).min(short / 2.0 - 0.1);
            mm("chamfer", "Chamfer", self.chamfer, 0.0, limit, 0.2);
        }
        if let Some(group) = self.holes.first() {
            mm("hole_diameter", "Hole size", group.diameter, 1.0, short - 1.0, 0.5);
            out.push(Param {
                key: "hole_count".into(),
                label: "Holes".into(),
                value: f64::from(group.count),
                min: 0.0,
                max: 64.0,
                step: 1.0,
                unit: String::new(),
            });
        }
        out
    }

    pub fn set_param(&mut self, key: &str, value: f64) -> Result<(), String> {
        if !value.is_finite() || value < 0.0 {
            return Err(format!("{value} is not a usable size."));
        }
        match key {
            "width" => self.width = value,
            "depth" => self.depth = value,
            "diameter" => {
                if self.shape == Shape::Tube {
                    self.bore = value - 2.0 * self.wall;
                }
                self.width = value;
                self.depth = value;
            }
            "height" => self.height = value,
            "wall" => {
                self.wall = value;
                if self.shape == Shape::Tube {
                    self.bore = self.width - 2.0 * value;
                }
            }
            "bore" => {
                self.bore = value;
                if self.shape == Shape::Tube {
                    self.wall = (self.width - value) / 2.0;
                }
            }
            "top_diameter" => self.top_diameter = value,
            "corner_radius" => self.corner_radius = value,
            "chamfer" => self.chamfer = value,
            "flat_base" => self.flat_base = value,
            "hole_diameter" => {
                if let Some(group) = self.holes.first_mut() {
                    group.diameter = value;
                }
            }
            "hole_count" => {
                let count = value.round() as u32;
                if count == 0 {
                    if !self.holes.is_empty() {
                        self.holes.remove(0);
                    }
                } else if let Some(group) = self.holes.first_mut() {
                    group.count = count;
                    if group.layout == Layout::Center && count > 1 {
                        group.layout = Layout::Auto;
                    }
                }
            }
            other => return Err(format!("Unknown parameter {other}.")),
        }
        self.sync();
        Ok(())
    }

    /// Restores relations between fields after one of them changed.
    pub fn sync(&mut self) {
        if self.shape.is_round() {
            self.depth = self.width;
        }
        if self.shape == Shape::Sphere {
            self.height = self.width - self.flat_base;
        }
        if self.shape == Shape::PhoneStand {
            self.depth = self.depth.max(self.stand_reach());
        }
    }

    /// How far back the leaning rest reaches; a shorter base would tip over.
    pub fn stand_reach(&self) -> f64 {
        let (sin, tan) = (STAND_ANGLE.to_radians().sin(), STAND_ANGLE.to_radians().tan());
        self.wall + STAND_SLOT + (self.height - self.wall) / tan + self.wall / sin
    }

    /// Explains why the spec cannot be built, in terms of the user's numbers.
    pub fn problem(&self) -> Option<String> {
        let name = self.shape.name();
        let short = self.width.min(self.depth);
        for param in self.params() {
            if param.key != "hole_count" && param.value > 1000.0 {
                return Some(format!(
                    "{} of {} mm is larger than I can build. The limit is 1000 mm.",
                    param.label,
                    fmt(param.value)
                ));
            }
        }
        if self.width < 0.4 || self.depth < 0.4 || self.height < 0.2 {
            return Some(format!("A {name} needs a size above zero in every direction."));
        }
        if self.shape.has_wall() && self.wall < 0.2 {
            return Some("The wall needs a thickness above zero.".into());
        }
        if matches!(self.shape, Shape::Enclosure | Shape::Tube | Shape::Cup)
            && 2.0 * self.wall >= short - 0.4
        {
            return Some(format!(
                "Walls of {} mm leave no space inside a {name} that is {} mm across.",
                fmt(self.wall),
                fmt(short)
            ));
        }
        if matches!(self.shape, Shape::Enclosure | Shape::Cup) && self.wall >= self.height - 0.2 {
            return Some(format!(
                "A {} mm floor leaves no space inside a {name} that is {} mm tall.",
                fmt(self.wall),
                fmt(self.height)
            ));
        }
        if self.shape == Shape::Bracket && self.wall >= self.width.min(self.height) - 1.0 {
            return Some(format!(
                "A {} mm thick bracket needs legs longer than that.",
                fmt(self.wall)
            ));
        }
        if self.shape == Shape::PhoneStand && self.height < 30.0 {
            return Some("A phone stand needs to be at least 30 mm tall to hold a phone.".into());
        }
        if self.shape.has_bore() && self.bore >= self.width - 0.4 {
            return Some(format!(
                "A {} mm bore does not fit in a {name} that is {} mm across.",
                fmt(self.bore),
                fmt(self.width)
            ));
        }
        if self.corner_radius > short / 2.0 {
            return Some(format!(
                "A {} mm corner radius is more than half of the {} mm side.",
                fmt(self.corner_radius),
                fmt(short)
            ));
        }
        if self.chamfer > 0.0 && 2.0 * self.chamfer >= self.height.min(short) {
            return Some(format!(
                "A {} mm chamfer is too large for a part {} mm thick.",
                fmt(self.chamfer),
                fmt(self.height.min(short))
            ));
        }
        self.hole_problem()
    }

    fn hole_problem(&self) -> Option<String> {
        let mut placed: Vec<(PlacedHole, f64)> = Vec::new();
        for group in &self.holes {
            let word = if group.count == 1 { "hole" } else { "holes" };
            let what = format!("{} {} mm {word}", group.count, fmt(group.diameter));
            if group.diameter < 0.5 {
                return Some("Holes need a diameter of at least 0.5 mm.".into());
            }
            for hole in self.place(group) {
                if hole.edge_gap < 0.6 {
                    return Some(format!(
                        "{what} do not fit on this {} without breaking through the edge.",
                        self.shape.name()
                    ));
                }
                for (other, diameter) in &placed {
                    let gap = (hole.u - other.u).hypot(hole.v - other.v)
                        - (group.diameter + diameter) / 2.0;
                    if hole.face == other.face && gap < 0.6 {
                        return Some(format!(
                            "{what} would run into each other on this {}.",
                            self.shape.name()
                        ));
                    }
                }
                placed.push((hole, group.diameter));
            }
        }
        None
    }

    pub fn placed_holes(&self) -> Vec<(PlacedHole, f64)> {
        self.holes
            .iter()
            .flat_map(|g| self.place(g).into_iter().map(|h| (h, g.diameter)))
            .collect()
    }

    fn place(&self, group: &HoleGroup) -> Vec<PlacedHole> {
        let d = group.diameter;
        let n = group.count as usize;
        if self.shape.is_round() {
            let r = self.width / 2.0;
            if n == 1 {
                return vec![PlacedHole::base(r, r, r - d / 2.0)];
            }
            let ring = (r - d / 2.0 - (r * 0.2).max(2.0)).max(0.0);
            return (0..n)
                .map(|i| {
                    let a = std::f64::consts::TAU * i as f64 / n as f64;
                    PlacedHole::base(r + ring * a.cos(), r + ring * a.sin(), r - ring - d / 2.0)
                })
                .collect();
        }
        if self.shape == Shape::Bracket {
            let on_foot = n.div_ceil(2);
            let t = self.wall;
            let mut out = grid(on_foot, self.width - t, self.depth, d, group.layout)
                .into_iter()
                .map(|(x, y, gap)| PlacedHole::base(x + t, y, gap))
                .collect::<Vec<_>>();
            out.extend(
                grid(n - on_foot, self.height - t, self.depth, d, group.layout)
                    .into_iter()
                    .map(|(z, y, gap)| PlacedHole {
                        face: Face::Upright,
                        u: y,
                        v: z + t,
                        edge_gap: gap,
                    }),
            );
            return out;
        }
        let inset = if self.shape == Shape::Enclosure {
            self.wall
        } else {
            0.0
        };
        grid(
            n,
            self.width - 2.0 * inset,
            self.depth - 2.0 * inset,
            d,
            group.layout,
        )
        .into_iter()
        .map(|(x, y, gap)| PlacedHole::base(x + inset, y + inset, gap))
        .collect()
    }

    /// Plain-language description of what will be built.
    pub fn describe(&self) -> String {
        let name = self.shape.name();
        let mut text = if self.shape == Shape::Sphere {
            format!("{} mm {name}", fmt(self.width))
        } else if self.shape.is_round() {
            format!(
                "{name}, {} mm {} and {} mm {}",
                fmt(self.width),
                if self.shape == Shape::Hex {
                    "across flats"
                } else {
                    "across"
                },
                fmt(self.height),
                if self.shape == Shape::Washer {
                    "thick"
                } else {
                    "tall"
                }
            )
        } else {
            format!(
                "{} × {} × {} mm {name}",
                fmt(self.width),
                fmt(self.depth),
                fmt(self.height)
            )
        };
        let mut extras = Vec::new();
        if self.shape.has_wall() {
            let noun = if matches!(self.shape, Shape::Bracket | Shape::PhoneStand) {
                "material"
            } else {
                "walls"
            };
            extras.push(format!("{} mm {noun}", fmt(self.wall)));
        }
        if self.shape.has_bore() && self.bore > 0.0 && self.shape != Shape::Tube {
            extras.push(format!("{} mm bore", with_article(self.bore)));
        }
        if self.shape == Shape::Cone && self.top_diameter > 0.0 {
            extras.push(format!("{} mm top", with_article(self.top_diameter)));
        }
        if self.flat_base > 0.0 {
            extras.push("a flat base".into());
        }
        for group in &self.holes {
            extras.push(describe_holes(group));
        }
        if self.corner_radius > 0.0 {
            extras.push(format!("{} mm rounded corners", fmt(self.corner_radius)));
        }
        if self.chamfer > 0.0 {
            extras.push(format!("{} mm chamfers", fmt(self.chamfer)));
        }
        if self.lid {
            extras.push("a separate lid".into());
        }
        if !extras.is_empty() {
            text.push_str(" with ");
            text.push_str(&join_list(&extras));
        }
        text
    }

    /// Lists what differs from `base`, for example "Height 10 → 20 mm".
    pub fn changes_from(&self, base: &Spec) -> Vec<String> {
        let mut out = Vec::new();
        let before = base.params();
        let hole_keys = ["hole_diameter", "hole_count"];
        for param in self.params() {
            if hole_keys.contains(&param.key.as_str()) {
                continue;
            }
            if let Some(old) = before.iter().find(|p| p.key == param.key) {
                if (old.value - param.value).abs() > 1e-6 {
                    out.push(format!(
                        "{} {} → {} mm",
                        param.label,
                        fmt(old.value),
                        fmt(param.value)
                    ));
                }
            }
        }
        if self.holes != base.holes {
            let list = |spec: &Spec| {
                if spec.holes.is_empty() {
                    "none".to_string()
                } else {
                    join_list(&spec.holes.iter().map(describe_holes).collect::<Vec<_>>())
                }
            };
            out.push(format!("Holes: {} → {}", list(base), list(self)));
        }
        if self.lid != base.lid {
            out.push(if self.lid { "Added a lid" } else { "Removed the lid" }.into());
        }
        if self.turned != base.turned {
            out.push("Turned 90° on the bed".into());
        }
        out
    }
}

pub const STAND_ANGLE: f64 = 65.0;
pub const STAND_SLOT: f64 = 13.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Base,
    Upright,
}

#[derive(Debug, Clone, Copy)]
pub struct PlacedHole {
    pub face: Face,
    pub u: f64,
    pub v: f64,
    pub edge_gap: f64,
}

impl PlacedHole {
    fn base(u: f64, v: f64, edge_gap: f64) -> Self {
        Self {
            face: Face::Base,
            u,
            v,
            edge_gap,
        }
    }
}

/// Positions `n` holes on a `w` × `d` rectangle as (x, y, gap to nearest edge).
fn grid(n: usize, w: f64, d: f64, hole: f64, layout: Layout) -> Vec<(f64, f64, f64)> {
    let gap = |x: f64, y: f64| x.min(w - x).min(y).min(d - y) - hole / 2.0;
    let at = |x: f64, y: f64| (x, y, gap(x, y));
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![at(w / 2.0, d / 2.0)];
    }
    let margin = hole / 2.0 + (hole * 0.6).max(3.0);
    let mx = margin.min(w / 2.0);
    let my = margin.min(d / 2.0);
    if n == 4 && layout != Layout::Center {
        return vec![at(mx, my), at(w - mx, my), at(w - mx, d - my), at(mx, d - my)];
    }
    let (long, short) = (w.max(d), w.min(d));
    let rows = if n <= 3 {
        1
    } else {
        ((n as f64 * short / long).sqrt().round() as usize).clamp(1, n)
    };
    let cols = n.div_ceil(rows);
    let spread = |i: usize, count: usize, len: f64, m: f64| {
        if count == 1 {
            len / 2.0
        } else {
            m + (len - 2.0 * m) * i as f64 / (count - 1) as f64
        }
    };
    let m_long = margin.min(long / 2.0);
    let m_short = margin.min(short / 2.0);
    let mut out = Vec::with_capacity(n);
    for row in 0..rows {
        let in_row = cols.min(n - out.len());
        for col in 0..in_row {
            let a = spread(col, in_row, long, m_long);
            let b = spread(row, rows, short, m_short);
            out.push(if w >= d { at(a, b) } else { at(b, a) });
        }
    }
    out
}

fn describe_holes(group: &HoleGroup) -> String {
    if group.count == 1 {
        format!("{} mm hole", with_article(group.diameter))
    } else {
        format!("{} holes of {} mm", group.count, fmt(group.diameter))
    }
}

pub fn join_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

fn with_article(value: f64) -> String {
    let text = fmt(value);
    let vowel_sound = text.starts_with('8') || text.split('.').next().is_some_and(|n| n == "11" || n == "18");
    format!("{} {text}", if vowel_sound { "an" } else { "a" })
}

pub fn fmt(value: f64) -> String {
    let rounded = round2(value);
    if rounded.fract() == 0.0 {
        format!("{rounded:.0}")
    } else {
        format!("{rounded}")
    }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holes(count: u32, diameter: f64) -> Vec<HoleGroup> {
        vec![HoleGroup {
            diameter,
            count,
            layout: Layout::Auto,
        }]
    }

    #[test]
    fn four_holes_go_to_the_corners() {
        let mut spec = Spec::new(Shape::Plate, 80.0, 50.0, 4.0);
        spec.holes = holes(4, 4.0);
        let placed = spec.placed_holes();
        assert_eq!(placed.len(), 4);
        assert!(placed.iter().all(|(h, _)| h.edge_gap >= 3.0 - 1e-9));
        assert_eq!(spec.problem(), None);
    }

    #[test]
    fn every_hole_count_is_placed() {
        for n in 1..=24 {
            let mut spec = Spec::new(Shape::Plate, 200.0, 120.0, 4.0);
            spec.holes = holes(n, 4.0);
            assert_eq!(spec.placed_holes().len(), n as usize, "{n} holes");
            assert_eq!(spec.problem(), None, "{n} holes");
        }
    }

    #[test]
    fn oversized_hole_is_explained() {
        let mut spec = Spec::new(Shape::Box, 30.0, 20.0, 10.0);
        spec.holes = holes(1, 40.0);
        assert!(spec.problem().unwrap().contains("do not fit"));
    }

    #[test]
    fn tube_keeps_wall_when_diameter_changes() {
        let mut spec = Spec::new(Shape::Tube, 30.0, 30.0, 50.0);
        spec.set_param("wall", 2.0).unwrap();
        spec.set_param("diameter", 40.0).unwrap();
        assert_eq!(spec.bore, 36.0);
        assert_eq!(spec.wall, 2.0);
    }

    #[test]
    fn changes_name_old_and_new_values() {
        let base = Spec::new(Shape::Box, 30.0, 20.0, 10.0);
        let mut next = base.clone();
        next.height = 20.0;
        assert_eq!(next.changes_from(&base), vec!["Height 10 → 20 mm"]);
    }
}
