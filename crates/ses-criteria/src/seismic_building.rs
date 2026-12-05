//! Seismic forces on the building (ASCE 7 Ch. 12): the equivalent lateral
//! force procedure (12.8) and, where the building qualifies, the
//! simplified alternative (12.14). The building's weight comes from the
//! blocks (Building geometry) and the surfaces' dead loads (Building
//! loads); every coefficient and equation from the adopted edition in the
//! code library.

use serde::{Deserialize, Serialize};
use ses_calc::sketch::{Item, Sketch, View};

use crate::frame::Frame;
use crate::geometry::{Axis, Block};
use crate::sheet::{SheetLine, SheetPod};
use crate::site::{DesignCriteria, RiskCategory, SiteClass, SurfaceKind};

const F: &str = "ASCE 7";

/// What the engineer chooses for the building's seismic design.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeismicBuildingCriteria {
    /// Row of Table 12.2-1 (`A.15_light_frame_wood_wsp`).
    pub system: String,
    /// Row of Table 12.8-2 (`all_other`).
    pub period_structure: String,
    /// Redundancy factor; `None` takes 1.0 in SDC A to C and 1.3 above.
    #[serde(default)]
    pub rho: Option<f64>,
    /// Design with 12.14 where the building qualifies.
    #[serde(default)]
    pub use_simplified: bool,
    /// Surfaces giving floor and wall dead loads; `None` takes the first
    /// floor and the first wall surface.
    #[serde(default)]
    pub floor_surface: Option<String>,
    #[serde(default)]
    pub wall_surface: Option<String>,
}

impl Default for SeismicBuildingCriteria {
    fn default() -> Self {
        Self {
            system: "A.15_light_frame_wood_wsp".into(),
            period_structure: "all_other".into(),
            rho: None,
            use_simplified: false,
            floor_surface: None,
            wall_surface: None,
        }
    }
}

/// One level of the building: elevation and seismic weight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Level {
    pub elevation_ft: f64,
    pub weight_kips: f64,
    /// Force at the level in the design procedure, kips.
    pub force_kips: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SeismicBuildingSheet {
    pub pods: Vec<SheetPod>,
    pub views: Vec<View>,
    pub levels: Vec<Level>,
    /// Design base shear, kips (12.14 when chosen and allowed, else 12.8).
    pub base_shear_kips: Option<f64>,
    pub procedure: String,
    pub notes: Vec<String>,
}

fn fmt(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 { format!("{v:.0}") } else if v.abs() >= 10.0 { format!("{v:.1}") } else { format!("{v:.3}") }
}

fn surface_dead(c: &DesignCriteria, id: Option<&str>, kind: SurfaceKind) -> Option<(String, f64)> {
    let s = match id {
        Some(id) => c.surfaces.iter().find(|s| s.id == id),
        None => c.surfaces.iter().find(|s| s.kind == kind),
    }?;
    Some((s.name.clone(), s.dead_psf))
}

