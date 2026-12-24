use std::collections::HashSet;
use std::time::Duration;

use manifold_rust::cancel::CancelToken;

use super::eval::run_unfinished;
use super::syntax::{parse, Stmt};
use super::{guard, has_assembly, CadError, Scene};
use crate::customize::words;
use crate::mesh::TriMesh;
use crate::models::Library;
use crate::stop::Stop;
use crate::threemf::IDENTITY;

/// A glimpse of the part is not worth waiting for as long as the part itself.
const TIME_LIMIT: Duration = Duration::from_secs(8);
const ROW_GAP_MM: f64 = 5.0;

/// What a source that is still being written makes so far.
#[derive(Debug, Clone)]
pub struct Partial {
    pub mesh: TriMesh,
    /// The parts are shown put together, not laid out for printing.
    pub assembled: bool,
    /// Parts and features that are finished and that the part did not have before.
    pub added: Vec<String>,
}

/// Builds the finished statements of a source. `base` is the source it changes:
/// whatever has not been written again yet is taken from there. Returns `None`
/// while there is nothing to show.
pub fn compile_partial(
    written: &str,
    base: Option<&str>,
    library: &Library,
    stop: &Stop,
) -> Result<Option<Partial>, CadError> {
    let (text, unclosed) = finished(written);
    let new = parse(&text)?;
    let old = base.and_then(|b| parse(b).ok()).filter(|old| changes(&new, old));
    let unfinished = unclosed.then(|| new.last()).flatten().and_then(module_name);
    let known = names(old.as_deref().unwrap_or_default());
    let added = new
        .iter()
        .filter(|stmt| stands_alone(stmt))
        .filter_map(module_name)
        .filter(|name| Some(*name) != unfinished && !known.contains(name))
        .map(words)
        .collect();
    let mut assembled = has_assembly(&text);
    let stmts = match (old, base) {
        (Some(old), Some(base)) => {
            let merged = merge(new, old, unclosed);
            assembled |= merged.keeps_placement && has_assembly(base);
            merged.stmts
        }
        _ => new,
    };
    let mesh = guard(stop, TIME_LIMIT, |token| build(&stmts, library, assembled, token))?;
    Ok(mesh.map(|mesh| Partial {
        mesh,
        assembled,
        added,
    }))
}

fn build(
    stmts: &[Stmt],
    library: &Library,
    assembled: bool,
    token: CancelToken,
) -> Result<Option<TriMesh>, CadError> {
    let scene = Scene {
        library,
        assembled,
        time: 0.0,
        unfinished: true,
    };
    let mut mesh = TriMesh::default();
    let (pieces, palette) = run_unfinished(stmts, &scene, token.clone())?;
    for piece in &pieces {
        mesh.append(&TriMesh::from_manifold(&piece.solid, &palette), &piece.pose);
    }
    if pieces.is_empty() {
        // Nothing says yet where the parts go, so they stand next to each other.
        let (pieces, palette) = run_unfinished(&unplaced(stmts), &scene, token)?;
        let mut next = 0.0;
        for piece in &pieces {
            let solid = TriMesh::from_manifold(&piece.solid, &palette);
            let bounds = solid.bounds();
            let mut pose = IDENTITY;
            pose.w.x = next - bounds.min.x;
            pose.w.z = -bounds.min.z;
            mesh.append(&solid, &pose);
            next += bounds.size.x + ROW_GAP_MM;
        }
    }
    if mesh.triangles.is_empty() {
        return Ok(None);
    }
    // A lid that is there before its box stays up where it belongs.
    if mesh.bounds().min.z < 0.0 {
        mesh.ground_to_bed();
    }
    Ok(Some(mesh))
}

/// Cuts a source after its last finished statement and closes the open blocks.
/// Also says whether there were any.
fn finished(written: &str) -> (String, bool) {
    let bytes = written.as_bytes();
    let find = |from: usize, end: &str| written[from..].find(end).map(|at| from + at + end.len());
    let (mut at, mut brackets, mut blocks) = (0, 0_i32, 0_usize);
    let mut cut = (0, 0);
    while at < bytes.len() {
        let rest = &bytes[at..];
        let next = if rest.starts_with(b"//") {
            find(at, "\n")
        } else if rest.starts_with(b"/*") {
            find(at + 2, "*/")
        } else if rest[0] == b'"' {
            string_end(bytes, at)
        } else {
            Some(at + 1)
        };
        let Some(next) = next else { break };
        match rest[0] {
            b'(' | b'[' => brackets += 1,
            b')' | b']' => brackets -= 1,
            b'{' => blocks += 1,
            b'}' => {
                blocks = blocks.saturating_sub(1);
                cut = (next, blocks);
            }
            b';' if brackets == 0 => cut = (next, blocks),
            _ => {}
        }
        at = next;
    }
    let (end, open) = cut;
    (format!("{}{}", &written[..end], "}".repeat(open)), open > 0)
}

