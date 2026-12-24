//! The wood beam's own-value list ([`crate::own`]) and what it assumes
//! where the engineer sets none.

use crate::own::{Assumed, Replaced, own_values};

use super::{Factors, Geometry, MemberKind, WoodBeamInput, WoodBeamResult, check_beam, factor_lengths, factors, first_layout, look, named_section, section_of};

own_values! {
    cd_dead: Any, "CD", "Load duration factor, dead load", "";
    cd_live: Any, "CD", "Load duration factor, floor live load", "";
    cd_snow: Any, "CD", "Load duration factor, snow", "";
    cd_roof_live: Any, "CD", "Load duration factor, roof live load", "";
    ct: Any, "Ct", "Temperature factor, strength", "";
    ct_e: Any, "Ct", "Temperature factor, E and Emin", "";
    cb: Any, "Cb", "Bearing area factor", "";
    kcr: Any, "Kcr", "Creep factor", "";
    fc_perp_support: Any, "Fc⊥", "Fc⊥ of the studs or plates", "psi";
    /// Any factor on Fb this sheet has no box for (Cfu, Cc, CI).
    other_fb: Any, "C", "Other factor on Fb", "";
    /// Any factor on Fv this sheet has no box for (Cvr).
    other_fv: Any, "C", "Other factor on Fv", "";
    fb: Stock, "Fb", "Bending value", "psi";
    /// Fb with the top edge in tension, over a support.
    fb_neg: Stock, "Fb−", "Bending value, top edge in tension", "psi";
    fv: Stock, "Fv", "Shear value", "psi";
    fc_perp: Stock, "Fc⊥", "Bearing value", "psi";
    e: Stock, "E", "Modulus of elasticity", "psi";
    e_min: Stock, "Emin", "Modulus for stability", "psi";
    /// Set: shear deflection is added with it.
    g_shear: Stock, "G", "Shear modulus", "psi";
    density_pcf: Stock, "γ", "Density", "pcf";
    cm_fb: Stock, "CM", "Wet service factor, Fb", "";
    cm_fv: Stock, "CM", "Wet service factor, Fv", "";
    cm_fc_perp: Stock, "CM", "Wet service factor, Fc⊥", "";
    cm_e: Stock, "CM", "Wet service factor, E and Emin", "";
    ci: Stock, "Ci", "Incising factor, Fb and Fv", "";
    ci_e: Stock, "Ci", "Incising factor, E and Emin", "";
    cr: Stock, "Cr", "Repetitive member factor", "";
    /// The whole width (every ply), in place of the dressed one.
    b_in: Section, "b", "Actual width", "in";
    d_in: Section, "d", "Actual depth", "in";
    cf: Section, "CF", "Size factor", "";
    cv: Section, "CV", "Volume factor", "";
    cl: Section, "CL", "Beam stability factor, top edge", "";
    cl_bottom: Section, "CL", "Beam stability factor, bottom edge", "";
    le_ft: Section, "ℓe", "Effective length, top edge", "ft";
    le_bottom_ft: Section, "ℓe", "Effective length, bottom edge", "ft";
}

/// `serde` helper: nothing set, so nothing stored.
pub(super) fn is_blank(o: &OwnValues) -> bool {
    o.is_blank()
}

impl WoodBeamInput {
    /// What the plies, timber or product is cut from: the key of
    /// [`OwnValues::stock`].
    pub fn stock_key(&self) -> String {
        match self.member {
            MemberKind::Sawn => self.stock().label(),
            MemberKind::Timber => format!("timber {} {}", self.species.short(), self.grade.label()),
            MemberKind::Glulam => format!("glulam {}", self.glulam),
            MemberKind::Scl => self.scl.clone(),
        }
    }

    /// The section's name: the key of [`OwnValues::section`].
    pub fn section_key(&self) -> String {
        named_section(self).map(|(s, _)| s.label).unwrap_or_default()
    }

    /// The engineer's values that go with this member.
    pub fn own_now(&self) -> OwnValues {
        if self.own.is_blank() { self.own.clone() } else { self.own.live(&self.stock_key(), &self.section_key()) }
    }

