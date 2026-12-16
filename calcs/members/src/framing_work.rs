//! Worked steps and free bodies of the repetitive framing sheets (floor
//! joist, wall stud; ADR 0078, 0087). Their checks store result lines, not
//! steps, so the steps are written here from those lines: nothing stored
//! changes, and every number printed is one the check computed.

use ses_calc::fbd::{Diagram, FreeBody, num, simple_span, standing};
use ses_calc::work::{StepCheck, Work, WorkStep};

fn step(title: &str, formula: &str, subst: String, result: String, refs: &[&str]) -> WorkStep {
    WorkStep {
        title: title.into(),
        formula: formula.into(),
        subst,
        result,
        refs: refs.iter().map(|r| r.to_string()).collect(),
        ..Default::default()
    }
}

fn checked(mut s: WorkStep, ratio: f64) -> WorkStep {
    s.check = Some(StepCheck { ok: ratio <= 1.0, text: format!("demand / capacity = {:.2}", ratio), ratio: Some(ratio) });
    s
}

/// Codes cited as `code:nds-2024/3.3` print as "NDS 2024 3.3".
fn refs(cites: &[String]) -> Vec<String> {
    cites
        .iter()
        .map(|c| {
            let c = c.strip_prefix("code:").unwrap_or(c);
            match c.split_once('/') {
                Some((ed, loc)) => format!("{} {loc}", ed.to_uppercase().replacen('-', " ", 1)),
                None => c.to_string(),
            }
        })
        .collect()
}

pub mod joist {
    use super::*;
    use ses_wood::joist::{JoistCheck, JoistDemand};

    /// One joist as a simple span under `w` plf.
    pub fn body(d: &JoistDemand, id: &str, title: &str, w: f64, what: &str, which: &[Diagram]) -> FreeBody {
        simple_span(id, title, d.span_ft.max(0.5), 0.0, &[], &[(0.0, d.span_ft.max(0.5), w, w, what.to_string())], false).with_diagrams("m", which)
    }

    pub fn work(d: &JoistDemand, r: &JoistCheck) -> Work {
        let l = d.span_ft;
        let (wd, wl) = (r.dead_plf, r.live_plf);
        let mut w = Work::default();
        let both = |which: &[Diagram]| body(d, "fbd-dl", "Free body, one joist, D + L", wd + wl, "Floor dead + live on one joist", which);
        let dead = |which: &[Diagram]| body(d, "fbd-d", "Free body, one joist, D only", wd, "Floor dead on one joist", which);
        w.steps.push(step(
            "Load on one joist",
            "w = q × s / 12",
            format!("w_D = {} psf × {} in / 12;  w_L = {} psf × {} in / 12", num(d.dead_psf), num(d.spacing_in), num(d.live_psf), num(d.spacing_in)),
            format!("w_D = {} plf, w_L = {} plf, w = {} plf", num(wd), num(wl), num(wd + wl)),
            &["ASCE 7-22 2.4.1"],
        ));
        w.add_body("1", both(&[]));
        w.steps.push(step(
            "Moment and shear, simple span",
            "M = w L² / 8;  V = R = w L / 2",
            format!("M = {} plf × {} ft² / 8;  V = {} plf × {} ft / 2", num(wd + wl), num(l), num(wd + wl), num(l)),
            format!("M = {} ft·lb, V = R = {} lb", num((wd + wl) * l * l / 8.0), num(r.reaction_lb)),
            &[],
        ));
        w.add_body("2", both(&[Diagram::Shear, Diagram::Moment]));
        for it in &r.items {
            let n = (w.steps.len() + 1).to_string();
            let dead_only = it.name.contains("dead only");
            let wv = if dead_only { wd } else { wd + wl };
            let (formula, subst) = if it.name.starts_with("Bending") {
                ("M = w L² / 8;  M′ = Fb′ S (sawn) or the maker's M × CD", format!("M = {} × {}² / 8 = {} ft·lb;  M′ = {} ft·lb", num(wv), num(l), num(it.demand), num(it.capacity)))
            } else if it.name.starts_with("Shear") {
                ("V = w L / 2;  V′ = 2 Fv′ A / 3 (sawn) or the maker's V × CD", format!("V = {} × {} / 2 = {} lb;  V′ = {} lb", num(wv), num(l), num(it.demand), num(it.capacity)))
            } else {
                let live = it.name.contains("live");
                let wv = if live { wl } else { wd + wl };
                ("Δ = 5 w L⁴ / (384 E I);  limit = L / n", format!("w = {} plf, L = {} ft:  Δ = {} in;  limit = {} in", num(wv), num(l), num(it.demand), num(it.capacity)))
            };
            w.steps.push(checked(
                WorkStep { refs: refs(&it.cites), ..step(&it.name, formula, subst, format!("{} ≤ {} {} → {:.0}%", num(it.demand), num(it.capacity), it.unit, it.ratio * 100.0), &[]) },
                it.ratio,
            ));
            let which: &[Diagram] = if it.name.starts_with("Bending") {
                &[Diagram::Moment]
            } else if it.name.starts_with("Shear") {
                &[Diagram::Shear]
            } else {
                &[]
            };
            if it.name.starts_with("Deflection") && it.name.contains("live") {
                w.add_body(&n, body(d, "fbd-l", "Free body, one joist, L only", wl, "Floor live on one joist", &[]));
            } else if dead_only {
                w.add_body(&n, dead(which));
            } else {
                w.add_body(&n, both(which));
            }
        }
        w.key = vec![("Joist".into(), r.section.clone()), ("Span / spacing".into(), format!("{} ft @ {} in", num(l), num(d.spacing_in))), ("Reaction, D + L".into(), format!("{} lb", num(r.reaction_lb)))];
        for it in &r.items {
            w.key.push((it.name.clone(), format!("{:.0}%", it.ratio * 100.0)));
        }
        w
    }
}

