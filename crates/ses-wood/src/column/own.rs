//! The wood column's own-value list ([`crate::own`]) and what it assumes
//! where the engineer sets none.

use crate::own::{Assumed, Replaced, own_values};

use super::{Base, ColumnKind, WoodColumnInput, build_inner, look};

own_values! {
    cd_dead: Any, "CD", "Load duration factor, dead load", "";
    cd_live: Any, "CD", "Load duration factor, floor live load", "";
    cd_snow: Any, "CD", "Load duration factor, snow", "";
    cd_roof_live: Any, "CD", "Load duration factor, roof live load", "";
    cd_wind: Any, "CD", "Load duration factor, wind or seismic", "";
    ct: Any, "Ct", "Temperature factor, strength", "";
    ct_e: Any, "Ct", "Temperature factor, Emin", "";
    /// Of the plate or beam under the column, before CM.
    fc_perp_base: Any, "Fc⊥", "Fc⊥ of the plate under the column", "psi";
    cb: Any, "Cb", "Bearing area factor on the plate", "";
    other_fc: Any, "C", "Other factor on Fc", "";
    other_fb: Any, "C", "Other factor on Fb", "";
    fc: Stock, "Fc", "Compression value", "psi";
    fb: Stock, "Fb", "Bending value", "psi";
    fb_weak: Stock, "Fb", "Bending value, weak axis", "psi";
    ft: Stock, "Ft", "Tension value", "psi";
    e_min: Stock, "Emin", "Modulus for stability, strong axis", "psi";
    e_min_weak: Stock, "Emin", "Modulus for stability, weak axis", "psi";
    density_pcf: Stock, "γ", "Density", "pcf";
    cm_fc: Stock, "CM", "Wet service factor, Fc", "";
    cm_fb: Stock, "CM", "Wet service factor, Fb", "";
    cm_ft: Stock, "CM", "Wet service factor, Ft", "";
    cm_e: Stock, "CM", "Wet service factor, Emin", "";
    ci: Stock, "Ci", "Incising factor, Fc, Fb and Ft", "";
    ci_e: Stock, "Ci", "Incising factor, Emin", "";
    c: Stock, "c", "Column type constant", "";
    kf: Stock, "Kf", "Built-up column factor", "";
    b_in: Section, "b", "Actual narrow side", "in";
    d_in: Section, "d", "Actual wide side", "in";
    cf_fc: Section, "CF", "Size factor, Fc", "";
    cf_fb: Section, "CF", "Size or depth factor, Fb", "";
    cl: Section, "CL", "Beam stability factor on Fb", "";
    /// Before Kf.
    cp: Section, "CP", "Column stability factor", "";
}

impl WoodColumnInput {
    /// What the column is cut from: the key of [`OwnValues::stock`].
    pub fn stock_key(&self) -> String {
        match self.kind {
            ColumnKind::Sawn if self.post.is_timber() => format!("timber {} {}", self.species.short(), self.grade.label()),
            ColumnKind::Sawn | ColumnKind::BuiltUp => self.stock().label(),
            ColumnKind::Glulam => format!("glulam {}", self.glulam),
            ColumnKind::Scl => self.scl.clone(),
        }
    }

    /// The section's name: the key of [`OwnValues::section`].
    pub fn section_key(&self) -> String {
        build_inner(&self.bare()).map(|b| b.sec.label).unwrap_or_default()
    }

