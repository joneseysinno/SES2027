//! Checking a calculator until it is proven (aj, 2026-12-22; ADR 0132).
//!
//! Two engineers check each calculator's textbook once
//! ([`crate::AUDITORS`]). After that, real sheets are picked at random for
//! an engineer other than the author to check, until an engineer marks the
//! calculator **proven**. Then the picking stops.
//!
//! * Which sheets are picked follows from the sheet's own random id, one in
//!   [`ONE_IN`]: nobody chooses, and asking twice gives the same answer.
//! * A sheet's check is for its numbers as they were (the fingerprint of
//!   method, version and inputs). Change an input and it asks again.
//! * Proven is for the calculator as it was: its major version and the
//!   textbook's text. Change either and it is no longer proven, so the
//!   picking starts again.
//!
//! Records are never edited: marking and taking back are both new records,
//! and the newest one counts.

use minicbor::{Decode, Encode};
use serde::{Deserialize, Serialize};
use ses_ports::{Endpoint, Graph, GraphError, GraphExt, GraphResult, NewEdge, NodeRef, Op, spaces};

use crate::store::BookView;
use crate::{ids, kinds};

/// One sheet in this many is picked for a check.
pub const ONE_IN: u64 = 5;

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
enum AuditRec {
    #[n(0)]
    Proven {
        /// Unix seconds.
        #[n(0)]
        at: u64,
        #[n(1)]
        by: String,
        /// False: taken back.
        #[n(2)]
        on: bool,
        /// The method's major version and the textbook's text it was given
        /// for.
        #[n(3)]
        major: u32,
        #[n(4)]
        book: String,
        #[n(5)]
        note: String,
    },
    #[n(1)]
    Sheet {
        #[n(0)]
        at: u64,
        #[n(1)]
        by: String,
        #[n(2)]
        agrees: bool,
        /// The numbers that were checked.
        #[n(3)]
        fingerprint: String,
        #[n(4)]
        note: String,
    },
}

/// The newest "proven" of a calculator that was not taken back.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ProvenView {
    pub by: String,
    pub at: u64,
    pub major: u32,
    /// [`BookView::hash`] when it was given.
    pub book: String,
    pub note: String,
}

impl BookView {
    /// Marked proven for this major version and this text.
    pub fn is_proven(&self, major: u32) -> bool {
        self.proven.as_ref().is_some_and(|p| p.major == major && p.book == self.hash)
    }
}

/// One engineer's check of one sheet.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SheetCheck {
    pub by: String,
    pub at: u64,
    pub agrees: bool,
    /// The sheet's numbers changed after this check.
    pub stale: bool,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetCheckInput {
    pub agrees: bool,
    #[serde(default)]
    pub note: String,
    /// The fingerprint on the engineer's screen: a sheet saved since is not
    /// what they checked.
    pub fingerprint: String,
}

/// Where one sheet stands in the audit.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SheetAudit {
    /// The calculator is proven: no sheet is picked.
    pub proven: bool,
    /// This sheet was picked.
    pub picked: bool,
    /// The saved sheet's numbers.
    pub fingerprint: String,
    /// The reader wrote the sheet, so someone else must check it.
    #[serde(default)]
    pub own: bool,
    /// Newest first.
    pub checks: Vec<SheetCheck>,
}

impl SheetAudit {
    /// Picked, and no engineer has agreed with the numbers as they are.
    pub fn wanted(&self) -> bool {
        self.picked && !self.proven && !self.checks.iter().find(|c| !c.stale).is_some_and(|c| c.agrees)
    }
}

/// Whether `sheet` of `method` is one of those picked.
pub fn picked(sheet: NodeRef, method: &str) -> bool {
    ids::hash64(&["ses.audit.pick/v1", &sheet.to_string(), method]).is_multiple_of(ONE_IN)
}

