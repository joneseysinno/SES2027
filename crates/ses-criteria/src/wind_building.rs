//! Wind on the building (ASCE 7 Ch. 26 to 30): velocity pressure at each
//! block's mean roof height, MWFRS pressures and wind base shear by the
//! envelope procedure (Ch. 28) where the block is low-rise and by the
//! directional procedure (Ch. 27) otherwise (both are shown), and
//! components and cladding pressures (Ch. 30). Coefficients and
//! equations come from the adopted edition in the code library; Rust only
//! picks cases and adds up forces.

use serde::{Deserialize, Serialize};
use ses_calc::sketch::{Item, Sketch, View};

use crate::frame::{Cited, Frame};
use crate::geometry::{Axis, Block, RoofForm};
use crate::sheet::{SheetLine, SheetPod};
use crate::site::DesignCriteria;

const F: &str = "ASCE 7";
/// Gust-effect factor of a rigid building (26.11.1).
const G_RIGID: f64 = 0.85;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindMethod {
    /// Envelope (Ch. 28) where the block is low-rise, directional otherwise.
    #[default]
    Auto,
    /// Directional (Ch. 27) for every block.
    Directional,
}

/// Building wind inputs (stored on the criteria record).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindBuildingCriteria {
    /// Row of Table 26.13-1 (`enclosed`, `partially_enclosed`...).
    #[serde(default = "enclosed")]
    pub enclosure: String,
    /// Effective wind area for components and cladding, ft².
    #[serde(default = "ten")]
    pub cc_area_ft2: f64,
    #[serde(default)]
    pub method: WindMethod,
}

fn enclosed() -> String {
    "enclosed".into()
}

fn ten() -> f64 {
    10.0
}

impl Default for WindBuildingCriteria {
    fn default() -> Self {
        Self { enclosure: enclosed(), cc_area_ft2: ten(), method: WindMethod::Auto }
    }
}

/// Wind base shear of one block in one direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockWind {
    pub id: String,
    pub h: f64,
    pub qh: f64,
    pub envelope: bool,
    /// Wind blowing north-south (on the long x faces) and east-west, kips.
    pub shear_ns: f64,
    pub shear_ew: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WindBuildingSheet {
    pub pods: Vec<SheetPod>,
    pub views: Vec<View>,
    pub blocks: Vec<BlockWind>,
    pub shear_ns: f64,
    pub shear_ew: f64,
    pub notes: Vec<String>,
}

fn fmt(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 { format!("{v:.0}") } else if v.abs() >= 10.0 { format!("{v:.1}") } else { format!("{v:.2}") }
}

/// Linear interpolation over the table rows at `loc` whose first key is
/// `first` and whose second key is a number, clamped at the ends.
fn interp(frame: &Frame, loc: &str, first: &str, output: &str, x: f64) -> Option<f64> {
    let (_, t) = frame.table(F, loc)?;
    let i = t.outputs.iter().position(|o| o == output)?;
    let mut pts: Vec<(f64, f64)> = t
        .rows
        .iter()
        .filter(|r| r.keys.first().is_some_and(|k| k == first))
        .filter_map(|r| Some((r.keys.get(1)?.parse::<f64>().ok()?, r.values.get(i).copied().flatten()?)))
        .collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (first_pt, last_pt) = (*pts.first()?, *pts.last()?);
    if x <= first_pt.0 {
        return Some(first_pt.1);
    }
    if x >= last_pt.0 {
        return Some(last_pt.1);
    }
    pts.windows(2).find(|w| x >= w[0].0 && x <= w[1].0).map(|w| {
        let t = (x - w[0].0) / (w[1].0 - w[0].0);
        w[0].1 + t * (w[1].1 - w[0].1)
    })
}

struct Ctx<'a> {
    frame: &'a Frame<'a>,
    v: f64,
    kzt: f64,
    ke: f64,
    alpha: f64,
    zg: f64,
    kd: f64,
    kd_cc: f64,
    gcpi: f64,
}

