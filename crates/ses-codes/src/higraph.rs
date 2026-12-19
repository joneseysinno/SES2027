//! The code library as a higraph, read from the database (ADR 0007).
//!
//! Nothing here is stored. [`CodeHigraph::read`] asks the graph for a
//! higraph over space 21 (`ses_ports::lens`, done by infinite-db-reader
//! inside `ses-graph`) with this reading of the flat relationships:
//!
//! | relationship | reads as |
//! |---|---|
//! | `code.contains` (item → in) | nesting: edition ⊃ chapter ⊃ section ⊃ provision |
//! | `code.interior` (interior → of) | nesting: provision ⊃ its formulas and tables |
//! | `code.adopts` (bundle → edition) | membership, region [`ADOPTED`]: IBC 2024 encloses ASCE 7-22 and so every provision in it |
//! | `code.scope` (edition → symbol) | membership, region [`NOTATION`]: an edition's symbols, orthogonal to its chapters |
//! | `code.uses`, `code.supersedes`, `code.withdraws`, `code.denotes` | links across the nesting |
//!
//! The reader checks the structure while it reads (two containers, cycles,
//! a member in two regions), so a damaged library shows up in
//! [`CodeHigraph::report`] instead of as a wrong answer. Commentary and
//! office notes will be further regions beside the provisions.

use std::collections::{BTreeMap, HashMap};

use ses_ports::lens::{HigraphReport, HigraphSpec, HigraphView};
use ses_ports::{Edge, Graph, GraphResult, NodeRef};

use crate::CODE_LIBRARY;
use crate::registry::kinds;
use crate::store::LibRec;

/// Region of an adoption bundle's members (the editions it adopts).
pub const ADOPTED: u64 = 1;
/// Region of an edition's members (its symbols).
pub const NOTATION: u64 = 2;

/// How the library's relationships read as a higraph.
pub fn spec() -> HigraphSpec {
    HigraphSpec {
        spaces: vec![CODE_LIBRARY.id],
        ..Default::default()
    }
    .nest(kinds::CONTAINS, "in", "item")
    .nest(kinds::INTERIOR, "of", "interior")
    .member(kinds::ADOPTS, "bundle", "edition", ADOPTED)
    .member(kinds::SCOPE, "edition", "symbol", NOTATION)
    .link(kinds::USES)
    .link(kinds::SUPERSEDES)
    .link(kinds::WITHDRAWS)
    .link(kinds::DENOTES)
}

/// One sealed reading of the library, with the records it names.
pub struct CodeHigraph {
    pub view: HigraphView,
    recs: HashMap<NodeRef, LibRec>,
    by_key: HashMap<String, NodeRef>,
}

/// The last reading, kept until the code library changes (`Graph::stamp`).
static CACHED: ses_ports::Derived<CodeHigraph> = ses_ports::Derived::new();

impl CodeHigraph {
    /// The library as it stands now, read once per change of the library
    /// and shared. A browse click no longer reads every claim of it.
    pub fn cached(graph: &dyn Graph) -> GraphResult<std::sync::Arc<Self>> {
        CACHED.get(graph, &[CODE_LIBRARY.id], Self::read)
    }

    /// Every record of the library with its node.
    pub fn records(&self) -> impl Iterator<Item = (&NodeRef, &LibRec)> {
        self.recs.iter()
    }

    pub fn read(graph: &dyn Graph) -> GraphResult<Self> {
        let view = graph.higraph(&spec())?;
        let mut recs = HashMap::new();
        let mut by_key = HashMap::new();
        for (node, bytes) in graph.list(CODE_LIBRARY)? {
            if let Ok(rec) = ses_ports::cbor::decode::<LibRec>(&bytes) {
                by_key.insert(rec.key(), node);
                recs.insert(node, rec);
            }
        }
        // Tables as printed, pivoted from their cells (ADR 0106).
        crate::cells::fill_rows(graph, &mut recs)?;
        Ok(Self { view, recs, by_key })
    }

    pub fn report(&self) -> &HigraphReport {
        &self.view.report
    }

    pub fn record(&self, node: &NodeRef) -> Option<&LibRec> {
        self.recs.get(node)
    }

