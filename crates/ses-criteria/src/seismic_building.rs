//! Seismic forces on the building (ASCE 7 Ch. 12): the equivalent lateral
//! force procedure (12.8) and, where the building qualifies, the
//! simplified alternative (12.14). The building's weight comes from the
//! blocks (Building geometry) and the surfaces' dead loads (Building
//! loads); every coefficient and equation from the adopted edition in the
//! code library. Weight comes from the systems' projection and from the
//! criteria surface loads. This sheet does not declare a wall or a floor
//! of its own.

use serde::{Deserialize, Serialize};
use ses_calc::sketch::{Item, Sketch, View};

use crate::frame::Frame;
use crate::geometry::{Axis, Block, Side};
use crate::parts::{PartKind, Structure};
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
    /// Extra weight the engineer adds (psf × area at a level).
    #[serde(default)]
    pub components: Vec<WeightComponent>,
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
            components: Vec::new(),
        }
    }
}

/// A weight row the engineer typed: name, psf, area, and the level it sits on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeightComponent {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub psf: Option<f64>,
    #[serde(default)]
    pub area_ft2: Option<f64>,
    /// Level elevation, ft. `None` until chosen.
    #[serde(default)]
    pub elevation_ft: Option<f64>,
}

/// One row of the seismic weight table: psf × area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeightPiece {
    pub id: String,
    pub name: String,
    /// `floor`, `wall`, `roof`, `snow`, `foundation`, `footing`, `beam`, `posts`, or `added`.
    pub kind: String,
    /// Level elevation, ft. `None` is grade (or not a seismic level).
    pub elevation_ft: Option<f64>,
    pub psf: f64,
    pub area_ft2: f64,
    /// True when this row is in the effective seismic weight W.
    pub in_w: bool,
    /// Surface name, "12.7.2", "entered", …
    pub source: String,
    #[serde(default)]
    pub added: bool,
}

impl WeightPiece {
    pub fn weight_lb(&self) -> f64 {
        self.psf * self.area_ft2
    }

    pub fn weight_kips(&self) -> f64 {
        self.weight_lb() / 1000.0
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
    /// Every building part and added component as psf × area.
    #[serde(default)]
    pub pieces: Vec<WeightPiece>,
    /// Design base shear, kips (12.14 when chosen and allowed, else 12.8).
    pub base_shear_kips: Option<f64>,
    pub procedure: String,
    pub notes: Vec<String>,
}

fn fmt(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{v:.0}")
    } else if v.abs() >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    }
}

fn surface_dead(c: &DesignCriteria, id: Option<&str>, kind: SurfaceKind) -> Option<(String, f64)> {
    let s = match id {
        Some(id) => c.surfaces.iter().find(|s| s.id == id),
        None => c.surfaces.iter().find(|s| s.kind == kind),
    }?;
    Some((s.name.clone(), s.dead_psf))
}

fn structure_of(c: &DesignCriteria) -> Structure {
    if c.building.parts.is_empty() {
        Structure::from_blocks(&c.building.blocks)
    } else {
        c.building.parts.clone()
    }
}

