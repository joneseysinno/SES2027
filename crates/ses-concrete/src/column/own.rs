//! The concrete column's own-value list ([`ses_calc::own`], ADR 0138):
//! every factor, property and limit the check takes from ACI 318-19 or
//! works out, and what it uses where the engineer sets none.

use ses_calc::own::{Assumed, Replaced};
use ses_calc::own_values;

use super::{ColumnSection, ConcreteColumnInput, Shape, Transverse, beta1, check_column};

own_values! {
    phi_c: Any, "φc", "Strength reduction factor, compression-controlled", "";
    phi_t: Any, "φt", "Strength reduction factor, tension-controlled", "";
    cap: Any, "α", "Axial cap, part of Po", "";
    beta1: Any, "β1", "Stress block factor", "";
    phi_v: Any, "φv", "Strength reduction factor, shear", "";
    lambda: Any, "λ", "Lightweight concrete factor", "";
    wc_pcf: Any, "wc", "Unit weight of the concrete", "pcf";
    ec: Any, "Ec", "Modulus of elasticity of the concrete", "psi";
    /// Of the ties or spiral, where it is not the bars'.
    fyt: Any, "fyt", "Yield strength of the ties or spiral", "psi";
    /// Rectangles only: a girt or wall may brace this side alone.
    k_weak: Any, "k,w", "Effective length factor, weak axis", "";
    lu_weak_ft: Any, "ℓu,w", "Unsupported length, weak axis", "ft";
    r_h: Any, "r/h", "Radius of gyration over the depth", "";
    limit: Any, "limit", "kℓu/r below which slenderness is neglected", "";
    limit_weak: Any, "limit,w", "The same, weak axis", "";
    klu_max: Any, "kℓu/r,max", "Most slender column this method covers", "";
    ei: Any, "EI/EcIg", "Effective stiffness over Ec Ig", "";
    beta_dns: Any, "βdns", "Sustained part of the factored axial load", "";
    cm: Any, "Cm", "Equivalent moment factor", "";
    phi_k: Any, "φK", "Stiffness reduction factor on Pc", "";
    e_min_in: Any, "e,min", "Eccentricity of the minimum moment", "in";
    e_min_weak_in: Any, "e,min,w", "The same, weak axis", "in";
    /// A part of h, so it follows the section in the sizing table.
    d_h: Any, "d/h", "Shear depth over h", "";
    legs: Any, "legs", "Tie legs that cross a shear crack", "";
    rho_min: Any, "ρ,min", "Least steel ratio", "";
    rho_max: Any, "ρ,max", "Most steel ratio", "";
    bars_min: Any, "n,min", "Fewest bars", "";
    clear_in: Any, "clear", "Least clear space between bars", "in";
    s_max_in: Any, "s,max", "Largest tie spacing", "in";
    pitch_min_in: Any, "pitch,min", "Least clear space between spiral turns", "in";
    pitch_max_in: Any, "pitch,max", "Most clear space between spiral turns", "in";
}

pub(super) fn is_blank(o: &OwnValues) -> bool {
    o.is_blank()
}

/// The unit weight typed, when it is under ACI's normalweight range (135 to
/// 160 pcf): Ec then takes Eq. 19.2.2.1.a, which has wc in it.
pub fn lightweight(o: &OwnValues) -> Option<f64> {
    o.wc_pcf.filter(|w| *w < 135.0)
}

/// The numbers the check works with: the engineer's, or the code's.
/// `limit`, `beta_dns` and `cm` change with the combination, so a blank one
/// is worked there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Basis {
    pub phi_c: f64,
    pub phi_t: f64,
    pub cap: f64,
    pub beta1: f64,
    pub phi_v: f64,
    pub lambda: f64,
    pub wc: f64,
    pub ec: f64,
    pub fyt: f64,
    pub k_weak: f64,
    /// in.
    pub lu_weak: f64,
    pub r_h: f64,
    pub limit_weak: f64,
    pub klu_max: f64,
    pub ei: f64,
    pub phi_k: f64,
    pub legs: f64,
    pub rho_min: f64,
    pub rho_max: f64,
    pub bars_min: f64,
    pub clear: f64,
    pub pitch_min: f64,
    pub pitch_max: f64,
}

