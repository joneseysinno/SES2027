//! The wood diaphragm's own-value list ([`ses_calc::own`], ADR 0138): every
//! factor and table value the check uses, and what it uses where the
//! engineer sets none.
//!
//! Two scopes hold a value to what it was typed for. The sheathing schedule
//! (panel, nail, spacing, framing width, blocking) carries vn and Ga; the
//! chord (size, species, grade) carries Ft, CM and CF. A 10d nail's vn never
//! reaches an 8d schedule.

use crate::own::{Assumed, Replaced, own_values};

use super::{
    NailSpacing, NailingZoneMode, WoodDiaphragmInput, aspect_limit, load_duration_factors, lookup, species_factor,
};
use crate::lumber::{tension_size_factor, values};

/// The longest open-front cantilever (4.2.6.1), ft.
pub const CANTILEVER_FT: f64 = 35.0;
/// Accidental torsion, part of the length (ASCE 7 12.8.4.2).
pub const TORSION: f64 = 0.05;

/// More seismic force in collectors of an irregular building (12.3.3.4).
pub const IRREGULAR: f64 = 1.25;

own_values! {
    f_w: Any, "W factor", "ASD factor on wind", "";
    f_e: Any, "E factor", "ASD factor on seismic", "";
    f_h: Any, "H factor", "Factor on earth where it adds", "";
    f_h_resist: Any, "H resisting", "Factor on earth where it resists", "";
    torsion: Any, "e/L", "Accidental torsion, part of the length", "";
    irregular: Any, "irregularity", "Factor on seismic collector force where irregular", "";
    vn: Section, "vn", "Nominal unit shear capacity", "plf";
    vn_b: Section, "vn,B", "Nominal unit shear capacity, Zone B", "plf";
    ga: Section, "Ga", "Apparent shear stiffness", "kips/in";
    species: Any, "SG factor", "Framing species factor on vn", "";
    omega_w: Any, "ΩD,wind", "ASD reduction factor, wind", "";
    omega_e: Any, "ΩD,seismic", "ASD reduction factor, seismic", "";
    omega_h: Any, "ΩD,earth", "ASD reduction factor, earth", "";
    cd_perm: Any, "CD,H", "Load duration factor, earth alone", "";
    cd_short: Any, "CD", "Load duration factor, wind and seismic", "";
    ft: Stock, "Ft", "Reference tension value of the chord", "psi";
    cm: Stock, "CM", "Wet service factor, chord", "";
    ct: Any, "Ct", "Temperature factor, chord", "";
    cf: Stock, "CF", "Size factor, chord", "";
    aspect: Any, "L/W", "Aspect ratio limit", "";
    cantilever_ft: Any, "L′,max", "Longest open-front cantilever", "ft";
    cantilever_aspect: Any, "L′/W′", "Open-front aspect ratio limit", "";
}

pub(super) fn is_blank(o: &OwnValues) -> bool {
    o.is_blank()
}

/// The factors on loads and sheathing, resolved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Factors {
    pub f_w: f64,
    pub f_e: f64,
    pub f_h: f64,
    pub f_h_resist: f64,
    pub torsion: f64,
    pub irregular: f64,
    pub species: f64,
    pub omega_w: f64,
    pub omega_e: f64,
    pub omega_h: f64,
    pub cd_perm: f64,
    pub cd_short: f64,
}

/// Specific gravity of the framing the nails are in.
fn gravity(i: &WoodDiaphragmInput) -> f64 {
    i.g_override.unwrap_or_else(|| values(i.framing_species, i.framing_grade).g)
}

impl Factors {
    pub fn of(i: &WoodDiaphragmInput) -> Result<Self, String> {
        let o = &i.own;
        let (perm, short) = load_duration_factors()?;
        let rows = crate::combos::asd(&i.asce7, true)?;
        let most = |j: usize| rows.iter().map(|c| c.k[j]).fold(0.0, f64::max);
        Ok(Self {
            f_w: o.f_w.unwrap_or(most(4)),
            f_e: o.f_e.unwrap_or(most(5)),
            f_h: o.f_h.unwrap_or(1.0),
            f_h_resist: o.f_h_resist.unwrap_or(0.6),
            torsion: o.torsion.unwrap_or(TORSION),
            irregular: o.irregular.unwrap_or(IRREGULAR),
            species: o.species.unwrap_or_else(|| species_factor(gravity(i))),
            omega_w: o.omega_w.unwrap_or(2.0),
            omega_e: o.omega_e.unwrap_or(2.8),
            omega_h: o.omega_h.unwrap_or(i.earth_basis.omega()),
            cd_perm: o.cd_perm.unwrap_or(perm),
            cd_short: o.cd_short.unwrap_or(short),
        })
    }
}