pub mod stud {
    use super::*;
    use ses_wood::stud::{StudCheck, StudCombo, StudInput};

    /// The wind on one stud that the combination's moment came from, plf
    /// (M = w h² / 8).
    fn wind_plf(i: &StudInput, c: &StudCombo) -> f64 {
        let h = i.height_ft.max(0.5);
        8.0 * c.m_in_lb / 12.0 / (h * h)
    }

    /// One stud between the plates, pinned at both, under a combination.
    pub fn body(i: &StudInput, c: &StudCombo, which: &[Diagram]) -> FreeBody {
        let h = i.height_ft.max(0.5);
        let w = wind_plf(i, c);
        let side: Vec<_> = if w > 1e-6 { vec![(0.0, h, w, w, format!("Wind on {} in of wall, {}", num(i.spacing_in), c.name))] } else { Vec::new() };
        let d = ses_wood::section::SawnSection::from_nominal(i.nominal).d / 12.0;
        standing(&format!("fbd-{}", c.name), &format!("Free body, one stud, {} (ASD)", c.name), h, d, &[(c.p_lb, format!("P on one stud, {}", c.name))], 0.0, &side, true)
            .with_diagrams("m", which)
    }

    pub fn work(i: &StudInput, r: &StudCheck) -> Work {
        let s12 = i.spacing_in / 12.0;
        let mut w = Work::default();
        let named = |n: &str| r.combos.iter().find(|c| c.name == n);
        let worst = r.combos.iter().max_by(|a, b| a.p_lb.total_cmp(&b.p_lb));
        let windy = r.combos.iter().filter(|c| c.m_in_lb > 0.0).max_by(|a, b| a.ratio.total_cmp(&b.ratio));
        w.steps.push(step(
            "Load on one stud",
            "P = w_top × s / 12 (each case)",
            format!(
                "D {} plf, L {} plf, Lr {} plf, S {} plf × {} in / 12;  wind {} psf × {} in / 12",
                num(i.dead_plf), num(i.live_plf), num(i.roof_live_plf), num(i.snow_plf), num(i.spacing_in), num(i.wind_psf), num(i.spacing_in)
            ),
            format!(
                "D {} lb, L {} lb, Lr {} lb, S {} lb; wind {} plf (strength level)",
                num(i.dead_plf * s12), num(i.live_plf * s12), num(i.roof_live_plf * s12), num(i.snow_plf * s12), num(i.wind_psf * s12)
            ),
            &["ASCE 7-22 2.4.1"],
        ));
        if let Some(c) = worst {
            w.add_body("1", body(i, c, &[Diagram::Axial]));
        }
        for it in &r.items {
            let n = (w.steps.len() + 1).to_string();
            let combo = it.name.split_once(", ").and_then(|(_, c)| named(c));
            let (formula, subst) = if it.name.starts_with("Slenderness") {
                ("ℓe/d = Ke ℓu / d;  limit = 50", format!("ℓe/d = {}", num(it.demand)))
            } else if it.name.starts_with("Compression and wind") {
                let c = combo.or(windy);
                (
                    "(fc/Fc′)² + fb / [Fb′ (1 − fc/FcE)] ≤ 1.0",
                    match c {
                        Some(c) => format!("fc = {} psi, Fc′ = {} psi, fb = {} psi, Fb′ = {} psi, FcE = {} psi", num(c.fc), num(c.fc_adj), num(c.fb), num(c.fb_adj), num(r.fce)),
                        None => format!("interaction = {}", num(it.demand)),
                    },
                )
            } else if it.name.starts_with("Compression") {
                (
                    "fc = P / A;  Fc′ = Fc* CP",
                    match combo {
                        Some(c) => format!("P = {} lb;  fc = {} psi;  CP = {};  Fc′ = {} psi", num(c.p_lb), num(c.fc), num(c.cp), num(c.fc_adj)),
                        None => format!("fc = {} psi", num(it.demand)),
                    },
                )
            } else if it.name.starts_with("Bearing") {
                ("fc⊥ = P / A;  Fc⊥′ = Fc⊥ (Cb = 1)", format!("fc⊥ = {} psi;  Fc⊥′ = {} psi", num(it.demand), num(it.capacity)))
            } else {
                ("Δ = 5 w h⁴ / (384 E I);  limit = h / n", format!("Δ = {} in;  limit = {} in", num(it.demand), num(it.capacity)))
            };
            w.steps.push(checked(
                WorkStep {
                    refs: refs(&it.cites),
                    ..step(&it.name, formula, subst, format!("{} ≤ {} {} → {:.0}%", num(it.demand), num(it.capacity), it.unit, it.ratio * 100.0), &[])
                },
                it.ratio,
            ));
            let pick = if it.name.starts_with("Compression and wind") || it.name.starts_with("Wind") { combo.or(windy) } else { combo.or(worst) };
            if let Some(c) = pick {
                let which: &[Diagram] = if c.m_in_lb > 0.0 { &[Diagram::Axial, Diagram::Moment] } else { &[Diagram::Axial] };
                w.add_body(&n, body(i, c, which));
            }
        }
        w.key = vec![("Stud".into(), r.section.clone()), ("Height / spacing".into(), format!("{} ft @ {} in", num(i.height_ft), num(i.spacing_in))), ("Tallest that passes".into(), format!("{} ft", num(r.max_height_ft)))];
        for it in &r.items {
            w.key.push((it.name.clone(), format!("{:.0}%", it.ratio * 100.0)));
        }
        w
    }
}