impl Basis {
    pub fn of(i: &ConcreteColumnInput) -> Self {
        let o = &i.own;
        let spiral = i.transverse == Transverse::Spiral;
        let root = i.fc.max(0.0).sqrt();
        Self {
            phi_c: o.phi_c.unwrap_or(if spiral { 0.75 } else { 0.65 }),
            phi_t: o.phi_t.unwrap_or(0.90),
            cap: o.cap.unwrap_or(if spiral { 0.85 } else { 0.80 }),
            beta1: o.beta1.unwrap_or_else(|| beta1(i.fc)),
            phi_v: o.phi_v.unwrap_or(0.75),
            lambda: o.lambda.unwrap_or(1.0),
            wc: o.wc_pcf.unwrap_or(150.0),
            ec: o.ec.unwrap_or_else(|| lightweight(o).map_or(57_000.0 * root, |w| 33.0 * w.powf(1.5) * root)),
            fyt: o.fyt.unwrap_or(i.fy),
            k_weak: o.k_weak.unwrap_or(i.k),
            lu_weak: o.lu_weak_ft.unwrap_or(i.height_ft) * 12.0,
            r_h: o.r_h.unwrap_or(if i.shape == Shape::Round { 0.25 } else { 0.3 }),
            limit_weak: o.limit_weak.unwrap_or(22.0),
            klu_max: o.klu_max.unwrap_or(100.0),
            ei: o.ei.unwrap_or(0.4),
            phi_k: o.phi_k.unwrap_or(0.75),
            legs: o.legs.unwrap_or(2.0),
            rho_min: o.rho_min.unwrap_or(0.01),
            rho_max: o.rho_max.unwrap_or(0.08),
            bars_min: o.bars_min.unwrap_or(if spiral { 6.0 } else { 4.0 }),
            clear: o.clear_in.unwrap_or_else(|| (1.5 * i.bar.dia()).max(1.5)),
            pitch_min: o.pitch_min_in.unwrap_or(1.0),
            pitch_max: o.pitch_max_in.unwrap_or(3.0),
        }
    }

    /// Eccentricity of the minimum moment, in: bending axis, weak axis.
    pub fn e_min(i: &ConcreteColumnInput, s: &ColumnSection) -> (f64, f64) {
        (i.own.e_min_in.unwrap_or(0.6 + 0.03 * s.h), i.own.e_min_weak_in.unwrap_or(0.6 + 0.03 * s.b))
    }

    /// Width and depth in shear, in (22.5.2.2 for a round section).
    pub fn shear(i: &ConcreteColumnInput, s: &ColumnSection) -> (f64, f64) {
        let round = i.shape == Shape::Round;
        let d = match i.own.d_h {
            Some(f) => f * s.h,
            None if round => 0.8 * s.h,
            None => s.h - s.to_bar,
        };
        (if round { s.h } else { s.b }, d)
    }

    /// The widest tie spacing a section whose least side is `least` may have.
    pub fn s_max(i: &ConcreteColumnInput, least: f64) -> f64 {
        i.own.s_max_in.unwrap_or_else(|| (16.0 * i.bar.dia()).min(48.0 * i.tie.dia()).min(least))
    }
}

