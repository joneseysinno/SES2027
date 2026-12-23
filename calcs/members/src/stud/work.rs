//! The stud wall's detailed results (ADR 0078, 0087): each step beside the
//! picture it works from. Forces come from the run, drawn by the shared free
//! body: the typical stud, one king and one trimmer of each opening.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::fbd::{Diagram, FreeBody, num, standing};
use ses_calc::sketch::View;
use ses_calc::work::{SUMMARY_KEY_ROWS, Work};
use ses_wood::stud::{StudCheck, StudCombo, StudInput};

use super::describe::{elevation, views};

pub fn work(input: &Value, outcome: &Outcome) -> Work {
    match (serde_json::from_value::<StudInput>(input.clone()), serde_json::from_value::<StudCheck>(outcome.result.clone())) {
        (Ok(i), Ok(r)) => work_of(&i, &r),
        _ => Work::from_result(&outcome.result),
    }
}

/// A piece between two points that hold it, under one combination.
fn body(r: &StudCheck, c: &StudCombo, piece: &str, height_ft: f64, which: &[Diagram]) -> FreeBody {
    let side: Vec<_> = if c.w_plf > 1e-6 { vec![(0.0, height_ft, c.w_plf, c.w_plf, "w".to_string())] } else { Vec::new() };
    standing(
        &format!("fbd-{piece}-{}", c.name),
        &format!("Free body, {piece}, {} (ASD)", c.name),
        height_ft,
        r.section.d / 12.0,
        &[(c.p_lb, "P".to_string())],
        0.0,
        &side,
        true,
    )
    .with_diagrams("m", which)
}

pub fn work_of(i: &StudInput, r: &StudCheck) -> Work {
    let mut w = Work::of_steps(&r.steps);
    let pictures = views(i);
    let view = |id: &str| pictures.iter().find(|v| v.id == id).cloned();
    let combo = |t: &str| t.split_once(", ").and_then(|(_, n)| r.combos.iter().find(|c| c.name == n));
    let bent = r.combos.iter().filter(|c| c.m_in_lb > 0.0).max_by(|a, b| a.ratio.total_cmp(&b.ratio));
    for (n, t) in w.titles() {
        let add = |w: &mut Work, id: &str| {
            if let Some(v) = view(id) {
                w.add_view(&n, v);
            }
        };
        let opening = r.openings.iter().find(|o| t.ends_with(&format!(", {}", o.label)));
        if t == "Section" || t == ses_wood::own::OWN_STEP {
            add(&mut w, "section");
        } else if t.starts_with("Load on one stud") {
            add(&mut w, "loads");
        } else if t.starts_with("Slenderness") || t.starts_with("Euler") {
            add(&mut w, "height");
        } else if t.starts_with("Wind") {
            add(&mut w, "wind");
            if let Some(c) = bent.filter(|_| t.contains("earthquake")) {
                w.add_body(&n, body(r, c, "one stud", i.height_ft, &[Diagram::Moment]));
            }
        } else if let Some(o) = opening.filter(|_| t.starts_with("King stud")) {
            if t.starts_with("King stud loads") {
                w.add_view(&n, View { id: "wall".into(), title: "Kings, trimmers and headers".into(), sketch: elevation(i, Some(r)) });
            }
            let which: &[Diagram] = if o.king.m_in_lb > 0.0 { &[Diagram::Moment] } else { &[Diagram::Axial] };
            w.add_body(&n, body(r, &o.king, &format!("one king, {}", o.label), i.height_ft, which));
        } else if let Some(o) = opening {
            w.add_body(&n, body(r, &o.trimmer, &format!("one trimmer, {}", o.label), o.head_ft, &[Diagram::Axial]));
        } else if let Some(c) = combo(&t) {
            let which: &[Diagram] = if t.starts_with("Shear") {
                &[Diagram::Shear]
            } else if c.m_in_lb > 0.0 {
                &[Diagram::Axial, Diagram::Moment]
            } else {
                &[Diagram::Axial]
            };
            w.add_body(&n, body(r, c, "one stud", i.height_ft, which));
        }
    }
    let mut key = vec![
        ("Studs".to_string(), r.section.label.clone()),
        ("Height, and the tallest that passes".to_string(), format!("{} ft, {} ft", num(i.height_ft), num(r.max_height_ft))),
    ];
    // What gets built at each opening, then the checks, the worst first.
    for o in &r.openings {
        key.push((format!("{}, each side", capital(&o.label)), format!("({}) king{} {:.0}%, ({}) trimmer{} {:.0}%", o.kings, s(o.kings), o.king_ratio * 100.0, o.trimmers, s(o.trimmers), o.trimmer_ratio * 100.0)));
    }
    let mut items: Vec<_> = r.items.iter().filter(|x| x.ratio > 0.0 && !x.name.ends_with("studs")).collect();
    items.sort_by(|a, b| b.ratio.total_cmp(&a.ratio));
    key.extend(items.iter().map(|x| (x.name.clone(), format!("{:.0}% ({})", x.ratio * 100.0, x.combo))));
    if key.len() > SUMMARY_KEY_ROWS {
        key.truncate(SUMMARY_KEY_ROWS - 1);
        key.push(("More".into(), "the rest is in the detailed results".into()));
    }
    w.key = key;
    w
}

fn s(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}