fn string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => return Some(at + 1),
            b'\\' => at += 2,
            _ => at += 1,
        }
    }
    None
}

/// The name a statement defines, if it is a definition.
fn defined(stmt: &Stmt) -> Option<&str> {
    match stmt {
        Stmt::Assign { name, .. } | Stmt::Module(name, _) | Stmt::Function(name, _) => Some(name),
        Stmt::Call { .. } | Stmt::If { .. } | Stmt::Block(_) => None,
    }
}

fn module_name(stmt: &Stmt) -> Option<&str> {
    match stmt {
        Stmt::Module(name, _) => Some(name),
        _ => None,
    }
}

fn names(stmts: &[Stmt]) -> HashSet<&str> {
    stmts.iter().filter_map(defined).collect()
}

/// Whether a source continues an older one instead of describing another part.
fn changes(new: &[Stmt], old: &[Stmt]) -> bool {
    let (new, old) = (names(new), names(old));
    new.intersection(&old).count() * 2 >= new.len().max(1)
}

struct Merged {
    stmts: Vec<Stmt>,
    /// Some of what the old source placed is still there.
    keeps_placement: bool,
}

/// The old source with everything replaced that has been written again.
fn merge(mut new: Vec<Stmt>, old: Vec<Stmt>, unclosed: bool) -> Merged {
    let old_names: HashSet<String> = names(&old).into_iter().map(str::to_string).collect();
    if unclosed && new.last().is_some_and(|s| defined(s).is_none_or(|n| old_names.contains(n))) {
        new.pop();
    }
    let written: HashSet<String> = names(&new).into_iter().map(str::to_string).collect();
    let placed = new.iter().filter(|s| defined(s).is_none()).count();
    let (kept, places): (Vec<_>, Vec<_>) = old
        .into_iter()
        .filter(|s| defined(s).is_none_or(|n| !written.contains(n)))
        .partition(|s| defined(s).is_some());
    let places: Vec<_> = places.into_iter().skip(placed).collect();
    let keeps_placement = !places.is_empty();
    // New definitions go first, because values are worked out in order.
    new.extend(kept);
    new.extend(places);
    Merged {
        stmts: new,
        keeps_placement,
    }
}

/// The definitions, with a call to every part that no other part uses.
fn unplaced(stmts: &[Stmt]) -> Vec<Stmt> {
    let mut used = HashSet::new();
    stmts.iter().for_each(|stmt| find_calls(stmt, &mut used));
    let calls = stmts
        .iter()
        .filter(|stmt| stands_alone(stmt))
        .filter_map(module_name)
        .filter(|name| !used.contains(name))
        .map(|name| Stmt::Call {
            name: name.to_string(),
            args: Vec::new(),
            children: Vec::new(),
            line: 0,
        });
    let mut out: Vec<Stmt> = stmts.iter().filter(|s| defined(s).is_some()).cloned().collect();
    out.extend(calls);
    out
}

/// A module that makes something without being told a size.
fn stands_alone(stmt: &Stmt) -> bool {
    matches!(stmt, Stmt::Module(_, m) if m.params.iter().all(|p| p.default.is_some()))
}