/// Up to four decimals, no trailing zeros.
pub fn short(x: f64) -> String {
    let s = format!("{x:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A load factor as a combination names it: "0.6", "1.0".
pub fn factor(x: f64) -> String {
    let s = short(x);
    if s.contains('.') { s } else { format!("{s}.0") }
}

impl WoodDiaphragmInput {
    /// The sheathing schedule vn and Ga belong to.
    pub fn schedule(&self) -> String {
        let zone = match (self.zone_mode, self.zone_b_spacing) {
            (NailingZoneMode::TwoZone, b) => format!(" and {}", b.unwrap_or(NailSpacing::S6).label()),
            _ => String::new(),
        };
        format!(
            "{} in {} {}, {} at {}{zone}, {}, {} framing, {}{}",
            self.thickness.label(),
            self.panel_material.label(),
            self.panel_grade.label(),
            self.nail.label(),
            self.boundary_spacing.label(),
            self.panel_case.label(),
            self.framing_face.label(),
            if self.blocked { "blocked" } else { "unblocked" },
            if self.high_load { ", high-load" } else { "" },
        )
    }

    /// The same as a drawing calls it out.
    pub fn nailing(&self) -> String {
        let at = |s: NailSpacing| format!("{} at {}/{}/12 in", self.nail.label(), short(s.inches()), short(s.other_edges()));
        let nails = match (self.zone_mode, self.zone_b_spacing) {
            (NailingZoneMode::TwoZone, b) => format!("Zone A {}, Zone B {}", at(self.boundary_spacing), at(b.unwrap_or(NailSpacing::S6))),
            _ => at(self.boundary_spacing),
        };
        format!(
            "{} in {} {}, {}{nails}{}",
            self.thickness.label(),
            self.panel_material.label(),
            self.panel_grade.label(),
            if self.blocked { "blocked, " } else { "unblocked, " },
            if self.framing_face == super::FramingFace::ThreeInch { ", 3x framing at panel edges" } else { "" },
        )
    }

    /// The chord Ft, CM and CF belong to.
    pub fn chord(&self) -> String {
        format!("{} {} {}", self.chord_nominal.label(), self.framing_species.label(), self.framing_grade.label())
    }

    /// The values that go with this schedule and chord.
    pub(super) fn live(&self) -> Self {
        let mut i = self.clone();
        i.own = self.own.live(&self.chord(), &self.schedule());
        i
    }

    /// `field` was just typed: it goes with the schedule and chord on the
    /// sheet.
    pub fn claim(&mut self, field: &str) {
        let (chord, schedule) = (self.chord(), self.schedule());
        self.own.claim(field, &chord, &schedule);
    }

    /// Values typed for another schedule or chord.
    pub fn left_out(&self) -> Vec<(&'static str, &'static str, String)> {
        self.own.left_out(&self.chord(), &self.schedule())
    }
}

/// Values that may be zero.
const FROM_ZERO: &[&str] = &["f_h", "f_h_resist", "torsion"];

/// A value no check can work with.
pub(super) fn refuse(o: &OwnValues) -> Result<(), String> {
    for (name, _, symbol, label, _) in OwnValues::FIELDS {
        let Some(v) = o.get(name) else { continue };
        let zero = FROM_ZERO.contains(name);
        if !v.is_finite() || v < 0.0 || (v == 0.0 && !zero) {
            return Err(format!("{label} ({symbol}) must be {}.", if zero { "zero or more" } else { "greater than zero" }));
        }
    }
    Ok(())
}

/// What the calculator uses for each value, whether or not the engineer
/// replaced it. A value with no part in the check is left out.
pub fn assumed(i: &WoodDiaphragmInput) -> Vec<Assumed> {
    let mut out = Vec::new();
    let mut bare = i.clone();
    bare.own = OwnValues::default();
    let Ok(f) = Factors::of(&bare) else { return out };
    let mut add = |name: &'static str, value: f64, why: &str| {
        if value.is_finite() {
            out.push(Assumed { name, value, why: why.into() });
        }
    };
    add("f_w", f.f_w, "ASCE 7 2.4.1: 0.6W");
    add("f_e", f.f_e, "ASCE 7 2.4.5: 0.7E");
    add("f_h", f.f_h, "ASCE 7 2.4.1, where H adds");
    add("f_h_resist", f.f_h_resist, "ASCE 7 2.4.1, where a permanent H resists");
    if i.distribution != super::Distribution::Flexible && i.accidental_torsion {
        add("torsion", f.torsion, "ASCE 7 12.8.4.2: 5%");
    }
    if i.irregular && i.omega0 <= 1.0 {
        add("irregular", f.irregular, "ASCE 7 12.3.3.4: 25%");
    }
    let key = super::table_key(&bare);
    if let Ok(e) = lookup(key) {
        let from = format!("{}, {} at {}", e.table, i.nail.label(), i.boundary_spacing.label());
        add("vn", e.vn, &from);
        add("ga", e.ga, &from);
    }
    if i.zone_mode == NailingZoneMode::TwoZone {
        let b = i.zone_b_spacing.unwrap_or(NailSpacing::S6);
        if let Ok(e) = lookup(super::LookupKey { spacing: b, ..key }) {
            add("vn_b", e.vn, &format!("{}, {} at {}", e.table, i.nail.label(), b.label()));
        }
    }
    add("species", f.species, &format!("SDPWS Table 4.2A and 4.2C note, G = {}", short(gravity(i))));
    add("omega_w", f.omega_w, "SDPWS 4.1.4");
    add("omega_e", f.omega_e, "SDPWS 4.1.4");
    add("omega_h", f.omega_h, "from the earth allowable basis");
    add("cd_perm", f.cd_perm, "NDS Table 2.3.2, permanent");
    add("cd_short", f.cd_short, "NDS Table 2.3.2, ten minutes");
    let chord = i.chord();
    add("ft", values(i.framing_species, i.framing_grade).ft, &format!("NDS Table 4A, {chord}"));
    add("cm", 1.0, "dry service");
    add("ct", 1.0, "NDS Table 2.3.3, up to 100 °F");
    add("cf", tension_size_factor(i.chord_nominal), "NDS Table 4A size factor for Ft");
    add("aspect", aspect_limit(i.blocked), "SDPWS Table 4.2.2");
    let last = i.wall_lines.iter().map(|w| w.x_ft).fold(f64::NEG_INFINITY, f64::max);
    let first = i.wall_lines.iter().map(|w| w.x_ft).fold(f64::INFINITY, f64::min);
    if !i.wall_lines.is_empty() && (first > 0.0 || last < i.length_ft) {
        add("cantilever_ft", CANTILEVER_FT, "SDPWS 4.2.6.1");
        add("cantilever_aspect", super::checks::open_front_aspect(i.torsionally_irregular, i.multi_story), "SDPWS 4.2.6.1 and 4.2.5.2");
    }
    out
}

pub(super) fn replaced(live: &WoodDiaphragmInput) -> Vec<Replaced> {
    if live.own.is_blank() { Vec::new() } else { live.own.replaced(&assumed(live)) }
}

#[cfg(test)]
mod tests {
    use super::super::{Distribution, EarthBasis, PanelThickness, WoodDiaphragmInput as In, WoodDiaphragmResult, evaluate};
    use super::*;

    fn set(i: &In, name: &str, v: f64) -> In {
        let mut t = i.clone();
        *t.own.slot(name).expect("a field") = Some(v);
        t.claim(name);
        t
    }

    fn cases() -> Vec<In> {
        let mut zones = In { distribution: Distribution::Envelope, ..In::three_lines_earth_example() };
        zones.boundary_spacing = NailSpacing::S4;
        zones.zone_mode = NailingZoneMode::TwoZone;
        zones.zone_b_spacing = Some(NailSpacing::S6);
        zones.zone_a_length_ft = 4.0;
        zones.earth[0].gamma_pcf = 150.0;
        let mut alone = In::three_lines_earth_example();
        alone.wind.clear();
        alone.seismic.clear();
        let corner = In { wind: Vec::new(), irregular: true, ..In::open_front_example() };
        vec![corner, In::bailey_example(crate::diaphragm::BAILEY_W, crate::diaphragm::BAILEY_E), In::simple_example(), In::open_front_example(), In::three_lines_earth_example(), alone, zones]
    }

    fn numbers(r: &WoodDiaphragmResult) -> Vec<f64> {
        let checks = r.steps.iter().filter_map(|s| s.check.as_ref()).filter_map(|c| c.ratio);
        checks.chain(r.combos.iter().flat_map(|c| [c.ratio, c.v_max_plf])).chain([r.zone_a_required_ft, r.deflection_simple_in]).chain(r.collector_forces_lb.iter().copied()).collect()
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
        let mut seen = Vec::new();
        for i in cases() {
            let base = numbers(&evaluate(&i).unwrap());
            for a in assumed(&i) {
                let r = numbers(&evaluate(&set(&i, a.name, a.value * 0.5)).unwrap());
                if r.iter().zip(&base).any(|(x, y)| (x - y).abs() > 1e-9) {
                    seen.push(a.name);
                }
            }
        }
        for (name, ..) in OwnValues::FIELDS {
            assert!(seen.contains(name), "{name} moves nothing");
        }
    }

    /// A vn typed for one schedule is not used for another.
    #[test]
    fn a_capacity_stays_with_its_nailing() {
        let i = set(&In::simple_example(), "vn", 700.0);
        assert_eq!(evaluate(&i).unwrap().vn_plf, 700.0);
        let mut other = i.clone();
        other.boundary_spacing = NailSpacing::S4;
        let r = evaluate(&other).unwrap();
        let bare = evaluate(&In { own: OwnValues::default(), ..other.clone() }).unwrap();
        assert_eq!(r.vn_plf, bare.vn_plf);
        assert!(r.assumptions.iter().any(|n| n.contains("10d common at 6 in") && n.contains("not used")), "{:?}", r.assumptions);
    }

    /// Typed vn and Ga stand for a schedule the table does not list.
    #[test]
    fn a_schedule_the_table_lacks_works_with_typed_values() {
        let mut i = In::simple_example();
        i.thickness = PanelThickness::T3_8;
        i.boundary_spacing = NailSpacing::S6;
        assert!(evaluate(&i).is_err(), "no 10d row for 3/8 in");
        let i = set(&set(&i, "vn", 600.0), "ga", 12.0);
        let r = evaluate(&i).unwrap();
        assert_eq!((r.vn_plf, r.ga_kip_in), (600.0, 12.0));
    }

    /// Each line's wind and seismic pass on at strength level whatever ASD
    /// factor is typed.
    #[test]
    fn walls_still_get_strength_level_loads() {
        let i = In::simple_example();
        let (a, b) = (evaluate(&i).unwrap(), evaluate(&set(&set(&i, "f_w", 1.0), "f_e", 0.91)).unwrap());
        for (x, y) in a.lines.iter().zip(&b.lines) {
            assert!((x.wind_lb - y.wind_lb).abs() < 1e-6 && (x.seismic_lb - y.seismic_lb).abs() < 1e-6);
        }
        assert!(b.combos.iter().any(|c| c.name == "0.91E"));
    }

    #[test]
    fn a_value_set_is_on_the_record_and_a_bad_one_is_refused() {
        let mut i = set(&In { earth_basis: EarthBasis::Wind, ..In::three_lines_earth_example() }, "omega_h", 2.4);
        i.own.why = "between wind and seismic".into();
        let r = evaluate(&i).unwrap();
        assert!(r.steps.iter().any(|s| s.title == crate::own::OWN_STEP && s.result.contains("2.4") && s.result.contains("between wind")));
        assert!(r.steps.iter().any(|s| s.n == "3.4" && s.formula.contains("2.4")));
        assert!(evaluate(&set(&i, "omega_h", 0.0)).is_err());
        assert!(evaluate(&set(&i, "f_w", f64::INFINITY)).is_err());
    }
}