    /// The node for a record key (`e:ASCE 7-22`, `p:ASCE 7-22/7.3`, `b:IBC 2024 adoption`).
    pub fn node(&self, key: &str) -> Option<NodeRef> {
        self.by_key.get(key).copied()
    }

    pub fn edition(&self, id: &str) -> Option<NodeRef> {
        self.node(&format!("e:{id}"))
    }

    /// An edition by its file key (`asce-7-22`).
    pub fn edition_by_key(&self, key: &str) -> Option<NodeRef> {
        self.recs.iter().find_map(|(n, r)| match r {
            LibRec::Edition { key: Some(k), .. } if k == key => Some(*n),
            _ => None,
        })
    }

    pub fn provision(&self, edition: &str, loc: &str) -> Option<NodeRef> {
        self.node(&format!("p:{edition}/{loc}"))
    }

    pub fn bundle(&self, id: &str) -> Option<NodeRef> {
        self.node(&format!("b:{id}"))
    }

    /// A short label: `ASCE 7-22`, `7.3 Flat roof snow loads`, `Eq. 7.3-1 #0`.
    pub fn label(&self, node: &NodeRef) -> String {
        match self.recs.get(node) {
            Some(LibRec::Edition { id, .. }) | Some(LibRec::Bundle { id, .. }) => id.clone(),
            Some(LibRec::Provision { loc, title, .. }) => format!("{loc} {title}"),
            Some(LibRec::Formula { expr, .. }) => expr.clone(),
            Some(LibRec::Lookup { axes, outputs, .. }) => {
                format!("{} → {}", axes.join(", "), outputs.join(", "))
            }
            Some(LibRec::Symbol { text, .. }) => text.clone(),
            Some(LibRec::Quantity { id, .. }) => id.clone(),
            _ => node.to_string(),
        }
    }

    /// Printed order: provisions by their place in the edition, then a
    /// provision's formulas, then its tables.
    fn order(&self, node: &NodeRef) -> (u8, u32) {
        match self.recs.get(node) {
            Some(LibRec::Edition { seq, .. }) => (0, seq.unwrap_or(u32::MAX)),
            Some(LibRec::Provision { seq, .. }) => (0, seq.unwrap_or(u32::MAX)),
            Some(LibRec::Formula { index, .. }) => (1, *index as u32),
            Some(LibRec::Lookup { index, .. }) => (2, *index as u32),
            _ => (3, 0),
        }
    }

    /// The editions, in library order (the nesting's roots).
    pub fn editions(&self) -> Vec<NodeRef> {
        let mut v: Vec<NodeRef> = self
            .view
            .roots
            .iter()
            .filter(|n| matches!(self.recs.get(n), Some(LibRec::Edition { .. })))
            .copied()
            .collect();
        v.sort_by_key(|n| self.order(n));
        v
    }

    /// What nests directly in `node`, in printed order.
    pub fn children(&self, node: &NodeRef) -> Vec<NodeRef> {
        let mut v = self.view.children_of(node).to_vec();
        v.sort_by_key(|n| self.order(n));
        v
    }

    pub fn parent(&self, node: &NodeRef) -> Option<NodeRef> {
        self.view.parent_of(node)
    }

    /// `node`'s place, from the edition down (`ASCE 7-22 > 26 > 26.10`).
    pub fn path(&self, node: &NodeRef) -> Vec<NodeRef> {
        let mut v = self.view.ancestors(node);
        v.reverse();
        v
    }

    /// Everything under `node` with its depth, in printed order: the
    /// table of contents of an edition, or of one chapter.
    pub fn outline(&self, node: &NodeRef) -> Vec<(usize, NodeRef)> {
        let mut out = Vec::new();
        let mut stack: Vec<(usize, NodeRef)> = self
            .children(node)
            .into_iter()
            .rev()
            .map(|n| (1, n))
            .collect();
        while let Some((d, n)) = stack.pop() {
            out.push((d, n));
            stack.extend(self.children(&n).into_iter().rev().map(|c| (d + 1, c)));
        }
        out
    }

    /// The editions a bundle adopts, in library order.
    pub fn adopted(&self, bundle: &NodeRef) -> Vec<NodeRef> {
        let members = self.view.regions.get(&ADOPTED).cloned().unwrap_or_default();
        let mut v: Vec<NodeRef> = members
            .into_iter()
            .filter(|e| self.view.encloses(bundle, e))
            .filter(|e| matches!(self.recs.get(e), Some(LibRec::Edition { .. })))
            .collect();
        v.sort_by_key(|n| self.order(n));
        v
    }

