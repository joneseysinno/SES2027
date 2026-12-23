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
use ses_wood::column::{ColumnCombo, WoodColumnInput, WoodColumnResult};

use super::describe::{capacity, elevation, loads, section};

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
    let side: Vec<_> = if w > 1e-6 { vec![(0.0, h, w, w, format!("Wind on {} ft of wall, {}", num(i.wind_width_ft), c.name))] } else { Vec::new() };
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
    b.with_diagrams("m", &which)
}

/// Net uplift: the post pulled up at the cap, held down at the base.
fn uplift_body(i: &WoodColumnInput, r: &WoodColumnResult, combo: &str, t: f64) -> FreeBody {
    let h = i.height_ft.max(0.5);
    standing(&format!("uplift-{combo}"), &format!("Free body, net uplift ({combo})"), h, r.section.d / 12.0, &[(-t, format!("Net uplift, {combo}"))], 0.0, &[], true)
        .with_diagrams("m", &[Diagram::Axial])
}

pub fn work_of(i: &WoodColumnInput, r: &WoodColumnResult) -> Work {
    let mut w = Work::of_steps(&r.steps);
    let gov = r.combos.iter().filter(|c| c.m <= 0.0).max_by(|a, b| a.ratio.total_cmp(&b.ratio)).or_else(|| r.combos.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)));
    let view = |id: &str, title: &str, sketch| View { id: id.into(), title: title.into(), sketch };
    for (n, t) in w.titles() {
        let after = |p: &str| t.strip_prefix(p).map(str::trim).map(str::to_string);
        if t == "Section" || t == ses_wood::own::OWN_STEP {
            w.add_view(&n, view("section", "Section and the axis that buckles", section(i, Some(r))));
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
        } else if let Some(name) = after("Column stability factor,").or_else(|| after("Compression and bending,")).or_else(|| after("Compression,")) {
            if let Some(c) = r.combos.iter().find(|c| c.name == name) {
                w.add_body(&n, body(i, r, c));
            }
            if t.starts_with("Column stability") {
                w.add_view(&n, view("capacity", "Allowable load against height", capacity(i, Some(r))));
            }
        } else if t.starts_with("Allowable axial load") {
            w.add_view(&n, view("capacity", "Allowable load against height", capacity(i, Some(r))));
        } else if let Some(name) = after("Uplift,") {
            let t = r.items.iter().find(|x| x.name == "Uplift tension").map(|x| x.demand * r.section.area).unwrap_or(r.uplift_lb);
            w.add_body(&n, uplift_body(i, r, &name, t));
        }
    }
    let mut key = vec![("Section".to_string(), r.section.label.clone()), ("P′ (D + L, CD = 1.0)".to_string(), format!("{} lb", num(r.p_allow_lb)))];
    for it in &r.items {
        key.push((it.name.clone(), format!("{:.0}% ({})", it.ratio * 100.0, it.combo)));
    }
    key.push(("Base load (service)".into(), format!("D {} · L {} · S {} · Lr {} lb", num(r.by_case[0]), num(r.by_case[1]), num(r.by_case[2]), num(r.by_case[3]))));
    if r.uplift_lb > 0.0 {
        key.push(("Net uplift".into(), format!("{} lb", num(r.uplift_lb))));
    }
    key.truncate(ses_calc::work::SUMMARY_KEY_ROWS);
    w.key = key;
    w
}
