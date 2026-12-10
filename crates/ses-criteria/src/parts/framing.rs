//! Framing systems on building parts (ADR 0015). A floor part calls out a
//! floor template; `ses_framing` expands it inside the floor's resolved
//! plan rectangle. The floor stays the same node the load sheets read:
//! framing adds the level below it.

use serde::{Deserialize, Serialize};
use ses_framing::{Finding, FloorSystem, Framing, Level, Outline};

use super::{PartKind, Resolved, Structure};

/// The framing system called out on one part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemOn {
    pub part: String,
    pub system: FloorSystem,
}

/// A floor's framing, with the part it belongs to.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FloorFraming {
    pub part: String,
    pub name: String,
    pub framing: Framing,
}

impl Structure {
    pub fn system(&self, part: &str) -> Option<&FloorSystem> {
        self.systems.iter().find(|s| s.part == part).map(|s| &s.system)
    }

    /// Call out (or clear) the framing system of a floor.
    pub fn set_system(&mut self, part: &str, system: Option<FloorSystem>) -> Result<(), String> {
        match self.part(part).map(|p| &p.kind) {
            Some(PartKind::Floor { .. }) => {}
            Some(_) => return Err("Only floors take a framing system for now.".into()),
            None => return Err(format!("No part {part}.")),
        }
        self.systems.retain(|s| s.part != part);
        if let Some(system) = system {
            self.systems.push(SystemOn { part: part.into(), system });
        }
        Ok(())
    }

    /// Edit a floor's framing system in place.
    pub fn edit_system(&mut self, part: &str, f: impl FnOnce(&mut FloorSystem)) -> bool {
        match self.systems.iter_mut().find(|s| s.part == part) {
            Some(s) => {
                f(&mut s.system);
                true
            }
            None => false,
        }
    }

    /// Frame floor `part` where the building puts it.
    pub fn frame_floor(&self, part: &str, r: &Resolved) -> Option<FloorFraming> {
        let system = self.system(part)?;
        let p = self.part(part)?;
        let PartKind::Floor { thickness_ft } = p.kind else { return None };
        let placed = r.placed.get(part)?;
        let rect = placed.rect;
        let mut framing = ses_framing::frame(system, Outline { x: rect.x, y: rect.y, length: rect.length, width: rect.width });
        // The floor's thickness in the building should be the framing's
        // depth, or the stories above sit at the wrong height.
        let depth_ft = framing.depth_in / 12.0;
        if framing.depth_in > 0.0 && ((thickness_ft - depth_ft) * 12.0).abs() > 0.5 {
            framing.findings.push(Finding {
                level: Level::Warn,
                text: format!(
                    "{} is {:.2} ft thick in the building; {} is {:.2} ft deep (joist + sheathing). Fit the floor to its framing.",
                    if p.name.is_empty() { &p.id } else { &p.name },
                    thickness_ft,
                    framing.mark,
                    depth_ft
                ),
            });
            framing.findings.sort_by_key(|f| f.level);
        }
        Some(FloorFraming { part: part.into(), name: p.name.clone(), framing })
    }

    /// Every framed floor.
    pub fn framings(&self) -> Vec<FloorFraming> {
        let r = self.resolve();
        self.systems.iter().filter_map(|s| self.frame_floor(&s.part, &r)).collect()
    }

    /// Set a floor's thickness to its framing's depth (joist + sheathing).
    pub fn fit_floor_to_framing(&mut self, part: &str) -> Option<f64> {
        let system = self.system(part)?;
        let t = ses_framing::template(&system.template)?;
        let joist = system.joist.clone().unwrap_or_else(|| t.joist.clone());
        let depth = (t.depth_in(&joist) / 12.0 * 1e4).round() / 1e4;
        let p = self.parts.iter_mut().find(|p| p.id == part)?;
        match &mut p.kind {
            PartKind::Floor { thickness_ft } => {
                *thickness_ft = depth;
                Some(depth)
            }
            _ => None,
        }
    }
}

/// A framing plan as a still SVG (tests and previews only).
#[cfg(test)]
pub(crate) fn svg(f: &ses_framing::Framing) -> String {
    use ses_calc::sketch::{Item, Stroke};
    let sk = ses_framing::framing_plan(f, &ses_framing::OFFICE).sketch;
    let b = sk.bounds().unwrap();
    let (k, pad) = (24.0, 60.0);
    let (w, h) = ((b[2] - b[0]) * k + 2.0 * pad, (b[3] - b[1]) * k + 2.0 * pad);
    let p = |q: [f64; 2]| ((q[0] - b[0]) * k + pad, (b[3] - q[1]) * k + pad);
    let mut out = format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {w} {h}' width='{w}' style='background:#fff;font-family:sans-serif'>");
    for it in &sk.items {
        match it {
            Item::Region { points, .. } => {
                let pts: Vec<String> = points.iter().map(|q| { let (x, y) = p(*q); format!("{x},{y}") }).collect();
                out += &format!("<polygon points='{}' fill='#d9d2c3' stroke='#555'/>", pts.join(" "));
            }
            Item::Line { a, b, stroke } => {
                let ((x1, y1), (x2, y2)) = (p(*a), p(*b));
                let st = match stroke { Stroke::Hidden => "stroke='#333' stroke-dasharray='8 5'", Stroke::Ground => "stroke='#2a7' stroke-width='1.5'", _ => "stroke='#000' stroke-width='2'" };
                out += &format!("<line x1='{x1}' y1='{y1}' x2='{x2}' y2='{y2}' {st}/>");
            }
            Item::Dim { a, b, offset, text, .. } => {
                let (nx, ny) = ses_calc::sketch::normal(*a, *b);
                let (a2, b2) = ([a[0] + nx * offset, a[1] + ny * offset], [b[0] + nx * offset, b[1] + ny * offset]);
                let ((x1, y1), (x2, y2)) = (p(a2), p(b2));
                out += &format!("<line x1='{x1}' y1='{y1}' x2='{x2}' y2='{y2}' stroke='#36c'/>");
                out += &format!("<text x='{}' y='{}' font-size='13' fill='#36c' text-anchor='middle'>{text}</text>", (x1 + x2) / 2.0, (y1 + y2) / 2.0 - 4.0);
            }
            Item::Label { at, text, .. } => {
                let (x, y) = p(*at);
                out += &format!("<text x='{x}' y='{y}' font-size='14' text-anchor='middle'>{}</text>", text.replace('"', "&quot;"));
            }
            Item::Arrow { .. } | Item::Note { .. } | Item::Key { .. } => {}
        }
    }
    out += "</svg>";
    out
}