    /// This column with none of the engineer's values. SCL has no wet
    /// service values, so a wet one is taken dry.
    fn bare(&self) -> Self {
        WoodColumnInput { own: OwnValues::default(), wet: self.wet && self.kind != ColumnKind::Scl, ..self.clone() }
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
pub fn assumed(i: &WoodColumnInput) -> Vec<Assumed> {
    let bare = i.bare();
    let Ok(b) = build_inner(&bare) else { return Vec::new() };
    let (f, sec) = (&b.f, &b.sec);
    let mut out = Vec::new();
    let mut add = |name: &'static str, value: f64, why: String| out.push(Assumed { name, value, why });
    let cd = |key: &str| look("Table 2.3.2", &[key], "CD").unwrap_or(1.0);
    add("cd_dead", cd("permanent"), "NDS Table 2.3.2, permanent load".into());
    add("cd_live", cd("ten_years"), "NDS Table 2.3.2, ten years: occupancy live load".into());
    add("cd_snow", cd("two_months"), "NDS Table 2.3.2, two months: snow".into());
    add("cd_roof_live", cd("seven_days"), "NDS Table 2.3.2, seven days: construction and roof live load".into());
    add("cd_wind", cd("ten_minutes"), "NDS Table 2.3.2, ten minutes: wind and earthquake".into());
    let temp = format!("NDS Table 2.3.3, {}", i.temperature.label());
    add("ct", f.ct, temp.clone());
    add("ct_e", f.ct_for_e(), temp);
    if i.base != Base::Concrete {
        add("fc_perp_base", i.base.fc_perp(), "NDS Supplement Table 4A, No.2 plate of the species picked".into());
        add("cb", 1.0, "NDS 3.10.4, a plate that ends at the column; safe elsewhere".into());
    }
    add("other_fc", 1.0, "no other factor".into());
    add("other_fb", 1.0, "no other factor".into());
    add("fc", f.fc, f.source.clone());
    add("fb", f.fb, f.source.clone());
    if matches!(i.kind, ColumnKind::Sawn | ColumnKind::BuiltUp) {
        add("fb_weak", f.fb_weak, format!("{}, with no flat use increase taken", f.source));
    }
    add("ft", f.ft, f.source.clone());
    add("e_min", f.e_min, f.source.clone());
    add("e_min_weak", b.e_min_weak, f.source.clone());
    add("density_pcf", if sec.area > 0.0 { sec.weight_plf * 144.0 / sec.area } else { 0.0 }, "the weight SES uses for this material".into());
    let service = if i.wet && !bare.wet { "dry: the maker gives no wet service value" } else if i.wet { "wet service" } else { "dry service" };
    for (name, v) in [("cm_fc", f.cm_fc), ("cm_fb", f.cm_fb), ("cm_ft", b.cm_ft), ("cm_e", f.cm_e)] {
        add(name, v, service.into());
    }
    let sawn = matches!(i.kind, ColumnKind::Sawn | ColumnKind::BuiltUp);
    let incised = if i.incised && sawn { "NDS 4.3.8, incised" } else { "not incised" };
    add("ci", f.ci_fc, incised.into());
    add("ci_e", f.ci_e, incised.into());
    add("c", f.c, if sawn { "NDS 3.7.1, sawn lumber" } else { "NDS 3.7.1, glulam and structural composite lumber" }.into());
    if i.kind == ColumnKind::BuiltUp {
        add("kf", b.kf_table, "NDS 15.3.2, for how the plies are joined; it applies across the plies only".into());
    }
    add("b_in", sec.b, "the dressed or listed size".into());
    add("d_in", sec.d, "the dressed or listed size".into());
    if sawn {
        add("cf_fc", f.cf_fc, "NDS Supplement, for this size".into());
    }
    add("cf_fb", f.cf_fb, if i.kind == ColumnKind::Scl { "the maker's depth factor" } else { "NDS Supplement, for this size" }.into());
    add("cl", 1.0, "NDS 4.4.1, held against rolling when d/b is 2 or less".into());
    // CP differs by combination: D + L, which every column has.
    let fc_star = f.fc * cd("ten_years") * f.cm_fc * f.ct * f.cf_fc * f.ci_fc;
    add("cp", super::cp(f.fce_weak.map_or(f.fce_strong, |w| w.min(f.fce_strong)), fc_star, f.c, 1.0), "NDS Eq. 3.7-1 at CD = 1.0; each combination has its own".into());
    out
}

/// Every value of the engineer's this member is checked with, beside what
/// the calculator would have used.
pub(super) fn replaced(i: &WoodColumnInput) -> Vec<Replaced> {
    let now = i.own_now();
    if OwnValues::FIELDS.iter().all(|(n, ..)| now.get(n).is_none()) { Vec::new() } else { now.replaced(&assumed(i)) }
}

#[cfg(test)]
mod tests {
    use super::super::{Ply, check_column, size_options};
    use super::*;

    fn post() -> WoodColumnInput {
        WoodColumnInput { ecc_in: 1.0, ..WoodColumnInput::default() }
    }

    fn with(base: &WoodColumnInput, name: &str, v: f64) -> WoodColumnInput {
        let mut i = base.clone();
        *i.own.slot(name).expect("a field") = Some(v);
        i.claim(name);
        i
    }

    /// Typing the calculator's own value changes nothing, for every box.
    #[test]
    fn the_calculators_own_value_typed_in_changes_nothing() {
        let built_up = WoodColumnInput { kind: ColumnKind::BuiltUp, ply: Ply::P2x6, wet: true, incised: true, base: Base::SpfPlate, ..post() };
        for base in [post(), built_up, WoodColumnInput { kind: ColumnKind::Glulam, width_in: 5.125, depth_in: 6.0, ..post() }] {
            let was = check_column(&base).unwrap();
            for a in assumed(&base).iter().filter(|a| a.name != "cp") {
                let now = check_column(&with(&base, a.name, a.value)).unwrap();
                for (x, y) in now.items.iter().zip(&was.items) {
                    assert!((x.ratio - y.ratio).abs() < 1e-9, "{}: {} {} against {}", a.name, x.name, x.ratio, y.ratio);
                }
            }
        }
    }

    /// Half of any strength value or factor uses the column up more.
    #[test]
    fn each_factor_reaches_its_check() {
        let base = WoodColumnInput { base: Base::SpfPlate, kind: ColumnKind::BuiltUp, ..post() };
        let was = check_column(&base).unwrap();
        let ratio = |r: &super::super::WoodColumnResult, item: &str| r.items.iter().find(|i| i.name == item).unwrap().ratio;
        for a in assumed(&base) {
            let item = match a.name {
                "fc_perp_base" | "cb" => "Bearing",
                "d_in" | "b_in" => "Slenderness ℓe/d",
                // Dead alone, and live and roof live, do not govern here;
                // tension needs uplift, and weight pulls the other way.
                "cd_dead" | "cd_live" | "cd_roof_live" | "cd_wind" | "fb_weak" | "ft" | "cm_ft" | "density_pcf" => continue,
                // Strong axis stiffness and weak axis stiffness both reach
                // the interaction.
                _ => "Compression and bending",
            };
            let now = check_column(&with(&base, a.name, a.value / 2.0)).unwrap();
            assert!(ratio(&now, item) > ratio(&was, item) + 1e-6, "{}: {} against {}", a.name, ratio(&now, item), ratio(&was, item));
        }
    }

    #[test]
    fn a_value_stays_with_the_member_it_was_typed_for() {
        let i = with(&post(), "fc", 9000.0);
        let bare = size_options(&post());
        for (a, b) in size_options(&i).iter().zip(&bare).filter(|(a, _)| a.family == "Glulam" || a.family == "PSL") {
            assert_eq!(a.ratio, b.ratio, "{}", a.label);
        }
        let other = WoodColumnInput { species: crate::Species::HemFir, ..i };
        assert!(check_column(&other).unwrap().notes.iter().any(|n| n.contains("is not used")));
    }
}