/// Values that may be zero.
const FROM_ZERO: &[&str] = &["limit", "limit_weak", "beta_dns", "e_min_in", "e_min_weak_in", "legs", "rho_min", "clear_in", "pitch_min_in"];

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
/// replaced it. Empty when the inputs do not check. A value with no part in
/// the check is left out.
pub fn assumed(i: &ConcreteColumnInput) -> Vec<Assumed> {
    let mut out = Vec::new();
    // The code's numbers, worked with the engineer's other values.
    let mut bare = i.clone();
    bare.own = OwnValues { wc_pcf: i.own.wc_pcf, ..OwnValues::default() };
    let b = Basis::of(&bare);
    let of_combo = |clear: fn(&mut OwnValues)| {
        let mut t = i.clone();
        clear(&mut t.own);
        let r = check_column(&t).ok()?;
        let g = r.combos.iter().find(|c| c.name == r.governing)?.clone();
        Some((g, r))
    };
    let Some((g, r)) = of_combo(|_| {}) else { return out };
    let spiral = i.transverse == Transverse::Spiral;
    let rect = i.shape == Shape::Rect;
    let mut add = |name: &'static str, value: f64, why: String| {
        if value.is_finite() {
            out.push(Assumed { name, value, why });
        }
    };
    let steel = if spiral { "spiral" } else { "ties" };
    add("phi_c", b.phi_c, format!("ACI Table 21.2.2, {steel}"));
    add("phi_t", b.phi_t, "ACI Table 21.2.2".into());
    add("cap", b.cap, format!("ACI Table 22.4.2.1, {steel}"));
    add("beta1", b.beta1, "ACI Table 22.2.2.4.3, from f′c".into());
    add("phi_v", b.phi_v, "ACI Table 21.2.1".into());
    add("lambda", b.lambda, "ACI 19.2.4: normalweight concrete".into());
    add("wc_pcf", 150.0, "normalweight concrete with its steel".into());
    let from = if lightweight(&i.own).is_some() { "ACI Eq. 19.2.2.1.a, from wc and f′c" } else { "ACI Eq. 19.2.2.1.b, from f′c" };
    add("ec", b.ec, from.into());
    add("fyt", b.fyt, "the same steel as the bars".into());
    if rect {
        add("k_weak", i.k, "the same as the bending axis".into());
        add("lu_weak_ft", i.height_ft, "the same as the bending axis".into());
        add("limit_weak", b.limit_weak, "ACI 6.2.5.1, as single curvature".into());
    }
    add("r_h", b.r_h, "ACI 6.2.5.2".into());
    if let Some((c, _)) = of_combo(|o| o.limit = None) {
        add("limit", c.limit, format!("ACI 6.2.5.1, {}", c.name));
    }
    add("klu_max", b.klu_max, "the most this sheet covers without a second-order analysis".into());
    if g.slender || g.mc_weak > 0.0 {
        add("ei", b.ei, "ACI Eq. 6.6.4.4.4a".into());
        add("phi_k", b.phi_k, "ACI 6.6.4.5.2".into());
        let beta = if i.sway || g.pu <= 0.0 { 0.0 } else { (1.2 * r.axial[0] / (g.pu * 1000.0)).clamp(0.0, 1.0) };
        add("beta_dns", beta, if i.sway { "ACI 6.6.4.6.2, short-term sway".into() } else { format!("1.2 PD / Pu, {}", g.name) });
        add("e_min_in", 0.6 + 0.03 * r.section.h, "ACI 6.6.4.5.4, from h".into());
        if rect {
            add("e_min_weak_in", 0.6 + 0.03 * r.section.b, "ACI 6.6.4.5.4, from b".into());
        }
    }
    if g.slender && !i.sway && let Some((c, _)) = of_combo(|o| o.cm = None) {
        add("cm", c.cm, format!("ACI 6.6.4.5.3, {}", c.name));
    }
    let (_, d) = Basis::shear(&bare, &r.section);
    add("d_h", d / r.section.h, if rect { "h less cover, tie and half a bar".into() } else { "ACI 22.5.2.2, round section".to_string() });
    add("legs", b.legs, "one closed tie or turn".into());
    add("rho_min", b.rho_min, "ACI 10.6.1.1".into());
    add("rho_max", b.rho_max, "ACI 10.6.1.1".into());
    add("bars_min", b.bars_min, format!("ACI 10.7.3.1, {steel}"));
    add("clear_in", b.clear, "ACI 25.2.3, from the bar".into());
    if spiral {
        add("pitch_min_in", b.pitch_min, "ACI 25.7.3.1".into());
        add("pitch_max_in", b.pitch_max, "ACI 25.7.3.1".into());
    } else {
        add("s_max_in", Basis::s_max(&bare, r.section.b.min(r.section.h)), "ACI 25.7.2.1, from the bar, the tie and the least side".into());
    }
    out
}

pub(super) fn replaced(i: &ConcreteColumnInput) -> Vec<Replaced> {
    if i.own.is_blank() { Vec::new() } else { i.own.replaced(&assumed(&ConcreteColumnInput { own: OwnValues::default(), ..i.clone() })) }
}

#[cfg(test)]
mod tests {
    use super::super::{ConcreteColumnInput, ConcreteColumnResult, Shape, Transverse, check_column};
    use super::*;

