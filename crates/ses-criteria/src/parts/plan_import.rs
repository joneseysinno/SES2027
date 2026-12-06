//! Walls and stairs read off a plan sheet (ADR 0016), proposed to a floor.
//! The plan's interior walls stand on the floor, so they become the floor
//! framing's walls above (the template's rules double joists under them);
//! the plan's stair becomes the floor's stair opening. Nothing changes
//! until the proposal is accepted.

use serde::Serialize;
use ses_framing::{Axis, Evidence, Opening, WallAbove};
use ses_plan_read::PlanView;

use super::{PartKind, Structure};

/// Openings and lines closer than this to a beam or bearing line are
/// taken to be on it, ft.
const SNAP_FT: f64 = 0.5;
/// The plan and the floor disagree when their sizes differ by more, ft.
const FIT_FT: f64 = 0.5;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanProposal {
    pub part: String,
    /// "A-1 Main floor plan".
    pub source: String,
    pub walls_above: Vec<WallAbove>,
    pub openings: Vec<Opening>,
    pub notes: Vec<String>,
    /// The plan's outline against the floor's.
    pub fits: bool,
}

fn fmt_ft(ft: f64) -> String {
    let total_in = (ft * 12.0 * 4.0).round() / 4.0;
    let f = (total_in / 12.0).floor();
    let i = total_in - f * 12.0;
    let frac = match ((i.fract()) * 4.0).round() as i32 {
        1 => " 1/4",
        2 => " 1/2",
        3 => " 3/4",
        _ => "",
    };
    format!("{}'-{}{}\"", f, i.floor(), frac)
}

