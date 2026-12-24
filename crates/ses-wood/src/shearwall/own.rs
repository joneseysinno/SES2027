//! The wood shear wall's own-value list ([`ses_calc::own`], ADR 0138): every
//! factor, table value and limit the check uses, and what it uses where the
//! engineer sets none.
//!
//! The sheathing on both sides carries vn and Ga; the end post (size,
//! species, grade) carries its reference values, CM and CF.

use crate::diaphragm::own::short;
use crate::diaphragm::species_factor;
use crate::lumber::{Stock, size_factors, tension_size_factor, values};
use crate::own::{Assumed, Replaced, own_values};
use crate::section::SawnSection;

use super::face_row;
use super::{DesignMethod, Geometry, MaterialKind, Opening, Pier, WoodShearwallInput, perforated_adjustment, pier_factors, portal};

/// Narrowest pier of a force-transfer wall, ft (SDPWS 4.3.5.2).
pub const PIER_MIN: f64 = 2.0;
/// Sill bolts: embedment (in.), concrete dowel bearing and bolt yield (psi).
pub const EMBED: f64 = 7.0;
pub const FEM: f64 = 7_500.0;
pub const FYB: f64 = 45_000.0;
/// Buckling coefficient c for sawn lumber (NDS 3.7.1).
pub const SAWN_C: f64 = 0.8;

own_values! {
    f_w: Any, "W factor", "ASD factor on wind", "";
    f_e: Any, "E factor", "ASD factor on seismic", "";
    f_d: Any, "D resisting, wind", "Factor on dead load that resists overturning, with wind", "";
    f_de: Any, "D resisting, seismic", "Factor on dead load that resists overturning, with seismic", "";
    f_dc: Any, "D adding, wind", "Factor on dead load that adds to compression, with wind", "";
    f_dce: Any, "D adding, seismic", "Factor on dead load that adds to compression, with seismic", "";
    vn_a: Section, "vn,A", "Nominal unit shear capacity, side A", "plf";
    ga_a: Section, "Ga,A", "Apparent shear stiffness, side A", "kips/in";
    vn_b: Section, "vn,B", "Nominal unit shear capacity, side B", "plf";
    ga_b: Section, "Ga,B", "Apparent shear stiffness, side B", "kips/in";
    species: Any, "SG factor", "Framing species factor on vn", "";
    omega_w: Any, "ΩD,wind", "ASD reduction factor, wind", "";
    omega_e: Any, "ΩD,seismic", "ASD reduction factor, seismic", "";
    slim_w: Any, "Slender, wind", "Narrow-pier factor on wind capacity", "";
    slim_e: Any, "Slender, seismic", "Narrow-pier factor on seismic capacity", "";
    co: Any, "Co", "Perforated wall factor", "";
    aspect: Any, "h/b", "Pier aspect ratio limit", "";
    pier_min: Any, "b min", "Narrowest pier of a force-transfer wall", "ft";
    end_off: Any, "b − arm", "Pier width less the overturning arm", "in";
    strap_slim: Any, "Strap part h/s", "Tallest the part that takes a corner strap may be for its width", "";
    portal_v: Any, "Portal leg", "ASD seismic shear of one portal leg", "lb";
    portal_w: Any, "Portal wind", "Portal frame factor for wind", "";
    portal_t: Any, "Portal T", "Hold-down each side of a portal leg must hold", "lb";
    fcp: Stock, "Fc⊥", "Bearing value of the sill plate under the end post", "psi";
    embed: Any, "Embedment", "Embedment of the sill bolts", "in";
    fem: Any, "Fem", "Dowel bearing strength of the concrete", "psi";
    fyb: Any, "Fyb", "Bending yield strength of the sill bolts", "psi";
    ft: Stock, "Ft", "Reference tension value of the end post", "psi";
    fc: Stock, "Fc", "Reference compression value of the end post", "psi";
    e: Stock, "E", "Modulus of elasticity of the end post", "psi";
    e_min: Stock, "Emin", "Modulus for buckling of the end post", "psi";
    cd: Any, "CD", "Load duration factor", "";
    cm_t: Stock, "CM (Ft)", "Wet service factor on Ft", "";
    cm_c: Stock, "CM (Fc)", "Wet service factor on Fc", "";
    ct: Any, "Ct", "Temperature factor", "";
    cf_t: Stock, "CF (Ft)", "Size factor on Ft", "";
    cf_c: Stock, "CF (Fc)", "Size factor on Fc", "";
    c: Any, "c", "Buckling coefficient", "";
    cp: Any, "CP", "Column stability factor", "";
}

