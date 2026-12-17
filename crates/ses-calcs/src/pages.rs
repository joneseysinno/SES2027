//! Every calculator page as a bigraph (ADR 0100, plan stages A and F).
//!
//! For every golden case of every method that describes its page: the
//! page must be well formed (every value made once, every read known, no
//! cycle), and every formula node must give its page value again from the
//! values it reads, and every node that implements a library equation must
//! agree with the code library's formula (the dual run). The Rust and the
//! printed formula can then never drift apart without this failing.
//!
//! `NOT_YET` lists the methods that do not describe their page yet. It may
//! only shrink.

use std::collections::BTreeMap;

use ses_calc::Method;

use crate::registry;

/// Methods whose page is still one card. Remove one when it describes its
/// page; never add one.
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
    "column",
    "beam",
    "foundation",
    "floor_joist",
    "wall_stud",
    "wood.shear_transfer",
    "wood.column",
    "concrete.beam",
    "concrete.column",
    "wood_diaphragm",
    "wood_shearwall",
    "concrete.special_shearwall",
];

fn gaps(m: &dyn Method) -> (usize, Vec<String>) {
    let mut out = Vec::new();
    let mut pages = 0;
    let mut cases = crate::goldens::cases(m.id(), m.blank());
    if cases.is_empty() {
        cases.push(ses_calc::golden::Case::new("blank", m.blank()));
    }
    for case in cases {
        let bound: BTreeMap<String, serde_json::Value> = case.bound.clone();
        let Ok(outcome) = m.evaluate(ses_calc::Inputs::new(&case.input, &bound)) else {
            continue;
        };
        let name = case.name;
        let Some(page) = m.page(&case.input, &outcome) else {
            out.push(format!("{name}: no page"));
            continue;
        };
        pages += 1;
        for p in page.problems() {
            out.push(format!("{name}: {p}"));
        }
        for a in ses_codes::page_check::check_page(&page) {
            if !a.agrees {
                out.push(format!(
                    "{name}: {} ({}) {:?}: {}",
                    a.compute, a.value, a.against, a.note
                ));
            }
        }
    }
    (pages, out)
}

#[test]
fn every_page_is_a_bigraph_that_agrees_with_its_formulas() {
    let mut report = String::new();
    for m in registry().iter() {
        if NOT_YET.contains(&m.id()) {
            continue;
        }
        let (pages, g) = gaps(m.as_ref());
        if pages == 0 {
            report.push_str(&format!("\n{}: no golden case gave a page", m.id()));
        }
        if !g.is_empty() {
            report.push_str(&format!("\n{}:\n  {}", m.id(), g.join("\n  ")));
        }
    }
    assert!(
        report.is_empty(),
        "pages that do not hold together:{report}"
    );
}

#[test]
fn the_not_yet_list_only_shrinks() {
    let ids: Vec<_> = registry().iter().map(|m| m.id()).collect();
    for id in NOT_YET {
        assert!(
            ids.contains(id),
            "{id} is on NOT_YET but not registered: take it off"
        );
    }
    let done: Vec<_> = registry()
        .iter()
        .filter(|m| NOT_YET.contains(&m.id()))
        .filter(|m| {
            let (pages, g) = gaps(m.as_ref());
            pages > 0 && g.is_empty()
        })
        .map(|m| m.id())
        .collect();
    assert!(
        done.is_empty(),
        "these now describe their page; take them off NOT_YET: {done:?}"
    );
}

#[test]
fn the_wood_beam_cites_nds_equations_the_library_has() {
    let m = registry().find("wood.beam").expect("registered");
    let case = crate::goldens::cases("wood.beam", m.blank())
        .into_iter()
        .find(|c| c.name == "lvl_girder_with_post")
        .expect("golden case");
    let out = m.run(&case.input, &[]).expect("runs");
    let page = m.page(&case.input, &out).expect("page");
    let library: Vec<_> = ses_codes::page_check::check_page(&page)
        .into_iter()
        .filter(|a| matches!(a.against, ses_codes::page_check::Against::Library { .. }))
        .collect();
    // RB (3.3-5), FbE and CL (3.3-6) and fv (3.4-2), each against the library.
    assert_eq!(library.len(), 4, "{library:?}");
    assert!(library.iter().all(|a| a.agrees), "{library:?}");
}
