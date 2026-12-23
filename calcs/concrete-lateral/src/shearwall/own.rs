//! What the special wall works with where the engineer sets no value of
//! their own (ADR 0138): the number, and where it is from.

use serde_json::Value;
use ses_calc::own::{Assumed, Replaced};
use ses_concrete::wall::Factors;
pub use ses_concrete::wall::own::OwnValues;

use super::gravity::LoadFactors;
use super::{SpecialWallInput, Worked, worked};

/// ASD load factors a diaphragm line is divided by (ASCE 7 2.4.1, 2.4.5).
pub const ASD_W: f64 = 0.6;
pub const ASD_E: f64 = 0.7;

/// "0.2", "600": as many decimals as the number has, five at most.
pub fn short(v: f64) -> String {
    let t = format!("{v:.5}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// "0.80", "0.655": at least two decimals.
pub fn two(v: f64) -> String {
    at_least(v, 2)
}

/// "1.0", "0.85": at least one decimal.
pub fn one(v: f64) -> String {
    at_least(v, 1)
}

fn at_least(v: f64, places: usize) -> String {
    let t = short(v);
    let has = t.split_once('.').map_or(0, |(_, d)| d.len());
    if has >= places { t } else { format!("{v:.places$}") }
}

/// What the calculator uses for each value, whether or not the engineer
/// replaced it, worked with the engineer's other values. Where each pier,
/// lintel or load has its own, the one of the whole wall, or the one that
/// governs, is shown and said. Empty when the inputs do not check; a value
/// with no part in the check is left out.
pub fn assumed(i: &SpecialWallInput, diaphragm: Option<&Value>) -> Vec<Assumed> {
    let mut out = Vec::new();
    let Ok(base) = worked(i, diaphragm) else { return out };
    let mut add = |name: &'static str, value: f64, why: &str| {
        if value.is_finite() {
            out.push(Assumed { name, value, why: why.into() });
        }
    };
    // The wall worked again without one of the engineer's values.
    let free = |name: &str, read: &dyn Fn(&Worked) -> Option<f64>| -> Option<f64> {
        if i.own.get(name).is_none() {
            return read(&base);
        }
        let mut t = i.clone();
        *t.own.slot(name)? = None;
        worked(&t, diaphragm).ok().as_ref().and_then(read)
    };
    let code = Factors::default();

    // In-plane shear: the wall's own section.
    let each = if i.openings.is_empty() { "" } else { "; each pier has its own" };
    if let Some(v) = free("alpha_c", &|w| w.answer.combos.first().map(|c| c.shear.alpha_c)) {
        add("alpha_c", v, &format!("ACI 18.10.4.1, from hw/ℓw of the wall{each}"));
    }
    let least = |w: &Worked| w.answer.combos.iter().map(|c| c.shear.phi).reduce(f64::min);
    if let Some(v) = free("phi_v", &least) {
        add("phi_v", v, &format!("ACI 21.2.4.1: 0.60 where shear fails before bending, else 0.75{each}"));
    }
    add("fy_v", code.fy_v, "ACI 20.2.2.4");
    add("vn_max", code.vn_max, "ACI 18.10.4.4");

    let need = |w: &Worked| (w.eff.minimum.vertical.required_rho, w.eff.minimum.horizontal.required_rho);
    let ratio = if base.facts.low_shear { "ACI Table 11.6.1, shear is low" } else { "ACI 18.10.2.1" };
    let squat = i.hw_ft <= 2.0 * i.lw_ft + 1e-9;
    if let Some(v) = free("rho_l", &|w| w.answer.combos.first().map(|c| c.reinforcement.rho_l_req)) {
        add("rho_l", v, &format!("{ratio}{}", if squat { "; not below ρt where hw/ℓw is 2 or less" } else { "" }));
    }
    if let Some(v) = free("rho_t", &|w| Some(need(w).1)) {
        add("rho_t", v, ratio);
    }
    add("s_max_in", code.s_max, "ACI 18.10.2.1");
    add("v_two", code.v_two, "ACI 18.10.2.2");
    add("t_two_in", code.t_two, "ACI 11.7.2.3");
    add("fc_max", code.fc_max, "ACI 18.2.5 as this sheet applies it");
    add("fy_max", code.fy_max, "ACI Table 20.2.2.4(a)");

    add("phi_t", code.phi_t, "ACI Table 21.2.2");
    add("phi_c", code.phi_c, "ACI Table 21.2.2: tied");
    add("ecu", code.ecu, "ACI 22.2.2.1");
    add("beta1", ses_concrete::wall::beta1(i.fc_psi), "ACI Table 22.2.2.4.3, from f′c");
    add("block", code.block, "ACI 22.2.2.4.1");
    add("cap", code.cap, "ACI Table 22.4.2.1: tied");

    // The edges: only what this wall's trigger and need use.
    use ses_concrete::wall::{BoundaryMethod, ComboReport, EdgeNeed};
    let edge = |f: &dyn Fn(&ComboReport) -> bool| base.answer.combos.iter().any(f);
    if edge(&|c| matches!(c.boundary.method, BoundaryMethod::Displacement { .. })) {
        add("delta_min", code.delta_min, "ACI 18.10.6.2");
        add("drift_x", code.drift_x, "ACI 18.10.6.2");
        add("c_over", code.c_over, "ACI 18.10.6.2");
    }
    if edge(&|c| matches!(c.boundary.method, BoundaryMethod::Stress { .. })) || base.segments.iter().any(|s| s.edge_ratio > 0.0) {
        add("sigma", code.sigma, "ACI 18.10.6.3");
    }
    add("rho_edge", 400.0 / i.fy_psi, "ACI 18.10.6.5(a): 400/fy");
    let special = |w: &Worked| w.answer.combos.iter().any(|c| c.boundary.need == EdgeNeed::Special);
    let tied = |w: &Worked| w.answer.combos.iter().any(|c| c.boundary.need != EdgeNeed::None);
    let ends = |w: &Worked, read: fn(&ses_concrete::wall::EndReport) -> f64| -> Vec<f64> {
        w.answer
            .combos
            .iter()
            .filter(|c| c.boundary.need != EdgeNeed::None)
            .flat_map(|c| c.boundary.ends.iter().filter(|e| e.confinement).map(read).collect::<Vec<_>>())
            .collect()
    };
    let most = |v: Vec<f64>| v.into_iter().reduce(f64::max);
    let fewest = |v: Vec<f64>| v.into_iter().reduce(f64::min);
    if tied(&base) {
        if let Some(v) = free("be_in", &|w| most(ends(w, |e| e.length_req))) {
            add("be_in", v, "ACI 18.10.6.4(a), from the neutral axis; the longer end");
        }
        if let Some(v) = free("hx_max_in", &|w| fewest(ends(w, |e| e.hx_max))) {
            add("hx_max_in", v, if special(&base) { "ACI 18.10.6.4(e)" } else { "ACI 18.7.5.2" });
        }
        if let Some(v) = free("s_tie_in", &|w| fewest(ends(w, |e| e.spacing_max))) {
            add("s_tie_in", v, if special(&base) { "ACI 18.7.5.3 and b/3; the closer end" } else { "ACI Table 18.10.6.5(b); the closer end" });
        }
    }
    if special(&base) {
        if let Some(v) = free("b_in", &|w| most(ends(w, |e| e.thickness_req))) {
            add("b_in", v, "ACI 18.10.6.4(b) and (c), from hu");
        }
        add("ash_area", code.ash_area, "ACI Eq. 18.7.5.4a");
        add("ash_min", code.ash_min, "ACI Eq. 18.7.5.4b");
        if let Some(v) = free("zone_ft", &|w| most(w.answer.combos.iter().map(|c| c.boundary.height_req / 12.0).collect())) {
            add("zone_ft", v, "ACI 18.10.6.2(b): the larger of ℓw and Mu/4Vu");
        }
        if let Some(v) = free("ld_in", &|w| w.answer.combos.first().map(|c| c.boundary.ld)) {
            add("ld_in", v, "ACI Eq. 25.4.2.4a, 12 in least");
        }
    }

    // Concrete over openings: the first lintel.
    let lintels = base.segments.iter().filter(|s| s.stm.is_some()).count();
    if lintels > 0 {
        let each = if lintels > 1 { "; the first lintel, each has its own" } else { "" };
        let coupled = i.lintel_role == super::LintelRole::Coupling;
        add("phi_s", code.phi_s, "ACI Table 21.2.1");
        add("angle", code.angle, "ACI 23.2.7");
        if let Some(v) = free("beta_s", &|w| w.segments.iter().find_map(|s| s.stm.map(|m| m.beta_s))) {
            add("beta_s", v, &format!("ACI Table 23.4.3(a), from the web steel{each}"));
        }
        add("beta_n", code.beta_n, "ACI Table 23.9.2: one tie at the node");
        if coupled {
            add("fce_e", code.fce_e, "ACI 23.11");
            add("fy_e", code.fy_e, "ACI 23.11");
            add("v_diag", code.v_diag, "ACI 18.10.7.2");
        }
        if let Some(v) = free("anchor_in", &|w| w.segments.iter().find_map(|s| s.stm.map(|m| m.anchorage))) {
            add("anchor_in", v, &format!("ACI Eq. 25.4.2.4a{each}"));
        }
    }

    let edition = super::snow(i).edition;
    if !i.point_loads.is_empty() {
        let each = if i.point_loads.len() > 1 { "; the first load, each has its own" } else { "" };
        add("phi_b", code.phi_b, "ACI Table 21.2.1");
        if let Some(v) = free("root", &|w| w.local.first().map(|c| c.bearing.root)) {
            add("root", v, &format!("ACI Table 22.8.3.2, 2 at most{each}"));
        }
        add("phi_w", code.phi_w, "ACI 11.5.3.1");
        add("wall", code.wall, "ACI Eq. 11.5.3.1");
        add("k", i.wall_ends.k(), "ACI Table 11.5.3.2, from the wall ends");
        add("lc_ft", if i.hu_ft > 0.0 { i.hu_ft } else { i.hw_ft }, if i.hu_ft > 0.0 { "the unsupported height hu" } else { "the wall's height" });
        add("spread", code.spread, "ACI 11.2.3.1");
        let mut plain = i.clone();
        plain.own = OwnValues::default();
        let q = LoadFactors::of(&plain);
        let has = |f: fn(&super::PointLoadInput) -> f64| i.point_loads.iter().any(|p| f(p) != 0.0);
        let (dead, live, roof, snow) = (has(|p| p.dead_kips), has(|p| p.live_kips), has(|p| p.roof_live_kips), has(|p| p.snow_kips));
        let row = |r: &str| format!("{edition} 2.3.1{r}");
        if dead {
            add("f_d", q.dead, &row(""));
            add("f_d_min", q.dead_least, &row(", combination 5"));
            add("f_d_only", q.dead_alone, &row(", combination 1"));
        }
        if live {
            add("f_l", q.live, &row(", exception 1: not for a garage or an assembly area"));
            add("f_l_main", q.live_main, &row(", combination 2"));
        }
        if roof {
            add("f_lr", q.roof, &row(", combinations 2 and 4"));
            add("f_lr_main", q.roof_main, &row(", combination 3"));
        }
        if snow {
            add("f_s_e", q.snow.seismic, &format!("{edition} 2.3.6"));
            add("f_s_w", q.snow.with_wind, &row(", combination 4"));
            add("f_s_l", q.snow.with_live, &row(", combination 2"));
            add("f_s_main", q.snow.primary, &row(", combination 3"));
        }
    }
    if i.load_source == super::LoadSource::Diaphragm {
        add("asd_w", ASD_W, &format!("{edition} 2.4.1"));
        add("asd_e", ASD_E, &format!("{edition} 2.4.5"));
    }
    out
}

pub(super) fn replaced(i: &SpecialWallInput, diaphragm: Option<&Value>) -> Vec<Replaced> {
    if i.own.is_blank() { Vec::new() } else { i.own.replaced(&assumed(i, diaphragm)) }
}

#[cfg(test)]
mod tests {
    use super::super::{EndInput, LoadKind, LoadSource, PointLoadInput, SpecialWallResult, WallLoad, evaluate};
    use super::*;
    use serde_json::json;

    fn set(i: &SpecialWallInput, name: &str, v: f64) -> SpecialWallInput {
        let mut t = i.clone();
        *t.own.slot(name).expect("a field") = Some(v);
        t
    }

    /// Every number of the result; not the words of the steps and notes.
    fn numbers(r: &SpecialWallResult) -> Vec<f64> {
        fn walk(v: &Value, out: &mut Vec<f64>) {
            match v {
                Value::Number(n) => out.extend(n.as_f64()),
                Value::Bool(b) => out.push(f64::from(u8::from(*b))),
                Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                Value::Object(o) => o.values().for_each(|x| walk(x, out)),
                _ => {}
            }
        }
        let mut r = r.clone();
        let mut out: Vec<f64> = r.steps.iter().filter_map(|s| s.check.as_ref()?.ratio).collect();
        r.steps.clear();
        walk(&serde_json::to_value(&r).unwrap(), &mut out);
        out
    }

    fn line() -> Value {
        json!({ "lines": [
            { "label": "A", "reaction_lb": 30_000.0, "governing": "0.7E (flexible)" },
            { "label": "B", "reaction_lb": 30_000.0, "governing": "0.6W (flexible)" },
        ] })
    }

    /// A point load of every kind on a wall.
    fn loaded(mut i: SpecialWallInput) -> SpecialWallInput {
        for (d, l, lr, s) in [(20.0, 30.0, 0.0, 0.0), (6.0, 1.0, 20.0, 0.0), (6.0, 1.0, 0.0, 30.0), (30.0, 0.0, 0.0, 0.0)] {
            i.point_loads = vec![PointLoadInput {
                name: "Girder".into(),
                x_ft: 2.0,
                bearing_in: 6.0,
                bearing_depth_in: Some(4.0),
                dead_kips: d,
                live_kips: l,
                roof_live_kips: lr,
                snow_kips: s,
            }]
            .into_iter()
            .chain(i.point_loads)
            .collect();
        }
        i
    }

    /// Walls that between them use every value.
    fn walls() -> Vec<(&'static str, SpecialWallInput)> {
        let typed = SpecialWallInput::example();
        let push = |i: &SpecialWallInput, kips: f64| {
            let mut t = i.clone();
            t.loads[0].kips = kips;
            t
        };
        let mut windy = SpecialWallInput::starter();
        windy.loads.push(WallLoad { name: "Wind".into(), kind: LoadKind::Wind, kips: 9.0, ..WallLoad::default() });
        windy.loads.push(WallLoad { name: "Earth".into(), kind: LoadKind::Earth, kips: 3.0, ..WallLoad::default() });
        let mut solid = SpecialWallInput::starter();
        solid.openings.clear();
        let mut line = push(&typed, 0.0);
        (line.load_source, line.line_label) = (LoadSource::Diaphragm, "A".into());
        let mut wind_line = line.clone();
        wind_line.line_label = "B".into();
        vec![
            ("typed", typed.clone()),
            ("special", SpecialWallInput { drift: Some(0.02), ..push(&typed, 200.0) }),
            ("stress", SpecialWallInput { drift: None, ..push(&typed, 300.0) }),
            ("grade 80, thin ends", SpecialWallInput {
                fy_psi: 80_000.0,
                left: EndInput { count: 2.0, ..typed.left.clone() },
                ..typed.clone()
            }),
            ("light", SpecialWallInput { web_mode: super::super::WebMode::Minimum, ..push(&typed, 5.0) }),
            ("starter", loaded(windy)),
            ("starter, pushed", push(&SpecialWallInput::starter(), 60.0)),
            ("gravity lintel", SpecialWallInput { lintel_role: super::super::LintelRole::Gravity, ..SpecialWallInput::starter() }),
            ("solid", loaded(solid)),
            ("diaphragm, seismic", line),
            ("diaphragm, wind", wind_line),
        ]
    }

    fn same(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x == y || (x - y).abs() <= 1e-6 * x.abs().max(1.0))
    }

    #[test]
    fn typing_the_calculators_own_value_changes_nothing() {
        let d = line();
        let mut wrong = Vec::new();
        for (title, i) in walls() {
            let base = numbers(&evaluate(&i, Some(&d)).unwrap_or_else(|e| panic!("{title}: {e:?}")));
            for a in assumed(&i, Some(&d)) {
                let r = numbers(&evaluate(&set(&i, a.name, a.value), Some(&d)).unwrap_or_else(|e| panic!("{title} {}: {e:?}", a.name)));
                // One number stands for every pier in this one.
                let one = a.name == "phi_v" && !i.openings.is_empty();
                if !one && !same(&r, &base) {
                    wrong.push(format!("{title}: {} = {} ({})", a.name, a.value, a.why));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn every_value_reaches_a_check() {
        let d = line();
        let mut seen = std::collections::BTreeSet::new();
        for (_, i) in walls() {
            let base = numbers(&evaluate(&i, Some(&d)).unwrap());
            for a in assumed(&i, Some(&d)) {
                for f in [0.1, 0.5, 0.9, 1.1, 2.0, 5.0] {
                    let v = if a.value == 0.0 { 0.5 } else { a.value * f };
                    if evaluate(&set(&i, a.name, v), Some(&d)).is_ok_and(|r| !same(&numbers(&r), &base)) {
                        seen.insert(a.name);
                    }
                }
            }
        }
        let still: Vec<_> = OwnValues::FIELDS.iter().map(|f| f.0).filter(|n| !seen.contains(n)).collect();
        assert!(still.is_empty(), "move nothing: {still:?}");
    }

    #[test]
    fn a_value_set_is_on_the_record_and_a_bad_one_is_refused() {
        let mut i = set(&SpecialWallInput::example(), "phi_v", 0.6);
        i.own.why = "plan reviewer asked".into();
        let r = evaluate(&i, None).unwrap();
        let s = r.steps.iter().find(|s| s.title == ses_calc::own::OWN_STEP).expect("the step");
        assert!(s.result.contains("0.6") && s.result.contains("plan reviewer asked"), "{}", s.result);
        assert!(r.warnings.iter().any(|n| n.contains("plan reviewer asked")));
        assert!(evaluate(&set(&i, "phi_t", 0.0), None).is_err(), "no strength is not a pass");
        assert!(evaluate(&set(&i, "rho_l", f64::NAN), None).is_err());
    }
}
