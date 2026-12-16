//! Every calculator gives three result levels (aj, 2026-12-15; ADR 0078,
//! AGENTS.md rule 19): a one-page summary, the intermediate report, and
//! detailed results in which every step shows its equation, the numbers in
//! it and the answer, beside a picture (free body, strain diagram, model)
//! of what it works from. `Method::work` supplies the steps and pictures.
//!
//! Checked on every golden case of every registered method. `NOT_YET` lists
//! the methods built before this rule; it may only shrink. A method on it
//! that now passes fails the test until it is taken off, and a new method
//! cannot be added to it.

use std::collections::BTreeMap;

use ses_calc::Method;
use ses_calc::work::SUMMARY_KEY_ROWS;

use crate::registry;

/// Built before the rule, still to draw their steps. Remove a method when
/// its `work` passes; never add one.
const NOT_YET: &[&str] = &[
    "site_criteria",
    "building_criteria",
    "building_geometry",
    "seismic_building",
    "seismic_criteria",
    "snow_criteria",
    "wind_site_criteria",
    "wind_building_criteria",
    "wind_cc_criteria",
    "building_loads",
    "design_criteria",
    "crane_pad_bearing",
    "retaining_wall",
    "beam",
    "column",
    "floor_joist",
    "wall_stud",
    "wood_diaphragm",
    "wood_shearwall",
];

/// What keeps `m` from the three levels, case by case. Empty: it passes.
fn gaps(m: &dyn Method) -> Vec<String> {
    let mut out = Vec::new();
    let mut cases = crate::goldens::cases(m.id(), m.blank());
    if cases.is_empty() {
        cases.push(ses_calc::golden::Case::new("blank", m.blank()));
    }
    for case in cases {
        let bound: BTreeMap<String, serde_json::Value> = case.bound.clone();
        let Ok(outcome) = m.evaluate(ses_calc::Inputs::new(&case.input, &bound)) else {
            continue;
        };
        let work = m.work(&case.input, &outcome);
        let name = case.name;
        if work.steps.is_empty() {
            out.push(format!("{name}: no worked steps"));
            continue;
        }
        let bare = work.bare_steps();
        if !bare.is_empty() {
            out.push(format!("{name}: steps with no picture {bare:?}"));
        }
        let incomplete = work.incomplete_steps();
        if !incomplete.is_empty() {
            out.push(format!("{name}: steps missing equation, numbers or answer {incomplete:?}"));
        }
        let open = work.open_bodies();
        if !open.is_empty() {
            out.push(format!("{name}: free bodies that do not balance {open:?}"));
        }
        let orphans = work.orphan_figures();
        if !orphans.is_empty() {
            out.push(format!("{name}: pictures for steps that are not there {orphans:?}"));
        }
        if work.key.is_empty() && outcome.governing.is_empty() {
            out.push(format!("{name}: the summary has no key results and no governing checks"));
        }
        if work.key.len() > SUMMARY_KEY_ROWS {
            out.push(format!("{name}: {} key results; a one-page summary holds {SUMMARY_KEY_ROWS}", work.key.len()));
        }
    }
    out
}

#[test]
fn every_calculator_has_three_result_levels() {
    let mut report = String::new();
    for m in registry().iter() {
        if NOT_YET.contains(&m.id()) {
            continue;
        }
        let g = gaps(m.as_ref());
        if !g.is_empty() {
            report.push_str(&format!("\n{}:\n  {}", m.id(), g.join("\n  ")));
        }
    }
    assert!(
        report.is_empty(),
        "calculators without full detailed results (draw each step in Method::work):{report}"
    );
}

#[test]
fn the_not_yet_list_only_shrinks() {
    let ids: Vec<_> = registry().iter().map(|m| m.id()).collect();
    for id in NOT_YET {
        assert!(ids.contains(id), "{id} is on NOT_YET but not registered: take it off");
    }
    let done: Vec<_> = registry()
        .iter()
        .filter(|m| NOT_YET.contains(&m.id()) && gaps(m.as_ref()).is_empty())
        .map(|m| m.id())
        .collect();
    assert!(done.is_empty(), "these now give all three levels; take them off NOT_YET: {done:?}");
    assert!(NOT_YET.len() <= 19, "NOT_YET may only shrink");
}