impl Structure {
    /// The plan view on `views` whose title names floor `part` ("Main
    /// floor" ↔ "MAIN FLOOR PLAN"), skipping electrical and framing plans.
    pub fn plan_for<'a>(&self, part: &str, views: &'a [PlanView]) -> Option<&'a PlanView> {
        let name = self.part(part)?.name.to_ascii_uppercase();
        let key: Vec<&str> = name.split_whitespace().filter(|w| !matches!(*w, "FLOOR" | "LEVEL")).collect();
        let plain = |v: &&PlanView| {
            let t = v.title.to_ascii_uppercase();
            !(t.contains("ELECTRICAL") || t.contains("FRAMING") || t.contains("ROOF") || t.contains("FOUNDATION"))
        };
        views.iter().filter(plain).find(|v| {
            let t = v.title.to_ascii_uppercase();
            !key.is_empty() && key.iter().all(|k| t.contains(k))
        })
    }

    /// What `view` says about floor `part`: its interior walls and stairs,
    /// in the floor's own coordinates (south-west corner at 0, 0).
    pub fn propose_from_plan(&self, part: &str, view: &PlanView, sheet: &str) -> Result<PlanProposal, String> {
        let p = self.part(part).ok_or_else(|| format!("No part {part}."))?;
        if !matches!(p.kind, PartKind::Floor { .. }) {
            return Err("Plans are read onto floors.".into());
        }
        let r = self.resolve();
        let rect = r.placed.get(part).ok_or_else(|| format!("{} is not placed in the building yet.", p.name))?.rect;
        let source = format!("{sheet} {}", view.title).trim().to_string();
        let mut notes = Vec::new();
        let (pw, ph) = (view.outline.width(), view.outline.height());
        let fits = (pw - rect.length).abs() <= FIT_FT && (ph - rect.width).abs() <= FIT_FT;
        if !fits {
            notes.push(format!(
                "The plan is {} x {} and {} is {} x {}; walls are placed from the south-west corner. Check the plan's scale or the floor's size.",
                fmt_ft(pw),
                fmt_ft(ph),
                if p.name.is_empty() { &p.id } else { &p.name },
                fmt_ft(rect.length),
                fmt_ft(rect.width)
            ));
        }
        let system = self.system(part);
        let span = system.map(|s| s.span).unwrap_or_default();
        let supports: Vec<f64> = system.map(|s| s.supports.iter().map(|x| x.at_ft).collect()).unwrap_or_default();
        let snap = |v: f64| supports.iter().copied().find(|s| (s - v).abs() <= SNAP_FT).unwrap_or(v);
        let walls_above = view
            .interior()
            .map(|w| WallAbove { name: format!("{} ({}, {})", w.id, w.stud(), fmt_ft(w.length())), a: w.a, b: w.b })
            .collect();
        let many = view.stairs.len() > 1;
        let openings = view
            .stairs
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let (mut x0, mut y0, mut x1, mut y1) = (s.x0, s.y0, s.x1, s.y1);
                match span {
                    Axis::X => {
                        x0 = snap(x0);
                        x1 = snap(x1);
                    }
                    Axis::Y => {
                        y0 = snap(y0);
                        y1 = snap(y1);
                    }
                }
                Opening { name: if many { format!("Stair {}", i + 1) } else { "Stair".into() }, x0, y0, x1, y1 }
            })
            .collect();
        notes.extend(view.notes.iter().cloned());
        Ok(PlanProposal { part: part.into(), source, walls_above, openings, notes, fits })
    }

    /// Take a proposal: the floor's walls above become the plan's, its
    /// stair openings the plan's (other openings stay), with evidence.
    pub fn accept_plan(&mut self, p: &PlanProposal) -> Result<(), String> {
        if self.system(&p.part).is_none() {
            return Err("Call out the floor's framing first; the plan's walls and stairs go into it.".into());
        }
        let walls = p.walls_above.clone();
        let openings = p.openings.clone();
        let source = p.source.clone();
        self.edit_system(&p.part, move |s| {
            s.walls_above = walls;
            s.openings.retain(|o| !o.name.starts_with("Stair"));
            let notes: Vec<Evidence> = openings
                .iter()
                .map(|o| Evidence { what: format!("opening {}", o.name), sheet: source.clone(), note: format!("Read from the stair's treads: {} to {} by {} to {} from the south-west corner", fmt_ft(o.x0), fmt_ft(o.x1), fmt_ft(o.y0), fmt_ft(o.y1)) })
                .collect();
            s.openings.extend(openings);
            s.evidence.retain(|e| !(e.what == "walls above" || e.what.starts_with("opening Stair")));
            s.evidence.push(Evidence { what: "walls above".into(), sheet: source.clone(), note: format!("{} interior walls read from the plan's wall lines", s.walls_above.len()) });
            s.evidence.extend(notes);
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::fmt_ft;

    #[test]
    fn feet_and_inches() {
        assert_eq!(fmt_ft(17.0 + 1.25 / 12.0), "17'-1 1/4\"");
        assert_eq!(fmt_ft(38.0), "38'-0\"");
    }
}

/// Rickert's A-1, read for real when the set is at hand:
/// `SES_RICKERT_PDF=path cargo test -p ses-criteria rickert_plan`.
#[cfg(test)]
mod rickert {
    use crate::parts::starters::rickert;
    use ses_framing::MemberKind;

    #[test]
    fn rickert_plan() {
        let Ok(path) = std::env::var("SES_RICKERT_PDF") else { return };
        let bytes = std::fs::read(path).unwrap();
        let sheet = ses_plan_read::read_page(&bytes, 1).unwrap();
        let views = ses_plan_read::plans(&sheet, &Default::default());
        let mut s = rickert();
        let main = s.parts.iter().find(|p| p.name == "Main floor").unwrap().id.clone();
        let v = s.plan_for(&main, &views).expect("A-1 has the main floor plan");
        assert_eq!(v.title, "MAIN FLOOR PLAN");
        let p = s.propose_from_plan(&main, v, "A-1").unwrap();
        assert!(p.fits, "{:?}", p.notes);
        assert_eq!(p.openings.len(), 1);
        // The stair sits between the B2-1 beams and snaps to them.
        let o = &p.openings[0];
        let b1 = 17.0 + 1.25 / 12.0;
        assert!((o.x0 - b1).abs() < 1e-9 && (o.x1 - (b1 + 3.0 + 11.5 / 12.0)).abs() < 1e-9, "{o:?}");
        assert!(o.y0 > 5.0 && o.y0 < 6.0 && o.y1 > 16.5 && o.y1 < 17.5, "{o:?}");
        assert!(p.walls_above.len() >= 6, "{:?}", p.walls_above);
        s.accept_plan(&p).unwrap();
        let f = s.frame_floor(&main, &s.resolve()).unwrap().framing;
        // Walls running with the joists double them; walls on the beams
        // bear there; the others cross the joists and are flagged.
        assert!(f.count(MemberKind::Doubled) > 0);
        // Walls on the beam lines bear there; two walls cross the joists.
        let crossing: Vec<&str> = f.findings.iter().filter(|x| x.text.contains("crosses the joists")).map(|x| x.text.as_str()).collect();
        assert_eq!(crossing.len(), 2, "{crossing:?}");
        if let Ok(out) = std::env::var("SES_FRAMING_SVG") {
            std::fs::write(out, crate::parts::framing::svg(&f)).unwrap();
        }
    }
}