    /// `name` was just typed: it goes with the member on the sheet now.
    pub fn claim(&mut self, name: &str) {
        let (stock, section) = (self.stock_key(), self.section_key());
        self.own.claim(name, &stock, &section);
    }

    /// Values typed for another member, which this check leaves out: name,
    /// label, and the member they were typed for.
    pub fn left_out(&self) -> Vec<(&'static str, &'static str, String)> {
        if self.own.is_blank() { Vec::new() } else { self.own.left_out(&self.stock_key(), &self.section_key()) }
    }
}

/// The calculator's own value for every field, with where it comes from: what
/// a blank box means on this sheet.
pub fn assumed(i: &WoodBeamInput) -> Vec<Assumed> {
    let mut bare = i.clone();
    bare.own = OwnValues::default();
    // SCL has no wet service values, so a wet one is only checked with the
    // engineer's: show the dry numbers beside them.
    let dry_scl = bare.member == MemberKind::Scl && bare.wet;
    bare.wet &= !dry_scl;
    let ran = check_beam(&bare).ok();
    let (sec, f): (_, Factors) = match &ran {
        Some(r) => (r.section.clone(), r.factors.clone()),
        None => {
            let Ok((sec, product)) = section_of(&bare) else { return Vec::new() };
            let g: Geometry = first_layout(&bare);
            let (l, longest) = factor_lengths(&g.line);
            let Ok(f) = factors(&bare, &sec, product, l, longest) else { return Vec::new() };
            (sec, f)
        }
    };
    let mut out = Vec::new();
    let mut add = |name: &'static str, value: f64, why: String| out.push(Assumed { name, value, why });
    let cd = |key: &str| look("Table 2.3.2", &[key], "CD").unwrap_or(1.0);
    add("cd_dead", cd("permanent"), "NDS Table 2.3.2, permanent load".into());
    add("cd_live", cd("ten_years"), "NDS Table 2.3.2, ten years: occupancy live load".into());
    add("cd_snow", cd("two_months"), "NDS Table 2.3.2, two months: snow".into());
    add("cd_roof_live", cd("seven_days"), "NDS Table 2.3.2, seven days: construction and roof live load".into());
    let temp = format!("NDS Table 2.3.3, {}", i.temperature.label());
    add("ct", f.ct, temp.clone());
    add("ct_e", f.ct_for_e(), temp);
    add("cb", 1.0, "NDS 3.10.4, bearing at a member end; taken at every support, which is safe".into());
    add("kcr", f.kcr, format!("NDS 3.5.2, {}", if bare.wet { "wet" } else { "dry" }));
    add("other_fb", 1.0, "no other factor".into());
    add("other_fv", 1.0, "no other factor".into());
    if let Some((v, sp)) = i.in_order().iter().find_map(|(_, s)| super::support_fc_perp(s)) {
        add("fc_perp_support", v, format!("NDS Supplement, {sp}: the species picked at each support"));
    }
    let product = section_of(&bare).ok().and_then(|(_, p)| p);
    let table = match (product, i.member) {
        (Some(p), _) => format!("{}, {}", p.source, p.label),
        (None, MemberKind::Timber) => format!("NDS Supplement Table 4D, {} {}", i.species.short(), i.grade.label()),
        (None, _) => format!("NDS Supplement, {}", i.stock().label()),
    };
    add("fb", f.fb, table.clone());
    if let Some(h) = f.hogging {
        add("fb_neg", h.fb, table.clone());
    }
    add("fv", f.fv, table.clone());
    add("fc_perp", f.fc_perp, table.clone());
    add("e", f.e, table.clone());
    add("e_min", f.e_min, table.clone());
    if let Some(p) = product.filter(|p| i.member == MemberKind::Scl && p.g_shear > 0.0) {
        add("g_shear", p.g_shear, table.clone());
    }
    add("density_pcf", if sec.area > 0.0 { sec.weight_plf * 144.0 / sec.area } else { 0.0 }, "the weight SES uses for this material".into());
    let service = if dry_scl { "dry: the maker gives no wet service value" } else if bare.wet { "wet service" } else { "dry service" };
    for (name, v) in [("cm_fb", f.cm_fb), ("cm_fv", f.cm_fv), ("cm_fc_perp", f.cm_fc_perp), ("cm_e", f.cm_e)] {
        add(name, v, service.into());
    }
    let incised = if i.incised && f.ci_e < 1.0 { "NDS 4.3.8, incised" } else { "not incised" };
    add("ci", f.ci_fb, incised.into());
    add("ci_e", f.ci_e, incised.into());
    add("cr", f.cr, if f.cr > 1.0 && i.spacing_in.is_some() { "NDS 4.3.9, joists 24 in or less apart under sheathing".into() } else if f.cr > 1.0 { "three or more plies share the load".into() } else { "not taken as repetitive".into() });
    add("b_in", sec.b, "the dressed or listed width".into());
    add("d_in", sec.d, "the dressed or listed depth".into());
    match i.member {
        MemberKind::Sawn | MemberKind::Timber => add("cf", f.cf, "NDS Supplement, for this depth and width".into()),
        MemberKind::Glulam => add("cv", f.cv, "NDS 5.3.6, for this span and section".into()),
        MemberKind::Scl => add("cv", f.cv, "the maker's depth factor".into()),
    }
    // CL differs by combination: the one that governs bending.
    let governing = |r: &WoodBeamResult, hogging: bool| {
        r.combos
            .iter()
            .flat_map(|c| &c.bends)
            .filter(|b| b.hogging == hogging)
            .max_by(|a, b| a.ratio.total_cmp(&b.ratio))
            .map(|b| b.cl)
    };
    let braced = |le: f64| if le <= 0.0 { "braced along its length" } else { "NDS Eq. 3.3-6, the combination that governs" };
    if let Some(cl) = ran.as_ref().and_then(|r| governing(r, false)) {
        add("cl", cl, braced(f.le_in).into());
    }
    add("le_ft", f.le_in / 12.0, if f.le_in > 0.0 { "NDS Table 3.3.3 for ℓu, any loading".into() } else { "braced along its length".into() });
    if let Some(h) = f.hogging {
        if let Some(cl) = ran.as_ref().and_then(|r| governing(r, true)) {
            add("cl_bottom", cl, braced(h.le_in).into());
        }
        add("le_bottom_ft", h.le_in / 12.0, if h.le_in > 0.0 { "NDS Table 3.3.3 for ℓu, any loading".into() } else { "braced along its length".into() });
    }
    out
}

