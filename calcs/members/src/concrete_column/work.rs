//! The concrete column's detailed results (ADR 0078, 0087): each step
//! beside the picture it works from: the section, the factored column as a
//! free body (Pu, end moments, the shears they need) with its axial and
//! moment diagrams, and the interaction diagram the ratio is read from.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::fbd::{Diagram, FreeBody, Role, Units, num};
use ses_calc::sketch::{Fill, View};
use ses_calc::work::Work;
use ses_concrete::column::{ColumnCombo, ConcreteColumnInput, ConcreteColumnResult};

use super::describe::{elevation, interaction_view, section_view};

pub fn work(input: &Value, outcome: &Outcome) -> Work {
    let (Ok(i), Ok(r)) = (
        serde_json::from_value::<ConcreteColumnInput>(input.clone()),
        serde_json::from_value::<ConcreteColumnResult>(outcome.result.clone()),
    ) else {
        return Work::from_result(&outcome.result);
    };
    work_of(&i, &r)
}

/// The column under one factored combination, kips and ft: Pu on the cap,
/// the larger end moment M2 at the top and M1 at the base (single or double
/// curvature as entered), held by the shears the end moments need.
pub fn body(i: &ConcreteColumnInput, r: &ConcreteColumnResult, c: &ColumnCombo, which: &[Diagram]) -> FreeBody {
    let h = i.height_ft.max(0.5);
    let mut b = FreeBody::new(format!("fbd-{}", c.name), format!("Free body, {} (factored, kips)", c.name)).units(Units::kip_ft());
    b.node("B", [0.0, 0.0]);
    b.node("T", [0.0, h]);
    b.member("m", "B", "T", r.section.h / 12.0, Fill::Concrete);
    if b.force("T", [0.0, -c.pu], format!("Pu, {}", c.name), Role::Applied) {
        b.tag("Pu");
    }
    if b.moment("T", -c.m2, "M2, larger end moment", Role::Applied) {
        b.tag("M2");
    }
    let m1 = if i.double_curvature { -c.m1 } else { c.m1 };
    let added = b.moment("B", m1, format!("M1, smaller end moment ({} curvature)", if i.double_curvature { "double" } else { "single" }), Role::Applied);
    if added {
        b.tag("M1");
    }
    b.hold("B", "T", [1.0, 0.0]);
    if c.slender && c.delta > 1.0 {
        b.note(format!("First-order moments drawn. Slender: Mc = δ·max(M2, M2,min) = {} × {} = {} kip·ft.", num(c.delta), num(c.m2.max(c.m2_min)), num(c.mc)));
    }
    b.with_diagrams("m", which)
}

pub fn work_of(i: &ConcreteColumnInput, r: &ConcreteColumnResult) -> Work {
    let mut w = Work::of_steps(&r.steps);
    let gov = r.combos.iter().find(|c| c.name == r.governing).or_else(|| r.combos.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)));
    let shear = r.combos.iter().max_by(|a, b| a.vu.abs().total_cmp(&b.vu.abs()));
    let view = |id: &str, title: &str, sketch| View { id: id.into(), title: title.into(), sketch };
    let section = || view("section", "Section, bars and ties", section_view(i, Some(r)));
    let pm = || view("interaction", "P–M interaction (strong axis) and every combination", interaction_view(Some(r)));
    let full = [Diagram::Axial, Diagram::Moment];
    for (n, t) in w.titles() {
        let named = |p: &str| t.strip_prefix(p).map(str::trim).and_then(|name| r.combos.iter().find(|c| c.name == name));
        if t == "Section and steel" || t == ses_calc::own::OWN_STEP || t == "Ties" || t == "Spiral" {
            w.add_view(&n, section());
        } else if t.starts_with("Service loads") {
            if let Some(c) = gov {
                w.add_body(&n, body(i, r, c, &full));
            }
        } else if t.starts_with("Pure compression") || t.starts_with("Interaction diagram") {
            w.add_view(&n, section());
            w.add_view(&n, pm());
        } else if let Some(c) = named("Slenderness,") {
            w.add_view(&n, view("elevation", "Column, end moments and buckled shape", elevation(i, Some(r))));
            w.add_body(&n, body(i, r, c, &full));
        } else if let Some(c) = named("Moment magnification,").or_else(|| named("Axial and bending,")) {
            w.add_body(&n, body(i, r, c, &full));
            if t.starts_with("Axial and bending") {
                w.add_view(&n, pm());
            }
        } else if t == "Shear" {
            if let Some(c) = shear {
                let mut b = body(i, r, c, &[Diagram::Shear]);
                b.id = format!("shear-{}", c.name);
                b.title = format!("Free body for shear, {} (factored, kips)", c.name);
                w.add_body(&n, b);
            }
        }
    }
    let mut key = vec![("Section".to_string(), r.section.label.clone())];
    if let Some(c) = gov {
        key.push(("Governing Pu, Mc".into(), format!("{} kips, {} kip·ft ({})", num(c.pu), num(c.mc), c.name)));
    }
    for it in &r.items {
        key.push((it.name.clone(), format!("{:.0}% ({})", it.ratio * 100.0, it.combo)));
    }
    key.push(("φPn,max".into(), format!("{} kips", num(r.strong.phi_pn_max_kip))));
    key.truncate(ses_calc::work::SUMMARY_KEY_ROWS);
    w.key = key;
    w
}
