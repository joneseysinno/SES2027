//! The wood column's detailed results (ADR 0078, 0087): each step beside
//! the picture it works from. Forces come from the run, drawn by the shared
//! free body ([`ses_calc::fbd`]): the governing combination's post with its
//! axial (N) diagram, the eccentric and wind combination with its moment
//! diagram, and uplift.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::fbd::{Diagram, FreeBody, num, standing};
use ses_calc::sketch::View;
use ses_calc::work::Work;
use ses_wood::column::{ColumnCombo, WoodColumnInput, WoodColumnResult, worst_axial};

use super::opened;
use super::describe::{capacity, elevation, fastening, loads, section};

pub fn work(input: &Value, outcome: &Outcome) -> Work {
    let (Ok(i), Ok(r)) = (
        serde_json::from_value::<WoodColumnInput>(input.clone()),
        serde_json::from_value::<WoodColumnResult>(outcome.result.clone()),
    ) else {
        return Work::from_result(&outcome.result);
    };
    work_of(&i, &r)
}

/// The post under one combination, pinned top and bottom: the axial load on
/// the cap (own weight in, as the check takes it), the cap couple P·e and
/// the wind on its face, with the reactions and the N, M diagrams.
pub fn body(i: &WoodColumnInput, r: &WoodColumnResult, c: &ColumnCombo) -> FreeBody {
    let h = i.height_ft.max(0.5);
    let e = i.ecc_in.max(0.0) * i.ecc_share;
    let cap = c.p.max(0.0) * e / 12.0; // ft·lb
    // The check adds the wind's midheight moment w·h²/8 to P·e; recover w.
    let wind_m = (c.m - c.p.max(0.0) * e).max(0.0) / 12.0;
    let w = 8.0 * wind_m / (h * h);
    let side: Vec<_> = if w > 1e-6 { vec![(0.0, h, w, w, format!("Wind on {} ft", num(i.wind_width_ft)))] } else { Vec::new() };
    let mut b = standing(
        &format!("fbd-{}", c.name),
        &format!("Free body, {} (ASD)", c.name),
        h,
        r.section.d / 12.0,
        &[(c.p, format!("P, {} (own weight in)", c.name))],
        -cap,
        &side,
        true,
    );
    let mut which = vec![Diagram::Axial];
    if c.m > 0.0 {
        which.push(Diagram::Moment);
    }
    if cap > 0.0 && w > 0.0 {
        b.note(format!(
            "The check adds P·e = {} ft·lb (at the cap) to w·h²/8 = {} ft·lb (at midheight): M = {} in·lb, an upper bound on the moment drawn.",
            num(cap),
            num(wind_m),
            num(c.m)
        ));
    }
    if c.m_weak > 0.0 {
        b.note(format!("The load is also {} in off centre the weak way: {} in·lb about the other axis.", num(i.ecc_weak_in), num(c.m_weak)));
    }
    b.with_diagrams("m", &which)
}

/// Net uplift: the post pulled up at the cap, held down at the base.
fn uplift_body(i: &WoodColumnInput, r: &WoodColumnResult, combo: &str, t: f64) -> FreeBody {
    let h = i.height_ft.max(0.5);
    standing(&format!("uplift-{combo}"), &format!("Free body, net uplift ({combo})"), h, r.section.d / 12.0, &[(-t, format!("Net uplift, {}", combo.split(" (").next().unwrap_or(combo)))], 0.0, &[], true)
        .with_diagrams("m", &[Diagram::Axial])
}

