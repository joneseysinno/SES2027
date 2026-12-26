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
        // Stage C (ADR 0105): the page runs as a graph from its inputs and
        // gives every number the Rust gave.
        match m.kernels(&case.input, &outcome) {
            None => out.push(format!("{name}: page has no kernels, it cannot run")),
            Some(k) => {
                for n in page.missing_kernels(&k) {
                    out.push(format!("{name}: sealed node {n} has no kernel"));
                }
                let run = page.run(&k, &BTreeMap::new());
                for (n, why) in &run.failed {
                    out.push(format!("{name}: {n} did not run: {why}"));
                }
                for d in page.differs(&run) {
                    out.push(format!("{name}: running the graph gives {} = {:?}, Rust gave {}", d.value, d.run, d.page));
                }
            }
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
    let reg = registry();
    let ids: Vec<_> = reg.iter().map(|m| m.id()).collect();
    for id in NOT_YET {
        assert!(
            ids.contains(id),
            "{id} is on NOT_YET but not registered: take it off"
        );
    }
    let reg = registry();
    let done: Vec<_> = reg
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

/// The page is the calculation, not a picture of one (ADR 0105): change an
/// input on the page, run the graph, and it must give what the Rust gives
/// for the changed input, every value on the page.
#[test]
fn a_what_if_on_the_wood_beam_page_matches_running_the_method_again() {
    let m = registry().find("wood.beam").expect("registered");
    // Page input, input field, how to change it.
    let whatifs: [(&str, &str, fn(f64) -> f64); 3] = [
        ("nL", "live_limit", |x| x * 2.0),
        ("nT", "total_limit", |x| x * 0.75),
        ("opening", "opening_ft", |x| x + 1.5), // through `fill`
    ];
    let mut tried = 0;
    let mut report = Vec::new();
    for case in crate::goldens::cases("wood.beam", m.blank()) {
        let Ok(before) = m.run(&case.input, &[]) else { continue };
        let page = m.page(&case.input, &before).expect("page");
        let k = m.kernels(&case.input, &before).expect("kernels");
        for (id, field, change) in whatifs {
            let Some(old) = page.get(id).map(|v| v.value) else { continue };
            let new = change(old);
            let mut input = case.input.clone();
            assert!(m.fill(&mut input, &format!("/{field}"), serde_json::json!(new)));
            let Ok(after) = m.run(&input, &[]) else { continue };
            let again = m.page(&input, &after).expect("page");
            // The layout must not settle differently (auto jack studs, the
            // half-required span rule): those are inputs of the next pass.
            let inputs_moved = again.values.iter().filter(|v| v.role == ses_calc::page::ValueRole::Input && v.id != id).any(|v| {
                page.get(&v.id).is_none_or(|w| !ses_calc::evaluate::close(w.value, v.value))
            });
            if inputs_moved || input["span_rule"] == "half_required" {
                continue;
            }
            tried += 1;
            let run = page.run(&k, &[(id.to_string(), new)].into());
            let d = again.differs(&run);
            if !d.is_empty() {
                report.push(format!("{} {id} -> {new}: {d:?}", case.name));
            }
        }
    }
    assert!(tried >= 10, "only {tried} what-ifs could be compared");
    assert!(report.is_empty(), "{}", report.join("\n"));
}

/// The concrete beam's code equations are checked against the library's
/// own encoding, not only cited (ADR 0108).
#[test]
fn the_concrete_pages_check_aci_equations_against_the_library() {
    // Column: Ec, EIeff, Pc.
    let m = registry().find("concrete.column").expect("registered");
    for case in crate::goldens::cases("concrete.column", m.blank()) {
        let Ok(out) = m.run(&case.input, &[]) else { continue };
        let page = m.page(&case.input, &out).expect("page");
        let library: Vec<_> = ses_codes::page_check::check_page(&page)
            .into_iter()
            .filter(|a| matches!(a.against, ses_codes::page_check::Against::Library { .. }))
            .collect();
        // A value the engineer set is not worked, and lightweight concrete's
        // Ec is the other equation.
        let typed = usize::from(case.input.pointer("/own/ec").is_some() || case.input.pointer("/own/wc_pcf").is_some())
            + usize::from(case.input.pointer("/own/ei").is_some());
        assert_eq!(library.len(), 3 - typed, "{}: {library:?}", case.name);
        assert!(library.iter().all(|a| a.agrees), "{}: {library:?}", case.name);
    }
    let m = registry().find("concrete.beam").expect("registered");
    for case in crate::goldens::cases("concrete.beam", m.blank()) {
        let Ok(out) = m.run(&case.input, &[]) else { continue };
        let page = m.page(&case.input, &out).expect("page");
        let library: Vec<_> = ses_codes::page_check::check_page(&page)
            .into_iter()
            .filter(|a| matches!(a.against, ses_codes::page_check::Against::Library { .. }))
            .collect();
        // Ec, fr, Mcr, Ie, Av,min/s, smax; a value the engineer set is not
        // worked, so there is nothing to compare.
        let typed = ["/own/ec", "/own/fr"].iter().filter(|p| case.input.pointer(p).is_some()).count();
        assert_eq!(library.len(), 6 - typed, "{}: {library:?}", case.name);
        assert!(library.iter().all(|a| a.agrees), "{}: {library:?}", case.name);
    }
}
