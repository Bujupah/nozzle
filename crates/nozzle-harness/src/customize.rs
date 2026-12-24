use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::cad::{parse, Expr, Stmt};
use crate::color::{self, hex};
use crate::spec::{fmt, Param};

const DEFAULT_MAX: f64 = 1000.0;

/// A colour the user can change, as `body_color = "orange"; // Body` in the source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorParam {
    pub key: String,
    pub label: String,
    pub value: String,
}

struct Setting {
    param: Param,
    has_range: bool,
    span: Range<usize>,
}

/// Reads the sizes a part can be adjusted by: plain numbers assigned at the top
/// level of its source. A comment on the same line, in the style of OpenSCAD's
/// Customizer, gives the range and label: `width = 60; // [20:200] Width (mm)`.
/// When some numbers have a range, the others are internal and left out.
pub fn params(source: &str) -> Vec<Param> {
    let found = settings(source);
    let any_range = found.iter().any(|s| s.has_range);
    let shown = found.into_iter().filter(|s| s.has_range || !any_range);
    shown.map(|s| s.param).collect()
}

/// Changes one of those numbers and leaves the rest of the source alone.
pub fn set_param(source: &str, key: &str, value: f64) -> Result<String, String> {
    let setting = settings(source)
        .into_iter()
        .find(|s| s.param.key == key)
        .ok_or_else(|| format!("This part has no size called “{key}”."))?;
    let Param {
        label, min, max, ..
    } = &setting.param;
    if !value.is_finite() || value < *min || value > *max {
        return Err(format!("{label} must be between {} and {}.", fmt(*min), fmt(*max)));
    }
    let mut out = source.to_string();
    out.replace_range(setting.span, &fmt(value));
    Ok(out)
}

/// Reads the colours named at the top level of a source.
pub fn colors(source: &str) -> Vec<ColorParam> {
    color_settings(source).into_iter().map(|(param, _)| param).collect()
}

pub fn set_color(source: &str, key: &str, value: &str) -> Result<String, String> {
    let color = color::parse(value).ok_or_else(|| format!("“{value}” is not a colour."))?;
    let (_, span) = color_settings(source)
        .into_iter()
        .find(|(param, _)| param.key == key)
        .ok_or_else(|| format!("This part has no colour called “{key}”."))?;
    let mut out = source.to_string();
    out.replace_range(span, &format!("\"{}\"", hex(color)));
    Ok(out)
}

fn color_settings(source: &str) -> Vec<(ColorParam, Range<usize>)> {
    let mut out: Vec<(ColorParam, Range<usize>)> = Vec::new();
    for stmt in parse(source).unwrap_or_default() {
        let Stmt::Assign {
            name,
            value: Expr::Str(text),
            span,
            ..
        } = stmt
        else {
            continue;
        };
        let Some(value) = color::parse(&text) else {
            continue;
        };
        let note = note_after(source, span.end);
        out.retain(|(param, _)| param.key != name);
        let label = if note.is_empty() {
            words(name.trim_end_matches("_color").trim_end_matches("_colour"))
        } else {
            note.to_string()
        };
        let param = ColorParam {
            key: name,
            label,
            value: hex(value),
        };
        out.push((param, span));
    }
    out
}

fn settings(source: &str) -> Vec<Setting> {
    let mut out: Vec<Setting> = Vec::new();
    for stmt in parse(source).unwrap_or_default() {
        let Stmt::Assign {
            name,
            value: Expr::Num(value),
            span,
            ..
        } = stmt
        else {
            continue;
        };
        if name.starts_with('$') {
            continue;
        }
        let note = note_after(source, span.end);
        out.retain(|s| s.param.key != name);
        out.push(Setting {
            param: describe(name, value, note),
            has_range: note.starts_with('['),
            span,
        });
    }
    out
}

fn note_after(source: &str, at: usize) -> &str {
    let line = source[at..].lines().next().unwrap_or_default();
    line.split_once("//").map_or("", |(_, note)| note.trim())
}

fn describe(key: String, value: f64, note: &str) -> Param {
    let (range, rest) = match note.strip_prefix('[').and_then(|n| n.split_once(']')) {
        Some((range, rest)) => (range, rest.trim()),
        None => ("", note),
    };
    let numbers: Option<Vec<f64>> = range.split(':').map(|n| n.trim().parse().ok()).collect();
    let (min, step, max) = match numbers.as_deref() {
        Some([min, max]) => (*min, None, *max),
        Some([min, step, max]) => (*min, Some(*step), *max),
        _ => (value.min(0.0) * 4.0, None, DEFAULT_MAX),
    };
    let (label, unit) = match rest.strip_suffix(')').and_then(|r| r.rsplit_once('(')) {
        Some((label, unit)) => (label.trim(), unit.trim()),
        None => (rest, ""),
    };
    Param {
        label: if label.is_empty() { words(&key) } else { label.to_string() },
        key,
        value,
        min: min.min(value),
        max: max.max(value),
        step: step.filter(|s| *s > 0.0).unwrap_or(if value.fract() == 0.0 { 1.0 } else { 0.1 }),
        unit: unit.to_string(),
    }
}

/// `wall_thickness` becomes `Wall thickness`.
pub fn words(key: &str) -> String {
    let text = key.replace('_', " ");
    let mut chars = text.trim().chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "\
$fn = 64;
width = 60; // [20:200] Outer width (mm)
teeth = 12; // [6:2:40] Teeth
wall_thickness = 1.6;
inner = width - 2 * wall_thickness;
name = \"Bo\"; // Name
module peg() { depth = 5; cylinder(h = depth, r = 1); }
cube([width, inner, teeth]);
";

    #[test]
    fn numbers_at_the_top_become_sizes() {
        let found = params(SOURCE);
        let keys: Vec<_> = found.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["width", "teeth"]);
        assert_eq!((found[0].label.as_str(), found[0].unit.as_str()), ("Outer width", "mm"));
        assert_eq!((found[0].min, found[0].max), (20.0, 200.0));
        assert_eq!((found[1].step, found[1].unit.as_str()), (2.0, ""));

        let plain = params("wall_thickness = 1.6;\ncube(wall_thickness);");
        assert_eq!(plain[0].label, "Wall thickness");
    }

    #[test]
    fn a_change_touches_only_its_number() {
        let edited = set_param(SOURCE, "width", 80.5).unwrap();
        assert_eq!(edited, SOURCE.replace("width = 60;", "width = 80.5;"));
        assert!(set_param(SOURCE, "width", 500.0).unwrap_err().contains("between 20 and 200"));
        assert!(set_param(SOURCE, "depth", 5.0).is_err());
    }

    #[test]
    fn colors_can_be_changed() {
        let source = "body_color = \"orange\";\nlid = \"#fff\"; // Lid\nname = \"Bo\";\ncube(1);";
        let found = colors(source);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].label.as_str(), found[0].value.as_str()), ("Body", "#ffa500"));
        assert_eq!(found[1].label, "Lid");
        let edited = set_color(source, "body_color", "#112233").unwrap();
        assert_eq!(edited, source.replace("orange", "#112233"));
        assert!(set_color(source, "name", "red").is_err());
        assert!(set_color(source, "lid", "nope").is_err());
    }
}
