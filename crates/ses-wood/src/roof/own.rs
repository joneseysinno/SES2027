//! The roof framing sheet's own-value list ([`crate::own`]) and what it
//! assumes where the engineer sets none.

use crate::beam::look;
use crate::lumber::{lumber, size_factors, width_class};
use crate::own::{Assumed, own_values};

use super::{RoofInput, dense, hanger_of, nail_value};

own_values! {
    cd_dead: Any, "CD", "Load duration factor, dead load", "";
    cd_live: Any, "CD", "Load duration factor, attic live load", "";
    cd_snow: Any, "CD", "Load duration factor, snow", "";
    cd_roof_live: Any, "CD", "Load duration factor, roof live load", "";
    cd_wind: Any, "CD", "Load duration factor, wind", "";
    /// Of the plate under the member.
    fc_perp: Any, "Fc⊥", "Fc⊥ at the plate", "psi";
    tie_up_lb: Any, "Tup", "Allowable uplift of one tie", "lb";
    nail_z_lb: Any, "Z", "Ledger fastener, lateral value at CD = 1", "lb";
    fb: Stock, "Fb", "Bending value", "psi";
    fv: Stock, "Fv", "Shear value", "psi";
    e: Stock, "E", "Modulus of elasticity", "psi";
    e_min: Stock, "Emin", "Modulus for stability", "psi";
    cr: Any, "Cr", "Repetitive member factor", "";
    lu_up_ft: Any, "lu", "Bottom edge unbraced length in uplift, along the slope", "ft";
    cf: Section, "CF", "Size factor, Fb", "";
    hanger_down_lb: Section, "Hdn", "Allowable download of the rafter hanger", "lb";
    hanger_up_lb: Section, "Hup", "Allowable uplift of the rafter hanger", "lb";
}

impl RoofInput {
    pub fn stock_key(&self) -> String {
        self.stock().label()
    }

    pub fn section_key(&self) -> String {
        self.nominal.label().into()
    }

    /// The engineer's values that go with the member on the sheet.
    pub fn own_now(&self) -> OwnValues {
        if self.own.is_blank() { self.own.clone() } else { self.own.live(&self.stock_key(), &self.section_key()) }
    }

    /// `name` was just typed: it goes with the member on the sheet now.
    pub fn claim(&mut self, name: &str) {
        let (stock, section) = (self.stock_key(), self.section_key());
        self.own.claim(name, &stock, &section);
    }

    pub fn left_out(&self) -> Vec<(&'static str, &'static str, String)> {
        if self.own.is_blank() { Vec::new() } else { self.own.left_out(&self.stock_key(), &self.section_key()) }
    }
}

/// The calculator's own value for every field, with where it comes from.
pub fn assumed(i: &RoofInput) -> Vec<Assumed> {
    let mut out = Vec::new();
    let mut add = |name: &'static str, value: f64, why: &str| out.push(Assumed { name, value, why: why.into() });
    let cd = |key: &str| look("Table 2.3.2", &[key], "CD").unwrap_or(1.0);
    add("cd_dead", cd("permanent"), "NDS Table 2.3.2, permanent load");
    add("cd_live", cd("ten_years"), "NDS Table 2.3.2, ten years: occupancy live load");
    add("cd_snow", cd("two_months"), "NDS Table 2.3.2, two months: snow");
    add("cd_roof_live", cd("seven_days"), "NDS Table 2.3.2, seven days: roof live load");
    add("cd_wind", cd("ten_minutes"), "NDS Table 2.3.2, ten minutes: wind");
    add("fc_perp", crate::values(i.plate_species, crate::Grade::No2).fc_perp, "NDS Supplement Table 4A, the plate species picked");
    if i.kind.has_ledger()
        && let Ok(z) = nail_value(i)
    {
        add("nail_z_lb", z.z, "NDS Table 12.3.1A yield equations for the nail picked");
    }
    if i.sizes_member() {
        let d = crate::SawnSection::from_nominal(i.nominal).d;
        if let (Ok(v), Ok(cf)) = (lumber(&i.stock(), width_class(d)), size_factors(&i.stock(), width_class(d), false)) {
            add("fb", v.fb, "NDS Supplement Table 4A or 4B");
            add("fv", v.fv, "NDS Supplement Table 4A or 4B");
            add("e", v.e, "NDS Supplement Table 4A or 4B");
            add("e_min", v.e_min, "NDS Supplement Table 4A or 4B");
            add("cf", cf.fb, "NDS Supplement Table 4A size factor");
        }
        let rep = if i.spacing_in <= 24.0 { "repetitive" } else { "other" };
        add("cr", look("4.3.9", &[rep], "Cr").unwrap_or(1.0), "NDS 4.3.9: three or more joined by sheathing, 24 in or less apart");
        add("lu_up_ft", i.span_ft / i.cos(), "the whole rafter, along the slope: nothing holds its bottom edge");
        if let Some(h) = hanger_of(i) {
            let dense = dense(i.species);
            add("hanger_down_lb", h.down(dense, cd("two_months"), i.slope_in12 > 12.0), &format!("Simpson C-C-2026 p. 126, {} at 115 (snow); other durations use their own column", h.model));
            add("hanger_up_lb", h.up(dense), &format!("Simpson C-C-2026 p. 126, {}", h.model));
        }
    }
    out
}