#[cfg(test)]
mod tests {
    use crate::parts::starters::rickert;
    use ses_framing::{Connection, Level, MemberKind};

    #[test]
    fn rickerts_main_floor_frames_like_its_framing_plan() {
        let s = rickert();
        let main = s.parts.iter().find(|p| p.name == "Main floor").unwrap().id.clone();
        let r = s.resolve();
        let ff = s.frame_floor(&main, &r).expect("main floor is framed");
        let f = &ff.framing;
        assert_eq!(f.mark, "F1");
        assert_eq!(f.section, "11 7/8\" TJI 210");
        // 28 ft across at 16 in: 20 joist lines; three bays (17'-1 1/4",
        // 3'-11 1/2", 16'-11 1/4") between the walls and two B2-1 beams.
        assert_eq!(f.count(MemberKind::Beam), 2);
        let bays: Vec<f64> = f.checks.iter().filter(|c| c.label.starts_with("Joists")).map(|c| c.demand.span_ft).collect();
        assert_eq!(bays.len(), 3, "{:?}", f.checks.iter().map(|c| &c.label).collect::<Vec<_>>());
        assert!((bays[0] - (17.0 + 1.25 / 12.0)).abs() < 1e-9);
        // The stair sits between the beams: trimmers, but no headers.
        assert_eq!(f.count(MemberKind::Header), 0);
        assert_eq!(f.count(MemberKind::Trimmer), 2);
        // Every joist check passes; the long bays govern.
        for c in &f.checks {
            assert!(c.result.as_ref().unwrap().passes, "{}: {:?}", c.label, c.result);
        }
        // Flush beams: hangers carry the joists, and nobody has picked them yet.
        let hangers = f.details.iter().find(|d| d.connection == Connection::JoistToFlushBeam).unwrap();
        assert!(hangers.places > 20 && hangers.demand_lb.unwrap() > 500.0, "{hangers:?}");
        assert!(f.findings.iter().any(|x| x.level == Level::Warn && x.text.contains("enter its allowable load")));
        // Blocking two bays at the north and south walls, A35 each block.
        assert!(f.count(MemberKind::Blocking) > 0);
        // The building has the floor 1.0 ft thick; F1 is 12 5/8 in deep.
        assert!(f.findings.iter().any(|x| x.text.contains("Fit the floor to its framing")), "{:?}", f.findings);
        let mut s2 = s.clone();
        let d = s2.fit_floor_to_framing(&main).unwrap();
        assert!((d - 12.625 / 12.0).abs() < 1e-4);
        let f2 = s2.frame_floor(&main, &s2.resolve()).unwrap().framing;
        assert!(!f2.findings.iter().any(|x| x.text.contains("Fit the floor")));
        // Where the numbers came from.
        assert!(f.evidence.iter().any(|e| e.sheet.starts_with("S-1")));
    }

    #[test]
    fn removing_a_floor_drops_its_system() {
        let mut s = rickert();
        let main = s.parts.iter().find(|p| p.name == "Main floor").unwrap().id.clone();
        assert!(s.system(&main).is_some());
        s.remove(&main);
        assert!(s.systems.is_empty());
    }

    #[test]
    fn only_floors_take_a_system() {
        let mut s = rickert();
        let wall = s.parts.iter().find(|p| p.name.starts_with("Main wall")).unwrap().id.clone();
        assert!(s.set_system(&wall, Some(ses_framing::FloorSystem::new("floor-2x10-16"))).is_err());
    }

    /// A still SVG of Rickert's framing plan, for docs and reviews:
    /// `SES_FRAMING_SVG=path cargo test -p ses-criteria framing_svg`.
    #[test]
    fn framing_svg() {
        let Ok(path) = std::env::var("SES_FRAMING_SVG") else { return };
        let s = rickert();
        let main = s.parts.iter().find(|p| p.name == "Main floor").unwrap().id.clone();
        let f = s.frame_floor(&main, &s.resolve()).unwrap().framing;
        std::fs::write(path, super::svg(&f)).unwrap();
    }
}

