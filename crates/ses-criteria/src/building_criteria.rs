//! Building criteria: the decisions made once for the whole project
//! (ADR 0047). Diaphragm flexibility, the seismic force-resisting system,
//! stories, occupancy, construction type, framing. Which decisions exist
//! is data ([`crate::definitions`]); this module holds the answers and
//! makes the sheet, including what the answers imply (R, Ω0, Cd and the
//! height limit for the project's Seismic Design Category).
//!
//! Geometry is not entered here: it is typed on Building sizes and only read
//! back (structural height, stories counted from the parts).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

use crate::definitions::{Answer, Library, library};
use crate::frame::Frame;
use crate::sheet::{SheetLine, SheetPod};
use crate::site::DesignCriteria;

const F: &str = "ASCE 7";
const TABLE: &str = "Table 12.2-1";

/// Criterion ids this crate reads to apply them (the rest are data only).
pub mod ids {
    pub const STORIES: &str = "stories";
    pub const ROOF_DIAPHRAGM: &str = "roof_diaphragm";
    pub const FLOOR_DIAPHRAGM: &str = "floor_diaphragm";
    pub const SEISMIC_SYSTEM: &str = "seismic_system";
    pub const FLEXIBLE: &str = "flexible";
}

/// The engineer's answers. On the wire and in the editor only: a pick is
/// stored as a `pick.is` edge to the option's library node, a number on
/// the criteria record and as a shared value node.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BuildingCriteria {
    /// criterion id -> option id.
    #[serde(default)]
    pub picks: BTreeMap<String, String>,
    /// criterion id -> number (counts are whole numbers).
    #[serde(default)]
    pub numbers: BTreeMap<String, f64>,
}

impl BuildingCriteria {
    /// The picked option, or the library default.
    pub fn pick<'a>(&'a self, lib: &'a Library, criterion: &str) -> Option<&'a str> {
        self.picks
            .get(criterion)
            .map(String::as_str)
            .or_else(|| lib.criterion(criterion)?.default.as_deref())
    }

    pub fn number(&self, criterion: &str) -> Option<f64> {
        self.numbers.get(criterion).copied().filter(|v| v.is_finite())
    }
}

impl DesignCriteria {
    /// The seismic force-resisting system row: the building criteria pick,
    /// else the one an older seismic sheet saved.
    pub fn seismic_system(&self) -> String {
        self.building_criteria
            .picks
            .get(ids::SEISMIC_SYSTEM)
            .cloned()
            .unwrap_or_else(|| self.seismic_building.system.clone())
    }

    /// Stories on Building sizes (the tallest block).
    pub fn stories_drawn(&self) -> Option<u32> {
        self.building.blocks.iter().map(|b| b.stories).max()
    }

    /// Stories: entered on Building criteria, else counted from the drawing.
    pub fn stories(&self) -> u32 {
        self.building_criteria
            .number(ids::STORIES)
            .map(|v| v.round().max(1.0) as u32)
            .or_else(|| self.stories_drawn())
            .unwrap_or(1)
    }

    /// Every diaphragm the structure has is flexible: the roof, and the
    /// floors when there is more than one story. Table 12.2-1 footnote g
    /// then lets Ω0 drop by 1/2 where it is 2-1/2 or more.
    pub fn diaphragms_flexible(&self) -> bool {
        let lib = library();
        let bc = &self.building_criteria;
        let roof = bc.pick(lib, ids::ROOF_DIAPHRAGM) == Some(ids::FLEXIBLE);
        let floors = self.stories() <= 1 || bc.pick(lib, ids::FLOOR_DIAPHRAGM) == Some(ids::FLEXIBLE);
        roof && floors
    }
}

/// R, Ω0, Cd and the height limit of a Table 12.2-1 row in `frame`.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemFactors {
    pub r: f64,
    /// As tabulated.
    pub omega0: Option<f64>,
    /// After footnote g where it applies.
    pub omega0_used: Option<f64>,
    pub cd: Option<f64>,
    /// Height limit for the SDC: `None` not limited, `Some(0)` not
    /// permitted. Outer `None`: no SDC known or no limit column.
    pub height_limit_ft: Option<Option<f64>>,
    pub cite: crate::frame::Cite,
}

