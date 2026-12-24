use crate::spec::{fmt, HoleGroup, Layout, Shape, Spec};

/// The prompt cannot be turned into a part without more information.
#[derive(Debug, Clone, PartialEq)]
pub struct NeedsInput {
    pub message: String,
    pub suggestions: Vec<String>,
}

impl NeedsInput {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            suggestions: Vec::new(),
        }
    }

    fn with(mut self, suggestions: &[&str]) -> Self {
        self.suggestions = suggestions.iter().map(|s| s.to_string()).collect();
        self
    }
}

pub fn parse_prompt(prompt: &str) -> Result<Spec, NeedsInput> {
    let reading = Reading::new(prompt);
    let Some(shape) = reading.shape() else {
        if reading.unknown.is_empty() && !reading.dims.is_empty() {
            let mut spec = build(Shape::Box, &reading)?;
            spec.assumptions
                .insert(0, "a plain box, since no shape was named".into());
            return Ok(spec);
        }
        let subject = if reading.unknown.is_empty() {
            "I need to know which shape to build.".to_string()
        } else {
            format!(
                "I don't know how to build “{}”.",
                reading.unknown.join(" ")
            )
        };
        return Err(NeedsInput::new(format!(
            "{subject} I can make boxes, open boxes, plates, cylinders, tubes, cups, cones, spheres, hex prisms, washers, spacers, L brackets and phone stands."
        ))
        .with(&[
            "60x40x30 open box with 2mm walls",
            "80x50x4 plate with four M4 holes",
            "tube 30mm diameter 50mm tall wall 2mm",
        ]));
    };
    build(shape, &reading)
}

/// True when a follow-up message describes a different part instead of a change.
pub fn starts_new_part(prompt: &str, base: &Spec) -> bool {
    let reading = Reading::new(prompt);
    let Some(shape) = reading.shape() else {
        return false;
    };
    if reading.edit_verb {
        return false;
    }
    let sized = !reading.dims.is_empty()
        || !reading.loose.is_empty()
        || !reading.values.is_empty();
    shape != base.shape || sized
}

pub fn edit_spec(base: &Spec, prompt: &str) -> Result<Spec, NeedsInput> {
    let reading = Reading::new(prompt);
    let mut next = base.clone();
    next.assumptions.clear();
    next.ignored = reading.unknown.clone();

    if let Some(factor) = reading.scale {
        for key in ["width", "depth", "diameter", "height"] {
            if let Some(param) = base.params().iter().find(|p| p.key == key) {
                set(&mut next, key, param.value * factor)?;
            }
        }
        if next.shape.has_bore() && next.shape != Shape::Tube {
            next.bore = base.bore * factor;
        }
        next.top_diameter = base.top_diameter * factor;
    }

    if let Some(dims) = reading.dims.first() {
        apply_dims(&mut next, dims);
        next.sync();
    }

    for change in &reading.relative {
        let key = axis_key(change.label, &next).ok_or_else(|| {
            NeedsInput::new(format!("This {} has no size like that to change.", next.shape.name()))
        })?;
        let current = value_of(&next, key);
        let target = match change.amount {
            Amount::By(mm) => current + change.sign * mm,
            Amount::Factor(f) => current * f,
            Amount::Unspecified => {
                next.assumptions
                    .push("a 25% change, since no amount was given".into());
                current * (1.0 + 0.25 * change.sign)
            }
        };
        if target <= 0.0 {
            return Err(NeedsInput::new(format!(
                "That would shrink it below zero. It is {} mm now.",
                fmt(current)
            )));
        }
        set(&mut next, key, target)?;
    }

    for (label, value) in &reading.values {
        let key = axis_key(*label, &next).ok_or_else(|| {
            NeedsInput::new(format!("This {} has no size like that to change.", next.shape.name()))
        })?;
        let value = if *label == Label::Radius && key == "diameter" {
            value * 2.0
        } else {
            *value
        };
        set(&mut next, key, value)?;
    }

    if reading.remove {
        for label in &reading.mentioned {
            match label {
                Label::Hole => next.holes.clear(),
                Label::Corner => next.corner_radius = 0.0,
                Label::Chamfer => next.chamfer = 0.0,
                Label::Bore => next.bore = 0.0,
                _ => {}
            }
        }
        if reading.lid {
            next.lid = false;
        }
    } else {
        edit_holes(&mut next, &reading)?;
        default_edges(&mut next, &reading);
        if reading.lid {
            require_enclosure_for_lid(&mut next)?;
        }
    }

    if !reading.loose.is_empty() {
        let value = fmt(reading.loose[0]);
        return Err(NeedsInput {
            message: format!("{value} mm of what? Name the side to change."),
            suggestions: base
                .params()
                .iter()
                .filter(|p| p.unit == "mm")
                .take(3)
                .map(|p| format!("set the {} to {value}mm", p.label.to_lowercase()))
                .collect(),
        });
    }

    next.sync();
    if next.changes_from(base).is_empty() {
        let why = if reading.unknown.is_empty() {
            "That leaves the part as it is.".to_string()
        } else {
            format!("I don't know how to apply “{}”.", reading.unknown.join(" "))
        };
        return Err(NeedsInput::new(format!(
            "{why} I can change sizes, walls, holes, corner radius and chamfers."
        ))
        .with(&["make it 10mm taller", "round the corners 3mm", "make it 20% bigger"]));
    }
    check(next)
}

fn build(shape: Shape, r: &Reading) -> Result<Spec, NeedsInput> {
    let shape = refine_shape(shape, r);
    let (w, d, h) = default_size(shape);
    let mut spec = Spec::new(shape, w, d, h);
    let mut given: Vec<&'static str> = Vec::new();

    match shape {
        Shape::Enclosure | Shape::Tube | Shape::Cup => spec.wall = 2.0,
        Shape::Bracket => spec.wall = 4.0,
        Shape::PhoneStand => spec.wall = 5.0,
        _ => {}
    }

    if let Some(dims) = r.dims.first() {
        given.extend(apply_dims(&mut spec, dims));
    }
    for (label, value) in &r.values {
        let Some(key) = axis_key(*label, &spec) else {
            spec.ignored.push(format!("{} mm {}", fmt(*value), label.word()));
            continue;
        };
        let value = if *label == Label::Radius && key == "diameter" {
            value * 2.0
        } else {
            *value
        };
        set(&mut spec, key, value)?;
        given.push(key);
    }
    if shape.has_bore() {
        if let Some(size) = r.holes.iter().find_map(|h| h.diameter) {
            set(&mut spec, "bore", size)?;
            given.push("bore");
        }
    }
    let filled = apply_loose(&mut spec, &r.loose, &given);
    given.extend(filled);

    fill_fastener(&mut spec, r, &mut given);
    if shape == Shape::Tube && given.contains(&"bore") && !given.contains(&"wall") {
        given.push("wall");
    } else if shape == Shape::Tube {
        spec.bore = spec.width - 2.0 * spec.wall;
    }
    if shape == Shape::Hex && !given.contains(&"bore") {
        spec.bore = 0.0;
        given.push("bore");
    }

    spec.sync();
    for param in spec.params() {
        let optional = [
            "corner_radius",
            "chamfer",
            "flat_base",
            "top_diameter",
            "hole_diameter",
            "hole_count",
        ];
        if !given.contains(&param.key.as_str()) && !optional.contains(&param.key.as_str()) {
            spec.assumptions
                .push(format!("{} {} mm", param.label.to_lowercase(), fmt(param.value)));
        }
    }

    if !r.remove {
        edit_holes(&mut spec, r)?;
        default_edges(&mut spec, r);
        if r.lid {
            require_enclosure_for_lid(&mut spec)?;
        }
    }
    spec.ignored.extend(r.unknown.iter().cloned());
    check(spec)
}