fn find_calls<'a>(stmt: &'a Stmt, out: &mut HashSet<&'a str>) {
    match stmt {
        Stmt::Assign { .. } | Stmt::Function(..) => {}
        Stmt::Module(_, module) => module.body.iter().for_each(|s| find_calls(s, out)),
        Stmt::Call { name, children, .. } => {
            out.insert(name);
            children.iter().for_each(|s| find_calls(s, out));
        }
        Stmt::If { yes, no, .. } => yes.iter().chain(no).for_each(|s| find_calls(s, out)),
        Stmt::Block(stmts) => stmts.iter().for_each(|s| find_calls(s, out)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn so_far(written: &str, base: Option<&str>) -> Option<Partial> {
        compile_partial(written, base, &Library::default(), &Stop::default())
            .unwrap_or_else(|e| panic!("{e}\n{written}"))
    }

    fn size(written: &str, base: Option<&str>) -> Option<[f64; 3]> {
        let size = so_far(written, base)?.mesh.bounds().size;
        Some([size.x, size.y, size.z].map(|v| (v * 100.0).round() / 100.0))
    }

    #[test]
    fn a_source_is_cut_after_its_last_finished_statement() {
        let cut = |text: &str| finished(text).0;
        assert_eq!(cut("a = 5; b = 1"), "a = 5;");
        assert_eq!(cut("union() { cube(3); sphere("), "union() { cube(3);}");
        assert_eq!(cut("m() { a(); } // half; a"), "m() { a(); }");
        assert_eq!(cut("t = \"a;b\"; u = \"c;"), "t = \"a;b\";");
        assert_eq!(cut("module a() { if (x) { b(); } c"), "module a() { if (x) { b(); }}");
        assert_eq!(finished("cube(3)"), (String::new(), false));
    }

    #[test]
    fn a_part_grows_with_its_source() {
        let whole = "w = 20;
            difference() { body(); holes(); }
            module body() { cube([w, w, 5]); translate([0, 0, 5]) cube([w, 5, 30]); }
            module holes() { translate([5, 10, -1]) cylinder(h = 9, d = 4); }";
        let until = |end: &str| &whole[..whole.find(end).unwrap() + end.len()];
        assert!(so_far(until("holes(); }"), None).is_none());
        assert_eq!(size(until("w, 5]);"), None), Some([20.0, 20.0, 5.0]));
        let body = so_far(until("5, 30]); }"), None).unwrap();
        assert_eq!(body.mesh.bounds().size.z, 35.0);
        assert_eq!(body.added, ["Body"]);
        let done = so_far(whole, None).unwrap();
        assert!(done.mesh.volume() < body.mesh.volume() - 50.0);
        assert_eq!(done.added, ["Body", "Holes"]);
    }

    #[test]
    fn parts_show_up_in_their_place() {
        let lid = "if ($assembled) { tray(); translate([0, 0, 30]) lid(); } else { tray(); }
            module lid() cube([9, 9, 2]);";
        let partial = so_far(lid, None).unwrap();
        assert!(partial.assembled);
        assert_eq!(partial.mesh.bounds().min.z, 30.0);
    }

    #[test]
    fn parts_nobody_placed_yet_stand_in_a_row() {
        let written = "module pin(d) cylinder(d = d, h = 5);
            module base() { cube(10); pin(2); }
            module lid() translate([0, 0, 40]) cube(10); x = 1;";
        let size = size(written, None).unwrap();
        assert!((size[0] - 26.0).abs() < 0.1 && (size[1] - 11.0).abs() < 0.1, "{size:?}");
        assert_eq!(size[2], 10.0);
    }

    #[test]
    fn a_change_keeps_what_is_not_written_yet() {
        let old = "w = 10; h = 5; base(); module base() cube([w, w, h]);";
        assert_eq!(size("w = 30;", Some(old)), Some([30.0, 30.0, 5.0]));
        let post = "w = 30; h = 5; base(); post();";
        assert_eq!(size(post, Some(old)), Some([30.0, 30.0, 5.0]));
        let more = format!("{post} module base() cube([w, w, h]); module post() {{ cube([5, 5, 40]); }}");
        assert_eq!(size(&more, Some(old)), Some([30.0, 30.0, 40.0]));
        assert_eq!(so_far(&more, Some(old)).unwrap().added, ["Post"]);
        // The half of a module that is written must not replace all of the old one.
        let half = "w = 10; h = 5; base(); module base() { cube(1); cube(";
        assert_eq!(size(half, Some(old)), Some([10.0, 10.0, 5.0]));
    }

    #[test]
    fn a_different_part_starts_empty() {
        let old = "w = 10; base(); module base() cube(w);";
        assert!(so_far("radius = 4; teeth = 9;", Some(old)).is_none());
        assert_eq!(size("radius = 4; cube(radius);", Some(old)), Some([4.0; 3]));
    }

    #[test]
    fn a_runaway_source_is_given_up() {
        let made = |source: &str| {
            compile_partial(source, None, &Library::default(), &Stop::default()).ok().flatten()
        };
        assert!(made("a(); module a() { a(); a(); }").is_none());
    }
}
