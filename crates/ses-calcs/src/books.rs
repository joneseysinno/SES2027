//! Every calculator ships with its audit textbook (aj, 2026-12-15; ADR
//! 0069, AGENTS.md rule 17). A method registered here with no book in
//! `crates/ses-book/books` fails this test. There is no exception list:
//! a new calculator lands with its book.

use crate::registry;

#[test]
fn every_calculator_has_its_audit_textbook() {
    let lib = ses_book::parse::release();
    let has = |id: &str| lib.books.iter().any(|b| b.method == id);
    let reg = registry();
    let missing: Vec<_> = reg.iter().map(|m| m.id()).filter(|id| !has(id)).collect();
    assert!(
        missing.is_empty(),
        "calculators with no audit textbook (write crates/ses-book/books/<method>.book): {missing:?}"
    );
}

#[test]
fn every_book_is_for_a_registered_calculator() {
    let lib = ses_book::parse::release();
    let reg = registry();
    let ids: Vec<_> = reg.iter().map(|m| m.id()).collect();
    let orphans: Vec<_> = lib.books.iter().map(|b| b.method.as_str()).filter(|m| !ids.contains(m)).collect();
    assert!(orphans.is_empty(), "books for methods that are not registered: {orphans:?}");
}
