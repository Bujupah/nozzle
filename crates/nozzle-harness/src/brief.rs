use std::fmt::Write;

use crate::events::{JobRequest, Version};
use crate::mesh::Bounds;
use crate::pipeline::Built;
use crate::spec::fmt;

const KEPT_EXCHANGES: usize = 8;

const RULES: &str = "\
You design parts for a 3D printer inside Nozzle, a desktop CAD app. You write OpenSCAD, and \
Nozzle builds it, measures it and shows it to the user.

How to reply:
- Write one or two short sentences for the user that say what you made or changed. Use plain words \
and do not mention OpenSCAD, code or these rules.
- Then give the complete source of the part in one ```openscad block. Never send only a fragment.
- If the request is too unclear to make a useful part, ask one short question and send no code. \
Prefer choosing sensible sizes over asking, and say which ones you chose.
- Do not use tools, read files or run commands. Everything you need is in this message.

How to write the part:
- Millimetres, Z up, resting on z = 0 in the pose it should be printed in, without supports where \
that is possible.
- One closed solid. Let joined shapes overlap by at least 0.01 mm, and let cutters pass through the \
surface they cut. Lay separate parts such as a lid next to each other with a gap of 5 mm.
- Walls at least 1.2 mm, floors at least 0.8 mm. Leave 0.2 to 0.3 mm of clearance between parts that \
fit together. Holes for screws need clearance too: 3.4 mm for M3, 4.5 mm for M4, 5.5 mm for M5.
- Put the main sizes at the top as plain numbers with a range and a label of one to three \
words, because the user edits them with input fields: width = 60; // [20:200] Width (mm)
- Give a range only to sizes worth editing, at most ten. Other numbers need no comment.
- Compute everything else from those sizes, so the part stays correct when one of them changes.
- The user watches the part grow while you write, so write in this order: the sizes; then the \
statements that place or combine the modules, such as difference() { body(); holes(); }; then one \
module without parameters for each part or feature, named after it, the largest first.
- Set $fn = 64 for round shapes. Use more only for large curves.
- Not available: include, use, surface, function literals, and libraries such as BOSL2.

Colours:
- Use color() when the user asks for colours, or when the object is known by its colours. \
Otherwise leave them out. They are saved in the 3MF file for printers with several filaments, so \
use at most four.
- Name every colour at the top, so the user can change it: body_color = \"#e8622c\"; // Body
- Wrap whole solids in color(). A colour on top of another needs its own volume at least 0.6 mm \
deep, with the same volume cut out of what is around it.

Several parts:
- When the object is made of parts that go together or move, write one module per part, named after \
it, and say how they fit. $assembled is false for the print layout and true for the view that shows \
them put together. Nozzle builds both:
if ($assembled) { base(); translate([0, 0, 30]) lid(); } else { base(); translate([70, 0, 0]) lid(); }
- Call the part modules directly there, moved only by translate, rotate and for, so that Nozzle \
can list the parts, pull them apart and check whether they collide.
- When something moves, drive it with $t, which runs from 0 to 1 in the assembled view: \
rotate([-110 * $t, 0, 0]) for a lid that opens. Rotate about the real hinge line. Start at the \
normal resting position. Parts must not pass through each other at any moment.
- For a single part that does not move, use neither.
";

/// Models with more pieces than this are described as a whole.
const MAX_PIECES: usize = 12;

/// A model file the part uses or may use.
pub struct ModelNote {
    pub name: String,
    pub bounds: Bounds,
    /// Extents of every separate piece.
    pub pieces: Vec<Bounds>,
    pub can_be_changed: bool,
    pub has_picture: bool,
}

fn extents(Bounds { min, max, .. }: &Bounds) -> String {
    format!(
        "x from {} to {}, y from {} to {}, z from {} to {}",
        fmt(min.x),
        fmt(max.x),
        fmt(min.y),
        fmt(max.y),
        fmt(min.z),
        fmt(max.z),
    )
}

/// Names of the model files a source imports.
pub fn imported_by(source: &str) -> impl Iterator<Item = &str> {
    source.split("import(").skip(1).filter_map(|rest| {
        let (before, rest) = rest.split_once('"')?;
        let plain = before.chars().all(|c| c.is_whitespace() || c.is_alphabetic() || c == '=');
        rest.split_once('"').filter(|_| plain).map(|(name, _)| name)
    })
}

/// The first message of a job: the rules, the part so far, and the request.
pub fn request(req: &JobRequest, models: &[ModelNote]) -> String {
    let mut out = String::from(RULES);
    let bed = req.bed;
    let _ = write!(
        out,
        "\nThe printer's build volume is {} × {} × {} mm.\n",
        fmt(bed.x),
        fmt(bed.y),
        fmt(bed.z)
    );
    let skipped = req.history.len().saturating_sub(KEPT_EXCHANGES);
    if !req.history.is_empty() {
        out.push_str("\nThe conversation so far:\n");
        for exchange in &req.history[skipped..] {
            let _ = writeln!(out, "User: {}\nYou: {}", exchange.user, exchange.reply);
        }
    }
    if let Some(source) = &req.base_source {
        let _ = write!(
            out,
            "\nThe current part, including sizes the user changed by hand:\n\
             ```openscad\n{}\n```\n\
             Change this part, and keep whatever the user did not ask to change. If they clearly \
             want a different part, start again.\n",
            source.trim_end()
        );
    }
    if !models.is_empty() {
        out.push_str(
            "\nModel files from the user. Use one with import(\"name\"), which gives a solid that can be \
             moved, cut and combined like any other. Its own coordinates are:\n",
        );
        for model in models {
            let _ = writeln!(
                out,
                "- \"{}\": {}, {} separate pieces{}",
                model.name,
                extents(&model.bounds),
                model.pieces.len(),
                if model.can_be_changed {
                    ""
                } else {
                    ". Its surface has gaps, so import fails; tell the user"
                }
            );
            if (2..=MAX_PIECES).contains(&model.pieces.len()) {
                for piece in &model.pieces {
                    let _ = writeln!(out, "  - a piece at {}", extents(piece));
                }
            }
        }
    }
    let shown = models.iter().filter(|m| m.has_picture).map(|m| m.name.as_str());
    let shown: Vec<&str> = shown.collect();
    match req.pictures.len() {
        0 => {}
        n => {
            let _ = write!(
                out,
                "\nThe first {n} attached picture(s) come from the user, the newest last. Take shapes, \
                 proportions and any written sizes from them.\n"
            );
        }
    }
    if !shown.is_empty() {
        let _ = write!(
            out,
            "\nNozzle attached pictures of {}, in that order. Each shows the model from the front \
             right, from behind and below, from the front, and from the top.\n",
            shown.join(", ")
        );
    }
    if !req.marks.is_empty() {
        out.push_str("\nThe user pointed at these places on the current part. Change those places, and leave the rest unless the message asks otherwise. Coordinates are in millimetres, in the pose shown on the plate:\n");
        for (i, mark) in req.marks.iter().enumerate() {
            let _ = write!(
                out,
                "- {}. {} ({})",
                i + 1,
                mark.label,
                mark.kind
            );
            if let Some(part) = &mark.part {
                let _ = write!(out, ", part {part}");
            }
            let _ = write!(
                out,
                ": centre {}, {}, {}; size {} × {} × {}",
                fmt(mark.centre[0]),
                fmt(mark.centre[1]),
                fmt(mark.centre[2]),
                fmt(mark.size[0]),
                fmt(mark.size[1]),
                fmt(mark.size[2]),
            );
            if let Some(normal) = mark.normal {
                let _ = write!(
                    out,
                    "; normal {}, {}, {}",
                    fmt(normal[0]),
                    fmt(normal[1]),
                    fmt(normal[2])
                );
            }
            if mark.picture.is_some() {
                out.push_str("; a picture of this place is attached");
            }
            out.push('\n');
        }
    }
    let _ = write!(out, "\nThe user's message:\n{}\n", req.prompt);
    out
}

/// Sent back when the source does not build.
pub fn correction(error: &str) -> String {
    format!(
        "Nozzle could not build that. {error}\n\n\
         Correct it and reply in the same form: one or two sentences for the user about the part, \
         not about this error, then the complete source."
    )
}

/// Sent after a build, so the agent can check its own work.
pub fn review(built: &Built, version: &Version, with_pictures: bool) -> String {
    let (mesh, checks) = (&built.mesh, &version.critique);
    let size = mesh.bounds().size;
    let mut out = format!(
        "Nozzle built it. Measured:\n\
         - Overall {} × {} × {} mm\n\
         - Volume {} cm³\n\
         - Separate pieces: {}\n\
         - Leans {}° before it tips over\n",
        fmt(size.x),
        fmt(size.y),
        fmt(size.z),
        fmt(mesh.volume() / 1000.0),
        mesh.pieces(),
        version.report.tips_at_deg.round()
    );
    for issue in &checks.issues {
        let _ = writeln!(out, "- Problem: {}", issue.message);
    }
    for passed in &checks.passed {
        let _ = writeln!(out, "- Good: {passed}");
    }
    if let Some(assembly) = &built.assembly {
        let names: Vec<&str> = assembly.parts.iter().map(|p| p.name.as_str()).collect();
        let _ = writeln!(out, "- Put together from: {}", names.join(", "));
        for clash in assembly.describe_clashes() {
            let _ = writeln!(out, "- Problem: {clash}");
        }
        if assembly.clashes.is_empty() {
            let when = if assembly.moves() { " at any moment of the motion" } else { "" };
            let _ = writeln!(out, "- Good: no parts overlap{when}");
        }
    }
    if with_pictures {
        out.push_str(
            "\nThe first picture shows the print layout from the front right, from behind and below, \
             from the front, and from the top.\n",
        );
        match &built.assembly {
            Some(a) if a.moves() => out.push_str(
                "The second shows the parts put together at the start, at one third, at two thirds \
                 and at the end of the motion.\n",
            ),
            Some(_) => out.push_str("The second shows the parts put together, from the same sides.\n"),
            None => {}
        }
    }
    out.push_str(
        "\nCheck it against the user's request: is every feature there, in the right place, joined \
         and usable? If it is right, reply with only OK. If something is wrong and you can fix it, \
         reply with one sentence that says what you corrected, then the complete source. Do not \
         make changes of taste.",
    );
    out
}

/// Splits a reply into what the agent said and the source it sent.
pub fn read_reply(reply: &str) -> (String, Option<String>) {
    let mut said = String::new();
    let mut blocks: Vec<String> = Vec::new();
    let mut inside = false;
    for line in reply.lines() {
        if line.trim_start().starts_with("```") {
            inside = !inside;
            if inside {
                blocks.push(String::new());
            }
            continue;
        }
        let to = match blocks.last_mut() {
            Some(block) if inside => block,
            _ => &mut said,
        };
        to.push_str(line);
        to.push('\n');
    }
    // A short snippet may come before the part itself.
    let source = blocks.into_iter().filter(|b| !b.trim().is_empty()).max_by_key(String::len);
    (said.trim().to_string(), source)
}