/// Levels of the building, merged across blocks by elevation, with their
/// weight in lb. Each block's stories split its eave height evenly; walls
/// are split half to the level above and half below.
fn levels(c: &DesignCriteria, roof_snow_psf: f64, notes: &mut Vec<String>) -> Vec<(f64, f64)> {
    let sb = &c.seismic_building;
    let floor = surface_dead(c, sb.floor_surface.as_deref(), SurfaceKind::Floor);
    let wall = surface_dead(c, sb.wall_surface.as_deref(), SurfaceKind::Wall);
    if floor.is_none() && c.building.blocks.iter().any(|b| b.stories > 1) {
        notes.push("No floor surface on Building loads: floors weigh nothing here.".into());
    }
    if wall.is_none() {
        notes.push("No wall surface on Building loads: walls weigh nothing here.".into());
    }
    let wall_psf = wall.map_or(0.0, |w| w.1);
    let floor_psf = floor.map_or(0.0, |f| f.1);
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut add = |elev: f64, w: f64| match out.iter_mut().find(|l| (l.0 - elev).abs() < 0.01) {
        Some(l) => l.1 += w,
        None => out.push((elev, w)),
    };
    for b in &c.building.blocks {
        let n = b.stories.max(1);
        let hs = b.eave_ft / n as f64;
        let area = b.length * b.width;
        // A porch roof has no walls of its own (its posts weigh little).
        let perim = if b.porch { 0.0 } else { 2.0 * (b.length + b.width) };
        let roof_psf = surface_dead(c, b.roof_surface.as_deref(), SurfaceKind::Roof).map_or(0.0, |r| r.1);
        for i in 1..=n {
            let elev = hs * i as f64;
            let w = if i == n {
                (roof_psf + roof_snow_psf) * area + wall_psf * perim * (hs / 2.0 + b.parapet_ft.max(0.0))
            } else {
                floor_psf * area + wall_psf * perim * hs
            };
            add(elev, w);
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The SDC letter's ρ default: 1.0 in A, B and C (12.3.4.1), else 1.3.
fn rho_default(sdc: &str) -> f64 {
    if matches!(sdc.trim(), "A" | "B" | "C" | "") { 1.0 } else { 1.3 }
}

fn simplified_limits(c: &DesignCriteria, stories: u32) -> Vec<String> {
    let mut why = Vec::new();
    if !matches!(c.site.risk_category, RiskCategory::I | RiskCategory::II) {
        why.push(format!("Risk Category {} (I or II only)", c.site.risk_category.id()));
    }
    if matches!(c.site.site_class, SiteClass::DE | SiteClass::E | SiteClass::F) {
        why.push(format!("Site Class {} (not E or F)", c.site.site_class.id()));
    }
    if stories > 3 {
        why.push(format!("{stories} stories (three at most)"));
    }
    let s = &c.seismic_building.system;
    if !(s.starts_with("A.") || s.starts_with("B.")) {
        why.push("system is not a bearing wall or building frame system".into());
    }
    why
}

/// The seismic building sheet in `frame`.
pub fn seismic_building(c: &DesignCriteria, frame: &Frame) -> SeismicBuildingSheet {
    let mut notes = Vec::new();
    let mut out = SeismicBuildingSheet::default();
    if c.building.blocks.is_empty() {
        notes.push("Enter the building on Building geometry to get seismic weights and forces.".into());
        out.notes = notes;
        return out;
    }
    let Some(sp) = c.seismic.as_ref() else {
        notes.push("Look up the seismic values on Site criteria first.".into());
        out.notes = notes;
        return out;
    };
    let sb = &c.seismic_building;
    let rc = c.site.risk_category.id();
    let cite = |loc: &str| frame.cite(F, loc);
    let ie = frame.lookup(F, "Ie", &[rc]).map_or(c.site.risk_category.seismic_importance(), |x| x.value);
    let sys = |o: &str| frame.lookup_at(F, "Table 12.2-1", o, &[sb.system.as_str()]).ok();
    let (Some(r), om, cd) = (sys("Rsys"), sys("Omega0"), sys("Cd")) else {
        notes.push(format!("{} has no row {} in Table 12.2-1.", frame.edition_id(F), sb.system));
        out.notes = notes;
        return out;
    };
    let rho = sb.rho.unwrap_or_else(|| rho_default(&sp.sdc));
    let mut sys_lines = vec![
        SheetLine::text("seismic_building/system", "Seismic force-resisting system", sb.system.replace('_', " "), "entered").cite(Some(r.cite.clone())),
        SheetLine::num("seismic_building/r", "R", "Response modification coefficient", r.value, "", "Table 12.2-1").cite(Some(r.cite.clone())).value_of("seismic.r"),
    ];
    if let Some(om) = &om {
        sys_lines.push(SheetLine::num("seismic_building/omega0", "Ω0", "Overstrength factor", om.value, "", "Table 12.2-1").cite(Some(om.cite.clone())).value_of("seismic.omega0"));
    }
    if let Some(cd) = &cd {
        sys_lines.push(SheetLine::num("seismic_building/cd", "Cd", "Deflection amplification factor", cd.value, "", "Table 12.2-1").cite(Some(cd.cite.clone())).value_of("seismic.cd"));
    }
    sys_lines.push(SheetLine::num("seismic_building/ie", "Ie", "Importance factor", ie, "", format!("Risk Category {rc}")));
    sys_lines.push(
        SheetLine::num("seismic_building/rho", "ρ", "Redundancy factor", rho, "", if sb.rho.is_some() { "entered".to_string() } else { format!("SDC {}", sp.sdc) })
            .cite(cite("12.3.4"))
            .value_of("seismic.rho"),
    );
    out.pods.push(SheetPod { id: "system".into(), title: "System".into(), lines: sys_lines, notes: vec![] });

    // Weight.
    let pf = crate::sheet::flat_roof(c, frame).governing;
    let pws = frame.eval(F, "pws", &[("pf", pf)]).ok();
    let snow_psf = pws.as_ref().map_or(0.0, |p| p.value);
    let lv = levels(c, snow_psf, &mut notes);
    let w_lb: f64 = lv.iter().map(|l| l.1).sum();
    let w = w_lb / 1000.0;
    let mut wl = Vec::new();
    if let Some(p) = &pws {
        wl.push(SheetLine::num("seismic_building/snow", "", "Roof snow in W", p.value, "psf", format!("pf {} psf", fmt(pf))).cite(Some(p.cite.clone())));
    }
    for (i, (e, wx)) in lv.iter().enumerate() {
        wl.push(SheetLine::num(&format!("seismic_building/level/{}/w", i + 1), "wx", &format!("Level {} at {} ft", i + 1, fmt(*e)), wx / 1000.0, "kips", "roof or floor, walls, snow").cite(cite("12.7.2")));
    }
    wl.push(SheetLine::num("seismic_building/w", "W", "Effective seismic weight", w, "kips", "sum of levels").cite(cite("12.7.2")).value_of("seismic.weight"));
    out.pods.push(SheetPod {
        id: "weight".into(),
        title: "Seismic weight".into(),
        lines: wl,
        notes: vec!["Each block's stories split its eave height evenly; half of each story's walls go to the level above and half below. Walls shared by two blocks count twice.".into()],
    });

    // 12.8 ELF.
    let hn = lv.last().map_or(0.0, |l| l.0);
    let ps = |o: &str| frame.lookup_at(F, "Table 12.8-2", o, &[sb.period_structure.as_str()]).map(|x| x.value).unwrap_or(if o == "Ctp" { 0.02 } else { 0.75 });
    let t = frame.eval_at(F, "Eq. 12.8-7", &[("Ctp", ps("Ctp")), ("x", ps("x")), ("hn", hn)]).ok();
    let tv = t.as_ref().map_or(0.0, |t| t.value);
    let vars = [("SDS", sp.sds), ("SD1", sp.sd1), ("S1", sp.s1), ("TL", sp.tl), ("T", tv.max(1e-6)), ("Rsys", r.value), ("Ie", ie)];
    let ev = |loc: &str| frame.eval_at(F, loc, &vars).ok();
    let mut cs = ev("Eq. 12.8-2");
    let mut cs_from = "SDS / (R/Ie)".to_string();
    let upper = if tv <= sp.tl { ev("Eq. 12.8-3") } else { ev("Eq. 12.8-4") };
    if let (Some(c0), Some(u)) = (&cs, &upper) {
        if u.value < c0.value {
            cs = Some(u.clone());
            cs_from = "upper limit, SD1 / (T R/Ie)".into();
        }
    }
    let mut lower = ev("Eq. 12.8-5");
    if sp.s1 >= 0.6 {
        if let (Some(l), Some(l6)) = (&lower, ev("Eq. 12.8-6")) {
            if l6.value > l.value {
                lower = Some(l6);
            }
        }
    }
    if let (Some(c0), Some(l)) = (&cs, &lower) {
        if l.value > c0.value {
            cs = Some(l.clone());
            cs_from = "lower limit".into();
        }
    }
    let k = frame.eval(F, "k", &[("T", tv)]).ok();
    let kv = k.as_ref().map_or(1.0, |k| k.value);
    let v_elf = cs.as_ref().and_then(|c0| frame.eval_at(F, "Eq. 12.8-1", &[("CsE", c0.value), ("W", w)]).ok());
    let sum_whk: f64 = lv.iter().map(|(e, wx)| wx * e.powf(kv)).sum();
    let fx_elf: Vec<f64> = lv
        .iter()
        .map(|(e, wx)| match (&v_elf, sum_whk > 0.0) {
            (Some(v), true) => v.value * wx * e.powf(kv) / sum_whk,
            _ => 0.0,
        })
        .collect();
    let mut el = vec![SheetLine::num("seismic_building/hn", "hn", "Structural height", hn, "ft", "highest level").value_of("seismic.hn")];
    if let Some(t) = &t {
        el.push(SheetLine::num("seismic_building/t", "Ta", "Approximate period", t.value, "s", format!("Ct hn^x, {}", sb.period_structure.replace('_', " "))).cite(Some(t.cite.clone())).value_of("seismic.t"));
    }
    if let Some(c0) = &cs {
        el.push(SheetLine::num("seismic_building/cs", "Cs", "Seismic response coefficient", c0.value, "", cs_from).cite(Some(c0.cite.clone())).value_of("seismic.cs"));
    }
    if let Some(v) = &v_elf {
        el.push(SheetLine::num("seismic_building/v_elf", "V", "Base shear, ELF", v.value, "kips", "Cs W").cite(Some(v.cite.clone())));
    }
    if let Some(k) = &k {
        el.push(SheetLine::num("seismic_building/k", "k", "Distribution exponent", k.value, "", "from T").cite(Some(k.cite.clone())));
    }
    for (i, f) in fx_elf.iter().enumerate() {
        el.push(SheetLine::num(&format!("seismic_building/level/{}/fx_elf", i + 1), "Fx", &format!("Level {} force, ELF", i + 1), *f, "kips", "Cvx V").cite(cite("12.8.3")));
    }
    out.pods.push(SheetPod {
        id: "elf".into(),
        title: "Equivalent lateral force (12.8)".into(),
        lines: el,
        notes: vec!["Period T is the approximate Ta (Cu Ta not used, which is conservative).".into()],
    });

    // 12.14 simplified.
    let stories = c.building.blocks.iter().map(|b| b.stories).max().unwrap_or(1);
    let why_not = simplified_limits(c, stories);
    let f12 = frame.lookup_at(F, "12.14.8.1", "F12", &[&stories.min(3).to_string()]).ok();
    let v_simple = f12.as_ref().and_then(|f| frame.eval_at(F, "12.14.8.1", &[("F12", f.value), ("SDS", sp.sds), ("W", w), ("Rsys", r.value)]).ok());
    let fx_simple: Vec<f64> = lv.iter().map(|(_, wx)| v_simple.as_ref().map_or(0.0, |v| if w_lb > 0.0 { v.value * wx / w_lb } else { 0.0 })).collect();
    let mut sl = vec![SheetLine::text(
        "seismic_building/simplified_ok",
        "Simplified method allowed",
        if why_not.is_empty() { "yes, on the checked limits".to_string() } else { format!("no: {}", why_not.join("; ")) },
        "Risk Category, Site Class, stories, system",
    )
    .cite(cite("12.14.1.1"))];
    if let Some(f) = &f12 {
        sl.push(SheetLine::num("seismic_building/f", "F", "Story factor", f.value, "", format!("{stories} stories")).cite(Some(f.cite.clone())));
    }
    if let Some(v) = &v_simple {
        sl.push(SheetLine::num("seismic_building/v_simple", "V", "Base shear, simplified", v.value, "kips", "F SDS W / R").cite(Some(v.cite.clone())));
        for (i, f) in fx_simple.iter().enumerate() {
            sl.push(SheetLine::num(&format!("seismic_building/level/{}/fx_simple", i + 1), "Fx", &format!("Level {} force, simplified", i + 1), *f, "kips", "wx / W V").cite(cite("12.14.8.2")));
        }
    }
    out.pods.push(SheetPod {
        id: "simplified".into(),
        title: "Simplified alternative (12.14)".into(),
        lines: sl,
        notes: vec![
            "Also confirm the 12.14.1.1 limits this sheet cannot see: regularity, diaphragms, lines of resistance, and system height.".into(),
            "SDS is the site value; 12.14.8.1 lets SS be taken as at most 1.5, which this sheet does not apply (conservative).".into(),
        ],
    });

    // Design values.
    let simple = sb.use_simplified && why_not.is_empty() && v_simple.is_some();
    let (v, fx, procedure) = if simple {
        (v_simple.clone(), fx_simple, "Simplified alternative (12.14)")
    } else {
        (v_elf.clone(), fx_elf, "Equivalent lateral force (12.8)")
    };
    if sb.use_simplified && !simple {
        notes.push("Simplified method chosen but not allowed here: the design uses ELF.".into());
    }
    let mut dl = vec![SheetLine::text("seismic_building/procedure", "Procedure", procedure, if sb.use_simplified { "entered" } else { "default" })];
    if let Some(v) = &v {
        dl.push(SheetLine::num("seismic_building/v", "V", "Design base shear", v.value, "kips", procedure).cite(Some(v.cite.clone())).value_of("seismic.base_shear"));
        dl.push(SheetLine::num("seismic_building/v_asd", "0.7 V", "Base shear for ASD", 0.7 * v.value, "kips", "0.7E").cite(cite("2.4.5")));
    }
    for (i, f) in fx.iter().enumerate() {
        dl.push(SheetLine::num(&format!("seismic_building/level/{}/fx", i + 1), "Fx", &format!("Level {} at {} ft", i + 1, fmt(lv[i].0)), *f, "kips", "design").value_of("seismic.fx"));
    }
    dl.push(SheetLine::num("seismic_building/ev", "Ev", "Vertical seismic, per unit dead", 0.2 * sp.sds, "× D", "0.2 SDS").cite(frame.cite(F, "Eq. 12.4-4a")));
    out.pods.insert(0, SheetPod { id: "design".into(), title: "Design forces".into(), lines: dl, notes: vec![] });

    out.levels = lv.iter().zip(fx.iter()).map(|((e, w), f)| Level { elevation_ft: *e, weight_kips: w / 1000.0, force_kips: *f }).collect();
    out.base_shear_kips = v.as_ref().map(|v| v.value);
    out.procedure = procedure.into();
    out.views.push(force_view(c, &out.levels, out.base_shear_kips));
    out.notes = notes;
    out
}

/// The seismic building sheet in the project's adopted frame.
pub fn evaluate_seismic_building(c: &DesignCriteria) -> Result<SeismicBuildingSheet, ses_check::CalcError> {
    Ok(seismic_building(c, &c.frame()))
}

/// The south elevation with the level forces and the base shear.
fn force_view(c: &DesignCriteria, levels: &[Level], v: Option<f64>) -> View {
    let base = crate::geometry::elevation_view(&c.building, Axis::X);
    let mut items = base.sketch.items;
    let x0 = c.building.blocks.iter().map(|b: &Block| b.x).fold(f64::MAX, f64::min);
    let x0 = if x0.is_finite() { x0 } else { 0.0 };
    for (i, l) in levels.iter().enumerate() {
        items.push(Item::Arrow {
            id: format!("fx-{}", i + 1),
            at: [x0, l.elevation_ft],
            dir: [1.0, 0.0],
            text: format!("F{} = {} k", i + 1, fmt(l.force_kips)),
            input: None,
        });
    }
    if let Some(v) = v {
        items.push(Item::Arrow { id: "v".into(), at: [x0 - 2.0, 0.0], dir: [-1.0, 0.0], text: format!("V = {} k", fmt(v)), input: None });
    }
    View {
        id: "seismic-forces".into(),
        title: "Seismic forces, south elevation".into(),
        sketch: Sketch { items, warnings: vec!["Forces act in either direction; shown one way.".into()] },
    }
}

/// A cited value of the sheet, for tests and callers.
pub fn line<'a>(s: &'a SeismicBuildingSheet, key: &str) -> Option<&'a SheetLine> {
    s.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Adoption;
    use crate::geometry::{BuildingGeometry, RoofForm};
    use crate::site::{BuildingSurface, LiveLoadOccupancy, SeismicSnapshot};

    fn surface(id: &str, kind: SurfaceKind, dead: f64) -> BuildingSurface {
        BuildingSurface { id: id.into(), name: id.into(), kind, dead_psf: dead, occupancy: LiveLoadOccupancy::NoLive, live_override_psf: None, serves: None, loads: Some(vec![]) }
    }

    fn two_story(adoption: Adoption) -> DesignCriteria {
        let mut c = DesignCriteria::default();
        c.adoption = adoption;
        c.seismic = Some(SeismicSnapshot { ss: 1.5, s1: 0.6, sds: 1.0, sd1: 0.6, sms: 1.5, sm1: 0.9, sdc: "D".into(), pgam: 0.6, tl: 8.0, ts: 0.6, t0: 0.12, request_url: String::new(), response_date: String::new() });
        c.surfaces = vec![surface("roof", SurfaceKind::Roof, 15.0), surface("floor", SurfaceKind::Floor, 12.0), surface("wall", SurfaceKind::Wall, 10.0)];
        c.building = BuildingGeometry {
            blocks: vec![Block { length: 40.0, width: 30.0, eave_ft: 20.0, stories: 2, roof: RoofForm::Flat, pitch: 0.0, ..Block::new("b1", "Main") }],
            ..Default::default()
        };
        c
    }

    #[test]
    fn a_two_story_light_frame_building_by_elf_and_simplified() {
        let c = two_story(Adoption::Ibc2024);
        let s = seismic_building(&c, &c.frame());
        // Roof: 15 x 1200 + 10 x 140 x 5 = 25,000 lb; floor: 12 x 1200 + 10 x 140 x 10 = 28,400 lb.
        assert_eq!(s.levels.len(), 2);
        assert!((s.levels[1].weight_kips - 25.0).abs() < 1e-9);
        assert!((s.levels[0].weight_kips - 28.4).abs() < 1e-9);
        let w = 53.4;
        // Ta = 0.02 x 20^0.75 = 0.189 s; Cs = 1.0 / 6.5 governs.
        let cs = line(&s, "seismic_building/cs").unwrap().value.unwrap();
        assert!((cs - 1.0 / 6.5).abs() < 1e-9);
        let v = line(&s, "seismic_building/v").unwrap().value.unwrap();
        assert!((v - w / 6.5).abs() < 1e-9);
        // k = 1: Fx in proportion to wx hx.
        let f2 = s.levels[1].force_kips;
        assert!((f2 - v * 25.0 * 20.0 / (25.0 * 20.0 + 28.4 * 10.0)).abs() < 1e-9);
        // 12.14: V = 1.1 SDS W / R.
        let vs = line(&s, "seismic_building/v_simple").unwrap().value.unwrap();
        assert!((vs - 1.1 * w / 6.5).abs() < 1e-9);
        assert_eq!(s.procedure, "Equivalent lateral force (12.8)");
        assert!(s.views[0].sketch.items.iter().any(|i| i.id() == Some("v")));
    }

    #[test]
    fn choosing_simplified_uses_it_only_where_allowed() {
        let mut c = two_story(Adoption::Ibc2024);
        c.seismic_building.use_simplified = true;
        let s = seismic_building(&c, &c.frame());
        assert_eq!(s.procedure, "Simplified alternative (12.14)");
        assert!((s.levels[1].force_kips - s.base_shear_kips.unwrap() * 25.0 / 53.4).abs() < 1e-9);
        c.site.risk_category = RiskCategory::III;
        let s = seismic_building(&c, &c.frame());
        assert_eq!(s.procedure, "Equivalent lateral force (12.8)");
        assert!(s.notes.iter().any(|n| n.contains("not allowed")));
    }

    #[test]
    fn snow_joins_the_weight_by_edition() {
        let mut c = two_story(Adoption::Ibc2021);
        c.snow.ground_snow_psf = 60.0; // pf = 42 psf
        let s = seismic_building(&c, &c.frame());
        assert!((line(&s, "seismic_building/snow").unwrap().value.unwrap() - 0.2 * 42.0).abs() < 1e-9);
        c.adoption = Adoption::Ibc2024;
        let s = seismic_building(&c, &c.frame());
        assert_eq!(line(&s, "seismic_building/snow").unwrap().value, Some(0.0), "7-22: pf 42 is under 45");
    }
}