impl Ctx<'_> {
    fn ev(&self, loc: &str, vars: &[(&str, f64)]) -> Option<Cited> {
        self.frame.eval_at(F, loc, vars).ok()
    }

    fn kz(&self, z: f64) -> Option<Cited> {
        self.frame.eval(F, "Kz", &[("z", z), ("zg", self.zg), ("alpha", self.alpha)]).ok()
    }

    /// Velocity pressure at `z` (Kd included where the edition puts it in qz).
    fn qz(&self, z: f64, kd: f64) -> Option<(f64, Cited, Cited)> {
        let kz = self.kz(z)?;
        let q = self.frame.eval(F, "qz", &[("Kz", kz.value), ("Kzt", self.kzt), ("Kd", kd), ("Ke", self.ke), ("Vw", self.v)]).ok()?;
        Some((q.value, kz, q))
    }

    /// Net MWFRS wind pressure for a GCpf difference (envelope), no GCpi.
    fn p_env(&self, qh: f64, gcpf: f64) -> Option<f64> {
        self.ev("Eq. 28.3-1", &[("qh", qh), ("Kd", self.kd), ("GCpf", gcpf), ("GCpi", 0.0)]).map(|c| c.value)
    }

    /// External MWFRS pressure on a surface (directional), no GCpi.
    fn p_dir(&self, q: f64, cp: f64) -> Option<f64> {
        self.ev("Eq. 27.3-1", &[("qz", q), ("Kd", self.kd), ("G", G_RIGID), ("Cp", cp), ("qi", q), ("GCpi", 0.0)]).map(|c| c.value)
    }

    /// Worst C&C pressure for `gcp` with ±GCpi.
    fn p_cc(&self, qh: f64, gcp: f64) -> Option<f64> {
        let gcpi = if gcp >= 0.0 { -self.gcpi } else { self.gcpi };
        self.ev("Eq. 30.3-1", &[("qh", qh), ("Kd", self.kd_cc), ("GCp", gcp), ("GCpi", gcpi)]).map(|c| c.value)
    }
}

/// Wind height h: the eave where the slope is 10° or less, else the mean
/// roof height (26.2).
pub fn wind_height(b: &Block) -> f64 {
    if b.slope_deg() <= 10.0 { b.eave_ft } else { b.mean_roof_ft() }
}