/// Height limit column for an SDC letter (A has none).
fn height_column(sdc: &str) -> Option<&'static str> {
    Some(match sdc.trim() {
        "B" => "hB",
        "C" => "hC",
        "D" => "hD",
        "E" => "hE",
        "F" => "hF",
        _ => return None,
    })
}

/// The system's factors in `frame`, `None` when the table has no such row.
pub fn system_factors(c: &DesignCriteria, frame: &Frame, system: &str) -> Option<SystemFactors> {
    let (cite, table) = frame.table(F, TABLE)?;
    let row = table.row(&[system])?;
    let col = |o: &str| table.outputs.iter().position(|x| x == o).and_then(|i| row.values.get(i).copied());
    let r = col("Rsys").flatten()?;
    let omega0 = col("Omega0").flatten();
    let omega0_used = omega0.map(|o| if o >= 2.5 && c.diaphragms_flexible() { o - 0.5 } else { o });
    let height_limit_ft = c
        .motion()
        .values
        .as_ref()
        .and_then(|s| height_column(&s.sdc))
        .and_then(col);
    Some(SystemFactors {
        r,
        omega0,
        omega0_used,
        cd: col("Cd").flatten(),
        height_limit_ft,
        cite: crate::frame::Cite { verify: cite.verify || row.verify, ..cite },
    })
}

/// The Building criteria sheet.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BuildingCriteriaSheet {
    pub pods: Vec<SheetPod>,
    /// Checks that fail (a system not permitted in this SDC, too tall).
    pub problems: Vec<String>,
    pub notes: Vec<String>,
}

fn fmt(v: f64) -> String {
    if v.fract() == 0.0 { format!("{v:.0}") } else { format!("{v:.2}") }
}

/// The sheet in `frame`.
pub fn building_criteria(c: &DesignCriteria, frame: &Frame) -> BuildingCriteriaSheet {
    let lib = library();
    let bc = &c.building_criteria;
    let mut out = BuildingCriteriaSheet::default();
    for (group, title) in &lib.groups {
        let mut lines = Vec::new();
        let mut notes = Vec::new();
        for def in lib.in_group(group) {
            let key = format!("building/{}", def.id);
            match &def.answer {
                Answer::Pick => {
                    let system = c.seismic_system();
                    let pick = if def.id == ids::SEISMIC_SYSTEM { Some(system.as_str()) } else { bc.pick(lib, &def.id) };
                    let Some(pick) = pick else { continue };
                    let label = def.label_of(pick);
                    let source = if bc.picks.contains_key(&def.id) || def.id == ids::SEISMIC_SYSTEM { "entered" } else { "default" };
                    let cite = def.cite_of(pick).and_then(|r| r.cite(frame));
                    lines.push(SheetLine::text(&key, &def.name, label, source).cite(cite));
                }
                Answer::Count | Answer::Number { .. } => {
                    let unit = match &def.answer {
                        Answer::Number { unit } => unit.as_str(),
                        _ => "",
                    };
                    let (value, source) = match bc.number(&def.id) {
                        Some(v) => (Some(v), "entered".to_string()),
                        None if def.id == ids::STORIES => {
                            (c.stories_drawn().map(f64::from), "counted on Building sizes".to_string())
                        }
                        None => (None, String::new()),
                    };
                    let Some(v) = value else { continue };
                    let mut line = SheetLine::num(&key, "", &def.name, v, unit, source)
                        .cite(def.cite.as_ref().and_then(|r| r.cite(frame)));
                    if let Some(concept) = &def.concept {
                        line = line.value_of(concept);
                    }
                    lines.push(line);
                }
            }
        }
        if group == "building" {
            lines.push(SheetLine::text(
                "building/risk_category",
                "Risk Category",
                c.site.risk_category.id(),
                "entered",
            )
            .cite(frame.cite("IBC", "1604.5")));
            if let (Some(n), Some(d)) = (bc.number(ids::STORIES), c.stories_drawn())
                && n.round() as u32 != d
            {
                notes.push(format!(
                    "{} stories entered; Building sizes has {d}. The entered number is used.",
                    fmt(n)
                ));
            }
        }
        if group == "diaphragms" {
            notes.extend(diaphragm_notes(c));
        }
        if group == "lateral" {
            frame.at(title);
            system_lines(c, frame, &mut lines, &mut notes, &mut out.problems);
        }
        if lines.is_empty() {
            continue;
        }
        out.pods.push(SheetPod { id: group.clone(), title: title.clone(), lines, notes });
    }
    out.pods.push(crate::sheet::materials_pod(c));
    out.pods.push(geometry_pod(c));
    out
}

