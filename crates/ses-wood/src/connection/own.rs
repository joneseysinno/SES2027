//! The connection's own-value list ([`crate::own`]) and what it assumes
//! where the engineer sets none.

use crate::own::{Assumed, Replaced, own_values};

use super::{ConnectionInput, Kind, Layout, fasteners, hardware};

own_values! {
    cd_dead: Any, "CD", "Load duration factor, dead load", "";
    cd_live: Any, "CD", "Load duration factor, floor live load", "";
    cd_snow: Any, "CD", "Load duration factor, snow", "";
    cd_roof_live: Any, "CD", "Load duration factor, roof live load", "";
    cd_wind: Any, "CD", "Load duration factor, wind or seismic", "";
    cm: Any, "CM", "Wet service factor, lateral", "";
    cm_w: Any, "CM", "Wet service factor, withdrawal", "";
    ct: Any, "Ct", "Temperature factor", "";
    other: Any, "C", "Other factor on lateral load", "";
    fyb: Stock, "Fyb", "Bending yield strength of the fastener", "psi";
    fem: Stock, "Fem", "Dowel bearing strength, main member", "psi";
    fes: Stock, "Fes", "Dowel bearing strength, side member", "psi";
    w: Stock, "W", "Withdrawal value", "lb/in";
    wh: Stock, "WH", "Head pull-through value", "lb";
    cg: Section, "Cg", "Group action factor", "";
    c_delta: Section, "CΔ", "Geometry factor", "";
    hw_down: Stock, "P", "Connector download", "lb";
    hw_up: Stock, "U", "Connector uplift", "lb";
    /// Tension of a strap, shear of an angle, side force of a base or cap.
    hw_side: Stock, "F", "Connector tension, shear or side load", "lb";
}

impl ConnectionInput {
    /// What the joint is made of: the key of [`OwnValues::stock`].
    pub fn stock_key(&self) -> String {
        if self.kind == Kind::Fasteners {
            format!("{} in {}", fasteners::size_label(self), self.species.short())
        } else if self.model.trim().is_empty() {
            self.kind.label().to_string()
        } else {
            self.model.trim().to_string()
        }
    }

    /// The same with its layout: the key of [`OwnValues::section`].
    pub fn section_key(&self) -> String {
        match self.layout {
            Layout::Group => format!("{}, {} x {}", self.stock_key(), self.rows, self.per_row),
            Layout::Line => format!("{} at {} in", self.stock_key(), self.spacing_in),
        }
    }

    /// The engineer's values that go with this joint.
    pub fn own_now(&self) -> OwnValues {
        if self.own.is_blank() { self.own.clone() } else { self.own.live(&self.stock_key(), &self.section_key()) }
    }

    /// `name` was just typed: it goes with the joint on the sheet now.
    pub fn claim(&mut self, name: &str) {
        let (stock, section) = (self.stock_key(), self.section_key());
        self.own.claim(name, &stock, &section);
    }

    pub fn left_out(&self) -> Vec<(&'static str, &'static str, String)> {
        if self.own.is_blank() { Vec::new() } else { self.own.left_out(&self.stock_key(), &self.section_key()) }
    }

    pub fn replaced(&self) -> Vec<Replaced> {
        let own = self.own_now();
        if own.is_blank() { Vec::new() } else { own.replaced(&assumed(self)) }
    }
}

/// The calculator's own value for every field that has a part in this kind
/// of connection, with where it comes from.
pub fn assumed(i: &ConnectionInput) -> Vec<Assumed> {
    let bare = ConnectionInput { own: OwnValues::default(), ..i.clone() };
    let mut out = Vec::new();
    let mut add = |name: &'static str, value: f64, why: String| out.push(Assumed { name, value, why });
    if i.kind != Kind::Fasteners {
        if let Ok(r) = super::check(&bare) && let Some(h) = &r.hardware {
            let wind = h.at("ten_minutes");
            let down = h.at("ten_years");
            let from = |what: &str| format!("{} for {}, {what}", h.source, h.model);
            match i.kind {
                Kind::Strap | Kind::Angle => add("hw_side", wind[0], from("wind and seismic column")),
                _ => {
                    if !h.bears {
                        add("hw_down", down[0], from("floor duration"));
                    }
                    add("hw_up", wind[1], from("wind and seismic column"));
                    if wind[2] > 0.0 {
                        add("hw_side", wind[2], from("wind and seismic column"));
                    }
                }
            }
        }
        return out;
    }
    let cd = |key: &str| crate::combos::cd(key).unwrap_or(1.0);
    add("cd_dead", cd("permanent"), "NDS Table 2.3.2, permanent load".into());
    add("cd_live", cd("ten_years"), "NDS Table 2.3.2, ten years: occupancy live load".into());
    add("cd_snow", cd("two_months"), "NDS Table 2.3.2, two months: snow".into());
    add("cd_roof_live", cd("seven_days"), "NDS Table 2.3.2, seven days: construction and roof live load".into());
    add("cd_wind", cd("ten_minutes"), "NDS Table 2.3.2, ten minutes: wind and earthquake".into());
    let Ok(f) = fasteners::fastener(&bare) else { return out };
    add("cm", f.cm, "NDS Table 11.3.3, for the moisture picked".into());
    add("cm_w", f.cm_w, "NDS Table 11.3.3, for the moisture picked".into());
    add("ct", f.ct, format!("NDS Table 11.3.4, {}", i.temperature.label()));
    add("other", 1.0, "no other factor".into());
    add("fyb", f.fyb, format!("NDS Table 12.3.1B notes, D = {} in", f.d));
    add("fem", f.fem, "NDS Table 12.3.3".into());
    add("fes", f.fes, "NDS Table 12.3.3".into());
    if f.w > 0.0 {
        add("w", f.w, "NDS 12.2, from G and the diameter".into());
    }
    if f.head > 0.0 {
        add("wh", f.head, "NDS 12.2.5, from the head and the side member".into());
    }
    add("cg", f.cg, "NDS Eq. 11.3-1; 1.0 under 1/4 in".into());
    add("c_delta", f.c_delta, "NDS 12.5.1, from the distances typed".into());
    out
}

/// Whether the hardware table is used at all: the engineer may bring a
/// connector it does not list, with its loads.
pub(super) fn own_connector(i: &ConnectionInput) -> bool {
    let o = i.own_now();
    !i.model.trim().is_empty() && !hardware::listed(i) && (o.hw_down.is_some() || o.hw_up.is_some() || o.hw_side.is_some())
}