fn same_elev(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

fn push_piece(pieces: &mut Vec<WeightPiece>, p: WeightPiece) {
    pieces.push(p);
}

/// Every weight row from the building and the engineer's components.
fn weight_pieces(c: &DesignCriteria, roof_snow_psf: f64, utah: bool, notes: &mut Vec<String>) -> Vec<WeightPiece> {
    let sb = &c.seismic_building;
    let floor = surface_dead(c, sb.floor_surface.as_deref(), SurfaceKind::Floor);
    let wall = surface_dead(c, sb.wall_surface.as_deref(), SurfaceKind::Wall);
    if floor.is_none() && c.building.blocks.iter().any(|b| b.stories > 1) {
        notes.push("No floor surface on Building loads: floors weigh nothing here.".into());
    }
    if wall.is_none() {
        notes.push("No wall surface on Building loads: walls weigh nothing here.".into());
    }
    let (floor_name, floor_psf) = floor.unwrap_or_else(|| ("(no floor surface)".into(), 0.0));
    let (wall_name, wall_psf) = wall.unwrap_or_else(|| ("(no wall surface)".into(), 0.0));

    let mut pieces = Vec::new();
    let structure = structure_of(c);
    let resolved = structure.resolve();

    // Foundations, footings, beams and posts: listed, left out of W.
    for p in &structure.parts {
        let Some(at) = resolved.placed.get(&p.id) else { continue };
        let name = if p.name.is_empty() { p.id.clone() } else { p.name.clone() };
        match &p.kind {
            PartKind::Foundation { .. } => {
                let area = at.rect.length * at.rect.width;
                push_piece(
                    &mut pieces,
                    WeightPiece {
                        id: format!("part/{}", p.id),
                        name,
                        kind: "foundation".into(),
                        elevation_ft: None,
                        psf: 0.0,
                        area_ft2: area,
                        in_w: false,
                        source: "not in W; add a component to include it".into(),
                        added: false,
                    },
                );
            }
            PartKind::Footing { width_ft, .. } => {
                // Footing plan follows the foundation; show width × length of the line.
                let along = at.rect.length.max(at.rect.width);
                let area = along * width_ft;
                push_piece(
                    &mut pieces,
                    WeightPiece {
                        id: format!("part/{}", p.id),
                        name,
                        kind: "footing".into(),
                        elevation_ft: None,
                        psf: 0.0,
                        area_ft2: area,
                        in_w: false,
                        source: "not in W; add a component to include it".into(),
                        added: false,
                    },
                );
            }
            PartKind::Beam { .. } => {
                let along = at.rect.length.max(at.rect.width);
                push_piece(
                    &mut pieces,
                    WeightPiece {
                        id: format!("part/{}", p.id),
                        name,
                        kind: "beam".into(),
                        elevation_ft: None,
                        psf: 0.0,
                        area_ft2: along,
                        in_w: false,
                        source: "not in W; add a component to include it".into(),
                        added: false,
                    },
                );
            }
            PartKind::Posts { .. } => {
                let along = at.rect.length.max(at.rect.width);
                push_piece(
                    &mut pieces,
                    WeightPiece {
                        id: format!("part/{}", p.id),
                        name,
                        kind: "posts".into(),
                        elevation_ft: None,
                        psf: 0.0,
                        area_ft2: along,
                        in_w: false,
                        source: "not in W; add a component to include it".into(),
                        added: false,
                    },
                );
            }
            _ => {}
        }
    }

    // Floors, walls, roofs and snow from the blocks (same arithmetic as before).
    for b in &c.building.blocks {
        let n = b.stories.max(1);
        let hs = b.eave_ft / n as f64;
        let area = b.length * b.width;
        let walls = [
            (Side::South, b.length),
            (Side::East, b.width),
            (Side::North, b.length),
            (Side::West, b.width),
        ];
        let roof = surface_dead(c, b.roof_surface.as_deref(), SurfaceKind::Roof);
        let (roof_name, roof_psf) = roof.unwrap_or_else(|| ("(no roof surface)".into(), 0.0));

        // Grade floor (story 1 on the foundation): listed, not in W.
        push_piece(
            &mut pieces,
            WeightPiece {
                id: format!("block/{}/floor/0", b.id),
                name: format!("{} grade floor", b.name),
                kind: "floor".into(),
                elevation_ft: None,
                psf: floor_psf,
                area_ft2: area,
                in_w: false,
                source: floor_name.clone(),
                added: false,
            },
        );

        for i in 1..=n {
            let elev = hs * i as f64;
            let below = hs * (i - 1) as f64;
            let is_roof = i == n;

            if !is_roof {
                push_piece(
                    &mut pieces,
                    WeightPiece {
                        id: format!("block/{}/floor/{i}", b.id),
                        name: format!("{} floor {i}", b.name),
                        kind: "floor".into(),
                        elevation_ft: Some(elev),
                        psf: floor_psf,
                        area_ft2: area,
                        in_w: true,
                        source: floor_name.clone(),
                        added: false,
                    },
                );
            } else {
                push_piece(
                    &mut pieces,
                    WeightPiece {
                        id: format!("block/{}/roof", b.id),
                        name: format!("{} roof", b.name),
                        kind: "roof".into(),
                        elevation_ft: Some(elev),
                        psf: roof_psf,
                        area_ft2: area,
                        in_w: true,
                        source: roof_name.clone(),
                        added: false,
                    },
                );
                // Always show the snow row so the 12.7.2 value is visible.
                push_piece(
                    &mut pieces,
                    WeightPiece {
                        id: format!("block/{}/snow", b.id),
                        name: format!("{} roof snow", b.name),
                        kind: "snow".into(),
                        elevation_ft: Some(elev),
                        psf: roof_snow_psf,
                        area_ft2: area,
                        in_w: true,
                        source: if utah { "Utah 1613.1.1".into() } else { "12.7.2".into() },
                        added: false,
                    },
                );
            }

            // Walls: half the story to the level above, half below. A porch
            // has no walls of its own. Parapet area sits on the roof level.
            for (side, len) in walls {
                let half_h = hs / 2.0;
                let half_area = len * half_h;
                let wall_label = format!("{} {} wall {i}", b.name, side.label());
                let wall_src = wall_name.clone();
                if b.porch {
                    push_piece(
                        &mut pieces,
                        WeightPiece {
                            id: format!("block/{}/wall/{i}/{}/porch", b.id, side.label()),
                            name: wall_label,
                            kind: "wall".into(),
                            elevation_ft: Some(elev),
                            psf: wall_psf,
                            area_ft2: len * hs,
                            in_w: false,
                            source: "porch roof, walls left out".into(),
                            added: false,
                        },
                    );
                    continue;
                }
                // Lower half.
                let (low_elev, low_in) = if below < 0.01 {
                    (None, false)
                } else {
                    (Some(below), true)
                };
                push_piece(
                    &mut pieces,
                    WeightPiece {
                        id: format!("block/{}/wall/{i}/{}/low", b.id, side.label()),
                        name: format!("{wall_label}, lower half"),
                        kind: "wall".into(),
                        elevation_ft: low_elev,
                        psf: wall_psf,
                        area_ft2: half_area,
                        in_w: low_in,
                        source: wall_src.clone(),
                        added: false,
                    },
                );
                // Upper half.
                push_piece(
                    &mut pieces,
                    WeightPiece {
                        id: format!("block/{}/wall/{i}/{}/high", b.id, side.label()),
                        name: format!("{wall_label}, upper half"),
                        kind: "wall".into(),
                        elevation_ft: Some(elev),
                        psf: wall_psf,
                        area_ft2: half_area,
                        in_w: true,
                        source: wall_src.clone(),
                        added: false,
                    },
                );
                if is_roof && b.parapet_ft > 0.0 {
                    push_piece(
                        &mut pieces,
                        WeightPiece {
                            id: format!("block/{}/wall/{i}/{}/parapet", b.id, side.label()),
                            name: format!("{wall_label}, parapet"),
                            kind: "wall".into(),
                            elevation_ft: Some(elev),
                            psf: wall_psf,
                            area_ft2: len * b.parapet_ft,
                            in_w: true,
                            source: wall_src,
                            added: false,
                        },
                    );
                }
            }
        }
    }

    // Engineer-added components that have psf, area and a level.
    for comp in &sb.components {
        let psf = comp.psf.unwrap_or(0.0);
        let area = comp.area_ft2.unwrap_or(0.0);
        let elev = comp.elevation_ft;
        let ready = comp.psf.is_some() && area > 0.0 && elev.is_some();
        let name = if comp.name.is_empty() { "Component".into() } else { comp.name.clone() };
        push_piece(
            &mut pieces,
            WeightPiece {
                id: format!("added/{}", comp.id),
                name,
                kind: "added".into(),
                elevation_ft: elev,
                psf,
                area_ft2: area,
                in_w: ready,
                source: if ready { "entered".into() } else { "incomplete".into() },
                added: true,
            },
        );
    }

    pieces
}

/// Levels of the building from the weight pieces that are in W, lb.
fn levels_from_pieces(pieces: &[WeightPiece]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    for p in pieces.iter().filter(|p| p.in_w) {
        let Some(elev) = p.elevation_ft else { continue };
        match out.iter_mut().find(|l| same_elev(l.0, elev)) {
            Some(l) => l.1 += p.weight_lb(),
            None => out.push((elev, p.weight_lb())),
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The SDC letter's ρ default: 1.0 in A, B and C (12.3.4.1), else 1.3.
fn rho_default(sdc: &str) -> f64 {
    if matches!(sdc.trim(), "A" | "B" | "C" | "") {
        1.0
    } else {
        1.3
    }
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
    let s = c.seismic_system();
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
        notes.push("Draw the building in Drafting (Building parts) to get seismic weights and forces.".into());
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
    // The system is a project-wide pick on Building criteria (ADR 0047),
    // which also publishes R, Ω0 and Cd as values; here they are shown.
    let system = c.seismic_system();
    let Some(factors) = crate::building_criteria::system_factors(c, frame, &system) else {
        notes.push(format!("{} has no row {} in Table 12.2-1.", frame.edition_id(F), system));
        out.notes = notes;
        return out;
    };
    let cited = |v: f64| crate::frame::Cited { value: v, cite: factors.cite.clone() };
    let r = cited(factors.r);
    let om = factors.omega0_used.map(cited);
    let cd = factors.cd.map(cited);
    let rho = sb.rho.unwrap_or_else(|| rho_default(&sp.sdc));
    let mut sys_lines = vec![
        SheetLine::text("seismic_building/system", "Seismic force-resisting system", crate::definitions::library().criterion(crate::building_criteria::ids::SEISMIC_SYSTEM).map_or_else(|| system.replace('_', " "), |d| d.label_of(&system)), "Building criteria").cite(Some(r.cite.clone())),
        SheetLine::num("seismic_building/r", "R", "Response modification coefficient", r.value, "", "Table 12.2-1").cite(Some(r.cite.clone())),
    ];
    if let Some(om) = &om {
        sys_lines.push(SheetLine::num("seismic_building/omega0", "Ω0", "Overstrength factor", om.value, "", if factors.omega0_used < factors.omega0 { "Table 12.2-1, footnote g" } else { "Table 12.2-1" }).cite(Some(om.cite.clone())));
    }
    if let Some(cd) = &cd {
        sys_lines.push(SheetLine::num("seismic_building/cd", "Cd", "Deflection amplification factor", cd.value, "", "Table 12.2-1").cite(Some(cd.cite.clone())));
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
    let a = c.site.elevation_ft.unwrap_or(0.0) / 1000.0;
    // Bundle-wide so Utah §1613.1.1 overrides ASCE 12.7.2 for pws.
    let pws = frame.eval_output("pws", &[("pf", pf), ("A", a)]).ok();
    let snow_psf = pws.as_ref().map_or(0.0, |p| p.value);
    if frame.utah && c.site.elevation_ft.is_none() {
        notes.push("Utah snow in W uses site elevation; none entered, so A is 0 (the 0.15 pf floor when pf is over 45 psf). Fill ground elevation on Site criteria.".into());
    }
    let pieces = weight_pieces(c, snow_psf, frame.utah, &mut notes);
    let lv = levels_from_pieces(&pieces);
    let w_lb: f64 = lv.iter().map(|l| l.1).sum();
    let w = w_lb / 1000.0;
    let mut wl = Vec::new();
    if let Some(p) = &pws {
        let snow_src = if p.cite.edition.starts_with("Utah") {
            format!("pf {} psf, A {} (elev {} ft)", fmt(pf), fmt(a), fmt(c.site.elevation_ft.unwrap_or(0.0)))
        } else {
            format!("pf {} psf", fmt(pf))
        };
        wl.push(SheetLine::num("seismic_building/snow", "", "Roof snow in W", p.value, "psf", snow_src).cite(Some(p.cite.clone())));
    }
    for (i, (e, wx)) in lv.iter().enumerate() {
        wl.push(
            SheetLine::num(&format!("seismic_building/level/{}/w", i + 1), "wx", &format!("Level {} at {} ft", i + 1, fmt(*e)), wx / 1000.0, "kips", "sum of pieces in W")
                .cite(cite("12.7.2")),
        );
    }
    wl.push(SheetLine::num("seismic_building/w", "W", "Effective seismic weight", w, "kips", "sum of levels").cite(cite("12.7.2")).value_of("seismic.weight"));
    out.pods.push(SheetPod {
        id: "weight".into(),
        title: "Seismic weight".into(),
        lines: wl,
        notes: vec![
            "Each row is pounds per square foot times its area. Plan area only (no slope, no overhangs). Half of each story's walls go to the level above and half below; the lower half of the first story is listed and left out of W. Walls shared by two blocks count twice. Foundations, footings, beams and posts are listed; add a component to put them in W.".into(),
        ],
    });
    out.pieces = pieces;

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
    let stories = c.stories();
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
        BuildingSurface {
            id: id.into(),
            name: id.into(),
            kind,
            dead_psf: dead,
            occupancy: LiveLoadOccupancy::NoLive,
            live_override_psf: None,
            serves: None,
            loads: Some(vec![]),
        }
    }

    fn two_story(adoption: Adoption) -> DesignCriteria {
        let mut c = DesignCriteria::default();
        c.adoption = adoption;
        c.seismic = Some(SeismicSnapshot {
            ss: 1.5,
            s1: 0.6,
            sds: 1.0,
            sd1: 0.6,
            sms: 1.5,
            sm1: 0.9,
            sdc: "D".into(),
            pgam: 0.6,
            tl: 8.0,
            ts: 0.6,
            t0: 0.12,
            request_url: String::new(),
            response_date: String::new(),
        });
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
    fn weight_pieces_match_level_totals_and_show_what_w_leaves_out() {
        let c = two_story(Adoption::Ibc2024);
        let s = seismic_building(&c, &c.frame());
        for p in &s.pieces {
            assert!((p.weight_kips() - p.psf * p.area_ft2 / 1000.0).abs() < 1e-12);
        }
        let in_w: f64 = s.pieces.iter().filter(|p| p.in_w).map(|p| p.weight_kips()).sum();
        assert!((in_w - 53.4).abs() < 1e-9);
        let at_10: f64 = s.pieces.iter().filter(|p| p.in_w && p.elevation_ft == Some(10.0)).map(|p| p.weight_kips()).sum();
        let at_20: f64 = s.pieces.iter().filter(|p| p.in_w && p.elevation_ft == Some(20.0)).map(|p| p.weight_kips()).sum();
        assert!((at_10 - 28.4).abs() < 1e-9);
        assert!((at_20 - 25.0).abs() < 1e-9);
        // Floor at 10 ft: 12 psf × 1200 = 14.4; walls to that level: 14.0.
        let floor = s.pieces.iter().find(|p| p.id == "block/b1/floor/1").unwrap();
        assert!((floor.psf - 12.0).abs() < 1e-9 && (floor.area_ft2 - 1200.0).abs() < 1e-9);
        let roof = s.pieces.iter().find(|p| p.id == "block/b1/roof").unwrap();
        assert!((roof.psf - 15.0).abs() < 1e-9 && (roof.area_ft2 - 1200.0).abs() < 1e-9);
        assert!(s.pieces.iter().any(|p| p.id == "block/b1/floor/0" && !p.in_w));
        assert!(s.pieces.iter().any(|p| p.id.contains("/low") && !p.in_w && p.elevation_ft.is_none()));
        assert!(s.pieces.iter().any(|p| p.kind == "foundation" && !p.in_w));
    }

    #[test]
    fn an_added_component_joins_w_at_its_level() {
        let mut c = two_story(Adoption::Ibc2024);
        c.seismic_building.components.push(WeightComponent {
            id: "c1".into(),
            name: "Mechanical".into(),
            psf: Some(10.0),
            area_ft2: Some(100.0),
            elevation_ft: Some(20.0),
        });
        let s = seismic_building(&c, &c.frame());
        assert!((s.levels[1].weight_kips - 26.0).abs() < 1e-9);
        assert!((line(&s, "seismic_building/w").unwrap().value.unwrap() - 54.4).abs() < 1e-9);
        let added = s.pieces.iter().find(|p| p.id == "added/c1").unwrap();
        assert!(added.in_w && (added.weight_kips() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_porch_roof_is_in_w_and_its_walls_are_not() {
        let mut c = two_story(Adoption::Ibc2024);
        c.building.blocks.push(Block {
            x: 0.0,
            y: -10.0,
            length: 20.0,
            width: 10.0,
            eave_ft: 10.0,
            stories: 1,
            porch: true,
            roof: RoofForm::Flat,
            pitch: 0.0,
            ..Block::new("porch", "Porch")
        });
        let s = seismic_building(&c, &c.frame());
        let roof = s.pieces.iter().find(|p| p.id == "block/porch/roof").unwrap();
        assert!(roof.in_w && (roof.area_ft2 - 200.0).abs() < 1e-9);
        assert!(s.pieces.iter().any(|p| p.id.starts_with("block/porch/wall/") && !p.in_w && p.source.contains("porch")));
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

    #[test]
    fn utah_snow_in_w_rises_with_site_elevation() {
        let mut c = two_story(Adoption::Ibc2024);
        c.site.address = "1 Main, Logan, UT".into();
        c.snow.ground_snow_psf = 100.0; // pf = 0.7*100 = 70 psf
        c.site.elevation_ft = Some(7000.0);
        let s = seismic_building(&c, &c.frame());
        // Ws = (0.15 + 0.016*2)*70 = 0.182*70 = 12.74 psf
        let snow = line(&s, "seismic_building/snow").unwrap();
        assert!((snow.value.unwrap() - 12.74).abs() < 1e-9);
        assert!(snow.cite.as_ref().unwrap().edition.starts_with("Utah"));
        let snow_piece = s.pieces.iter().find(|p| p.kind == "snow").unwrap();
        assert!((snow_piece.psf - 12.74).abs() < 1e-9);
        // Plain ASCE would be 0.15*70 = 10.5; Utah adds 2.24 psf × 1200 ft² = 2.688 kips over ASCE.
        assert!((s.levels[1].weight_kips - (25.0 + 12.74 * 1.2)).abs() < 1e-6);
        c.site.elevation_ft = None;
        let s = seismic_building(&c, &c.frame());
        assert!(s.notes.iter().any(|n| n.contains("elevation")));
    }
}