pub(crate) fn proven(graph: &dyn Graph, book: NodeRef) -> GraphResult<Option<ProvenView>> {
    let mut best: Option<((u64, u64), bool, ProvenView)> = None;
    for e in graph.edges_at(&book, Some(kinds::PROVES))? {
        let Some(node) = e.role("record") else { continue };
        let Some(AuditRec::Proven { at, by, on, major, book, note }) = graph.get_cbor::<AuditRec>(&node)? else { continue };
        let order = (at, graph.version(&node).unwrap_or(0));
        if best.as_ref().is_none_or(|b| order > b.0) {
            best = Some((order, on, ProvenView { by, at, major, book, note }));
        }
    }
    Ok(best.filter(|b| b.1).map(|b| b.2))
}

fn bad(m: &str) -> GraphError {
    GraphError::Invalid(m.to_string())
}

/// Mark the calculator of `book` proven at `major`, or take it back.
pub fn set_proven(
    graph: &dyn Graph,
    book: &BookView,
    major: u32,
    on: bool,
    note: &str,
    (person, name): (NodeRef, &str),
    at: u64,
) -> GraphResult<()> {
    if on && !book.audited() {
        return Err(bad("Two engineers must agree on every point of the textbook first."));
    }
    if !on && note.trim().is_empty() {
        return Err(bad("Say why the calculator is no longer proven."));
    }
    let _lock = graph.command();
    let rec = AuditRec::Proven { at, by: name.into(), on, major, book: book.hash.clone(), note: note.trim().into() };
    let node = graph.alloc_node(spaces::AUDIT_RECORD)?;
    graph.apply(vec![
        Op::put_cbor(node, &rec)?,
        Op::Link(NewEdge::new(
            kinds::PROVES,
            vec![Endpoint::new("record", node), Endpoint::new("book", ids::book(&book.method)), Endpoint::new("by", person)],
        )),
    ])?;
    Ok(())
}

/// Every check of `sheet` as a sheet of `method`, newest first.
pub fn sheet_checks(graph: &dyn Graph, sheet: NodeRef, method: &str, fingerprint: &str) -> GraphResult<Vec<SheetCheck>> {
    let book = ids::book(method);
    let mut out = Vec::new();
    for e in graph.edges_at(&sheet, Some(kinds::CHECKS))? {
        if e.role("sheet") != Some(sheet) || e.role("book") != Some(book) {
            continue;
        }
        let Some(node) = e.role("record") else { continue };
        let Some(AuditRec::Sheet { at, by, agrees, fingerprint: was, note }) = graph.get_cbor::<AuditRec>(&node)? else { continue };
        let order = graph.version(&node).unwrap_or(0);
        out.push((at, order, SheetCheck { by, at, agrees, stale: was != fingerprint, note }));
    }
    out.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    Ok(out.into_iter().map(|x| x.2).collect())
}