fn check(spec: Spec) -> Result<Spec, NeedsInput> {
    match spec.problem() {
        Some(message) => Err(NeedsInput::new(message)),
        None => Ok(spec),
    }
}

fn refine_shape(shape: Shape, r: &Reading) -> Shape {
    let wall = r.values.iter().any(|(l, _)| *l == Label::Wall);
    match shape {
        Shape::Box if r.hollow || wall || r.lid => Shape::Enclosure,
        Shape::Cylinder if r.hollow || wall => Shape::Tube,
        other => other,
    }
}

fn default_size(shape: Shape) -> (f64, f64, f64) {
    match shape {
        Shape::Box => (40.0, 30.0, 20.0),
        Shape::Enclosure => (60.0, 40.0, 30.0),
        Shape::Plate => (60.0, 40.0, 3.0),
        Shape::Cylinder => (20.0, 20.0, 20.0),
        Shape::Tube => (20.0, 20.0, 40.0),
        Shape::Cup => (70.0, 70.0, 80.0),
        Shape::Cone => (30.0, 30.0, 40.0),
        Shape::Sphere => (30.0, 30.0, 30.0),
        Shape::Hex => (10.0, 10.0, 10.0),
        Shape::Washer => (16.0, 16.0, 1.6),
        Shape::Spacer => (8.0, 8.0, 10.0),
        Shape::Bracket => (50.0, 30.0, 40.0),
        Shape::PhoneStand => (75.0, 75.0, 90.0),
    }
}

fn apply_dims(spec: &mut Spec, dims: &[f64]) -> Vec<&'static str> {
    if spec.shape.is_round() {
        spec.width = dims[0];
        spec.depth = dims[0];
        let mut given = vec!["diameter"];
        match (dims.get(1), dims.get(2)) {
            (Some(bore), Some(height)) if spec.shape.has_bore() => {
                spec.bore = *bore;
                spec.wall = (spec.width - bore) / 2.0;
                spec.height = *height;
                given.extend(["bore", "height"]);
            }
            (Some(height), _) => {
                spec.height = *height;
                given.push("height");
            }
            _ => {}
        }
        return given;
    }
    let mut given = Vec::new();
    for (value, key) in dims.iter().zip(["width", "depth", "height"]) {
        match key {
            "width" => spec.width = *value,
            "depth" => spec.depth = *value,
            _ => spec.height = *value,
        }
        given.push(key);
    }
    given
}