/// The design aids that size one demand in several materials (beam,
/// column): every option's steps, grouped by option, beside a free body of
/// the demand with its loads case by case.
pub mod options {
    use super::*;
    use ses_check::{BeamDemand, CaseLoads, ColumnDemand, MemberOption};

    fn cases(loads: &CaseLoads) -> Vec<(String, f64)> {
        loads.loads.iter().filter(|l| l.axial != 0.0).map(|l| (format!("{} ({})", l.case.symbol(), "service"), l.axial)).collect()
    }

    /// The span with each case's line load stacked, held by statics.
    pub fn beam_body(d: &BeamDemand, which: &[Diagram]) -> FreeBody {
        let l = d.span_ft.max(0.5);
        let lines: Vec<_> = cases(&d.loads_plf).into_iter().map(|(what, w)| (0.0, l, w, w, what)).collect();
        let id = if which.is_empty() { "fbd-loads" } else { "fbd-loads-vm" };
        let mut b = simple_span(id, "Free body, service loads by case (each option factors them its own way)", l, 0.0, &[], &lines, false);
        b.note("Each option applies its own combinations (strength for concrete and steel, ASD for wood) to these service loads.");
        b.with_diagrams("m", which)
    }

    /// The column with each case's axial load on its cap.
    pub fn column_body(d: &ColumnDemand) -> FreeBody {
        let h = d.length_ft.max(0.5);
        let down: Vec<_> = cases(&d.loads).into_iter().map(|(what, p)| (p, what)).collect();
        standing("fbd-loads", "Free body, service loads by case", h, 0.0, &down, 0.0, &[], true).with_diagrams("m", &[Diagram::Axial])
    }

    fn add_options(w: &mut Work, options: &[&MemberOption], body: &dyn Fn(&str) -> FreeBody) {
        for (k, o) in options.iter().enumerate() {
            let group = format!("{} — {}", o.material.label(), o.section);
            for (j, s) in o.steps.iter().enumerate() {
                let mut ws = WorkStep::from(s);
                ws.n = format!("{}.{}", k + 2, j + 1);
                ws.group = group.clone();
                let n = ws.n.clone();
                w.steps.push(ws);
                w.add_body(&n, body(&s.title));
            }
        }
    }

    pub fn beam_work(d: &BeamDemand, options: &[&MemberOption]) -> Work {
        let mut w = Work::default();
        let total: f64 = d.loads_plf.loads.iter().map(|l| l.axial).sum();
        let l = d.span_ft;
        w.steps.push(WorkStep {
            n: "1".into(),
            ..step(
                "Service loads and reactions",
                "R = w L / 2;  M = w L² / 8 (each case)",
                format!("Σw = {} plf;  L = {} ft", num(total), num(l)),
                format!("R = {} lb, M = {} ft·lb (sum of service cases)", num(total * l / 2.0), num(total * l * l / 8.0)),
                &[],
            )
        });
        w.add_body("1", beam_body(d, &[Diagram::Shear, Diagram::Moment]));
        add_options(&mut w, options, &|title: &str| {
            if title.contains("hear") || title.contains("Fv") {
                beam_body(d, &[Diagram::Shear])
            } else {
                beam_body(d, &[Diagram::Moment])
            }
        });
        w
    }

    pub fn column_work(d: &ColumnDemand, options: &[&MemberOption]) -> Work {
        let mut w = Work::default();
        let total: f64 = d.loads.loads.iter().map(|l| l.axial).sum();
        w.steps.push(WorkStep {
            n: "1".into(),
            ..step("Service loads on the cap", "P = Σ case loads", format!("{} cases, ℓ = {} ft", d.loads.loads.len(), num(d.length_ft)), format!("ΣP = {} lb (service)", num(total)), &[])
        });
        w.add_body("1", column_body(d));
        add_options(&mut w, options, &|_| column_body(d));
        w
    }
}
