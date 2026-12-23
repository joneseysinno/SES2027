//! The concrete beam's detailed results (ADR 0078, 0087): each step beside
//! what it works from. The factored free body (uniform load, the arching
//! triangle of a lintel, the reactions) with its shear and moment drawn by
//! [`ses_calc::fbd`], the section, the bars and stirrups, the service loads.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::fbd::{Diagram, FreeBody, num, simple_span};
use ses_calc::sketch::View;
use ses_calc::work::Work;
use ses_concrete::{ConcreteBeamInput, ConcreteBeamResult};

use super::describe::views;

pub fn work(input: &Value, outcome: &Outcome) -> Work {
    let (Ok(i), Ok(r)) = (
        serde_json::from_value::<ConcreteBeamInput>(input.clone()),
        serde_json::from_value::<ConcreteBeamResult>(outcome.result.clone()),
    ) else {
        return Work::from_result(&outcome.result);
    };
    work_of(&i, &r)
}

/// The span under the governing strength row: what Mu and Vu are read from.
pub fn body(i: &ConcreteBeamInput, r: &ConcreteBeamResult, which: &[Diagram]) -> FreeBody {
    let l = r.span_in / 12.0;
    let mut lines = vec![(0.0, l, r.wu_uniform_plf, r.wu_uniform_plf, "Factored uniform load (governing strength row)".to_string())];
    if r.wu_peak_plf > 0.0 {
        lines.push((0.0, l / 2.0, 0.0, r.wu_peak_plf, "Arching triangle, factored".to_string()));
        lines.push((l / 2.0, l, r.wu_peak_plf, 0.0, "Arching triangle, factored".to_string()));
    }
    let mut b = simple_span("fbd-strength", "Free body, factored (governing strength row)", l, i.h_in / 12.0, &[], &lines, false);
    if which.contains(&Diagram::Shear) {
        b.id = "fbd-shear".into();
        b.title = "Free body for shear: Vu taken at the bearing centre + d".into();
        b.note(format!("Vu = {} lb at x = {} in from the support centre (bearing/2 + d).", num(r.vu_kip * 1000.0), num(r.x_shear_in)));
    } else {
        b.note(format!("Mu = {} kip·ft at midspan.", num(r.mu_kip_ft)));
    }
    b.with_diagrams("m", which)
}

pub fn work_of(i: &ConcreteBeamInput, r: &ConcreteBeamResult) -> Work {
    let mut w = Work::of_steps(&r.steps);
    let v = views(i);
    let find = |id: &str| v.iter().find(|x| x.id == id).cloned();
    let add = |w: &mut Work, n: &str, x: Option<View>| {
        if let Some(x) = x {
            w.add_view(n, x);
        }
    };
    for (n, t) in w.titles() {
        match t.as_str() {
            "Section" | ses_calc::own::OWN_STEP => {
                add(&mut w, &n, find("section"));
                add(&mut w, &n, find("elevation"));
            }
            "Loads and factored moment" => {
                add(&mut w, &n, find("loads"));
                if i.lintel {
                    add(&mut w, &n, find("lintel"));
                }
                w.add_body(&n, body(i, r, &[Diagram::Moment]));
            }
            "Flexural strength" | "Minimum flexural steel" => {
                add(&mut w, &n, find("section"));
                w.add_body(&n, body(i, r, &[Diagram::Moment]));
            }
            "One-way shear" => {
                add(&mut w, &n, find("bars"));
                w.add_body(&n, body(i, r, &[Diagram::Shear]));
            }
            "Section properties for deflection" => add(&mut w, &n, find("section")),
            "Deflection" => {
                add(&mut w, &n, find("loads"));
                add(&mut w, &n, find("elevation"));
            }
            _ => add(&mut w, &n, find("elevation")),
        }
    }
    w.key = vec![
        ("Section".into(), format!("{} × {} in, {} {}", num(i.b_in), num(i.h_in), num(i.bar_count), i.bar.label())),
        ("Mu, φMn".into(), format!("Mu {} · φMn {} kip·ft", num(r.mu_kip_ft), num(r.phi_mn_kip_ft))),
        ("Vu, φVn".into(), format!("Vu {} · φVn {} kips", num(r.vu_kip), num(r.phi_vn_kip))),
        ("Deflection".into(), format!("{} in (limit {} in)", num(r.deflection_in), num(r.deflection_limit_in))),
        ("Reaction, factored".into(), format!("{} lb each end", num(r.wu_uniform_plf * r.span_in / 24.0 + r.wu_peak_plf * r.span_in / 48.0))),
    ];
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_free_body_gives_the_sheets_moment() {
        for lintel in [false, true] {
            let mut i = ConcreteBeamInput::default();
            i.lintel = lintel;
            let r = ses_concrete::check_beam(&i).unwrap();
            let b = body(&i, &r, &[Diagram::Moment]);
            assert!(b.closes(1e-9));
            let m = b.stations("m", 200).iter().map(|s| s.m).fold(f64::MIN, f64::max);
            assert!((m / 1000.0 - r.mu_kip_ft).abs() <= 0.005 * r.mu_kip_ft.max(1e-9), "lintel {lintel}: {m} vs {}", r.mu_kip_ft);
        }
    }
}
