//! The stud wall's own-value list ([`crate::own`]) and what it assumes
//! where the engineer sets none.

use crate::own::{Assumed, Replaced, own_values};

use super::{StudInput, look, section_and_factors, stance};

own_values! {
    cd_dead: Any, "CD", "Load duration factor, dead load", "";
    cd_live: Any, "CD", "Load duration factor, floor live load", "";
    cd_snow: Any, "CD", "Load duration factor, snow", "";
    cd_roof_live: Any, "CD", "Load duration factor, roof live load", "";
    cd_wind: Any, "CD", "Load duration factor, wind or seismic", "";
    ct: Any, "Ct", "Temperature factor, strength", "";
    ct_e: Any, "Ct", "Temperature factor, E and Emin", "";
    ke: Any, "Ke", "Effective length factor", "";
    cr: Any, "Cr", "Repetitive member factor, studs", "";
    cr_king: Any, "Cr", "Repetitive member factor, kings", "";
    /// Of the plate, before CM.
    fc_perp: Any, "Fc⊥", "Fc⊥ of the plate", "psi";
    cm_perp: Any, "CM", "Wet service factor, Fc⊥", "";
    cb: Any, "Cb", "Bearing area factor on the plate", "";
    defl_share: Any, "kW", "Part of the wind that deflection takes", "";
    other_fc: Any, "C", "Other factor on Fc", "";
    other_fb: Any, "C", "Other factor on Fb", "";
    fc: Stock, "Fc", "Compression value", "psi";
    fb: Stock, "Fb", "Bending value", "psi";
    fv: Stock, "Fv", "Shear value", "psi";
    e: Stock, "E", "Modulus of elasticity", "psi";
    e_min: Stock, "Emin", "Modulus for stability", "psi";
    cm_fc: Stock, "CM", "Wet service factor, Fc", "";
    cm_fb: Stock, "CM", "Wet service factor, Fb", "";
    cm_fv: Stock, "CM", "Wet service factor, Fv", "";
    cm_e: Stock, "CM", "Wet service factor, E and Emin", "";
    ci: Stock, "Ci", "Incising factor, Fc, Fb and Fv", "";
    ci_e: Stock, "Ci", "Incising factor, E and Emin", "";
    c: Stock, "c", "Column type constant", "";
    b_in: Section, "b", "Actual thickness", "in";
    d_in: Section, "d", "Actual depth", "in";
    cf_fc: Section, "CF", "Size factor, Fc", "";
    cf_fb: Section, "CF", "Size factor, Fb", "";
    cl: Section, "CL", "Beam stability factor on Fb", "";
    cp: Section, "CP", "Column stability factor", "";
}

impl StudInput {
    /// What the studs are cut from: the key of [`OwnValues::stock`].
    pub fn stock_key(&self) -> String {
        self.stock().label()
    }

    /// The stud's size and lumber: the key of [`OwnValues::section`].
    pub fn section_key(&self) -> String {
        format!("{} {}", self.nominal.label(), self.stock_key())
    }

    fn bare(&self) -> Self {
        StudInput { own: OwnValues::default(), ..self.clone() }
    }

    /// The engineer's values that go with this stud.
    pub fn own_now(&self) -> OwnValues {
        if self.own.is_blank() { self.own.clone() } else { self.own.live(&self.stock_key(), &self.section_key()) }
    }

    /// `name` was just typed: it goes with the stud on the sheet now.
    pub fn claim(&mut self, name: &str) {
        let (stock, section) = (self.stock_key(), self.section_key());
        self.own.claim(name, &stock, &section);
    }

    /// Values typed for another stud, which this check leaves out.
    pub fn left_out(&self) -> Vec<(&'static str, &'static str, String)> {
        if self.own.is_blank() { Vec::new() } else { self.own.left_out(&self.stock_key(), &self.section_key()) }
    }
}