fn diaphragm_notes(c: &DesignCriteria) -> Vec<String> {
    let lib = library();
    let bc = &c.building_criteria;
    let mut notes = Vec::new();
    let roof = bc.pick(lib, ids::ROOF_DIAPHRAGM).unwrap_or_default();
    let floor = bc.pick(lib, ids::FLOOR_DIAPHRAGM).unwrap_or_default();
    let multi = c.stories() > 1;
    let any = |id: &str| roof == id || (multi && floor == id);
    if any(ids::FLEXIBLE) {
        notes.push("Flexible: story shear goes to each wall line by tributary area; accidental torsion (12.8.4.2) is not required for it.".into());
    }
    if any("rigid") {
        notes.push("Rigid: story shear goes to walls by stiffness, with inherent and 5% accidental torsion (12.8.4.2).".into());
    }
    if any("semi_rigid") {
        notes.push("Semi-rigid: model the diaphragm's stiffness, or design for the envelope of flexible and rigid.".into());
    }
    if c.diaphragms_flexible() {
        notes.push("Every diaphragm is flexible, so Table 12.2-1 footnote g applies: Ω0 of 2-1/2 or more is reduced by 1/2.".into());
    }
    notes
}

fn system_lines(
    c: &DesignCriteria,
    frame: &Frame,
    lines: &mut Vec<SheetLine>,
    notes: &mut Vec<String>,
    problems: &mut Vec<String>,
) {
    let system = c.seismic_system();
    let Some(f) = system_factors(c, frame, &system) else {
        problems.push(format!("{} {TABLE} has no row {system}.", frame.edition_id(F)));
        return;
    };
    let cite = Some(f.cite.clone());
    // Each factor's own step: the row it was read from.
    let row = format!("row {system}");
    let read = |symbol: &str, v: f64| crate::work::hand(frame, TABLE, symbol, &format!("{symbol} ← {TABLE}"), row.clone(), v);
    read("R", f.r);
    match (f.omega0, f.omega0_used) {
        (Some(tab), Some(used)) if used < tab => {
            crate::work::hand(frame, TABLE, "Ω0", "Ω0 = Ω0,table − 1/2", format!("Ω0 = {} − 0.5", fmt(tab)), used);
        }
        (_, Some(used)) => read("Ω0", used),
        _ => {}
    }
    if let Some(cd) = f.cd {
        read("Cd", cd);
    }
    // These keys are the values calculators already link to; this sheet
    // publishes them now, the seismic sheet only shows them.
    lines.push(SheetLine::num("seismic_building/r", "R", "Response modification coefficient", f.r, "", TABLE).cite(cite.clone()).value_of("seismic.r"));
    if let (Some(tab), Some(used)) = (f.omega0, f.omega0_used) {
        let source = if used < tab { format!("{TABLE}, {} less 1/2 (footnote g)", fmt(tab)) } else { TABLE.to_string() };
        lines.push(SheetLine::num("seismic_building/omega0", "Ω0", "Overstrength factor", used, "", source).cite(cite.clone()).value_of("seismic.omega0"));
    }
    if let Some(cd) = f.cd {
        lines.push(SheetLine::num("seismic_building/cd", "Cd", "Deflection amplification factor", cd, "", TABLE).cite(cite.clone()).value_of("seismic.cd"));
    }
    let sdc = c.motion().values.map(|s| s.sdc).unwrap_or_default();
    let hn = structural_height(c);
    match f.height_limit_ft {
        None if sdc.is_empty() => notes.push("Look up the seismic values on Site criteria to check the system's height limit.".into()),
        None => lines.push(SheetLine::text("building/height_limit", &format!("Height limit, SDC {sdc}"), "none", TABLE).cite(cite.clone())),
        Some(None) => lines.push(SheetLine::text("building/height_limit", &format!("Height limit, SDC {sdc}"), "not limited", TABLE).cite(cite.clone())),
        Some(Some(limit)) if limit <= 0.0 => {
            lines.push(SheetLine::text("building/height_limit", &format!("Height limit, SDC {sdc}"), "not permitted", TABLE).cite(cite.clone()));
            problems.push(format!("{} is not permitted in Seismic Design Category {sdc} ({TABLE}).", library().criterion(ids::SEISMIC_SYSTEM).map_or(system.clone(), |d| d.label_of(&system))));
        }
        Some(Some(limit)) => {
            lines.push(SheetLine::num("building/height_limit", "", &format!("Height limit, SDC {sdc}"), limit, "ft", TABLE).cite(cite.clone()).value_of("seismic.height_limit"));
            if let Some(h) = hn {
                lines.push(SheetLine::text(
                    "building/height_check",
                    "Structural height within the limit",
                    if h <= limit + 1e-9 { format!("yes, hn {} ft ≤ {} ft", fmt(h), fmt(limit)) } else { format!("no, hn {} ft > {} ft", fmt(h), fmt(limit)) },
                    "hn from Building sizes",
                ));
                if h > limit + 1e-9 {
                    problems.push(format!("Structural height {} ft is over the {} ft limit for this system in SDC {sdc} ({TABLE}; 12.2.5.4 may allow more for some steel and concrete systems).", fmt(h), fmt(limit)));
                }
            }
        }
    }
    if f.cite.verify {
        notes.push(format!("{} {TABLE} row {system} is flagged to check against the printed code.", f.cite.edition));
    }
}