/// The building wind sheet in `frame`.
pub fn wind_building(c: &DesignCriteria, frame: &Frame) -> WindBuildingSheet {
    let mut out = WindBuildingSheet::default();
    if c.building.blocks.is_empty() {
        out.notes.push("Enter the building on Building geometry to get wind pressures and forces.".into());
        return out;
    }
    let w = &c.wind_site;
    let wb = &c.wind_building;
    let exp = w.wind_exposure.id();
    let tc = |o: &str| frame.lookup(F, o, &[exp]).ok().map(|x| x.value);
    let (Some(alpha), Some(zg)) = (tc("alpha"), tc("zg")) else {
        out.notes.push(format!("{} has no terrain constants for exposure {exp}.", frame.edition_id(F)));
        return out;
    };
    let ke = frame.eval(F, "Ke", &[("zgr", c.site.elevation_ft.unwrap_or(0.0))]).map_or(1.0, |k| k.value);
    let kd = frame.lookup(F, "Kd", &["building_mwfrs"]).ok();
    let kd_cc = frame.lookup(F, "Kd", &["building_cc"]).map_or(0.85, |k| k.value);
    let gcpi = frame.lookup(F, "GCpi", &[wb.enclosure.as_str()]).ok();
    let cx = Ctx {
        frame,
        v: w.wind_speed_mph,
        kzt: if w.kzt > 0.0 { w.kzt } else { 1.0 },
        ke,
        alpha,
        zg,
        kd: kd.as_ref().map_or(0.85, |k| k.value),
        kd_cc,
        gcpi: gcpi.as_ref().map_or(0.18, |g| g.value),
    };
    let cite = |loc: &str| frame.cite(F, loc);
    let mut common = vec![
        SheetLine::num("wind_building/v", "V", "Basic wind speed", w.wind_speed_mph, "mph", "Site criteria").cite(cite("26.5")),
        SheetLine::text("wind_building/exposure", "Exposure", exp, "Site criteria").cite(cite("26.7")),
        SheetLine::num("wind_building/alpha", "α", "Terrain exponent", alpha, "", format!("exposure {exp}")).cite(cite("Table 26.11-1")),
        SheetLine::num("wind_building/zg", "zg", "Gradient height", zg, "ft", format!("exposure {exp}")).cite(cite("Table 26.11-1")),
    ];
    if let Some(k) = &kd {
        common.push(SheetLine::num("wind_building/kd", "Kd", "Directionality factor", k.value, "", "buildings").cite(Some(k.cite.clone())).value_of("wind.kd"));
    }
    if let Some(g) = &gcpi {
        common.push(SheetLine::num("wind_building/gcpi", "GCpi", "Internal pressure coefficient (±)", g.value, "", wb.enclosure.replace('_', " ")).cite(Some(g.cite.clone())).value_of("wind.gcpi"));
    }
    common.push(SheetLine::num("wind_building/g", "G", "Gust-effect factor", G_RIGID, "", "rigid building").cite(cite("26.11.1")));
    out.pods.push(SheetPod { id: "common".into(), title: "Wind on the building".into(), lines: common, notes: vec![] });

    let pminw = frame.eval_at(F, "27.1.5", &[]).map_or(16.0, |p| p.value);
    for b in &c.building.blocks {
        let k = |f: &str| format!("wind_building/{}/{f}", b.id);
        let h = wind_height(b);
        let Some((qh, kz, qc)) = cx.qz(h, cx.kd) else { continue };
        let lmin = b.length.min(b.width);
        let low_rise = h <= 60.0 && h <= lmin;
        let envelope = low_rise && wb.method == WindMethod::Auto;
        let mut lines = vec![
            SheetLine::num(&k("h"), "h", "Mean roof height for wind", h, "ft", if b.slope_deg() <= 10.0 { "eave (slope 10° or less)" } else { "mean roof" }).cite(cite("26.2")).value_of("wind.mean_roof_height"),
            SheetLine::num(&k("kz"), "Kh", "Exposure coefficient at h", kz.value, "", format!("exposure {exp}")).cite(Some(kz.cite.clone())),
            SheetLine::num(&k("qh"), "qh", "Velocity pressure at h", qh, "psf", "0.00256 Kh Kzt Ke V²").cite(Some(qc.cite.clone())).value_of("wind.qz"),
            SheetLine::text(
                &k("method"),
                "MWFRS method",
                if envelope {
                    "Envelope (Ch. 28)".to_string()
                } else if low_rise {
                    "Directional (Ch. 27), chosen".to_string()
                } else if h > 60.0 {
                    format!("Directional (Ch. 27): h {} ft is over 60 ft", fmt(h))
                } else {
                    format!("Directional (Ch. 27): h {} ft is over the least width {} ft", fmt(h), fmt(lmin))
                },
                "low-rise check",
            )
            .cite(cite("28.1")),
        ];
        let hw = b.eave_ft + b.parapet_ft.max(0.0);
        let a = frame.eval(F, "a", &[("Lmin", lmin), ("h", h)]).map_or(3.0, |x| x.value);
        let theta = b.slope_deg();
        // Wind blowing north-south loads the x faces (width B = length).
        let dirs = [("ns", "north-south", b.length, b.width, Axis::Y), ("ew", "east-west", b.width, b.length, Axis::X)];
        let mut shears = [0.0, 0.0];
        for (di, (dk, dname, wall_b, along, wind_axis)) in dirs.iter().enumerate() {
            // Wall area facing the wind: B times the wall height, plus the
            // gable triangle when the wind runs along a gable's ridge.
            let gable_end = b.roof == RoofForm::Gable && b.ridge == *wind_axis;
            let area = wall_b * hw + if gable_end { 0.5 * b.rise_ft() * wall_b } else { 0.0 };
            // Directional: walls (net of windward and leeward).
            let lb = along / wall_b;
            let cp_lw = interp(frame, "Fig. 27.3-1", "leeward_wall", "Cp", lb).unwrap_or(-0.5);
            let p_ww = cx.p_dir(qh, 0.8).unwrap_or(0.0);
            let p_lw = cx.p_dir(qh, cp_lw).unwrap_or(0.0);
            let f_dir = ((p_ww - p_lw) * area).max(pminw * area) / 1000.0;
            // Envelope: case A across the ridge, B along it; flat roofs take both.
            let ridge_across = b.roof == RoofForm::Flat || (b.ridge != *wind_axis);
            let ridge_along = b.roof == RoofForm::Flat || b.ridge == *wind_axis;
            let z = |case: &str, th: f64, zone: &str| interp(frame, "Fig. 28.3-1", case, zone, th).unwrap_or(0.0);
            let mut f_env: f64 = 0.0;
            let mut env_desc = String::new();
            if ridge_across {
                let th = if b.roof == RoofForm::Flat { 0.0 } else { theta };
                let mid = cx.p_env(qh, z("A", th, "z1") - z("A", th, "z4")).unwrap_or(0.0);
                let end = cx.p_env(qh, z("A", th, "z1E") - z("A", th, "z4E")).unwrap_or(0.0);
                let f = (mid * (wall_b - 2.0 * a).max(0.0) + end * (2.0 * a).min(*wall_b)) / wall_b * area / 1000.0;
                if f > f_env {
                    f_env = f;
                    env_desc = format!("case A: zones 1−4 {} psf, 1E−4E {} psf", fmt(mid), fmt(end));
                }
            }
            if ridge_along {
                let mid = cx.p_env(qh, z("B", 0.0, "z5") - z("B", 0.0, "z6")).unwrap_or(0.0);
                let end = cx.p_env(qh, z("B", 0.0, "z5E") - z("B", 0.0, "z6E")).unwrap_or(0.0);
                let f = (mid * (wall_b - 2.0 * a).max(0.0) + end * (2.0 * a).min(*wall_b)) / wall_b * area / 1000.0;
                if f > f_env {
                    f_env = f;
                    env_desc = format!("case B: zones 5−6 {} psf, 5E−6E {} psf", fmt(mid), fmt(end));
                }
            }
            let f_env = f_env.max(pminw * area / 1000.0);
            lines.push(
                SheetLine::num(&k(&format!("dir_{dk}")), "", &format!("Wind {dname}, directional: walls {} / {} psf", fmt(p_ww), fmt(p_lw)), f_dir, "kips", format!("Cp 0.8 and {} (L/B {}), wall area {} ft²", fmt(cp_lw), fmt(lb), fmt(area)))
                    .cite(cite("Fig. 27.3-1")),
            );
            if low_rise {
                lines.push(SheetLine::num(&k(&format!("env_{dk}")), "", &format!("Wind {dname}, envelope"), f_env, "kips", format!("{env_desc}; a = {} ft", fmt(a))).cite(cite("Fig. 28.3-1")));
            }
            let f = if envelope { f_env } else { f_dir };
            shears[di] = f;
            lines.push(SheetLine::num(&k(&format!("v_{dk}")), "V", &format!("MWFRS wind shear, wind {dname}"), f, "kips", if envelope { "envelope" } else { "directional" }).cite(cite("27.1.5")).value_of("wind.mwfrs_shear"));
        }
        out.pods.push(SheetPod {
            id: format!("mwfrs-{}", b.id),
            title: format!("{}: main wind force resisting system", b.name),
            lines,
            notes: vec![
                format!("Wall forces only (horizontal roof components left out); not less than {} psf on the wall area.", fmt(pminw)),
                "Each block is taken as standing alone: a wall shared with another block still counts.".into(),
            ],
        });

        // Components and cladding.
        let ae = wb.cc_area_ft2.max(1.0);
        let gcp = |o: &str| frame.eval(F, o, &[("Ae", ae)]).ok().map(|x| x.value);
        let mut cl = Vec::new();
        let mut cc_notes = vec![format!("Effective wind area {} ft²; worst sign of GCpi.", fmt(ae))];
        if h <= 60.0 {
            for (key, label, o) in [("w4p", "Wall zone 4 and 5, inward", "GCp4p"), ("w4n", "Wall zone 4, outward", "GCp4n"), ("w5n", "Wall zone 5 (corners), outward", "GCp5n")] {
                if let Some(g) = gcp(o) {
                    if let Some(p) = cx.p_cc(qh, g) {
                        cl.push(SheetLine::num(&k(&format!("cc_{key}")), "p", label, p, "psf", format!("GCp {}", fmt(g))).cite(cite("Fig. 30.3-1")).value_of("wind.p"));
                    }
                }
            }
            if theta <= 7.0 {
                for (key, label, o) in [("r_p", "Roof, inward", "GCprp"), ("r1p", "Roof zone 1′ (interior), uplift", "GCp1pn"), ("r1", "Roof zone 1, uplift", "GCp1n"), ("r2", "Roof zone 2 (edges), uplift", "GCp2n"), ("r3", "Roof zone 3 (corners), uplift", "GCp3n")] {
                    if let Some(g) = gcp(o) {
                        if let Some(p) = cx.p_cc(qh, g) {
                            cl.push(SheetLine::num(&k(&format!("cc_{key}")), "p", label, p, "psf", format!("GCp {}", fmt(g))).cite(cite("Fig. 30.3-2A")).value_of("wind.p"));
                        }
                    }
                }
            } else {
                cc_notes.push(format!("Roof slope {}° is over 7°: roof C&C coefficients for sloped roofs are not in the library yet.", fmt(theta)));
            }
        } else {
            cc_notes.push("h is over 60 ft: the low-rise C&C figures do not apply.".into());
        }
        out.pods.push(SheetPod { id: format!("cc-{}", b.id), title: format!("{}: components and cladding", b.name), lines: cl, notes: cc_notes });
        out.blocks.push(BlockWind { id: b.id.clone(), h, qh, envelope, shear_ns: shears[0], shear_ew: shears[1] });
    }
    out.shear_ns = out.blocks.iter().map(|b| b.shear_ns).sum();
    out.shear_ew = out.blocks.iter().map(|b| b.shear_ew).sum();
    out.pods.insert(
        1,
        SheetPod {
            id: "totals".into(),
            title: "Building wind shear".into(),
            lines: vec![
                SheetLine::num("wind_building/v_ns", "V", "Wind north-south, all blocks", out.shear_ns, "kips", "sum of blocks").value_of("wind.mwfrs_shear"),
                SheetLine::num("wind_building/v_ew", "V", "Wind east-west, all blocks", out.shear_ew, "kips", "sum of blocks").value_of("wind.mwfrs_shear"),
            ],
            notes: vec!["Strength-level wind (1.0W in strength combinations, 0.6W in ASD).".into()],
        },
    );
    out.views.push(shear_view(c, &out.blocks));
    out
}