/// Record that an engineer checked `sheet`, whose saved numbers are
/// `fingerprint`.
pub fn record_sheet_check(
    graph: &dyn Graph,
    sheet: NodeRef,
    method: &str,
    fingerprint: &str,
    input: &SheetCheckInput,
    (person, name): (NodeRef, &str),
    at: u64,
) -> GraphResult<()> {
    if input.fingerprint != fingerprint {
        return Err(bad("The saved sheet is not what you checked. Save it or open it again, then check it."));
    }
    if !input.agrees && input.note.trim().is_empty() {
        return Err(bad("Say what does not agree."));
    }
    let _lock = graph.command();
    let rec = AuditRec::Sheet {
        at,
        by: name.into(),
        agrees: input.agrees,
        fingerprint: fingerprint.into(),
        note: input.note.trim().into(),
    };
    let node = graph.alloc_node(spaces::AUDIT_RECORD)?;
    graph.apply(vec![
        Op::put_cbor(node, &rec)?,
        Op::Link(NewEdge::new(
            kinds::CHECKS,
            vec![
                Endpoint::new("record", node),
                Endpoint::new("sheet", sheet),
                Endpoint::new("book", ids::book(method)),
                Endpoint::new("by", person),
            ],
        )),
    ])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{MarkInput, book_view, record_mark, seed_library};
    use crate::{BOOK_ITEM, BOOK_MARK};

    fn graph() -> (tempfile::TempDir, ses_graph::GraphDb) {
        let dir = tempfile::tempdir().unwrap();
        let g = ses_graph::GraphDb::open(dir.path()).unwrap();
        g.declare(&[ses_codes::CODE_LIBRARY, BOOK_ITEM, BOOK_MARK, spaces::AUDIT_RECORD, spaces::PERSON, spaces::PROJECT]).unwrap();
        ses_codes::seed_document(&g).unwrap();
        (dir, g)
    }

    #[test]
    fn proven_needs_two_engineers_and_ends_when_the_calculator_changes() {
        let (_d, g) = graph();
        let text = |idea: &str| format!("book m.t | T\ntopic a | A\ncite nds-2024 @ 3.3 | flexure\nidea\n  {idea}\n");
        seed_library(&g, &crate::parse::parse_all(&[("t", &text("i"))]).unwrap(), 1).unwrap();
        let (aj, kim) = (g.alloc_node(spaces::PERSON).unwrap(), g.alloc_node(spaces::PERSON).unwrap());
        let view = || book_view(&g, "m.t").unwrap().unwrap();
        let t = view().topics[0].clone();
        let tick = |who, name| {
            let m = MarkInput { topic: t.node.unwrap(), point: t.checks[0].point.clone(), state: "agrees".into(), note: String::new() };
            record_mark(&g, &m, who, name, 5).unwrap()
        };
        tick(aj, "aj");
        assert!(set_proven(&g, &view(), 3, true, "", (aj, "aj"), 6).is_err(), "one engineer is not enough");
        tick(kim, "Kim");
        set_proven(&g, &view(), 3, true, "", (aj, "aj"), 6).unwrap();
        assert!(view().is_proven(3));
        assert!(!view().is_proven(4), "a new major version is a new calculator");
        assert!(set_proven(&g, &view(), 3, false, " ", (kim, "Kim"), 7).is_err(), "taking it back needs a reason");
        set_proven(&g, &view(), 3, false, "found a slip", (kim, "Kim"), 7).unwrap();
        assert!(!view().is_proven(3));
        set_proven(&g, &view(), 3, true, "fixed", (aj, "aj"), 8).unwrap();
        seed_library(&g, &crate::parse::parse_all(&[("t", &text("rewritten"))]).unwrap(), 2).unwrap();
        assert!(view().proven.is_some() && !view().is_proven(3), "new text ends it");
    }

    #[test]
    fn a_picked_sheet_is_wanted_until_someone_agrees_with_its_numbers() {
        let (_d, g) = graph();
        let aj = g.alloc_node(spaces::PERSON).unwrap();
        let sheet = g.alloc_node(spaces::PROJECT).unwrap();
        let audit = |fp: &str| SheetAudit {
            picked: true,
            fingerprint: fp.into(),
            checks: sheet_checks(&g, sheet, "m.t", fp).unwrap(),
            ..Default::default()
        };
        let check = |agrees, note: &str, seen: &str, at| {
            let i = SheetCheckInput { agrees, note: note.into(), fingerprint: seen.into() };
            record_sheet_check(&g, sheet, "m.t", "f1", &i, (aj, "aj"), at)
        };
        assert!(audit("f1").wanted());
        assert!(check(true, "", "f0", 1).is_err(), "looked at other numbers");
        assert!(check(false, "", "f1", 1).is_err(), "a disagreement needs a note");
        check(false, "Cv is wrong", "f1", 1).unwrap();
        assert!(audit("f1").wanted());
        check(true, "", "f1", 2).unwrap();
        assert!(!audit("f1").wanted());
        assert!(audit("f2").wanted(), "new inputs, new check");
        assert!(sheet_checks(&g, sheet, "other", "f1").unwrap().is_empty());
    }

    #[test]
    fn about_one_sheet_in_five_is_picked() {
        let n = (0..5000u128).filter(|k| picked(NodeRef::new(9, *k * 7919), "wood.beam")).count();
        assert!((800..1200).contains(&n), "{n} of 5000");
    }
}
