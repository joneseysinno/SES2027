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
use super::opened;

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
    // Citations name the edition, so the audit can look them up.
    let asce = opened::edition(i);
    for x in w.steps.iter_mut().flat_map(|s| s.refs.iter_mut()) {
        for (from, to) in [("AWC NDS ", "NDS 2024 "), ("ASCE 7 ", &format!("{asce} ")), ("IBC ", "IBC 2024 ")] {
            if let Some(rest) = x.strip_prefix(from) {
                *x = format!("{to}{rest}");
                break;
            }
        }
    }
    // Every combination comes right after the loads.
    let (every, combos) = opened::every_combination(i, r);
    let after = w.steps.iter().rposition(|s| s.title == "Load on one stud" || s.title.starts_with("Wind and earthquake")).map_or(w.steps.len(), |k| k + 1);
    w.steps.insert(after, every);
    for (k, s) in w.steps.iter_mut().enumerate() {
        s.n = (k + 1).to_string();
    }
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
        } else if t.starts_with("Load on one stud") || t == opened::EVERY {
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
    if i.plate != ses_wood::stud::Plate::Same {
        key.push(("Plates".into(), i.plate.species(i.species).label().to_string()));
    }
    for o in &r.openings {
        key.push((format!("{}, each side", capital(&o.label)), format!("({}) king{} and ({}) trimmer{}", o.kings, s(o.kings), o.trimmers, s(o.trimmers))));
    }
    if let Some(c) = bent {
        key.push(("Largest load on one stud".into(), format!("P = {} lb with M = {} in·lb ({})", num(c.p_lb.round()), num(c.m_in_lb.round()), c.name)));
    }
    if key.len() > SUMMARY_KEY_ROWS {
        key.truncate(SUMMARY_KEY_ROWS - 1);
        key.push(("More".into(), "the rest is in the detailed results".into()));
    }
    w.key = key;
    let mut tables = vec![(opened::EVERY.to_string(), combos)];
    tables.extend(opened::counts(i, r));
    for (title, mut t) in tables {
        t.steps = w.steps.iter().filter(|s| s.title == title).map(|s| s.n.clone()).collect();
        w.tables.push(t);
    }
    w.basis = opened::basis(i);
    w.checks = opened::checks(i, r);
    w.passes_on = Some(opened::passes_on(i, r));
    // The king that works hardest, or the stud where there is no opening.
    let hardest = r.openings.iter().filter(|o| o.king.m_in_lb > 0.0).max_by(|a, b| a.king_ratio.total_cmp(&b.king_ratio));
    w.diagram = hardest
        .map(|o| body(r, &o.king, &format!("one king, {}", o.label), i.height_ft, &[Diagram::Moment]))
        .or_else(|| bent.map(|c| body(r, c, "one stud", i.height_ft, &[Diagram::Moment])))
        .map(|b| b.view());
    w.second = opened::second(i, r);
    w
}

fn s(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}