/// The plan with each block's wind shear in both directions.
fn shear_view(c: &DesignCriteria, blocks: &[BlockWind]) -> View {
    let mut items = crate::geometry::plan_view(&c.building).sketch.items;
    for (b, w) in c.building.blocks.iter().zip(blocks) {
        let (cx, cy) = (b.x + b.length / 2.0, b.y + b.width / 2.0);
        items.push(Item::Arrow { id: format!("wns-{}", b.id), at: [cx, b.y], dir: [0.0, 1.0], text: format!("{} k", fmt(w.shear_ns)), input: None });
        items.push(Item::Arrow { id: format!("wew-{}", b.id), at: [b.x, cy], dir: [1.0, 0.0], text: format!("{} k", fmt(w.shear_ew)), input: None });
    }
    View { id: "wind-shear".into(), title: "Wind shear by block, plan".into(), sketch: Sketch { items, warnings: vec!["Wind acts in either direction; shown one way.".into()] } }
}

/// The building wind sheet in the project's adopted frame.
pub fn evaluate_wind_building(c: &DesignCriteria) -> Result<WindBuildingSheet, ses_check::CalcError> {
    Ok(wind_building(c, &c.frame()))
}

pub fn line<'a>(s: &'a WindBuildingSheet, key: &str) -> Option<&'a SheetLine> {
    s.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Adoption;
    use crate::geometry::BuildingGeometry;
    use crate::site::WindExposure;

    fn box_building(adoption: Adoption, eave: f64) -> DesignCriteria {
        let mut c = DesignCriteria::default();
        c.adoption = adoption;
        c.wind_site.wind_speed_mph = 115.0;
        c.wind_site.wind_exposure = WindExposure::C;
        c.building = BuildingGeometry {
            blocks: vec![Block { length: 60.0, width: 40.0, eave_ft: eave, roof: RoofForm::Flat, pitch: 0.0, ..Block::new("b1", "Main") }],
            ..Default::default()
        };
        c
    }

    #[test]
    fn velocity_pressure_follows_the_edition() {
        // 7-16: Kz = 2.01 (15/900)^(2/9.5) at h 15 ft (z under 15 uses 15); qh includes Kd.
        let c = box_building(Adoption::Ibc2021, 12.0);
        let s = wind_building(&c, &c.frame());
        let kz = 2.01 * (15.0f64 / 900.0).powf(2.0 / 9.5);
        let q16 = 0.00256 * kz * 0.85 * 115.0 * 115.0;
        assert!((line(&s, "wind_building/b1/qh").unwrap().value.unwrap() - q16).abs() < 1e-9);
        // 7-22: Kd leaves qz.
        let c = box_building(Adoption::Ibc2024, 12.0);
        let s = wind_building(&c, &c.frame());
        let kz = 2.41 * (15.0f64 / 2460.0).powf(2.0 / 9.8);
        let q22 = 0.00256 * kz * 115.0 * 115.0;
        assert!((line(&s, "wind_building/b1/qh").unwrap().value.unwrap() - q22).abs() < 1e-9);
    }

    #[test]
    fn a_low_rise_box_uses_the_envelope_and_a_tall_one_the_directional() {
        let c = box_building(Adoption::Ibc2024, 20.0);
        let s = wind_building(&c, &c.frame());
        assert!(s.blocks[0].envelope);
        let qh = s.blocks[0].qh;
        // Wind north-south on the 60 ft face: a = 4 ft; case A at 0 deg
        // (zones 1-4: 0.40+0.29, 1E-4E: 0.61+0.43) vs case B (5-6: 0.40+0.29, 5E-6E: 0.61+0.43): equal.
        let mid = qh * 0.85 * 0.69;
        let end = qh * 0.85 * 1.04;
        let want = ((mid * 52.0 + end * 8.0) * 20.0 / 1000.0).max(16.0 * 60.0 * 20.0 / 1000.0);
        assert!((s.blocks[0].shear_ns - want).abs() < 1e-9, "{} vs {want}", s.blocks[0].shear_ns);
        let tall = box_building(Adoption::Ibc2024, 45.0);
        let s = wind_building(&tall, &tall.frame());
        assert!(!s.blocks[0].envelope, "h 45 ft over the 40 ft width");
        // Directional N-S: L/B = 40/60, leeward -0.5.
        let qh = s.blocks[0].qh;
        let want = ((qh * 0.85 * 0.85 * (0.8 + 0.5)) * 60.0 * 45.0 / 1000.0).max(16.0 * 60.0 * 45.0 / 1000.0);
        assert!((s.blocks[0].shear_ns - want).abs() < 1e-9);
    }

    #[test]
    fn cladding_takes_the_worst_internal_pressure() {
        let c = box_building(Adoption::Ibc2024, 12.0);
        let s = wind_building(&c, &c.frame());
        let qh = s.blocks[0].qh;
        let r3 = line(&s, "wind_building/b1/cc_r3").unwrap().value.unwrap();
        assert!((r3 - qh * 0.85 * (-3.2 - 0.18)).abs() < 1e-9);
        let wp = line(&s, "wind_building/b1/cc_w4p").unwrap().value.unwrap();
        assert!((wp - qh * 0.85 * (1.0 + 0.18)).abs() < 1e-9);
    }
}