    /// Is `node` (any provision, formula or table) in force under `bundle`?
    /// Enclosure runs through the nesting, so this is one lookup.
    pub fn in_force(&self, bundle: &NodeRef, node: &NodeRef) -> bool {
        self.view.encloses(bundle, node)
    }

    /// An edition's symbols (its notation region).
    pub fn notation(&self, edition: &NodeRef) -> Vec<NodeRef> {
        let mut v: Vec<NodeRef> = self
            .view
            .regions
            .get(&NOTATION)
            .into_iter()
            .flatten()
            .filter(|s| self.view.encloses(edition, s))
            .copied()
            .collect();
        v.sort_by_key(|n| match self.recs.get(n) {
            Some(LibRec::Symbol { seq, .. }) => seq.unwrap_or(u32::MAX),
            _ => u32::MAX,
        });
        v
    }

    /// Formulas and tables that read or write `symbol`, with the direction.
    pub fn readers_of(&self, symbol: &NodeRef) -> Vec<(NodeRef, String)> {
        self.view
            .links_at(symbol, Some(kinds::USES))
            .filter_map(|e| Some((e.role("by")?, e.attr("dir").unwrap_or("").to_string())))
            .collect()
    }

    /// The predecessor of a provision or edition, with the stored diff.
    pub fn predecessor(&self, node: &NodeRef) -> Option<(NodeRef, BTreeMap<String, String>)> {
        self.view
            .links_at(node, Some(kinds::SUPERSEDES))
            .find(|e| e.role("new") == Some(*node))
            .and_then(|e| Some((e.role("old")?, e.attrs.clone())))
    }

