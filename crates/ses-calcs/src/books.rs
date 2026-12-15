//! Every calculator ships with its audit textbook (aj, 2026-12-15; ADR
//! 0069, AGENTS.md rule 17). A method registered here with no book in
//! `crates/ses-book/books` fails this test. `PENDING` lists the methods
//! whose books are still being written: it may only shrink, and a method in
//! it that has a book fails too, so the list stays honest.

use crate::registry;

/// Methods without a book yet. Remove a line when its book lands; never
/// add one (a new calculator ships with its book).
const PENDING: &[&str] = &[
    "beam",
    "building_criteria",
    "building_geometry",
    "building_loads",
    "column",
    "concrete.beam",
    "concrete.column",
    "concrete.special_shearwall",
    "crane_pad_bearing",
    "design_criteria",
    "floor_joist",
    "foundation",
    "retaining_wall",
    "seismic_building",
    "seismic_criteria",
    "site_criteria",
    "snow_criteria",
    "wall_stud",
    "wind_building_criteria",
    "wind_site_criteria",
    "wood.column",
    "wood_diaphragm",
    "wood_shearwall",
];

#[test]
fn every_calculator_has_its_audit_textbook() {
    let lib = ses_book::parse::release();
    let has = |id: &str| lib.books.iter().any(|b| b.method == id);
    let mut missing = Vec::new();
    let mut ids = Vec::new();
    for m in registry().iter() {
        ids.push(m.id());
        if !has(m.id()) && !PENDING.contains(&m.id()) {
            missing.push(m.id());
        }
    }
    assert!(
        missing.is_empty(),
        "calculators with no audit textbook (write crates/ses-book/books/<method>.book): {missing:?}"
    );
    let done: Vec<_> = PENDING.iter().filter(|id| has(id)).collect();
    assert!(done.is_empty(), "these have books now; take them off PENDING: {done:?}");
    let gone: Vec<_> = PENDING.iter().filter(|id| !ids.contains(id)).collect();
    assert!(gone.is_empty(), "PENDING names methods that are not registered: {gone:?}");
}