/// Every value of the engineer's this member is checked with, beside what
/// the calculator would have used.
pub(super) fn replaced(i: &WoodBeamInput) -> Vec<Replaced> {
    let now = i.own_now();
    if OwnValues::FIELDS.iter().all(|(n, ..)| now.get(n).is_none()) { Vec::new() } else { now.replaced(&assumed(i)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_calc::loads::{CaseAmount, TypedLoad};

    use crate::beam::{SizeTry, Support, Temperature, size_options};

    fn header() -> WoodBeamInput {
        let floor = TypedLoad { width_ft: 7.0, cases: vec![CaseAmount::new("dead", 15.0, "psf"), CaseAmount::new("live", 40.0, "psf")], ..TypedLoad::default() };
        WoodBeamInput { kept: true, unbraced_ft: 6.0, loads: vec![floor], ..WoodBeamInput::default() }
    }

    fn with(name: &str, v: f64) -> WoodBeamInput {
        let mut i = header();
        *i.own.slot(name).expect("a field") = Some(v);
        i.claim(name);
        i
    }

    /// Typing the calculator's own value changes nothing, for every box:
    /// each reaches the same place in the check that its default does.
    #[test]
    fn the_calculators_own_value_typed_in_changes_nothing() {
        let supports = [0.0, 8.0, 14.0].map(|x| Support { x_ft: x, ..Support::default() }).to_vec();
        for base in [header(), WoodBeamInput { wet: true, supports, ..header() }] {
            let was = check_beam(&base).unwrap();
            for a in assumed(&base) {
                // CL is worked for each combination, so one number for all
                // may be on the safe side of the others.
                if a.name.starts_with("cl") {
                    continue;
                }
                let mut i = base.clone();
                *i.own.slot(a.name).unwrap() = Some(a.value);
                i.claim(a.name);
                let now = check_beam(&i).unwrap();
                assert!((now.ratio - was.ratio).abs() < 1e-9, "{}: {} against {}", a.name, now.ratio, was.ratio);
                assert_eq!(now.combos.len(), was.combos.len());
                for (x, y) in now.combos.iter().zip(&was.combos) {
                    assert!((x.bending_ratio - y.bending_ratio).abs() < 1e-9 && (x.shear_ratio - y.shear_ratio).abs() < 1e-9, "{}", a.name);
                }
            }
        }
    }

    /// Half of each factor moves the check the way the factor says.
    #[test]
    fn each_factor_reaches_its_check() {
        let was = check_beam(&header()).unwrap();
        let halved = |name: &str| check_beam(&with(name, assumed(&header()).iter().find(|a| a.name == name).unwrap().value / 2.0)).unwrap();
        // CL falls less than half as Fb does, so compare Fb* there.
        for name in ["fb", "cm_fb", "cf", "cr", "other_fb"] {
            let c = &halved(name).combos[0].bends[0];
            assert!((c.fb_star / was.combos[0].bends[0].fb_star - 0.5).abs() < 1e-9, "{name}");
        }
        for name in ["fv", "cm_fv", "other_fv"] {
            assert!((halved(name).combos[0].shear_ratio / was.combos[0].shear_ratio - 2.0).abs() < 1e-9, "{name}");
        }
        for name in ["e", "cm_e", "ct_e", "ci_e"] {
            assert!((halved(name).deflection.ei / was.deflection.ei - 0.5).abs() < 1e-9, "{name}");
        }
        for name in ["fc_perp", "cm_fc_perp", "cb"] {
            assert!(halved(name).bearings[0].fc_perp < was.bearings[0].fc_perp, "{name}");
        }
        assert_eq!(check_beam(&with("cl", 0.7)).unwrap().combos[0].cl, 0.7);
        assert_eq!(check_beam(&with("cd_live", 0.9)).unwrap().combos.iter().find(|c| c.name == "D + L").unwrap().cd, 0.9);
    }

    #[test]
    fn a_value_stays_with_the_member_it_was_typed_for() {
        let mut i = with("fb", 5000.0);
        // Another species: left out, and said so.
        i.species = crate::Species::HemFir;
        let r = check_beam(&i).unwrap();
        assert!(r.factors.fb < 5000.0 && r.notes.iter().any(|n| n.contains("is not used")), "{:?}", r.notes);
        // The glulam rows of the sizing table are not helped by it.
        let tries = [SizeTry::Glulam { glulam: "24F-V4".into() }];
        let (a, b) = (size_options(&with("fb", 5000.0), &tries), size_options(&header(), &tries));
        assert_eq!(a.iter().map(|o| o.ratio).collect::<Vec<_>>(), b.iter().map(|o| o.ratio).collect::<Vec<_>>());
        // Typing another value for the new species drops the old one.
        i.own.fv = Some(200.0);
        i.claim("fv");
        assert_eq!((i.own.fb, i.own.fv), (None, Some(200.0)));
    }

    #[test]
    fn a_changed_value_is_on_the_sheet_with_its_reason() {
        let mut i = with("cd_snow", 1.0);
        i.own.why = "Snow stays all winter".into();
        let r = check_beam(&i).unwrap();
        let s = r.steps.iter().find(|s| s.title == "Values set by the engineer").expect("a step");
        assert!(s.subst.contains("1.15") && s.result.contains("Snow stays all winter"), "{s:?}");
        assert!(check_beam(&header()).unwrap().steps.iter().all(|s| s.title != "Values set by the engineer"));
    }

    #[test]
    fn heat_takes_ct_from_the_table() {
        let f = |temperature, wet| check_beam(&WoodBeamInput { temperature, wet, ..header() }).unwrap().factors;
        let hot = f(Temperature::To125, false);
        assert_eq!((hot.ct, hot.ct_for_e()), (0.8, 0.9));
        let steam = f(Temperature::To150, true);
        assert_eq!((steam.ct, steam.ct_for_e()), (0.5, 0.9));
    }
}