/// hn: the highest eave of the building on Building sizes.
fn structural_height(c: &DesignCriteria) -> Option<f64> {
    c.building
        .blocks
        .iter()
        .map(|b| b.eave_ft)
        .fold(None, |m: Option<f64>, h| Some(m.map_or(h, |m| m.max(h))))
}

fn geometry_pod(c: &DesignCriteria) -> SheetPod {
    let mut lines = Vec::new();
    let mut notes = Vec::new();
    if c.building.blocks.is_empty() {
        notes.push("No building yet. Type it on Building sizes; the sheets read it from there.".into());
    } else {
        lines.push(SheetLine::text("building/blocks", "Blocks", c.building.blocks.len().to_string(), "Building sizes"));
        if let Some(h) = structural_height(c) {
            lines.push(SheetLine::num("building/hn", "hn", "Structural height (highest eave)", h, "ft", "Building sizes"));
        }
        if let Some(s) = c.stories_drawn() {
            lines.push(SheetLine::text("building/stories_drawn", "Stories drawn", s.to_string(), "Building sizes"));
        }
        let (x0, x1, y0, y1) = c.building.blocks.iter().fold(
            (f64::MAX, f64::MIN, f64::MAX, f64::MIN),
            |(a, b, cc, d), k| (a.min(k.x), b.max(k.x + k.length), cc.min(k.y), d.max(k.y + k.width)),
        );
        lines.push(SheetLine::text(
            "building/footprint",
            "Plan extent",
            format!("{} ft × {} ft", fmt(x1 - x0), fmt(y1 - y0)),
            "Building sizes",
        ));
    }
    SheetPod { id: "geometry".into(), title: "Geometry (from Building sizes)".into(), lines, notes }
}