    /// Successor-side links of a provision: what replaced it, or the
    /// edition that withdrew it (with the reason when one was written).
    pub fn fate<'a>(&'a self, node: &'a NodeRef) -> Vec<&'a Edge> {
        self.view
            .links_at(node, None)
            .filter(|e| {
                (e.kind == kinds::SUPERSEDES && e.role("old") == Some(*node))
                    || (e.kind == kinds::WITHDRAWS && e.role("old") == Some(*node))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::catalog;
    use crate::seed_document;
    use ses_graph::GraphDb;

    fn read() -> (tempfile::TempDir, GraphDb, CodeHigraph) {
        let dir = tempfile::tempdir().unwrap();
        let g = GraphDb::open(dir.path()).unwrap();
        g.declare(&[CODE_LIBRARY]).unwrap();
        seed_document(&g).unwrap();
        let t = std::time::Instant::now();
        let h = CodeHigraph::read(&g).unwrap();
        eprintln!(
            "code higraph read in {:?} ({} claims)",
            t.elapsed(),
            h.view.claims_read
        );
        (dir, g, h)
    }

    #[test]
    fn the_cached_library_is_shared_until_the_library_changes() {
        let dir = tempfile::tempdir().unwrap();
        let g = GraphDb::open(dir.path()).unwrap();
        g.declare(&[CODE_LIBRARY]).unwrap();
        seed_document(&g).unwrap();
        let t = std::time::Instant::now();
        let first = CodeHigraph::cached(&g).unwrap();
        let cold = t.elapsed();
        let t = std::time::Instant::now();
        let second = CodeHigraph::cached(&g).unwrap();
        eprintln!("code higraph cached: cold {cold:?}, warm {:?}", t.elapsed());
        assert!(std::sync::Arc::ptr_eq(&first, &second));
        // Any change to the library makes the next call read it again.
        let ed = first.editions()[0];
        let bytes = g.get(&ed).unwrap().unwrap();
        g.apply(vec![ses_ports::Op::Put { node: ed, payload: bytes, tags: Vec::new() }])
            .unwrap();
        let third = CodeHigraph::cached(&g).unwrap();
        assert!(!std::sync::Arc::ptr_eq(&first, &third));
    }

    #[test]
    fn the_library_reads_as_a_clean_higraph_matching_the_document() {
        let (_d, _g, h) = read();
        assert!(h.report().is_clean(), "{:?}", h.report());
        let cat = catalog();
        // Every edition is a root, in library order.
        let eds: Vec<String> = h.editions().iter().map(|e| h.label(e)).collect();
        let want: Vec<String> = cat.editions.iter().map(|e| e.id.clone()).collect();
        assert_eq!(eds, want);
        // Every provision sits where the document says, in printed order.
        for ed in &cat.editions {
            let en = h.edition(&ed.id).unwrap();
            for p in &ed.provisions {
                let n = h.provision(&ed.id, &p.loc).unwrap();
                let parent = match &p.parent {
                    Some(l) => h.provision(&ed.id, l).unwrap(),
                    None => en,
                };
                assert_eq!(h.parent(&n), Some(parent), "{} {}", ed.id, p.loc);
                assert_eq!(
                    h.children(&n).len(),
                    p.formulas.len()
                        + p.lookups.len()
                        + ed.provisions
                            .iter()
                            .filter(|c| c.parent.as_deref() == Some(&p.loc))
                            .count()
                );
            }
            let toc: Vec<String> = h
                .outline(&en)
                .into_iter()
                .filter_map(|(_, n)| match h.record(&n) {
                    Some(LibRec::Provision { loc, .. }) => Some(loc.clone()),
                    _ => None,
                })
                .collect();
            let printed: Vec<String> = ed.provisions.iter().map(|p| p.loc.clone()).collect();
            let mut a = toc.clone();
            let mut b = printed.clone();
            a.sort();
            b.sort();
            assert_eq!(a, b, "{}", ed.id);
        }
        let eq = h.provision("ASCE 7-22", "Eq. 26.10-1").unwrap();
        let path: Vec<String> = h.path(&eq).iter().map(|n| h.label(n)).collect();
        assert_eq!(path[0], "ASCE 7-22");
        assert_eq!(path.len(), 3);
    }

    #[test]
    fn an_adoption_encloses_everything_in_its_editions() {
        let (_d, _g, h) = read();
        let ibc24 = h.bundle("IBC 2024 adoption").unwrap();
        let ibc21 = h.bundle("IBC 2021 adoption").unwrap();
        let eds: Vec<String> = h.adopted(&ibc24).iter().map(|e| h.label(e)).collect();
        assert!(eds.contains(&"ASCE 7-22".to_string()), "{eds:?}");
        assert!(!eds.contains(&"ASCE 7-16".to_string()));
        let new = h.provision("ASCE 7-22", "Eq. 26.10-1").unwrap();
        let old = h.provision("ASCE 7-16", "Eq. 26.10-1").unwrap();
        assert!(h.in_force(&ibc24, &new) && !h.in_force(&ibc24, &old));
        assert!(h.in_force(&ibc21, &old) && !h.in_force(&ibc21, &new));
        // ...down to a formula inside the equation.
        let f = h.children(&new)[0];
        assert!(h.in_force(&ibc24, &f));
        // And what 7-22 changed there is a link the higraph carries.
        let (pred, diff) = h.predecessor(&new).unwrap();
        assert_eq!(pred, old);
        assert_eq!(diff.get("removed").map(String::as_str), Some("Kd"));
    }

    #[test]
    fn notation_is_an_orthogonal_region_and_symbols_link_to_their_readers() {
        let (_d, _g, h) = read();
        let aci = h.edition("ACI 318-19").unwrap();
        let notation = h.notation(&aci);
        let fc = h.node("s:ACI 318-19/f′c").unwrap();
        assert!(notation.contains(&fc));
        // Symbols are enclosed by the edition but are not in its chapters.
        assert!(h.parent(&fc).is_none());
        let readers = h.readers_of(&fc);
        assert!(readers.len() >= 10, "{}", readers.len());
        assert!(readers.iter().all(|(n, dir)| {
            dir == "in"
                && matches!(
                    h.record(n),
                    Some(LibRec::Formula { .. } | LibRec::Lookup { .. })
                )
        }));
        // 7-16's snow importance factor provision was withdrawn by 7-22, with why.
        let is = h.provision("ASCE 7-16", "7.3.3").unwrap();
        let fate = h.fate(&is);
        assert!(
            fate.iter()
                .any(|e| e.kind == kinds::WITHDRAWS && e.attr("note").is_some())
        );
    }
}
