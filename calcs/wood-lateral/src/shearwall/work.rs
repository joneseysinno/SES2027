//! The wood shear wall's detailed results (ADR 0078, 0087): every step
//! beside a free body of the pier it works from, drawn by `ses_calc::fbd`:
//! the story shear at the top, the dead load on the wall, and the holdown
//! tension, chord compression and base shear that hold it.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::fbd::{FreeBody, Role, num};
use ses_calc::work::Work;
use ses_wood::shearwall::{DesignMethod, PierForces, WoodShearwallInput, WoodShearwallResult};

/// One pier (or the whole wall) under the governing lateral load, `full`
/// dead load (compression case) or 0.6 of it (uplift case).
pub fn pier_body(i: &WoodShearwallInput, p: &PierForces, full: bool) -> FreeBody {
    let h = i.height_ft.max(1.0);
    let b = p.width_ft.max(0.5);
    let (v, lateral) = if p.unit_shear_wind_plf >= p.unit_shear_seismic_plf { (p.unit_shear_wind_plf, "0.6W") } else { (p.unit_shear_seismic_plf, "0.7E") };
    // Dead on the pier, back from C = v h + wd b / 2.
    let wd = (2.0 * (p.compression_lb - v * h) / b).max(0.0);
    let (k, case) = if full { (1.0, format!("D + {lateral}")) } else { (0.6, format!("0.6D + {lateral}")) };
    let (id, what) = if full { (format!("pier-{}-c", p.index), "chord compression") } else { (format!("pier-{}-t", p.index), "holdown tension") };
    let mut fb = FreeBody::new(id, format!("Free body, pier {} ({} ft), {case}: {what}", p.index + 1, num(b)));
    fb.node("BL", [0.0, 0.0]);
    fb.node("BR", [b, 0.0]);
    fb.node("TL", [0.0, h]);
    fb.node("TR", [b, h]);
    fb.member("base", "BL", "BR", 0.0, ses_calc::sketch::Fill::Structure);
    fb.member("top", "TL", "TR", 0.0, ses_calc::sketch::Fill::Structure);
    fb.member("left", "BL", "TL", 0.0, ses_calc::sketch::Fill::Structure);
    fb.member("right", "BR", "TR", 0.0, ses_calc::sketch::Fill::Structure);
    if fb.force("TL", [v * b, 0.0], format!("Story shear on the pier, v b = {} plf × {} ft ({lateral}, ASD)", num(v), num(b)), Role::Applied) {
        fb.tag("V");
    }
    if fb.line("top", 0.0, b, k * wd, k * wd, [0.0, -1.0], format!("Dead load × {}", num(k)), Role::Applied) {
        fb.tag("wD");
    }
    fb.hold("BL", "BR", [0.0, 1.0]);
    // Name the reactions as a designer reads them.
    for a in fb.actions.iter_mut().filter(|a| a.role == Role::Reaction) {
        if let ses_calc::fbd::Load::Force { f } = a.load {
            let at_left = matches!(&a.on, ses_calc::fbd::On::Node { node } if node == "BL");
            if f[0].abs() > f[1].abs() {
                a.tag = "Vb".into();
                a.what = "Base shear (sill anchorage)".into();
            } else if at_left && f[1] < 0.0 {
                a.tag = "T".into();
                a.what = "Holdown tension, left end".into();
            } else if f[1] > 0.0 {
                a.tag = if at_left { "C'".into() } else { "C".into() };
                a.what = format!("Chord compression, {} end", if at_left { "left" } else { "right" });
            }
        }
    }
    if i.method == DesignMethod::Perforated {
        fb.note("Perforated wall: drawn as one pier by statics; the sheet's holdowns use vmax h (SDPWS 4.3.6.4.2).");
    }
    fb.note(format!("The sheet: T = v h − 0.6 wD b/2 = {} lb; C = v h + wD b/2 = {} lb.", num(p.tension_lb), num(p.compression_lb)));
    fb
}

pub fn work(input: &Value, outcome: &Outcome) -> Work {
    let (Ok(i), Ok(r)) = (
        serde_json::from_value::<WoodShearwallInput>(input.clone()),
        serde_json::from_value::<WoodShearwallResult>(outcome.result.clone()),
    ) else {
        return Work::from_result(&outcome.result);
    };
    let mut w = Work::of_steps(&r.steps);
    // The pier the governing tension comes from (the narrowest, as a rule).
    let pier = r.piers.iter().max_by(|a, b| a.tension_lb.total_cmp(&b.tension_lb)).cloned().unwrap_or(PierForces {
        index: 0,
        width_ft: i.length_ft,
        unit_shear_wind_plf: r.v_wind_plf,
        unit_shear_seismic_plf: r.v_seismic_plf,
        tension_lb: r.governing_tension_lb,
        compression_lb: r.governing_compression_lb,
        aspect: i.height_ft / i.length_ft.max(0.5),
    });
    for (n, t) in w.titles() {
        if t == ses_calc::own::OWN_STEP {
            if let Some(v) = super::views(&i).into_iter().find(|v| v.id == "elevation") {
                w.add_view(&n, v);
            }
        } else if t.contains("compression") && !t.contains("tension") {
            w.add_body(&n, pier_body(&i, &pier, true));
        } else if t.contains("tension") && t.contains("compression") {
            w.add_body(&n, pier_body(&i, &pier, false));
            w.add_body(&n, pier_body(&i, &pier, true));
        } else {
            w.add_body(&n, pier_body(&i, &pier, false));
        }
    }
    w.key = vec![
        ("Unit shear".into(), format!("wind {} · seismic {} plf", num(r.v_wind_plf), num(r.v_seismic_plf))),
        ("Allowable unit shear".into(), format!("wind {} · seismic {} plf", num(r.v_allow_wind_plf), num(r.v_allow_seismic_plf))),
        ("Holdown tension T".into(), format!("{} lb", num(r.governing_tension_lb))),
        ("Chord compression C".into(), format!("{} lb", num(r.governing_compression_lb))),
        ("Demand / capacity".into(), format!("{:.0}%", r.demand_capacity_ratio * 100.0)),
    ];
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_calc::Method;

    #[test]
    fn the_pier_free_body_gives_the_sheets_t_and_c() {
        let p = PierForces { index: 0, width_ft: 16.0, unit_shear_wind_plf: 187.5, unit_shear_seismic_plf: 175.0, tension_lb: 1395.0, compression_lb: 2675.0, aspect: 0.625 };
        let mut i: WoodShearwallInput = serde_json::from_value(crate::shearwall::WoodShearwall.blank()).unwrap();
        i.height_ft = 10.0;
        for full in [false, true] {
            let b = pier_body(&i, &p, full);
            assert!(b.closes(1e-9), "{:?}", b.residual());
            let get = |tag: &str| {
                b.actions.iter().find(|a| a.tag == tag).map(|a| match a.load {
                    ses_calc::fbd::Load::Force { f } => f[1].abs(),
                    _ => 0.0,
                })
            };
            if full {
                assert!((get("C").unwrap() - 2675.0).abs() < 1e-6);
            } else {
                assert!((get("T").unwrap() - 1395.0).abs() < 1e-6, "{:?}", b.actions);
            }
        }
    }
}