pub(super) fn is_blank(o: &OwnValues) -> bool {
    o.is_blank()
}

/// The factors on loads and sheathing, resolved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Factors {
    pub f_w: f64,
    pub f_e: f64,
    pub f_d: f64,
    pub f_de: f64,
    pub f_dc: f64,
    pub f_dce: f64,
    pub species: f64,
    pub omega_w: f64,
    pub omega_e: f64,
}

impl Factors {
    /// `sds` adds the vertical seismic effect 0.7 (0.2 SDS D).
    pub fn of(o: &OwnValues, g: f64, sds: f64) -> Self {
        let ev = 0.7 * 0.2 * sds;
        Self {
            f_w: o.f_w.unwrap_or(0.6),
            f_e: o.f_e.unwrap_or(0.7),
            f_d: o.f_d.unwrap_or(0.6),
            f_de: o.f_de.unwrap_or(0.6 - ev),
            f_dc: o.f_dc.unwrap_or(1.0),
            f_dce: o.f_dce.unwrap_or(1.0 + ev),
            species: o.species.unwrap_or_else(|| species_factor(g)),
            omega_w: o.omega_w.unwrap_or(2.0),
            omega_e: o.omega_e.unwrap_or(2.8),
        }
    }
}

/// What the end post is worked with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Post {
    pub ft: f64,
    pub fc: f64,
    pub e: f64,
    pub e_min: f64,
    pub cd: f64,
    pub cm_t: f64,
    pub cm_c: f64,
    pub ct: f64,
    pub cf_t: f64,
    pub cf_c: f64,
    /// Fc CD CM Ct CF, psi.
    pub fc_star: f64,
    pub le_d: f64,
    pub cp: f64,
    pub fcp: f64,
}

impl Post {
    pub fn of(i: &WoodShearwallInput) -> Self {
        let o = &i.own;
        let v = values(i.framing_species, i.framing_grade);
        let sec = SawnSection::from_nominal(i.end_post_nominal);
        let cd = o.cd.unwrap_or(1.6);
        let (cm_t, cm_c, ct) = (o.cm_t.unwrap_or(v.cm), o.cm_c.unwrap_or(v.cm), o.ct.unwrap_or(v.ct));
        let (ft, fc, e_min) = (o.ft.unwrap_or(v.ft), o.fc.unwrap_or(v.fc), o.e_min.unwrap_or(v.e_min));
        let cf_c = o.cf_c.unwrap_or(1.0);
        let fc_star = fc * cd * cm_c * ct * cf_c;
        // Out of the wall the post buckles over its depth and the wall's
        // height. Along the wall the sheathing nailed to it holds it (NDS
        // A.11.3), unless the engineer gives a length it is free over; then
        // each ply bends on its own thickness.
        let across = if sec.d > 0.0 { i.height_ft.max(0.1) * 12.0 / sec.d } else { 999.0 };
        let along = i.end_post_unbraced_ft.map_or(0.0, |l| l.max(0.0) * 12.0 / sec.b.max(0.1));
        let le_d = across.max(along);
        let fc_e = 0.822 * e_min / (le_d * le_d);
        let c = o.c.unwrap_or(SAWN_C);
        let ratio = if fc_star > 0.0 { fc_e / fc_star } else { 0.0 };
        let k = (1.0 + ratio) / (2.0 * c);
        let cp = o.cp.unwrap_or((k - (k.powi(2) - ratio / c).sqrt()).clamp(0.0, 1.0));
        Self {
            ft,
            fc,
            e: o.e.unwrap_or(v.e),
            e_min,
            cd,
            cm_t,
            cm_c,
            ct,
            cf_t: o.cf_t.unwrap_or_else(|| tension_size_factor(i.end_post_nominal)),
            cf_c,
            fc_star,
            le_d,
            cp,
            fcp: o.fcp.unwrap_or(v.fc_perp),
        }
    }
}