/// The calculator's own value for every field, with where it comes from: what
/// a blank box means on this sheet.
pub fn assumed(i: &StudInput) -> Vec<Assumed> {
    let i = i.bare();
    let Ok((sec, f)) = section_and_factors(&i) else { return Vec::new() };
    let mut out = Vec::new();
    let mut add = |name: &'static str, value: f64, why: &str| out.push(Assumed { name, value, why: why.into() });
    let cd = |key: &str| look("Table 2.3.2", &[key], "CD").unwrap_or(1.0);
    add("cd_dead", cd("permanent"), "NDS Table 2.3.2, permanent load");
    add("cd_live", cd("ten_years"), "NDS Table 2.3.2, ten years: occupancy live load");
    add("cd_snow", cd("two_months"), "NDS Table 2.3.2, two months: snow");
    add("cd_roof_live", cd("seven_days"), "NDS Table 2.3.2, seven days: construction and roof live load");
    add("cd_wind", cd("ten_minutes"), "NDS Table 2.3.2, ten minutes: wind and earthquake");
    let temp = format!("NDS Table 2.3.3, {}", i.temperature.label());
    add("ct", f.ct, &temp);
    add("ct_e", f.ct_e, &temp);
    add("ke", f.ke, "NDS Table G1, pinned at both plates");
    add("cr", f.cr, if f.cr > 1.0 { "NDS 4.3.9, sheathed studs at 24 in or less" } else { "NDS 4.3.9, not sheathed, or over 24 in apart" });
    add("cr_king", 1.0, "NDS 4.3.9, one or two kings; 1.15 from three kings up");
    add("fc_perp", f.fc_perp, "NDS Supplement Table 4A, No.2 plate of the species picked");
    let service = if i.wet { "wet service" } else { "dry service" };
    add("cm_perp", f.cm_perp, service);
    add("cb", f.cb, "NDS 3.10.4, a stud at the end of its plate; safe elsewhere");
    add("defl_share", f.defl_share, "IBC Table 1604.3, note on components and cladding wind");
    add("other_fc", 1.0, "no other factor");
    add("other_fb", 1.0, "no other factor");
    for (name, v) in [("fc", f.fc), ("fb", f.fb), ("fv", f.fv), ("e", f.e), ("e_min", f.e_min)] {
        add(name, v, &f.source);
    }
    for (name, v) in [("cm_fc", f.cm_fc), ("cm_fb", f.cm_fb), ("cm_fv", f.cm_fv), ("cm_e", f.cm_e)] {
        add(name, v, service);
    }
    let incised = if i.incised { "NDS 4.3.8, incised" } else { "not incised" };
    add("ci", f.ci, incised);
    add("ci_e", f.ci_e, incised);
    add("c", f.c, "NDS 3.7.1, sawn lumber");
    add("b_in", sec.b, "the dressed size");
    add("d_in", sec.d, "the dressed size");
    add("cf_fc", f.cf_fc, "NDS Supplement, for this size");
    add("cf_fb", f.cf_fb, "NDS Supplement, for this size");
    // CP and CL differ by combination: those of D + L.
    let st = stance(&i, &sec, &f, i.height_ft, i.sheathed);
    let one = cd("ten_years");
    add("cl", super::beam_stability(st.rb, f.e_min_adj(), f.fb_star(one) * f.cr), if i.sheathed { "NDS 4.4.1, the sheathing holds the compression edge" } else { "NDS Eq. 3.3-6 at CD = 1.0; each combination has its own" });
    add("cp", super::column_stability(st.fce, f.fc_star(one), f.c), "NDS Eq. 3.7-1 at CD = 1.0; each combination has its own");
    out
}

/// Every value of the engineer's this wall is checked with, beside what the
/// calculator would have used.
pub(super) fn replaced(i: &StudInput) -> Vec<Replaced> {
    let now = i.own_now();
    if OwnValues::FIELDS.iter().all(|(n, ..)| now.get(n).is_none()) { Vec::new() } else { now.replaced(&assumed(i)) }
}