/// The source in a reply that is still being written.
pub fn source_so_far(reply: &str) -> Option<&str> {
    let mut source = None;
    let mut inside = false;
    let mut at = 0;
    for line in reply.split_inclusive('\n') {
        let next = at + line.len();
        if line.trim_start().starts_with("```") {
            inside = !inside && line.ends_with('\n');
            if inside {
                source = Some(next..next);
            }
        } else if let Some(source) = source.as_mut().filter(|_| inside) {
            source.end = next;
        }
        at = next;
    }
    reply.get(source?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cad::compile;
    use crate::events::Exchange;

    #[test]
    fn a_reply_is_split_into_words_and_source() {
        let (said, source) = read_reply("A box.\n\n```openscad\ncube(5);\n```\n");
        assert_eq!((said.as_str(), source.as_deref()), ("A box.", Some("cube(5);\n")));
        assert_eq!(read_reply("How wide?"), ("How wide?".into(), None));
        let cut_off = read_reply("A box.\n```\ncube(5);");
        assert_eq!(cut_off.1.as_deref(), Some("cube(5);\n"));
    }

    #[test]
    fn a_source_is_found_while_it_is_written() {
        assert_eq!(source_so_far("A box.\n```open"), None);
        assert_eq!(source_so_far("A box.\n```openscad\n"), Some(""));
        assert_eq!(source_so_far("A box.\n```openscad\ncube(5);\ncu"), Some("cube(5);\ncu"));
        assert_eq!(source_so_far("```\ncube(5);\n```\nDone."), Some("cube(5);\n"));
        assert_eq!(source_so_far("```\na;\n```\nor\n```\nb;\n"), Some("b;\n"));
    }

    #[test]
    fn a_request_carries_the_part_and_the_conversation() {
        let req = JobRequest {
            prompt: "make it taller".into(),
            base_source: Some("cube(7);".into()),
            history: vec![Exchange {
                user: "a cube".into(),
                reply: "A small cube.".into(),
            }],
            ..JobRequest::default()
        };
        let text = request(&req, &[]);
        for part in ["cube(7);", "User: a cube", "You: A small cube.", "make it taller"] {
            assert!(text.contains(part), "{part}");
        }
    }

    #[test]
    fn model_files_are_described() {
        let mesh = compile("translate([5, 0, 0]) cube(10); translate([30, 0, 0]) cube(2);").unwrap();
        let models = [ModelNote {
            name: "clip.3mf".into(),
            bounds: mesh.bounds(),
            pieces: mesh.piece_bounds(),
            can_be_changed: true,
            has_picture: true,
        }];
        let text = request(&JobRequest::default(), &models);
        assert!(text.contains("\"clip.3mf\": x from 5 to 32"), "{text}");
        assert!(text.contains("a piece at x from 30 to 32"), "{text}");
        assert!(text.contains("attached pictures of clip.3mf"));
        let source = "import(\"a.stl\"); x() import( file = \"b.3mf\"); import(name);";
        assert_eq!(imported_by(source).collect::<Vec<_>>(), ["a.stl", "b.3mf"]);
    }
}