/// Table 4A's size factor on Fc, which the check leaves out (its own Fc is
/// never higher for it).
fn table_cf_c(i: &WoodShearwallInput) -> Option<f64> {
    let w = crate::joist::width_key(i.end_post_nominal);
    size_factors(&Stock::visual(i.framing_species, i.framing_grade), w, false).ok().map(|f| f.fc)
}

/// Pier aspect ratio limit (Table 4.3.4).
pub fn aspect_of(kind: MaterialKind, blocked: bool) -> f64 {
    match kind {
        MaterialKind::WoodStructuralPanel if blocked => 3.5,
        MaterialKind::Fiberboard => 3.5,
        _ => 2.0,
    }
}

impl WoodShearwallInput {
    /// The sheathing vn and Ga belong to.
    pub fn sheathing(&self) -> String {
        match &self.side_b {
            Some(b) => format!("{} on side A and {} on side B", self.side_a.label(), b.label()),
            None => self.side_a.label(),
        }
    }

    /// The end post its reference values belong to.
    pub fn post(&self) -> String {
        format!("{} {} {}", self.end_post_nominal.label(), self.framing_species.label(), self.framing_grade.label())
    }

    /// The wall as checked: without values typed for another member.
    pub fn live(&self) -> Self {
        let mut i = self.clone();
        i.own = self.own.live(&self.post(), &self.sheathing());
        i
    }

    /// `field` was just typed: it goes with the sheathing and post on the
    /// sheet.
    pub fn claim(&mut self, field: &str) {
        let (post, sheathing) = (self.post(), self.sheathing());
        self.own.claim(field, &post, &sheathing);
    }

    /// Values typed for other sheathing or another post.
    pub fn left_out(&self) -> Vec<(&'static str, &'static str, String)> {
        self.own.left_out(&self.post(), &self.sheathing())
    }
}

/// Values that may be zero.
const FROM_ZERO: &[&str] = &["f_d", "f_de", "f_dc", "f_dce", "end_off"];

/// A value no check can work with.
pub(super) fn refuse(o: &OwnValues) -> Result<(), String> {
    for (name, _, symbol, label, _) in OwnValues::FIELDS {
        let Some(v) = o.get(name) else { continue };
        let zero = FROM_ZERO.contains(name);
        if !v.is_finite() || v < 0.0 || (v == 0.0 && !zero) {
            return Err(format!("{label} ({symbol}) must be {}.", if zero { "zero or more" } else { "greater than zero" }));
        }
        if matches!(*name, "cp" | "co" | "c") && v > 1.0 {
            return Err(format!("{label} ({symbol}) cannot be more than 1."));
        }
    }
    Ok(())
}