    fn set(i: &ConcreteColumnInput, name: &str, v: f64) -> ConcreteColumnInput {
        let mut t = i.clone();
        *t.own.slot(name).expect("a field") = Some(v);
        t
    }

    /// Slender about both axes, with moments that magnify and some shear.
    fn tall() -> ConcreteColumnInput {
        let mut i = ConcreteColumnInput { height_ft: 24.0, h_in: 16.0, fc: 4000.0, ..ConcreteColumnInput::default() };
        for m in &mut i.moments {
            for c in &mut m.cases {
                c.value *= 6.0;
            }
        }
        i
    }

    fn spiral() -> ConcreteColumnInput {
        ConcreteColumnInput { shape: Shape::Round, transverse: Transverse::Spiral, tie_spacing_in: 2.5, ..tall() }
    }

    fn numbers(r: &ConcreteColumnResult) -> Vec<f64> {
        r.items.iter().map(|x| x.ratio).chain(r.combos.iter().flat_map(|c| [c.ratio, c.ratio_weak])).collect()
    }

    #[test]
    fn typing_the_calculators_own_value_changes_nothing() {
        for i in [ConcreteColumnInput::default(), tall(), spiral()] {
            let base = check_column(&i).unwrap();
            for a in assumed(&i) {
                let r = check_column(&set(&i, a.name, a.value)).unwrap();
                // One number stands for every combination in these three, so
                // only the governing one is unchanged.
                let one = ["limit", "beta_dns", "cm"].contains(&a.name);
                for (x, y) in r.items.iter().zip(&base.items).filter(|(x, _)| !one || x.name == "Axial and bending") {
                    assert!((x.ratio - y.ratio).abs() < 1e-9 || x.ratio == y.ratio, "{} {}: {} against {}", a.name, x.name, x.ratio, y.ratio);
                }
            }
        }
    }

    #[test]
    fn every_value_reaches_a_check() {
        let mut seen = Vec::new();
        // The last has small moments, so the minimum one governs.
        for i in [tall(), spiral(), ConcreteColumnInput { height_ft: 18.0, ..ConcreteColumnInput::default() }] {
            let base = numbers(&check_column(&i).unwrap());
            for a in assumed(&i) {
                for f in [0.1, 0.3, 4.0] {
                    let v = if a.value == 0.0 { 0.5 } else { a.value * f };
                    let r = numbers(&check_column(&set(&i, a.name, v)).unwrap());
                    if r.iter().zip(&base).any(|(x, y)| x != y && !((x - y).abs() < 1e-9)) {
                        seen.push(a.name);
                    }
                }
            }
        }
        for (name, ..) in OwnValues::FIELDS {
            assert!(seen.contains(name), "{name} moves nothing");
        }
    }

    /// A girt at mid-height halves the weak-axis length and nothing else.
    #[test]
    fn a_brace_on_the_weak_side_helps_that_side_only() {
        let i = tall();
        let (a, b) = (check_column(&i).unwrap(), check_column(&set(&i, "lu_weak_ft", 12.0)).unwrap());
        let of = |r: &ConcreteColumnResult, n: &str| r.items.iter().find(|x| x.name == n).unwrap().ratio;
        assert!(of(&b, "Axial, weak axis") < of(&a, "Axial, weak axis"));
        assert_eq!(of(&b, "Axial and bending"), of(&a, "Axial and bending"));
    }

    #[test]
    fn a_value_set_is_on_the_record_and_a_bad_one_is_refused() {
        let mut i = set(&tall(), "phi_v", 0.6);
        i.own.why = "seismic, 21.2.4".into();
        let r = check_column(&i).unwrap();
        assert!(r.steps.iter().any(|s| s.title == ses_calc::own::OWN_STEP && s.result.contains("0.6") && s.result.contains("seismic")));
        assert!(r.steps.iter().any(|s| s.formula.contains("φVn = 0.6(")));
        assert!(r.notes.iter().any(|n| n.contains("seismic, 21.2.4")));
        assert!(check_column(&set(&i, "ei", 0.0)).is_err(), "no stiffness is not a pass");
        assert!(check_column(&set(&i, "rho_min", f64::NAN)).is_err());
    }
}
