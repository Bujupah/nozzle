use serde::{Deserialize, Serialize};

use crate::mesh::MeshReport;
use crate::spec::{fmt, Bed, Shape, Spec, MIN_WALL_MM};

const MIN_FLOOR_MM: f64 = 0.6;
const OVERHANG_LIMIT_MM2: f64 = 30.0;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IssueCode {
    NotWatertight,
    ThinWall,
    ThinFloor,
    Overhang,
    ExceedsBed,
    PoorAdhesion,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Issue {
    pub code: IssueCode,
    pub severity: Severity,
    pub message: String,
    /// What the next revision would change, when there is a known fix.
    pub fix: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Critique {
    pub printable: bool,
    pub issues: Vec<Issue>,
    pub passed: Vec<String>,
}

/// Checks the measured mesh against common limits of a 0.4 mm FDM printer.
/// Fixes are only known for parts that have a `spec`.
pub fn critique(spec: Option<&Spec>, report: &MeshReport, bed: Bed) -> Critique {
    let mut issues = Vec::new();
    let mut passed = Vec::new();
    let mut add = |code, severity, message: String| {
        issues.push(Issue {
            code,
            severity,
            message,
            fix: spec.and_then(|s| fix_for(code, s, report, bed)).map(|(_, label)| label),
        });
    };

    if report.manifold {
        passed.push("Watertight mesh".to_string());
    } else {
        add(
            IssueCode::NotWatertight,
            Severity::Error,
            format!("The mesh has {} open edges, so a slicer may reject it.", report.open_edges),
        );
    }

    if report.fits_bed {
        passed.push("Fits the bed".to_string());
    } else {
        let s = report.bounds.size;
        add(
            IssueCode::ExceedsBed,
            Severity::Error,
            format!(
                "At {} × {} × {} mm the part is larger than the {} × {} × {} mm build volume.",
                fmt(s.x),
                fmt(s.y),
                fmt(s.z),
                fmt(bed.x),
                fmt(bed.y),
                fmt(bed.z)
            ),
        );
    }

    if report.side_wall_mm + 0.01 < MIN_WALL_MM {
        add(
            IssueCode::ThinWall,
            Severity::Warning,
            format!(
                "The thinnest wall is {} mm. Below {MIN_WALL_MM} mm, a 0.4 mm nozzle prints fragile walls.",
                fmt(report.side_wall_mm)
            ),
        );
    } else {
        passed.push(format!("Walls at least {} mm", fmt(report.side_wall_mm)));
    }
    let washer = spec.is_some_and(|s| s.shape == Shape::Washer);
    if report.floor_mm + 0.01 < MIN_FLOOR_MM && !washer {
        add(
            IssueCode::ThinFloor,
            Severity::Warning,
            format!(
                "The thinnest horizontal section is {} mm, which is fewer than three 0.2 mm layers.",
                fmt(report.floor_mm)
            ),
        );
    }

    if report.overhang_area_mm2 > OVERHANG_LIMIT_MM2 {
        add(
            IssueCode::Overhang,
            Severity::Warning,
            format!(
                "{} mm² of the surface overhangs more than 45° and needs support.",
                report.overhang_area_mm2.round()
            ),
        );
    } else {
        passed.push("Prints without support".to_string());
    }

    let foot = report.bounds.size.x.min(report.bounds.size.y);
    let slender = report.bounds.size.z > 5.0 * foot;
    if report.bed_contact_mm2 < 20.0 {
        add(
            IssueCode::PoorAdhesion,
            Severity::Warning,
            format!(
                "Only {} mm² touches the bed, so the part may come loose.",
                report.bed_contact_mm2.round()
            ),
        );
    } else if slender {
        add(
            IssueCode::PoorAdhesion,
            Severity::Warning,
            "The part is tall for its footprint. Add a brim in the slicer.".into(),
        );
    } else {
        passed.push(format!("{} mm² of bed contact", report.bed_contact_mm2.round()));
    }

    Critique {
        printable: issues.is_empty(),
        issues,
        passed,
    }
}

/// Returns the first revision that would resolve an issue, with its reason.
pub fn plan_fix(
    spec: &Spec,
    critique: &Critique,
    report: &MeshReport,
    bed: Bed,
) -> Option<(Spec, String)> {
    critique.issues.iter().find_map(|issue| {
        fix_for(issue.code, spec, report, bed).filter(|(next, _)| next.problem().is_none())
    })
}

fn fix_for(code: IssueCode, spec: &Spec, report: &MeshReport, bed: Bed) -> Option<(Spec, String)> {
    let mut next = spec.clone();
    let label = match code {
        IssueCode::ThinWall if spec.shape.has_wall() && spec.wall < MIN_WALL_MM => {
            next.set_param("wall", MIN_WALL_MM).ok()?;
            format!("Thicken the walls from {} to {MIN_WALL_MM} mm", fmt(spec.wall))
        }
        IssueCode::ThinFloor if spec.shape == Shape::Plate && spec.height < 0.8 => {
            next.height = 0.8;
            format!("Thicken the plate from {} to 0.8 mm", fmt(spec.height))
        }
        IssueCode::Overhang | IssueCode::PoorAdhesion
            if spec.shape == Shape::Sphere && spec.flat_base == 0.0 =>
        {
            // Cutting at 45° removes every part of the ball that would need support.
            let cut = spec.width / 2.0 * (1.0 - 44f64.to_radians().cos());
            next.flat_base = (cut * 2.0).ceil() / 2.0;
            next.sync();
            "Cut a flat base so the ball stands without support".into()
        }
        IssueCode::ExceedsBed if !spec.turned => {
            let s = report.bounds.size;
            if s.y > bed.x || s.x > bed.y || s.z > bed.z {
                return None;
            }
            next.turned = true;
            "Turn the part 90° to fit the bed".into()
        }
        _ => return None,
    };
    next.problem().is_none().then_some((next, label))
}