/// What the calculator uses for each value, whether or not the engineer
/// replaced it. A value with no part in the check is left out.
pub fn assumed(i: &WoodShearwallInput) -> Vec<Assumed> {
    let mut out = Vec::new();
    let bare = WoodShearwallInput { own: OwnValues::default(), ..i.clone() };
    let g = i.g_override.unwrap_or_else(|| values(i.framing_species, i.framing_grade).g);
    let f = Factors::of(&bare.own, g, i.sds.unwrap_or(0.0));
    let mut add = |name: &'static str, value: f64, why: &str| {
        if value.is_finite() {
            out.push(Assumed { name, value, why: why.into() });
        }
    };
    add("f_w", f.f_w, "ASCE 7 2.4.1: 0.6W");
    add("f_e", f.f_e, "ASCE 7 2.4.5: 0.7E");
    add("f_d", f.f_d, "ASCE 7 2.4.1: 0.6D");
    let sds = match i.sds {
        Some(s) => format!("with SDS = {}", short(s)),
        None => "with no SDS given".into(),
    };
    add("f_de", f.f_de, &format!("ASCE 7 2.4.5: 0.6D − 0.7 (0.2 SDS D), {sds}"));
    add("f_dc", f.f_dc, "ASCE 7 2.4.1: D");
    add("f_dce", f.f_dce, &format!("ASCE 7 2.4.5: D + 0.7 (0.2 SDS D), {sds}"));
    let (a, b) = (face_row(&i.side_a, i.studs_16).ok(), i.side_b.as_ref().and_then(|b| face_row(b, i.studs_16).ok()));
    if let Some(a) = &a {
        add("vn_a", a.vn, a.table);
        add("ga_a", a.ga, a.table);
    }
    if let Some(b) = &b {
        add("vn_b", b.vn, b.table);
        add("ga_b", b.ga, b.table);
    }
    add("species", f.species, &format!("SDPWS Table 4.3A note, G = {}", short(g)));
    add("omega_w", f.omega_w, "SDPWS 4.1.4");
    add("omega_e", f.omega_e, "SDPWS 4.1.4");
    let geom = Geometry { length_ft: i.length_ft, height_ft: i.height_ft, openings: i.openings.clone() };
    let kinds = || [Some(i.side_a.kind()), i.side_b.as_ref().map(|b| b.kind())].into_iter().flatten();
    let blocked = i.side_a.blocked() && i.side_b.as_ref().is_none_or(|b| b.blocked());
    let panel = kinds().any(|k| k.is_wsp());
    let portal = i.method == DesignMethod::PortalFrame;
    if let Ok(piers) = geom.piers()
        && !portal
    {
        let kind = if panel { MaterialKind::WoodStructuralPanel } else { i.side_a.kind() };
        let factors = pier_factors(&geom, &piers, i.method, kind, blocked);
        let slim = factors.iter().copied().fold(1.0, f64::min);
        let why = if i.method == DesignMethod::Perforated { "2b/h of the narrowest pier over 2:1" } else { "1.25 − 0.125 h/b of the narrowest pier over 2:1" };
        add("slim_w", slim, why);
        add("slim_e", slim, why);
        if i.method == DesignMethod::Perforated {
            let widths: Vec<f64> = piers.iter().zip(&factors).map(|(p, f)| p.width_ft * f).collect();
            if let Ok((co, ..)) = perforated_adjustment(&geom, &widths) {
                add("co", co, "SDPWS Table 4.3.5.6");
            }
        }
    }
    if let Ok(r) = super::combined(&bare)
        && !portal
    {
        add("aspect", aspect_of(r.0.material_kind, r.0.blocked), "SDPWS Table 4.3.4");
    }
    if i.method == DesignMethod::ForceTransfer {
        add("pier_min", PIER_MIN, "SDPWS 4.3.5.2");
    }
    if portal {
        if let Ok(piers) = geom.piers() {
            let least = piers.iter().filter_map(|p| portal::leg(p.width_ft, i.portal_height_ft.unwrap_or(i.height_ft))).map(|l| l.0).fold(f64::INFINITY, f64::min);
            add("portal_v", least, "APA TT-100 Table 1, the narrowest leg");
        }
        add("portal_w", portal::WIND, "APA TT-100 Table 1 footnote");
        add("portal_t", portal::HOLDOWN_LB, "APA TT-100 Figure 1");
    }
    if let Ok(r) = super::evaluate(&bare) {
        add("end_off", r.end_off_in, "half the end post at the far end, and to the hold-down's centre at the near one");
    }
    add("embed", EMBED, "ACI and IBC practice for sill bolts, 7 in.");
    add("fem", FEM, "NDS Table 12E, concrete of 2,500 psi or more");
    add("fyb", FYB, "NDS Table 12E, ASTM A307 bolts");
    let p = Post::of(&bare);
    let post = i.post();
    let t4a = format!("NDS Table 4A, {post}");
    add("ft", p.ft, &t4a);
    add("fc", p.fc, &t4a);
    add("fcp", p.fcp, &t4a);
    add("e", p.e, &t4a);
    add("e_min", p.e_min, &t4a);
    add("cd", p.cd, "NDS Table 2.3.2, ten minutes");
    add("cm_t", p.cm_t, "dry service");
    add("cm_c", p.cm_c, "dry service");
    add("ct", p.ct, "NDS Table 2.3.3, up to 100 °F");
    add("cf_t", p.cf_t, "NDS Table 4A size factor for Ft");
    let why = match table_cf_c(i) {
        Some(t) if t != 1.0 => format!("not taken; Table 4A gives {}", short(t)),
        _ => "NDS Table 4A size factor for Fc".into(),
    };
    add("cf_c", p.cf_c, &why);
    add("c", SAWN_C, "NDS 3.7.1, sawn lumber");
    add("cp", p.cp, &format!("NDS Eq. 3.7-1, le/d = {:.1}", p.le_d));
    out
}