/// Numbers without a label fill whichever main sizes are still open, in order.
fn apply_loose(spec: &mut Spec, loose: &[f64], given: &[&'static str]) -> Vec<&'static str> {
    if matches!(spec.shape, Shape::Box) && loose.len() == 1 && given.is_empty() {
        spec.width = loose[0];
        spec.depth = loose[0];
        spec.height = loose[0];
        return vec!["width", "depth", "height"];
    }
    let order: &[&'static str] = if spec.shape.is_round() {
        &["diameter", "height"]
    } else {
        &["width", "depth", "height"]
    };
    let open = order.iter().filter(|k| !given.contains(k));
    let mut used = Vec::new();
    for (value, key) in loose.iter().zip(open) {
        match *key {
            "diameter" => {
                spec.width = *value;
                spec.depth = *value;
            }
            "width" => spec.width = *value,
            "depth" => spec.depth = *value,
            _ => spec.height = *value,
        }
        used.push(*key);
    }
    used
}

/// Screw size, outer diameter, bore and thickness of DIN 125 washers.
const WASHERS: [(f64, f64, f64, f64); 8] = [
    (2.5, 6.0, 2.7, 0.5),
    (3.0, 7.0, 3.2, 0.5),
    (4.0, 9.0, 4.3, 0.8),
    (5.0, 10.0, 5.3, 1.0),
    (6.0, 12.0, 6.4, 1.6),
    (8.0, 16.0, 8.4, 1.6),
    (10.0, 20.0, 10.5, 2.0),
    (12.0, 24.0, 13.0, 2.5),
];

fn fill_fastener(spec: &mut Spec, r: &Reading, given: &mut Vec<&'static str>) {
    let screw = r.screw;
    match spec.shape {
        Shape::Washer => {
            let row = WASHERS.iter().find(|w| match screw {
                Some(m) => w.0 == m,
                None => w.1 == spec.width,
            });
            if let Some((_, od, bore, thick)) = row {
                if !given.contains(&"diameter") {
                    spec.width = *od;
                }
                if !given.contains(&"bore") {
                    spec.bore = *bore;
                }
                if !given.contains(&"height") {
                    spec.height = *thick;
                }
                if screw.is_some() {
                    given.extend(["diameter", "bore", "height"]);
                }
            } else if !given.contains(&"bore") {
                spec.bore = screw.map(clearance).unwrap_or(spec.width / 2.0);
            }
        }
        Shape::Spacer | Shape::Hex => {
            if let Some(m) = screw {
                if !given.contains(&"bore") {
                    spec.bore = clearance(m);
                    given.push("bore");
                }
                if !given.contains(&"diameter") {
                    spec.width = (spec.bore + 4.0).ceil();
                }
            } else if spec.shape == Shape::Spacer && !given.contains(&"bore") {
                spec.bore = spec.width / 2.0;
            }
        }
        _ => {}
    }
}

/// ISO 273 medium-fit clearance hole for a metric screw.
fn clearance(m: f64) -> f64 {
    match m {
        m if m <= 2.0 => 2.4,
        m if m <= 2.5 => 2.9,
        m if m <= 3.0 => 3.4,
        m if m <= 4.0 => 4.5,
        m if m <= 5.0 => 5.5,
        m if m <= 6.0 => 6.6,
        m if m <= 8.0 => 9.0,
        m if m <= 10.0 => 11.0,
        m => m + 1.5,
    }
}

fn edit_holes(spec: &mut Spec, r: &Reading) -> Result<(), NeedsInput> {
    if r.holes.is_empty() {
        return Ok(());
    }
    if spec.shape.has_bore() {
        if let Some(size) = r.holes.iter().find_map(|h| h.diameter) {
            return set(spec, "bore", size);
        }
        return Ok(());
    }
    if !spec.shape.takes_holes() {
        return Err(NeedsInput::new(format!(
            "I can't put holes in a {} yet.",
            spec.shape.name()
        )));
    }
    let editing_existing = !spec.holes.is_empty() && !r.add;
    if editing_existing {
        let request = &r.holes[0];
        for group in &mut spec.holes {
            if let Some(d) = request.diameter {
                group.diameter = d;
            }
        }
        if let (Some(n), Some(group)) = (request.count, spec.holes.first_mut()) {
            group.count = n;
            group.layout = request.layout;
        }
        return Ok(());
    }
    for request in &r.holes {
        let count = request.count.unwrap_or_else(|| match (request.plural, request.layout) {
            (_, Layout::Corners) => 4,
            (true, _) => {
                let n = if spec.shape == Shape::Bracket { 4 } else { 2 };
                spec.assumptions.push(format!("{n} holes"));
                n
            }
            (false, _) => 1,
        });
        let diameter = request.diameter.unwrap_or_else(|| {
            let d = (spec.width.min(spec.depth) / 4.0).clamp(2.0, 5.0);
            spec.assumptions.push(format!("hole size {} mm", fmt(d)));
            d
        });
        spec.holes.push(HoleGroup {
            diameter,
            count,
            layout: request.layout,
        });
    }
    Ok(())
}

fn default_edges(spec: &mut Spec, r: &Reading) {
    let has = |label| r.values.iter().any(|(l, _)| *l == label);
    let short = spec.width.min(spec.depth);
    let rounds = matches!(spec.shape, Shape::Box | Shape::Plate | Shape::Enclosure);
    if r.mentioned.contains(&Label::Corner) && !has(Label::Corner) && !has(Label::Radius) {
        if rounds {
            spec.corner_radius = (short / 6.0).min(3.0);
            spec.assumptions
                .push(format!("corner radius {} mm", fmt(spec.corner_radius)));
        } else {
            spec.ignored.push("rounded corners".into());
        }
    }
    if r.mentioned.contains(&Label::Chamfer) && !has(Label::Chamfer) {
        if matches!(spec.shape, Shape::Box | Shape::Plate | Shape::Cylinder) {
            spec.chamfer = (spec.height / 4.0).min(1.0);
            spec.assumptions
                .push(format!("chamfer {} mm", fmt(spec.chamfer)));
        } else {
            spec.ignored.push("chamfer".into());
        }
    }
}

fn require_enclosure_for_lid(spec: &mut Spec) -> Result<(), NeedsInput> {
    if spec.shape != Shape::Enclosure {
        return Err(NeedsInput::new(format!(
            "I can only add a lid to an open box, not to a {}.",
            spec.shape.name()
        )));
    }
    spec.lid = true;
    Ok(())
}

fn axis_key(label: Label, spec: &Spec) -> Option<&'static str> {
    let round = spec.shape.is_round();
    let key = match label {
        Label::Width | Label::Depth if round => "diameter",
        Label::Width => "width",
        Label::Depth => "depth",
        Label::Height => "height",
        Label::Thick => match spec.shape {
            Shape::Cylinder | Shape::Cone | Shape::Sphere => "diameter",
            shape if shape.has_wall() => "wall",
            _ => "height",
        },
        Label::Wall => "wall",
        Label::Diameter => "diameter",
        Label::Bore => "bore",
        Label::Radius if round => "diameter",
        Label::Radius | Label::Corner => "corner_radius",
        Label::Chamfer => "chamfer",
        Label::Top => "top_diameter",
        Label::Hole => "hole_diameter",
    };
    let known = spec.params().iter().any(|p| p.key == key)
        || (key == "bore" && spec.shape == Shape::Tube)
        || (key == "height" && spec.shape != Shape::Sphere);
    known.then_some(key)
}

fn value_of(spec: &Spec, key: &str) -> f64 {
    spec.params()
        .iter()
        .find(|p| p.key == key)
        .map(|p| p.value)
        .unwrap_or(0.0)
}

fn set(spec: &mut Spec, key: &str, value: f64) -> Result<(), NeedsInput> {
    spec.set_param(key, value).map_err(NeedsInput::new)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Label {
    Width,
    Depth,
    Height,
    Thick,
    Wall,
    Diameter,
    Bore,
    Radius,
    Corner,
    Chamfer,
    Top,
    Hole,
}

impl Label {
    fn word(self) -> &'static str {
        match self {
            Self::Width => "width",
            Self::Depth => "depth",
            Self::Height => "height",
            Self::Thick => "thickness",
            Self::Wall => "wall",
            Self::Diameter => "diameter",
            Self::Bore => "bore",
            Self::Radius => "radius",
            Self::Corner => "corner radius",
            Self::Chamfer => "chamfer",
            Self::Top => "top diameter",
            Self::Hole => "hole",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Amount {
    By(f64),
    Factor(f64),
    Unspecified,
}

#[derive(Debug, Clone, Copy)]
struct Relative {
    label: Label,
    sign: f64,
    amount: Amount,
}

#[derive(Debug, Clone)]
struct HoleRequest {
    diameter: Option<f64>,
    count: Option<u32>,
    plural: bool,
    layout: Layout,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num { value: f64, unit: Option<f64> },
    Percent(f64),
    Screw(f64),
    Times,
    Word(String),
    Break,
}

#[derive(Debug, Clone, PartialEq)]
enum Item {
    Num { value: f64, unit: Option<f64> },
    Dims(Vec<f64>),
    Value { mm: f64, count: Option<u32> },
    Screw { size: f64, count: Option<u32> },
    Percent(f64),
    Factor(f64),
    Times,
    Label { label: Label, plural: bool, count: Option<u32> },
    More { label: Label, sign: f64 },
    Resize(f64),
    Shape(Shape),
    Place(Layout),
    Filler,
    Break,
    Unknown(String),
}

impl Item {
    fn is_hole(&self) -> bool {
        matches!(self, Self::Label { label: Label::Hole, .. })
    }

    fn is_skippable(&self) -> bool {
        matches!(self, Self::Filler | Self::Place(_) | Self::Unknown(_))
    }
}

/// Everything the rules could extract from one message.
#[derive(Debug, Default)]
struct Reading {
    shapes: Vec<Shape>,
    dims: Vec<Vec<f64>>,
    values: Vec<(Label, f64)>,
    relative: Vec<Relative>,
    loose: Vec<f64>,
    holes: Vec<HoleRequest>,
    mentioned: Vec<Label>,
    screw: Option<f64>,
    scale: Option<f64>,
    unknown: Vec<String>,
    hollow: bool,
    lid: bool,
    remove: bool,
    add: bool,
    edit_verb: bool,
}

impl Reading {
    fn new(prompt: &str) -> Self {
        let tokens = tokenize(prompt);
        let words: Vec<&str> = tokens
            .iter()
            .filter_map(|t| match t {
                Token::Word(w) => Some(w.as_str()),
                _ => None,
            })
            .collect();
        let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
        let make_change = words
            .windows(2)
            .any(|w| w[0] == "make" && ["it", "the", "this", "them", "holes", "walls"].contains(&w[1]));
        let mut out = Self {
            hollow: has(&["hollow", "open"]),
            lid: has(&["lid", "lids"]),
            remove: has(&["remove", "delete", "without", "no", "drop"]),
            add: has(&["add", "another", "extra"]),
            edit_verb: make_change || has(&EDIT_VERBS),
            ..Self::default()
        };
        let mut items = classify(&tokens, &words);
        group_numbers(&mut items);
        merge_comparatives(&mut items);
        out.collect(&items);
        out
    }

    fn shape(&self) -> Option<Shape> {
        self.shapes
            .iter()
            .copied()
            .find(|s| !matches!(s, Shape::Plate | Shape::Box))
            .or_else(|| self.shapes.first().copied())
    }

    fn collect(&mut self, items: &[Item]) {
        let bound = bind(items);
        let bound_value = |target: usize| {
            bound
                .iter()
                .position(|b| *b == Some(target))
                .map(|i| &items[i])
        };
        for (i, item) in items.iter().enumerate() {
            let target = bound[i].map(|j| &items[j]);
            match item {
                Item::Dims(dims) => self.dims.push(dims.clone()),
                Item::Value { mm, .. } => match target {
                    Some(Item::Label { label: Label::Hole, .. }) => {}
                    Some(Item::Label { label, .. }) => self.values.push((*label, *mm)),
                    Some(Item::More { label, sign }) => {
                        self.push_relative(*label, *sign, Amount::By(*mm));
                    }
                    _ => self.loose.push(*mm),
                },
                Item::Screw { size, .. } => {
                    if target.is_none() {
                        self.screw = Some(*size);
                    }
                }
                Item::Factor(f) => match target {
                    Some(Item::Label { label, .. }) => {
                        self.push_relative(*label, 1.0, Amount::Factor(*f));
                    }
                    _ => self.scale = Some(*f),
                },
                Item::Percent(p) => match target {
                    Some(Item::More { label, sign }) => {
                        self.push_relative(*label, *sign, Amount::Factor(1.0 + sign * p / 100.0));
                    }
                    Some(Item::Label { label, .. }) => {
                        self.push_relative(*label, 1.0, Amount::Factor(p / 100.0));
                    }
                    Some(Item::Resize(sign)) => self.scale = Some(1.0 + sign * p / 100.0),
                    _ => self.scale = Some(p / 100.0),
                },
                Item::Label { label, plural, count } => {
                    self.mentioned.push(*label);
                    if *label != Label::Hole {
                        continue;
                    }
                    let (diameter, value_count) = match bound_value(i) {
                        Some(Item::Value { mm, count }) => (Some(*mm), *count),
                        Some(Item::Screw { size, count }) => (Some(clearance(*size)), *count),
                        _ => (None, None),
                    };
                    self.holes.push(HoleRequest {
                        diameter,
                        count: count.or(value_count),
                        plural: *plural,
                        layout: layout_near(items, i),
                    });
                }
                Item::More { label, sign } => {
                    if bound_value(i).is_none() {
                        self.push_relative(*label, *sign, Amount::Unspecified);
                    }
                }
                Item::Resize(sign) => {
                    if bound_value(i).is_none() && self.scale.is_none() {
                        self.scale = Some(1.0 + 0.25 * sign);
                    }
                }
                Item::Shape(shape) => self.shapes.push(*shape),
                Item::Unknown(word) => {
                    if !self.unknown.contains(word) {
                        self.unknown.push(word.clone());
                    }
                }
                Item::Num { .. } | Item::Times | Item::Place(_) | Item::Filler | Item::Break => {}
            }
        }
    }

    fn push_relative(&mut self, label: Label, sign: f64, amount: Amount) {
        self.relative.push(Relative {
            label,
            sign,
            amount,
        });
    }
}

const EDIT_VERBS: [&str; 21] = [
    "change", "set", "increase", "decrease", "reduce", "raise", "lower", "extend", "shorten",
    "shrink", "grow", "add", "remove", "delete", "scale", "resize", "use", "double", "halve",
    "keep", "it",
];

const GROW: [&str; 4] = ["increase", "raise", "extend", "grow"];
const SHRINK: [&str; 5] = ["decrease", "reduce", "lower", "shorten", "shrink"];

const FILLERS: &[&str] = &[
    "a", "an", "the", "of", "is", "are", "to", "in", "on", "at", "by", "for", "it", "its", "this",
    "that", "them", "these", "my", "me", "i", "want", "need", "please", "can", "you", "make",
    "create", "build", "design", "model", "generate", "give", "print", "printable", "part",
    "piece", "object", "thing", "add", "remove", "delete", "without", "no", "change", "set", "use",
    "keep", "scale", "resize", "drop", "about", "around", "approximately", "exactly", "each",
    "every", "all", "both", "through", "mounting", "screw", "bolt", "outer", "outside", "inner",
    "inside", "external", "internal", "hollow", "open", "solid", "simple", "basic", "small",
    "large", "big", "new", "another", "extra", "l", "angle", "shaped", "shape", "same", "size",
    "as", "so", "be", "should", "has", "have", "having", "sides", "side", "edges", "edge", "lid",
    "lids",
];

fn tokenize(prompt: &str) -> Vec<Token> {
    let text: Vec<char> = prompt.to_lowercase().chars().collect();
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    let digit = |i: usize| text.get(i).is_some_and(|c| c.is_ascii_digit());
    let next_solid = |mut i: usize| {
        while text.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        i
    };
    while i < text.len() {
        let c = text[i];
        if c.is_ascii_digit() || (c == '.' && digit(i + 1)) {
            let start = i;
            while digit(i) || (text.get(i) == Some(&'.') && digit(i + 1)) {
                i += 1;
            }
            let raw: String = text[start..i].iter().collect();
            let value: f64 = raw.parse().unwrap_or(0.0);
            let word_at = |from: usize| -> String {
                text[from..]
                    .iter()
                    .take_while(|c| c.is_alphabetic() || matches!(c, '"' | '”' | '%'))
                    .collect()
            };
            let attached = word_at(i);
            let spaced_at = next_solid(i);
            let spaced = word_at(spaced_at);
            if let Some(unit) = unit_factor(&attached) {
                i += attached.chars().count();
                out.push(unit_token(value, unit));
            } else if attached.is_empty() && spaced != "in" && unit_factor(&spaced).is_some() {
                i = spaced_at + spaced.chars().count();
                out.push(unit_token(value, unit_factor(&spaced).unwrap_or(Unit::Mm(1.0))));
            } else {
                out.push(Token::Num { value, unit: None });
            }
            continue;
        }
        let after_number = matches!(
            out.last(),
            Some(Token::Num { .. })
        );
        if matches!(c, 'x' | '×' | '*') && after_number {
            let next = next_solid(i + 1);
            let screw = text.get(next) == Some(&'m') && digit(next + 1);
            if digit(next) || screw {
                out.push(Token::Times);
                i += 1;
                continue;
            }
        }
        if matches!(c, 'ø' | '⌀') {
            out.push(Token::Word("diameter".into()));
            i += 1;
            continue;
        }
        if c.is_alphabetic() {
            let start = i;
            while text.get(i).is_some_and(|c| c.is_alphabetic() || *c == '\'') {
                i += 1;
            }
            let word: String = text[start..i].iter().collect();
            if word == "m" && digit(i) {
                let from = i;
                while digit(i) || (text.get(i) == Some(&'.') && digit(i + 1)) {
                    i += 1;
                }
                let raw: String = text[from..i].iter().collect();
                out.push(Token::Screw(raw.parse().unwrap_or(3.0)));
            } else if word == "by" && after_number && digit(next_solid(i)) {
                out.push(Token::Times);
            } else if let Some(value) = number_word(&word) {
                out.push(Token::Num { value, unit: None });
            } else if matches!(word.as_str(), "with" | "and" | "but" | "then") {
                out.push(Token::Break);
            } else {
                out.push(Token::Word(word));
            }
            continue;
        }
        if matches!(c, ',' | '.' | ';' | '\n' | '(' | ')' | '+' | '&') {
            out.push(Token::Break);
        }
        i += 1;
    }
    out
}

#[derive(Clone, Copy)]
enum Unit {
    Mm(f64),
    Percent,
}

fn unit_factor(word: &str) -> Option<Unit> {
    match word {
        "mm" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => Some(Unit::Mm(1.0)),
        "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => Some(Unit::Mm(10.0)),
        "in" | "inch" | "inches" | "\"" | "”" => Some(Unit::Mm(25.4)),
        "%" | "percent" => Some(Unit::Percent),
        _ => None,
    }
}

fn unit_token(value: f64, unit: Unit) -> Token {
    match unit {
        Unit::Mm(factor) => Token::Num {
            value,
            unit: Some(factor),
        },
        Unit::Percent => Token::Percent(value),
    }
}

fn number_word(word: &str) -> Option<f64> {
    Some(match word {
        "two" => 2.0,
        "three" => 3.0,
        "four" => 4.0,
        "five" => 5.0,
        "six" => 6.0,
        "eight" => 8.0,
        "ten" => 10.0,
        "twelve" => 12.0,
        _ => return None,
    })
}

fn shape_word(word: &str) -> Option<Shape> {
    Some(match word {
        "box" | "boxes" | "block" | "cube" | "cuboid" | "rectangle" | "rectangular" | "brick" => {
            Shape::Box
        }
        "enclosure" | "case" | "tray" | "bin" | "container" | "housing" => Shape::Enclosure,
        "plate" | "sheet" | "panel" | "tile" | "slab" => Shape::Plate,
        "cylinder" | "rod" | "pin" | "dowel" | "peg" | "puck" | "disc" | "disk" => Shape::Cylinder,
        "tube" | "pipe" | "sleeve" | "ring" => Shape::Tube,
        "cup" | "mug" | "vase" | "pot" | "planter" | "jar" => Shape::Cup,
        "cone" => Shape::Cone,
        "sphere" | "ball" => Shape::Sphere,
        "hex" | "hexagon" | "hexagonal" => Shape::Hex,
        "washer" => Shape::Washer,
        "spacer" | "standoff" | "bushing" => Shape::Spacer,
        "bracket" => Shape::Bracket,
        _ => return None,
    })
}

fn classify(tokens: &[Token], words: &[&str]) -> Vec<Item> {
    let holes_mentioned = words
        .iter()
        .any(|w| ["hole", "holes", "screws", "bolts"].contains(w));
    let direction = if words.contains(&"to") {
        None
    } else if words.iter().any(|w| GROW.contains(w)) {
        Some(1.0)
    } else if words.iter().any(|w| SHRINK.contains(w)) {
        Some(-1.0)
    } else {
        None
    };
    let word = |i: usize| match tokens.get(i) {
        Some(Token::Word(w)) => w.as_str(),
        _ => "",
    };
    let label = |label| Item::Label {
        label,
        plural: false,
        count: None,
    };
    let mut out: Vec<Item> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let w = match &tokens[i] {
            Token::Num { value, unit } => {
                out.push(Item::Num {
                    value: *value,
                    unit: *unit,
                });
                i += 1;
                continue;
            }
            Token::Percent(p) => {
                out.push(Item::Percent(*p));
                i += 1;
                continue;
            }
            Token::Screw(size) => {
                out.push(Item::Screw {
                    size: *size,
                    count: None,
                });
                i += 1;
                continue;
            }
            Token::Times => {
                out.push(Item::Times);
                i += 1;
                continue;
            }
            Token::Break => {
                out.push(Item::Break);
                i += 1;
                continue;
            }
            Token::Word(w) => w.as_str(),
        };
        let next = word(i + 1);
        let is_diameter = |w: &str| matches!(w, "diameter" | "dia" | "diam");
        let is_corner = |w: &str| matches!(w, "corner" | "corners" | "edge" | "edges");
        let mut used = 1;
        let item = match w {
            "outer" | "outside" | "external" if is_diameter(next) => {
                used = 2;
                label(Label::Diameter)
            }
            "inner" | "inside" | "internal" if is_diameter(next) => {
                used = 2;
                label(Label::Bore)
            }
            "top" if is_diameter(next) => {
                used = 2;
                label(Label::Top)
            }
            "hole" | "holes" | "bore" if is_diameter(next) || next == "size" => {
                used = 2;
                Item::Label {
                    label: Label::Hole,
                    plural: w == "holes",
                    count: None,
                }
            }
            "diameter" | "dia" | "diam" if matches!(next, "hole" | "holes" | "bore") => {
                used = 2;
                Item::Label {
                    label: Label::Hole,
                    plural: next == "holes",
                    count: None,
                }
            }
            "wall" | "walls" if matches!(next, "thickness" | "thick") => {
                used = 2;
                label(Label::Wall)
            }
            "thick" if matches!(next, "wall" | "walls") => {
                used = 2;
                label(Label::Wall)
            }
            "corner" if next == "radius" => {
                used = 2;
                label(Label::Corner)
            }
            "hole" | "holes" | "bore" | "screws" | "bolts" => {
                let repeats = out
                    .iter()
                    .rev()
                    .take(4)
                    .take_while(|it| !matches!(it, Item::Break))
                    .any(Item::is_hole);
                if repeats && matches!(w, "screws" | "bolts") {
                    Item::Filler
                } else {
                    Item::Label {
                        label: Label::Hole,
                        plural: w != "hole" && w != "bore",
                        count: None,
                    }
                }
            }
            "round" | "rounded" | "rounding" => {
                let names_corner = (i + 1..i + 4).any(|j| is_corner(word(j)));
                if names_corner {
                    Item::Filler
                } else if w == "round" {
                    Item::Unknown(w.into())
                } else {
                    label(Label::Corner)
                }
            }
            "corner" | "corners" | "edge" | "edges" => {
                let rounded = (i.saturating_sub(3)..i)
                    .any(|j| matches!(word(j), "round" | "rounded" | "rounding"));
                if rounded {
                    label(Label::Corner)
                } else if w.starts_with("edge") {
                    Item::Filler
                } else if holes_mentioned {
                    Item::Place(Layout::Corners)
                } else {
                    label(Label::Corner)
                }
            }
            "fillet" | "fillets" | "filleted" => label(Label::Corner),
            "center" | "centre" | "centered" | "centred" | "middle" | "central" => {
                Item::Place(Layout::Center)
            }
            "wide" | "width" => label(Label::Width),
            "deep" | "depth" | "long" | "length" => label(Label::Depth),
            "tall" | "height" | "high" => label(Label::Height),
            "thick" | "thickness" => label(Label::Thick),
            "wall" | "walls" | "walled" => label(Label::Wall),
            "diameter" | "dia" | "diam" | "od" | "across" => label(Label::Diameter),
            "id" => label(Label::Bore),
            "radius" => label(Label::Radius),
            "chamfer" | "chamfers" | "chamfered" | "bevel" | "beveled" | "bevelled" => {
                label(Label::Chamfer)
            }
            "wider" => more(Label::Width, 1.0),
            "narrower" => more(Label::Width, -1.0),
            "longer" | "deeper" => more(Label::Depth, 1.0),
            "taller" | "higher" => more(Label::Height, 1.0),
            "shorter" => more(Label::Height, -1.0),
            "thicker" => more(Label::Thick, 1.0),
            "thinner" => more(Label::Thick, -1.0),
            "bigger" | "larger" => Item::Resize(1.0),
            "smaller" => Item::Resize(-1.0),
            "twice" | "double" => Item::Factor(2.0),
            "triple" => Item::Factor(3.0),
            "half" | "halve" => Item::Factor(0.5),
            "phone" if matches!(next, "stand" | "holder" | "dock") => {
                used = 2;
                Item::Shape(Shape::PhoneStand)
            }
            _ => match shape_word(w).or_else(|| w.strip_suffix('s').and_then(shape_word)) {
                Some(shape) => Item::Shape(shape),
                None if FILLERS.contains(&w)
                    || EDIT_VERBS.contains(&w)
                    || unit_factor(w).is_some() =>
                {
                    Item::Filler
                }
                None => Item::Unknown(w.into()),
            },
        };
        let item = match (item, direction) {
            (Item::Label { label, .. }, Some(sign)) => more(label, sign),
            (item, _) => item,
        };
        out.push(item);
        i += used;
    }
    out
}

fn more(label: Label, sign: f64) -> Item {
    Item::More { label, sign }
}

/// Turns raw numbers into sizes, dimension groups ("40x20x10") and hole counts ("4x M4").
fn group_numbers(items: &mut Vec<Item>) {
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    let next_solid = |from: usize| (from..items.len()).find(|j| !items[*j].is_skippable());
    let mut pending: Option<u32> = None;
    let mut i = 0;
    while i < items.len() {
        match &items[i] {
            Item::Num { value, unit } => {
                let mut chain = vec![(*value, *unit)];
                let mut screw = None;
                let mut j = i + 1;
                while matches!(items.get(j), Some(Item::Times)) {
                    match items.get(j + 1) {
                        Some(Item::Num { value, unit }) => chain.push((*value, *unit)),
                        Some(Item::Screw { size, .. }) => screw = Some(*size),
                        _ => break,
                    }
                    j += 2;
                    if screw.is_some() {
                        break;
                    }
                }
                let countable =
                    unit.is_none() && value.fract() == 0.0 && (1.0..=64.0).contains(value);
                let following = next_solid(j).map(|k| &items[k]);
                if let (Some(size), true) = (screw, chain.len() == 1) {
                    out.push(Item::Screw {
                        size,
                        count: countable.then_some(*value as u32),
                    });
                } else if chain.len() == 2 && countable && following.is_some_and(Item::is_hole) {
                    out.push(Item::Value {
                        mm: chain[1].0 * chain[1].1.unwrap_or(1.0),
                        count: Some(*value as u32),
                    });
                } else if chain.len() > 1 {
                    let shared = chain.last().and_then(|(_, u)| *u).unwrap_or(1.0);
                    out.push(Item::Dims(
                        chain.iter().map(|(v, u)| v * u.unwrap_or(shared)).collect(),
                    ));
                } else {
                    let counts_next = match following {
                        Some(Item::Label { label: Label::Hole, plural, .. }) => {
                            *plural || *value == 1.0
                        }
                        Some(Item::Num { unit: Some(_), .. } | Item::Screw { .. }) => {
                            next_solid(j)
                                .and_then(|k| next_solid(k + 1))
                                .is_some_and(|k| items[k].is_hole())
                        }
                        _ => false,
                    };
                    if countable && counts_next {
                        pending = Some(*value as u32);
                    } else {
                        out.push(Item::Value {
                            mm: value * unit.unwrap_or(1.0),
                            count: pending.take(),
                        });
                    }
                }
                i = j;
                continue;
            }
            Item::Screw { size, .. } => out.push(Item::Screw {
                size: *size,
                count: pending.take(),
            }),
            Item::Label { label: Label::Hole, plural, .. } => out.push(Item::Label {
                label: Label::Hole,
                plural: *plural,
                count: pending.take(),
            }),
            other => out.push(other.clone()),
        }
        i += 1;
    }
    *items = out;
}

/// "walls 1mm thicker" and "make the holes bigger" name the size and the change separately.
fn merge_comparatives(items: &mut [Item]) {
    for clause in items.split_mut(|it| matches!(it, Item::Break)) {
        for named in [Label::Hole, Label::Wall] {
            let Some(at) = clause
                .iter()
                .position(|it| matches!(it, Item::Label { label, .. } if *label == named))
            else {
                continue;
            };
            let change = clause.iter().position(|it| match it {
                Item::More { label, .. } => named == Label::Hole || *label == Label::Thick,
                Item::Resize(_) => named == Label::Hole,
                _ => false,
            });
            if let Some(change) = change {
                let sign = match clause[change] {
                    Item::More { sign, .. } | Item::Resize(sign) => sign,
                    _ => 1.0,
                };
                clause[change] = more(named, sign);
                clause[at] = Item::Filler;
            }
        }
    }
}

/// Pairs each size with the label next to it. "diameter 20 height 3" and
/// "20mm diameter 3mm high" both leave one number with a single neighbour, so
/// resolving those first settles the rest of the chain.
fn bind(items: &[Item]) -> Vec<Option<usize>> {
    let accepts = |value: &Item, target: &Item| {
        matches!(
            (value, target),
            (Item::Value { .. }, Item::Label { .. } | Item::More { .. })
                | (Item::Screw { .. }, Item::Label { label: Label::Hole, .. })
                | (Item::Factor(_), Item::Label { .. } | Item::Resize(_))
                | (
                    Item::Percent(_),
                    Item::Label { .. } | Item::More { .. } | Item::Resize(_)
                )
        )
    };
    let mut bound = vec![None; items.len()];
    let mut taken = vec![false; items.len()];
    let mut open: Vec<(usize, Option<usize>, Option<usize>)> = items
        .iter()
        .enumerate()
        .filter(|(_, it)| {
            matches!(
                it,
                Item::Value { .. } | Item::Screw { .. } | Item::Factor(_) | Item::Percent(_)
            )
        })
        .map(|(i, value)| {
            let left = (0..i)
                .rev()
                .find(|j| !items[*j].is_skippable())
                .filter(|j| accepts(value, &items[*j]));
            let right = (i + 1..items.len())
                .find(|j| !items[*j].is_skippable())
                .filter(|j| accepts(value, &items[*j]));
            (i, left, right)
        })
        .collect();

    while !open.is_empty() {
        for (_, left, right) in &mut open {
            *left = left.filter(|j| !taken[*j]);
            *right = right.filter(|j| !taken[*j]);
        }
        let pick = open
            .iter()
            .position(|(_, l, r)| l.is_some() != r.is_some())
            .unwrap_or(0);
        let (value, left, right) = open.remove(pick);
        if let Some(target) = right.or(left) {
            bound[value] = Some(target);
            taken[target] = true;
        }
    }
    bound
}

fn layout_near(items: &[Item], hole: usize) -> Layout {
    let place = |it: &Item| match it {
        Item::Place(layout) => Some(*layout),
        _ => None,
    };
    let before = items[..hole]
        .iter()
        .rev()
        .take_while(|it| !matches!(it, Item::Break) && !it.is_hole())
        .find_map(place);
    let after = items[hole + 1..]
        .iter()
        .take_while(|it| !matches!(it, Item::Break) && !it.is_hole())
        .find_map(place);
    before.or(after).unwrap_or(Layout::Auto)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(prompt: &str) -> Spec {
        parse_prompt(prompt).unwrap_or_else(|e| panic!("{prompt}: {}", e.message))
    }

    fn size(spec: &Spec) -> (f64, f64, f64) {
        (spec.width, spec.depth, spec.height)
    }

    #[test]
    fn box_with_a_hole() {
        for prompt in [
            "a 40x20x10 mm box with a 5mm hole",
            "40 x 20 x 10 box with a hole 5mm",
            "box 4x2x1cm with a 5 mm diameter hole",
            "40 by 20 by 10 block, hole diameter 5",
        ] {
            let spec = parse(prompt);
            assert_eq!(spec.shape, Shape::Box, "{prompt}");
            assert_eq!(size(&spec), (40.0, 20.0, 10.0), "{prompt}");
            assert_eq!(spec.holes.len(), 1, "{prompt}");
            assert_eq!(spec.holes[0].diameter, 5.0, "{prompt}");
            assert_eq!(spec.holes[0].count, 1, "{prompt}");
        }
    }

    #[test]
    fn rectangle_is_not_an_angle_bracket() {
        let spec = parse("a rectangle 60x40x5");
        assert_eq!(spec.shape, Shape::Box);
        assert!(spec.holes.is_empty());
    }

    #[test]
    fn labels_bind_on_either_side() {
        for prompt in [
            "cylinder 20mm diameter 30mm tall",
            "cylinder diameter 20 height 30",
            "cylinder height 30mm, diameter 20mm",
            "cylinder with a 10mm radius and 30mm height",
            "cylinder 20x30",
        ] {
            assert_eq!(size(&parse(prompt)), (20.0, 20.0, 30.0), "{prompt}");
        }
    }

    #[test]
    fn tube_wall_follows_its_label() {
        let spec = parse("tube 30mm diameter 50mm tall wall 2mm");
        assert_eq!(spec.shape, Shape::Tube);
        assert_eq!((spec.width, spec.height, spec.wall, spec.bore), (30.0, 50.0, 2.0, 26.0));
        let spec = parse("tube outer diameter 30 inner diameter 20 height 50");
        assert_eq!((spec.width, spec.bore, spec.wall), (30.0, 20.0, 5.0));
    }

    #[test]
    fn hollow_box_is_open() {
        for prompt in [
            "hollow box 60x40x30 wall 2mm",
            "60x40x30 open box with 2mm walls",
            "60x40x30 enclosure, 2mm thick walls",
            "60x40x30 box with a wall thickness of 2mm",
        ] {
            let spec = parse(prompt);
            assert_eq!(spec.shape, Shape::Enclosure, "{prompt}");
            assert_eq!(spec.wall, 2.0, "{prompt}");
            assert_eq!(size(&spec), (60.0, 40.0, 30.0), "{prompt}");
        }
    }

    #[test]
    fn hole_counts_and_sizes() {
        for (prompt, count, diameter) in [
            ("plate 80x50x4 with 4 holes 4mm", 4, 4.0),
            ("plate 80x50x4 with 4 4mm holes", 4, 4.0),
            ("plate 80x50x4 with four M4 holes", 4, 4.5),
            ("plate 80x50x4 with 4x M4 holes", 4, 4.5),
            ("plate 80x50x4 with 4x 4mm holes", 4, 4.0),
            ("plate 80x50x4 with 4mm holes in each corner", 4, 4.0),
            ("plate 80x50x4 with 4 holes for M4 screws", 4, 4.5),
            ("plate 80x50x4 with 6 mounting holes of 3mm", 6, 3.0),
        ] {
            let spec = parse(prompt);
            assert_eq!(size(&spec), (80.0, 50.0, 4.0), "{prompt}");
            assert_eq!(spec.holes.len(), 1, "{prompt}: {:?}", spec.holes);
            assert_eq!(spec.holes[0].count, count, "{prompt}");
            assert_eq!(spec.holes[0].diameter, diameter, "{prompt}");
        }
    }

    #[test]
    fn two_hole_groups() {
        let spec = parse("100x60x5 plate with a 20mm center hole and four 4mm corner holes");
        assert_eq!(spec.holes.len(), 2);
        assert_eq!(spec.holes[0].layout, Layout::Center);
        assert_eq!((spec.holes[1].count, spec.holes[1].diameter), (4, 4.0));
        assert_eq!(spec.holes[1].layout, Layout::Corners);
    }

    #[test]
    fn washers_use_standard_sizes() {
        let spec = parse("washer 16mm OD");
        assert_eq!((spec.width, spec.bore, spec.height), (16.0, 8.4, 1.6));
        let spec = parse("M8 washer");
        assert_eq!((spec.width, spec.bore, spec.height), (16.0, 8.4, 1.6));
    }

    #[test]
    fn bracket_has_no_unasked_holes() {
        let spec = parse("L bracket 50x30x40");
        assert_eq!(spec.shape, Shape::Bracket);
        assert!(spec.holes.is_empty());
        assert_eq!(parse("L bracket 50x30x40 with 4 M4 holes").holes[0].count, 4);
    }

    #[test]
    fn unknown_subjects_are_refused() {
        for prompt in ["spinning top 30mm", "a dragon 60x40x20", "hello"] {
            let err = parse_prompt(prompt).unwrap_err();
            assert!(err.message.contains("don't know"), "{prompt}: {}", err.message);
            assert!(!err.suggestions.is_empty());
        }
    }

    #[test]
    fn unused_words_and_guesses_are_reported() {
        let spec = parse("red cylinder 20mm diameter");
        assert_eq!(spec.ignored, vec!["red"]);
        assert!(spec.assumptions.iter().any(|a| a.contains("height")));
        assert!(parse("cylinder 20mm diameter 30mm tall").assumptions.is_empty());
        assert!(parse("80x50x4 plate with 4 holes 4mm").assumptions.is_empty());
    }

    #[test]
    fn edges() {
        let spec = parse("60x40x5 plate with 5mm rounded corners and a 1mm chamfer");
        assert_eq!((spec.corner_radius, spec.chamfer), (5.0, 1.0));
        assert!(spec.holes.is_empty());
        let spec = parse("60x40x5 plate with rounded corners and 4 holes 4mm");
        assert_eq!(spec.corner_radius, 3.0);
        assert_eq!(spec.holes[0].count, 4);
    }

    #[test]
    fn impossible_parts_are_explained() {
        let err = parse_prompt("30x20x10 box with a 40mm hole").unwrap_err();
        assert!(err.message.contains("do not fit"), "{}", err.message);
        let err = parse_prompt("tube 20mm diameter wall 12mm").unwrap_err();
        assert!(err.message.contains("no space"), "{}", err.message);
    }

    #[test]
    fn follow_up_edits() {
        let base = parse("40x20x10 box with a 5mm hole");
        let edit = |text: &str| {
            assert!(!starts_new_part(text, &base), "{text}");
            edit_spec(&base, text).unwrap_or_else(|e| panic!("{text}: {}", e.message))
        };
        assert_eq!(edit("make it 10mm taller").height, 20.0);
        assert_eq!(edit("increase the height by 10mm").height, 20.0);
        assert_eq!(edit("increase the height to 30mm").height, 30.0);
        assert_eq!(edit("height 25").height, 25.0);
        assert_eq!(edit("make it twice as tall").height, 20.0);
        assert_eq!(edit("make it 50% taller").height, 15.0);
        assert_eq!(size(&edit("make it 50% bigger")), (60.0, 30.0, 15.0));
        assert_eq!(edit("make the hole 8mm").holes[0].diameter, 8.0);
        assert_eq!(edit("make the hole 1mm bigger").holes[0].diameter, 6.0);
        assert!(edit("remove the hole").holes.is_empty());
        assert_eq!(edit("round the corners 3mm").corner_radius, 3.0);
        assert_eq!(edit("add a 1mm chamfer").chamfer, 1.0);
        assert_eq!(size(&edit("make it 60x30x12")), (60.0, 30.0, 12.0));
    }

    #[test]
    fn wall_edits() {
        let base = parse("60x40x30 open box with 2mm walls");
        assert_eq!(edit_spec(&base, "make the walls 1mm thicker").unwrap().wall, 3.0);
        assert_eq!(edit_spec(&base, "thicker walls").unwrap().wall, 2.5);
        assert!(edit_spec(&base, "add a lid").unwrap().lid);
    }

    #[test]
    fn unclear_edits_ask() {
        let base = parse("40x20x10 box");
        assert!(edit_spec(&base, "make it 25mm").unwrap_err().message.contains("of what"));
        assert!(edit_spec(&base, "make it blue").unwrap_err().message.contains("blue"));
    }

    #[test]
    fn new_parts_are_told_apart_from_edits() {
        let base = parse("40x20x10 box");
        assert!(starts_new_part("washer 16mm OD", &base));
        assert!(starts_new_part("a 30x30x30 box", &base));
        assert!(starts_new_part("make a tube 20mm diameter", &base));
        assert!(!starts_new_part("make the box 20mm tall", &base));
        assert!(!starts_new_part("add a 4mm hole", &base));
    }

    #[test]
    fn odd_input_never_panics() {
        for prompt in [
            "", " ", "x", "10", "10x", "x10", "1.2.3", "mm", "ø", "4x", "m", "m4", "%", "50%",
            "é×ü 10×20", "box 0x0x0", "box 99999mm", "hole hole hole", "box with 60 holes 9mm",
            "tube wall", "\"", "box -5mm", "half", "remove", "sphere 0",
        ] {
            let _ = parse_prompt(prompt);
            let base = parse("40x20x10 box with a 5mm hole");
            let _ = starts_new_part(prompt, &base);
            let _ = edit_spec(&base, prompt);
        }
    }
}