/// The sheet in the project's adopted frame over the shipped library.
pub fn evaluate_building_criteria(c: &DesignCriteria) -> Result<BuildingCriteriaSheet, CalcError> {
    Ok(building_criteria(c, &c.frame()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Block;
    use crate::site::SeismicSnapshot;

    fn sdc(letter: &str) -> SeismicSnapshot {
        SeismicSnapshot {
            ss: 1.5, s1: 0.6, sds: 1.0, sd1: 0.6, sms: 1.5, sm1: 0.9,
            sdc: letter.into(), pgam: 0.6, tl: 8.0, ts: 0.6, t0: 0.12,
            request_url: String::new(), response_date: String::new(), typed: None,
        }
    }

    fn line<'a>(s: &'a BuildingCriteriaSheet, key: &str) -> Option<&'a SheetLine> {
        s.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key)
    }

    #[test]
    fn wood_shear_walls_with_flexible_diaphragms_get_footnote_g() {
        let mut c = DesignCriteria::default();
        c.seismic = Some(sdc("D"));
        let s = evaluate_building_criteria(&c).unwrap();
        assert_eq!(line(&s, "seismic_building/r").unwrap().value, Some(6.5));
        assert_eq!(line(&s, "seismic_building/omega0").unwrap().value, Some(2.5), "3 less 1/2");
        assert_eq!(line(&s, "building/height_limit").unwrap().value, Some(65.0));

        c.building_criteria.picks.insert(ids::ROOF_DIAPHRAGM.into(), "rigid".into());
        let s = evaluate_building_criteria(&c).unwrap();
        assert_eq!(line(&s, "seismic_building/omega0").unwrap().value, Some(3.0), "rigid: as tabulated");
    }

    #[test]
    fn material_strengths_are_on_this_sheet_and_not_on_the_site_sheet() {
        let mut c = DesignCriteria::default();
        c.materials.concrete_fc_psi = 3000.0;
        let s = evaluate_building_criteria(&c).unwrap();
        // The keys other sheets link to stay as they were.
        assert_eq!(line(&s, "material/fc").unwrap().value, Some(3000.0));
        assert_eq!(line(&s, "material/fy").unwrap().value, Some(60_000.0));
        let site = crate::evaluate_site_sheet(&c).unwrap();
        assert!(site.line("material/fc").is_none() && site.line("material/fy").is_none());
        assert!(site.line("material/q_allow").is_some(), "bearing belongs to the ground");
    }

    #[test]
    fn a_system_not_permitted_in_the_sdc_is_a_problem() {
        let mut c = DesignCriteria::default();
        c.seismic = Some(sdc("D"));
        c.building_criteria.picks.insert(ids::SEISMIC_SYSTEM.into(), "A.2_ordinary_rc_shear_wall".into());
        let s = evaluate_building_criteria(&c).unwrap();
        assert_eq!(line(&s, "building/height_limit").unwrap().text.as_deref(), Some("not permitted"));
        assert!(s.problems.iter().any(|p| p.contains("not permitted")), "{:?}", s.problems);
        c.seismic = Some(sdc("B"));
        let s = evaluate_building_criteria(&c).unwrap();
        assert_eq!(line(&s, "building/height_limit").unwrap().text.as_deref(), Some("not limited"));
        assert!(s.problems.is_empty());
    }

    #[test]
    fn a_building_over_the_height_limit_is_a_problem() {
        let mut c = DesignCriteria::default();
        c.seismic = Some(sdc("D"));
        let mut b = Block::new("b1", "Main");
        b.eave_ft = 70.0;
        c.building.blocks.push(b);
        let s = evaluate_building_criteria(&c).unwrap();
        assert!(s.problems.iter().any(|p| p.contains("over the 65 ft")), "{:?}", s.problems);
    }

    #[test]
    fn stories_come_from_drafting_unless_entered() {
        let mut c = DesignCriteria::default();
        let mut b = Block::new("b1", "Main");
        b.stories = 2;
        c.building.blocks.push(b);
        assert_eq!(c.stories(), 2);
        let s = evaluate_building_criteria(&c).unwrap();
        let l = line(&s, "building/stories").unwrap();
        assert_eq!((l.value, l.source.as_str(), l.concept.as_deref()), (Some(2.0), "counted on Building sizes", Some("building.stories")));
        c.building_criteria.numbers.insert(ids::STORIES.into(), 3.0);
        assert_eq!(c.stories(), 3);
        // Two stories with flexible roof but rigid floors: footnote g is off.
        c.building_criteria.picks.insert(ids::FLOOR_DIAPHRAGM.into(), "rigid".into());
        assert!(!c.diaphragms_flexible());
    }

    #[test]
    fn an_older_seismic_sheet_system_is_used_until_a_pick_is_made() {
        let mut c = DesignCriteria::default();
        c.seismic_building.system = "B.22_light_frame_wood_wsp".into();
        assert_eq!(c.seismic_system(), "B.22_light_frame_wood_wsp");
        c.building_criteria.picks.insert(ids::SEISMIC_SYSTEM.into(), "A.15_light_frame_wood_wsp".into());
        assert_eq!(c.seismic_system(), "A.15_light_frame_wood_wsp");
    }
}