pub(super) fn replaced(live: &WoodShearwallInput) -> Vec<Replaced> {
    if live.own.is_blank() { Vec::new() } else { live.own.replaced(&assumed(live)) }
}

/// What a header over an opening beside pier `k` pulls up on its two ends,
/// lb ASD, wind then seismic, left then right: half the opening's roof
/// uplift, less its dead load. Only where every pier is held down by itself;
/// the other ways count the load over the openings with the wall's.
pub fn header_pulls(input: &WoodShearwallInput, f: &Factors, piers: &[Pier]) -> Vec<[[f64; 2]; 2]> {
    let beside = |p: &Pier| {
        let wide = |at: f64, edge: fn(&Opening) -> f64| input.openings.iter().find(|o| (edge(o) - at).abs() < 1e-6).map_or(0.0, |o| o.width_ft);
        [wide(p.x_ft, |o| o.x_ft + o.width_ft), wide(p.x_ft + p.width_ft, |o| o.x_ft)]
    };
    let dead = input.header_dead_plf.unwrap_or(0.0);
    let net = [f.f_w * input.uplift_plf - f.f_d * dead, -f.f_de * dead];
    let alone = input.method == super::DesignMethod::Segmented;
    piers.iter().map(|p| net.map(|q| beside(p).map(|b| if alone { q * b / 2.0 } else { 0.0 }))).collect()
}

/// The end that is pulled the more.
pub fn worse_end(ends: [f64; 2]) -> f64 {
    // Plus zero: no "-0" where nothing pulls.
    ends[0].max(ends[1]) + 0.0
}

#[cfg(test)]
mod tests {
    use super::super::{EdgeSpacing, SheathingFace, WoodShearwallInput as In, WoodShearwallResult, evaluate};
    use super::*;
    use crate::diaphragm::{CommonNail, FramingFace, PanelGrade, PanelMaterial, PanelThickness};

    fn set(i: &In, name: &str, v: f64) -> In {
        let mut t = i.clone();
        *t.own.slot(name).expect("a field") = Some(v);
        t.claim(name);
        t
    }

    fn panel(spacing: EdgeSpacing) -> SheathingFace {
        SheathingFace::WoodStructuralPanel {
            grade: PanelGrade::RatedSheathing,
            material: PanelMaterial::Osb,
            thickness: PanelThickness::T7_16,
            nail: CommonNail::N8d,
            spacing,
            face: FramingFace::TwoInch,
            blocked: true,
            inside_face_holdown: false,
        }
    }

    fn cases() -> Vec<In> {
        let mut both = In::simple_example();
        both.length_ft = 4.0;
        both.wind_lb = 1500.0;
        both.seismic_lb = 1500.0;
        both.side_b = Some(both.side_a.clone());
        both.g_override = Some(0.42);
        both.sds = Some(0.8);
        let portal = In { method: super::super::DesignMethod::PortalFrame, ..In::garage_door_example() };
        // A light bolt schedule and a short, heavily loaded pier.
        let mut tight = In { dead_plf: 400.0, seismic_lb: 0.0, wind_lb: 9000.0, ..In::simple_example() };
        tight.bolt_spacing_in = Some(24.0);
        vec![In::simple_example(), In::perforated_example(), In::force_transfer_example(), both, portal, tight]
    }