pub fn work_of(i: &WoodColumnInput, r: &WoodColumnResult) -> Work {
    let mut w = Work::of_steps(&r.steps);
    // Every combination, right after the loads it adds up.
    let at = w.steps.iter().position(|s| s.title.starts_with("Axial load by case")).map_or(0, |k| k + 1);
    w.steps.insert(at, opened::combos_step(i, r));
    for (k, s) in w.steps.iter_mut().enumerate() {
        s.n = (k + 1).to_string();
        // With the edition, so the audit can look each clause up.
        for r in &mut s.refs {
            if let Some(rest) = r.strip_prefix("AWC NDS ") {
                *r = format!("NDS 2024 {rest}");
            }
        }
        if s.title.starts_with("Post base") {
            s.refs.push("Simpson Strong-Tie ABA, ABU and ABW product data; ICC-ES ESR-1622".into());
        }
    }
    let gov = worst_axial(&r.combos);
    let view = |id: &str, title: &str, sketch| View { id: id.into(), title: title.into(), sketch };
    for (n, t) in w.titles() {
        let after = |p: &str| t.strip_prefix(p).map(str::trim).map(str::to_string);
        if t == "Section" || t == ses_wood::own::OWN_STEP {
            w.add_view(&n, view("section", "Section and the axis that buckles", section(i, Some(r))));
        } else if t == opened::COMBOS {
            if let Some(c) = gov {
                w.add_body(&n, body(i, r, c));
            }
        } else if t.starts_with("Axial load by case") {
            w.add_view(&n, view("loads", "Axial load by case", loads(i, Some(r))));
            if let Some(c) = gov {
                w.add_body(&n, body(i, r, c));
            }
        } else if t.starts_with("Effective length") {
            w.add_view(&n, view("elevation", "Column, bracing and loads", elevation(i, Some(r))));
        } else if t.starts_with("Euler") {
            w.add_view(&n, view("elevation", "Column, bracing and loads", elevation(i, Some(r))));
            w.add_view(&n, view("capacity", "Allowable load against height", capacity(i, Some(r))));
        } else if let Some(name) = after("Column stability factor,").or_else(|| after("Compression and bending,")).or_else(|| after("Compression,")).or_else(|| after("Bearing at the base,")) {
            if let Some(c) = r.combos.iter().find(|c| c.name == name) {
                w.add_body(&n, body(i, r, c));
            }
            if t.starts_with("Column stability") {
                w.add_view(&n, view("capacity", "Allowable load against height", capacity(i, Some(r))));
            }
        } else if t.starts_with("Allowable axial load") {
            w.add_view(&n, view("capacity", "Allowable load against height", capacity(i, Some(r))));
        } else if t.starts_with("Plies joined") {
            w.add_view(&n, view("fastening", "How the plies are joined", fastening(r).in_units(ses_calc::sketch::Unit::Inches)));
        } else if t.starts_with("Post base") {
            // The way that uses the base most.
            match (&r.post_base, r.combos.iter().max_by(|a, b| a.p.total_cmp(&b.p))) {
                (Some(b), _) if b.up / b.up_allow > b.down / b.down_allow => w.add_body(&n, uplift_body(i, r, "the largest pull", b.up)),
                (_, Some(c)) => w.add_body(&n, body(i, r, c)),
                _ => {}
            }
        } else if let Some(name) = after("Uplift,") {
            let t = r.items.iter().find(|x| x.name == "Uplift tension").map(|x| x.demand * r.section.area).unwrap_or(r.uplift_lb);
            w.add_body(&n, uplift_body(i, r, &name, t));
        }
    }
    // The checks have their own table on every view: these are what a plan
    // checker and the framer need beside it.
    let mut key = vec![
        ("Post".to_string(), r.section.label.clone()),
        (
            "Height and bracing".to_string(),
            format!(
                "{} ft, Ke {}, weak axis {}",
                num(i.height_ft),
                num(r.factors.ke),
                if i.sheathed { "braced by sheathing".to_string() } else if i.weak_unbraced_ft > 0.0 && i.weak_unbraced_ft < i.height_ft { format!("braced every {} ft", num(i.weak_unbraced_ft)) } else { "free over the height".to_string() }
            ),
        ),
        ("Allowable load P′ (D + L)".to_string(), format!("{} lb", num(r.p_allow_lb.round()))),
        ("Tallest that passes".to_string(), format!("{:.2} ft", r.max_height_ft)),
    ];
    if let Some(b) = &r.post_base {
        key.push(("Post base".into(), format!("Simpson {}, {}, {}", b.model, b.fasteners, b.anchor)));
    }
    if let Some(j) = &r.joined {
        key.push(("Plies".into(), j.text.clone()));
    }
    key.truncate(ses_calc::work::SUMMARY_KEY_ROWS);
    w.key = key;
    for (starts, mut t) in opened::tables(i, r) {
        t.steps = w.titles().into_iter().filter(|(_, title)| title.starts_with(starts)).map(|(n, _)| n).collect();
        if !t.steps.is_empty() {
            w.tables.push(t);
        }
    }
    w.basis = opened::basis(i);
    w.checks = opened::checks(i, r);
    w.passes_on = Some(opened::passes_on(r));
    w.diagram = Some(view("capacity", "Allowable load against height", capacity(i, Some(r))));
    w.second = opened::second(i, r);
    w
}