    fn numbers(r: &WoodShearwallResult) -> Vec<f64> {
        let checks = r.steps.iter().filter_map(|s| s.check.as_ref()).filter_map(|c| c.ratio);
        checks
            .chain([r.vn_plf, r.v_allow_wind_plf, r.v_allow_seismic_plf, r.governing_tension_lb, r.governing_compression_lb])
            .chain([r.deflection_wind_in, r.deflection_seismic_in])
            .collect()
    }

    #[test]
    fn typing_the_calculators_own_value_changes_nothing() {
        for i in cases() {
            let base = numbers(&evaluate(&i).unwrap());
            for a in assumed(&i) {
                let r = numbers(&evaluate(&set(&i, a.name, a.value)).unwrap());
                assert_eq!(r.len(), base.len());
                for (x, y) in r.iter().zip(&base) {
                    assert!((x - y).abs() < 1e-9, "{}: {x} against {y}", a.name);
                }
            }
        }
    }

    #[test]
    fn every_value_reaches_a_check() {
        // A sill bolt's embedment matters only when it is very short.
        let mut seen = Vec::new();
        for i in cases() {
            let base = numbers(&evaluate(&i).unwrap());
            for a in assumed(&i) {
                let r = numbers(&evaluate(&set(&i, a.name, a.value * if a.name == "embed" { 0.1 } else { 0.7 })).unwrap());
                if r.iter().zip(&base).any(|(x, y)| (x - y).abs() > 1e-9) {
                    seen.push(a.name);
                }
            }
        }
        // The strap's shape limit has no value of the sheet's own: blank is none.
        let i = In::force_transfer_example();
        if numbers(&evaluate(&set(&i, "strap_slim", 1.0)).unwrap()) != numbers(&evaluate(&i).unwrap()) {
            seen.push("strap_slim");
        }
        for (name, ..) in OwnValues::FIELDS {
            assert!(seen.contains(name), "{name} moves nothing");
        }
    }

    /// A vn typed for one nailing is not used for another, and typed vn and
    /// Ga stand for sheathing the table does not list.
    #[test]
    fn a_capacity_stays_with_its_sheathing() {
        let i = set(&In::simple_example(), "vn_a", 700.0);
        assert_eq!(evaluate(&i).unwrap().vn_plf, 700.0);
        let other = In { side_a: panel(EdgeSpacing::S4), ..i.clone() };
        let r = evaluate(&other).unwrap();
        assert_eq!(r.vn_plf, 980.0);
        assert!(r.assumptions.iter().any(|n| n.contains("@ 6 in") && n.contains("not used")), "{:?}", r.assumptions);
        // 3 in. nailing on 2x framing has no row.
        let bare = In { side_a: panel(EdgeSpacing::S3), ..In::simple_example() };
        assert!(evaluate(&bare).is_err());
        let r = evaluate(&set(&set(&bare, "vn_a", 1100.0), "ga_a", 24.0)).unwrap();
        assert_eq!((r.vn_plf, r.ga_kip_in), (1100.0, 24.0));
    }

    #[test]
    fn a_value_set_is_on_the_record_and_a_bad_one_is_refused() {
        let mut i = set(&In::simple_example(), "omega_e", 2.5);
        i.own.why = "tested wall".into();
        let r = evaluate(&i).unwrap();
        assert!(r.steps.iter().any(|s| s.title == crate::own::OWN_STEP && s.result.contains("2.5") && s.result.contains("tested wall")));
        assert!(r.steps.iter().any(|s| s.title.contains("Seismic unit shear") && s.formula.contains("2.5")));
        assert!(evaluate(&set(&i, "omega_e", 0.0)).is_err());
        assert!(evaluate(&set(&i, "cp", 1.2)).is_err());
        assert!(evaluate(&set(&i, "f_d", 0.0)).is_ok());
    }
}
