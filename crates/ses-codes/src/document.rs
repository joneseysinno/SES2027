//! The code library in the graph: editions, provisions, interiors, diffs.
//!
//! [`seed_document`] writes the parsed [`Catalog`] into space 21
//! (`CODE_LIBRARY`), next to the quantities and symbols of
//! [`crate::seed`]. Everything is a node (compact CBOR) and every
//! relationship is an edge, so "what does ASCE 7-22 §7.3 contain", "which
//! 7-16 provision does Eq. 26.10-1 replace and what did it lose", "which
//! equations read f′c" and "what does IBC 2024 adopt" are graph walks:
//!
//! | edge | endpoints (subject first) | attrs |
//! |---|---|---|
//! | `code.contains` | `item` provision, `in` parent provision or edition | |
//! | `code.interior` | `interior` formula or lookup, `of` provision | |
//! | `code.uses` | `by` formula or lookup, `symbol` edition symbol | `var`, `dir` (in/out) |
//! | `code.supersedes` | `new` provision or edition, `old` predecessor | `change`, `added`, `removed`, `reshaped` |
//! | `code.withdraws` | `old` predecessor provision, `by` edition | `note` |
//! | `code.adopts` | `bundle`, `edition` | |
//!
//! Tables are **derived**: a lookup's rows are the interior's data, and a
//! calculator reads them through [`CodeIndex`] or the catalog, never by
//! copying numbers into its own code.
//!
//! Seeding is idempotent and cheap on restart: a stamp node holds a hash of
//! the source files, and nothing is read or written when it matches.

use std::collections::{BTreeMap, HashMap};

use ses_ports::{Edge, Endpoint, Graph, GraphExt, GraphResult, NewEdge, NodeRef};

use crate::CODE_LIBRARY;
use crate::diff::{self, Change};
use crate::outline::{Catalog, SOURCES, catalog};
use crate::registry::kinds;
use crate::store::{GoldenRec, LibRec, LibraryIndex, RowRec, Writer, seed};

/// Bump when the stored shape changes, so a restart rewrites the library.
const SCHEMA: u64 = 2;

/// Edge kinds this module owns (reconciled per subject node).
pub const MANAGED: &[&str] = &[
    kinds::CONTAINS,
    kinds::INTERIOR,
    kinds::USES,
    kinds::SUPERSEDES,
    kinds::WITHDRAWS,
    kinds::ADOPTS,
    kinds::CELL,
];

/// FNV-1a over the source files: stable across Rust versions.
pub fn sources_hash() -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ SCHEMA;
    for (name, text) in SOURCES {
        for b in name.bytes().chain(text.bytes()) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// Where the document landed.
#[derive(Debug, Clone, Default)]
pub struct CodeIndex {
    pub library: LibraryIndex,
    /// `edition/loc` → provision node.
    pub provisions: HashMap<String, NodeRef>,
    /// `edition/loc#i` → interior node.
    pub formulas: HashMap<String, NodeRef>,
    pub lookups: HashMap<String, NodeRef>,
    pub bundles: HashMap<String, NodeRef>,
}

impl CodeIndex {
    pub fn provision(&self, edition: &str, loc: &str) -> Option<NodeRef> {
        self.provisions.get(&format!("{edition}/{loc}")).copied()
    }

    /// Read what is stored, writing nothing.
    pub fn load(graph: &dyn Graph) -> GraphResult<Self> {
        let mut index = CodeIndex {
            library: LibraryIndex::load(graph)?,
            ..Default::default()
        };
        for (node, bytes) in graph.list(CODE_LIBRARY)? {
            let Ok(rec) = ses_ports::cbor::decode::<LibRec>(&bytes) else {
                continue;
            };
            match &rec {
                LibRec::Provision { edition, loc, .. } => {
                    index.provisions.insert(format!("{edition}/{loc}"), node);
                }
                LibRec::Formula {
                    edition,
                    loc,
                    index: i,
                    ..
                } => {
                    index.formulas.insert(format!("{edition}/{loc}#{i}"), node);
                }
                LibRec::Lookup {
                    edition,
                    loc,
                    index: i,
                    ..
                } => {
                    index.lookups.insert(format!("{edition}/{loc}#{i}"), node);
                }
                LibRec::Bundle { id, .. } => {
                    index.bundles.insert(id.clone(), node);
                }
                _ => {}
            }
        }
        Ok(index)
    }
}

/// Open the library at server start: import the release built into this
/// binary when the database has not imported it yet, otherwise read what
/// is stored. Returns the number of ops applied and the index.
///
/// The database is the master copy (ADR 0007). The `.code` files are the
/// import format a release ships in; [`crate::master::load_catalog`] reads
/// the library back out and [`crate::export`] writes it as text again.
pub fn seed_document(graph: &dyn Graph) -> GraphResult<(usize, CodeIndex)> {
    seed_catalog(graph, catalog(), sources_hash())
}

/// Import `cat` (one release) into the database. Writes only what differs,
/// at content-addressed ids, and records the release in the stamp. The
/// same path writes an edit: load, change, import.
pub fn seed_catalog(
    graph: &dyn Graph,
    cat: &Catalog,
    hash: u64,
) -> GraphResult<(usize, CodeIndex)> {
    let (mut n, _) = seed(graph, &crate::LIBRARY)?;
    let _lock = graph.command();
    let mut w = Writer::open(graph)?;
    if let Some(LibRec::Stamp { hash: h }) = w.get("stamp")
        && *h == hash
        && w.existing["stamp"].0 == crate::ids::node("stamp")
    {
        drop(_lock);
        return Ok((n, CodeIndex::load(graph)?));
    }
    w.keep = crate::checks::checked_items(graph)?;
    import(&mut w, cat)?;
    w.ensure(LibRec::Stamp { hash })?;
    let ops = std::mem::take(&mut w.ops);
    n += ops.len();
    if !ops.is_empty() {
        graph.apply(ops)?;
    }
    Ok((n, CodeIndex::load(graph)?))
}

fn import(w: &mut Writer<'_>, cat: &Catalog) -> GraphResult<()> {
    let mut index = CodeIndex::default();
    // subject → wanted managed edges.
    let mut wanted: BTreeMap<NodeRef, Vec<Edge>> = BTreeMap::new();
    let mut want = |subject: NodeRef, e: NewEdge, identity: &[&str]| {
        wanted
            .entry(subject)
            .or_default()
            .push(crate::ids::edge(e, identity))
    };

    for (i, q) in cat.quantities.iter().enumerate() {
        let node = w.ensure(LibRec::Quantity {
            id: q.id.clone(),
            name: q.name.clone(),
            unit: q.unit.clone(),
            seq: Some(i as u32),
        })?;
        index.library.quantities.insert(q.id.clone(), node);
    }
    for (ei, ed) in cat.editions.iter().enumerate() {
        let ed_node = w.ensure(LibRec::Edition {
            id: ed.id.clone(),
            title: ed.title.clone(),
            key: Some(ed.key.clone()),
            units: Some(ed.units.clone()),
            scope: ed.scope.clone(),
            seq: Some(ei as u32),
        })?;
        index.library.editions.insert(ed.id.clone(), ed_node);
        let mut var_node: HashMap<&str, NodeRef> = HashMap::new();
        for (si, s) in ed.symbols.iter().enumerate() {
            // A starter-library symbol keeps its note.
            let note = match w.get(&format!("s:{}/{}", ed.id, s.text)) {
                Some(LibRec::Symbol { note, .. }) if !note.starts_with("var ") => note.clone(),
                _ => String::new(),
            };
            let node = w.ensure(LibRec::Symbol {
                edition: ed.id.clone(),
                text: s.text.clone(),
                note,
                var: Some(s.var.clone()),
                seq: Some(si as u32),
            })?;
            index
                .library
                .symbols
                .insert(format!("{}/{}", ed.id, s.text), node);
            var_node.insert(s.var.as_str(), node);
            // A quantity from the file, else one the starter library holds.
            let q = index.library.quantity(&s.quantity).or_else(|| {
                w.existing
                    .get(&format!("q:{}", s.quantity))
                    .map(|(n, _)| *n)
            });
            if let Some(q) = q {
                w.symbol_edges(node, ed_node, q)?;
            }
        }
        for (pi, p) in ed.provisions.iter().enumerate() {
            let node = w.ensure(LibRec::Provision {
                edition: ed.id.clone(),
                loc: p.loc.clone(),
                kind: p.kind.code(),
                title: p.title.clone(),
                verify: p.verify,
                change: p.change.clone(),
                note: p.note.clone(),
                num: Some(p.num.clone()),
                seq: Some(pi as u32),
            })?;
            index
                .provisions
                .insert(format!("{}/{}", ed.id, p.loc), node);
            let parent = match &p.parent {
                Some(l) => index.provisions[&format!("{}/{}", ed.id, l)],
                None => ed_node,
            };
            want(
                node,
                NewEdge::new(
                    kinds::CONTAINS,
                    vec![Endpoint::new("item", node), Endpoint::new("in", parent)],
                ),
                &[],
            );
            for (i, f) in p.formulas.iter().enumerate() {
                let goldens = f
                    .goldens
                    .iter()
                    .map(|g| GoldenRec {
                        names: g.inputs.iter().map(|(k, _)| k.clone()).collect(),
                        values: g.inputs.iter().map(|(_, v)| *v).collect(),
                        output: g.output,
                        tol: g.tol,
                    })
                    .collect();
                let fnode = w.ensure(LibRec::Formula {
                    edition: ed.id.clone(),
                    loc: p.loc.clone(),
                    index: i as u16,
                    expr: f.src.clone(),
                    unit_system: f.unit_system.clone(),
                    goldens,
                })?;
                index
                    .formulas
                    .insert(format!("{}/{}#{i}", ed.id, p.loc), fnode);
                want(
                    fnode,
                    NewEdge::new(
                        kinds::INTERIOR,
                        vec![Endpoint::new("interior", fnode), Endpoint::new("of", node)],
                    ),
                    &[],
                );
                let mut ports: Vec<(&str, &str)> = vec![(f.formula.output.as_str(), "out")];
                let inputs = f.formula.inputs();
                ports.extend(inputs.iter().map(|v| (v.as_str(), "in")));
                for (var, dir) in ports {
                    if let Some(sym) = var_node.get(var) {
                        want(
                            fnode,
                            NewEdge::new(
                                kinds::USES,
                                vec![Endpoint::new("by", fnode), Endpoint::new("symbol", *sym)],
                            )
                            .attr("var", var)
                            .attr("dir", dir),
                            &["var", "dir"],
                        );
                    }
                }
            }
            for (i, l) in p.lookups.iter().enumerate() {
                // The table record holds its shape; its numbers are cells
                // (ADR 0106). A table the office has checked keeps what it
                // holds, cells included.
                let lkey = format!("l:{}/{}#{i}", ed.id, p.loc);
                let kept = w.existing.get(&lkey).is_some_and(|(n, _)| w.keep.contains(n));
                let legacy: Vec<RowRec> = match w.get(&lkey) {
                    Some(LibRec::Lookup { rows, .. }) if kept => rows.clone(),
                    _ => Vec::new(),
                };
                let lnode = w.ensure(LibRec::Lookup {
                    edition: ed.id.clone(),
                    loc: p.loc.clone(),
                    index: i as u16,
                    axes: l.axes.clone(),
                    outputs: l.outputs.clone(),
                    rows: Vec::new(),
                })?;
                let source: Vec<RowRec> = if legacy.is_empty() {
                    l.rows
                        .iter()
                        .map(|r| RowRec {
                            keys: r.keys.clone(),
                            values: r.values.clone(),
                            verify: r.verify,
                        })
                        .collect()
                } else {
                    legacy
                };
                for (seq, r) in source.iter().enumerate() {
                    let mut keys = Vec::new();
                    for k in crate::cells::key_recs(&l.axes, &r.keys) {
                        keys.push(w.ensure_missing(k)?.0);
                    }
                    let ident = crate::cells::ident(&r.keys);
                    for (o, out) in l.outputs.iter().enumerate() {
                        let cell = LibRec::Cell {
                            edition: ed.id.clone(),
                            loc: p.loc.clone(),
                            index: i as u16,
                            ident,
                            seq: seq as u32,
                            output: out.clone(),
                            value: r.values.get(o).copied().flatten(),
                            verify: r.verify,
                        };
                        let cnode = if kept { w.ensure_missing(cell)?.0 } else { w.ensure(cell)? };
                        want(cnode, crate::cells::cell_edge(cnode, lnode, &keys), &[]);
                    }
                }
                index
                    .lookups
                    .insert(format!("{}/{}#{i}", ed.id, p.loc), lnode);
                want(
                    lnode,
                    NewEdge::new(
                        kinds::INTERIOR,
                        vec![Endpoint::new("interior", lnode), Endpoint::new("of", node)],
                    ),
                    &[],
                );
                for var in &l.outputs {
                    if let Some(sym) = var_node.get(var.as_str()) {
                        want(
                            lnode,
                            NewEdge::new(
                                kinds::USES,
                                vec![Endpoint::new("by", lnode), Endpoint::new("symbol", *sym)],
                            )
                            .attr("var", var.as_str())
                            .attr("dir", "out"),
                            &["var", "dir"],
                        );
                    }
                }
            }
        }
    }
    // Supersession, after every edition's provisions have nodes.
    for ed in &cat.editions {
        let Some(pred) = &ed.supersedes else { continue };
        let (new_ed, old_ed) = (index.library.editions[&ed.id], index.library.editions[pred]);
        want(
            new_ed,
            NewEdge::new(
                kinds::SUPERSEDES,
                vec![Endpoint::new("new", new_ed), Endpoint::new("old", old_ed)],
            ),
            &[],
        );
        for s in diff::supersessions(cat, ed) {
            let (Some(old), true) = (s.old, s.change != Change::New) else {
                continue;
            };
            let new_node = index.provisions[&format!("{}/{}", ed.id, s.new.loc)];
            let old_node = index.provisions[&format!("{pred}/{}", old.loc)];
            let join = |set: &std::collections::BTreeSet<String>| {
                set.iter().cloned().collect::<Vec<_>>().join(",")
            };
            let mut e = NewEdge::new(
                kinds::SUPERSEDES,
                vec![
                    Endpoint::new("new", new_node),
                    Endpoint::new("old", old_node),
                ],
            )
            .attr("change", s.change.id());
            for (k, v) in [
                ("added", &s.signature.added),
                ("removed", &s.signature.removed),
                ("reshaped", &s.signature.reshaped),
            ] {
                if !v.is_empty() {
                    e = e.attr(k, join(v));
                }
            }
            want(new_node, e, &[]);
        }
        for gone in diff::withdrawn(cat, ed) {
            let old_node = index.provisions[&format!("{pred}/{}", gone.loc)];
            let mut e = NewEdge::new(
                kinds::WITHDRAWS,
                vec![Endpoint::new("old", old_node), Endpoint::new("by", new_ed)],
            );
            if let Some(n) = &gone.note {
                e = e.attr("note", n.as_str());
            }
            want(old_node, e, &[]);
        }
    }
    for (bi, b) in cat.bundles.iter().enumerate() {
        let node = w.ensure(LibRec::Bundle {
            id: b.id.clone(),
            seq: Some(bi as u32),
        })?;
        index.bundles.insert(b.id.clone(), node);
        for (n, ed) in b.editions.iter().enumerate() {
            if let Some(e) = index.library.editions.get(ed) {
                want(
                    node,
                    NewEdge::new(
                        kinds::ADOPTS,
                        vec![Endpoint::new("bundle", node), Endpoint::new("edition", *e)],
                    )
                    .attr("n", n.to_string()),
                    &[],
                );
            }
        }
    }
    // Every record that has managed edges gets exactly the wanted ones,
    // including records that now want none.
    let subjects: Vec<NodeRef> = w
        .existing
        .values()
        .filter(|(_, r)| {
            matches!(
                r,
                LibRec::Edition { .. }
                    | LibRec::Provision { .. }
                    | LibRec::Formula { .. }
                    | LibRec::Lookup { .. }
                    | LibRec::Cell { .. }
                    | LibRec::Bundle { .. }
            )
        })
        .map(|(n, _)| *n)
        .collect();
    for subject in subjects {
        let edges = wanted.remove(&subject).unwrap_or_default();
        w.reconcile(
            subject,
            |e| e.subject() == Some(subject) && MANAGED.contains(&e.kind.as_str()),
            edges,
        )?;
    }
    Ok(())
}

/// A stored provision, read back.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredProvision {
    pub edition: String,
    pub loc: String,
    pub title: String,
    pub verify: bool,
}

pub fn read_provision(graph: &dyn Graph, node: &NodeRef) -> GraphResult<Option<StoredProvision>> {
    Ok(match graph.get_cbor::<LibRec>(node)? {
        Some(LibRec::Provision {
            edition,
            loc,
            title,
            verify,
            ..
        }) => Some(StoredProvision {
            edition,
            loc,
            title,
            verify,
        }),
        _ => None,
    })
}

/// The provision or edition `node` is filed in.
pub fn parent(graph: &dyn Graph, node: &NodeRef) -> GraphResult<Option<NodeRef>> {
    graph.follow(node, kinds::CONTAINS, "in")
}

/// What `node` contains, by walking `code.contains` edges.
pub fn children(graph: &dyn Graph, node: &NodeRef) -> GraphResult<Vec<NodeRef>> {
    Ok(graph
        .edges_at(node, Some(kinds::CONTAINS))?
        .into_iter()
        .filter(|e| e.role("in") == Some(*node))
        .filter_map(|e| e.role("item"))
        .collect())
}

/// The predecessor provision and the stored diff attributes.
pub fn predecessor(
    graph: &dyn Graph,
    node: &NodeRef,
) -> GraphResult<Option<(NodeRef, BTreeMap<String, String>)>> {
    Ok(graph
        .edges_at(node, Some(kinds::SUPERSEDES))?
        .into_iter()
        .find(|e| e.role("new") == Some(*node))
        .and_then(|e| e.role("old").map(|o| (o, e.attrs.clone()))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_graph::GraphDb;

    fn graph() -> (tempfile::TempDir, GraphDb) {
        let dir = tempfile::tempdir().unwrap();
        let g = GraphDb::open(dir.path()).unwrap();
        g.declare(&[CODE_LIBRARY]).unwrap();
        (dir, g)
    }

    #[test]
    fn seeding_twice_writes_nothing_the_second_time() {
        let (_d, g) = graph();
        let (first, index) = seed_document(&g).unwrap();
        assert!(first > 1000, "{first}");
        let (second, again) = seed_document(&g).unwrap();
        assert_eq!(second, 0);
        assert_eq!(index.provisions, again.provisions);
        let n: usize = catalog().editions.iter().map(|e| e.provisions.len()).sum();
        // Content-addressed: any install names this provision the same way.
        assert_eq!(
            index.provision("ASCE 7-22", "7.3"),
            Some(crate::ids::node("p:ASCE 7-22/7.3"))
        );
        assert_eq!(index.provisions.len(), n);
    }

    #[test]
    fn a_changed_catalog_reconciles_instead_of_duplicating() {
        let (_d, g) = graph();
        seed_document(&g).unwrap();
        // Same catalog, new stamp: a full reconcile that finds nothing to change.
        let (n, _) = seed_catalog(&g, catalog(), 1).unwrap();
        assert_eq!(n, 1, "only the stamp should be rewritten, got {n} ops");
    }

    #[test]
    fn the_graph_answers_where_a_provision_sits_and_what_it_replaced() {
        let (_d, g) = graph();
        let (_, ix) = seed_document(&g).unwrap();
        let eq = ix.provision("ASCE 7-22", "Eq. 26.10-1").unwrap();
        // Filed under 26.10 > 26 > the edition (equation numbers name their section).
        let mut chain = vec![];
        let mut at = eq;
        while let Some(p) = parent(&g, &at).unwrap() {
            chain.push(p);
            at = p;
        }
        assert_eq!(chain.len(), 3);
        assert_eq!(*chain.last().unwrap(), ix.library.editions["ASCE 7-22"]);
        let (old, attrs) = predecessor(&g, &eq).unwrap().unwrap();
        assert_eq!(
            read_provision(&g, &old).unwrap().unwrap().edition,
            "ASCE 7-16"
        );
        assert_eq!(attrs.get("removed").map(String::as_str), Some("Kd"));
    }

    #[test]
    fn equations_that_read_f_c_are_a_graph_walk() {
        let (_d, g) = graph();
        let (_, ix) = seed_document(&g).unwrap();
        let fc = ix.library.symbols["ACI 318-19/f′c"];
        let users = g.edges_at(&fc, Some(kinds::USES)).unwrap();
        assert!(users.len() >= 10, "{}", users.len());
        // ...and that symbol is the same concept AISC's f′c denotes.
        let q = g.follow(&fc, kinds::DENOTES, "quantity").unwrap().unwrap();
        let aisc = ix.library.symbols["AISC 360-22/f′c"];
        assert_eq!(
            g.follow(&aisc, kinds::DENOTES, "quantity").unwrap(),
            Some(q)
        );
    }

    #[test]
    fn ibc_2024_adopts_asce_7_22_and_withdrawn_provisions_carry_why() {
        let (_d, g) = graph();
        let (_, ix) = seed_document(&g).unwrap();
        let b = ix.bundles["IBC 2024 adoption"];
        let eds: Vec<_> = g
            .edges_at(&b, Some(kinds::ADOPTS))
            .unwrap()
            .into_iter()
            .filter_map(|e| e.role("edition"))
            .collect();
        assert!(eds.contains(&ix.library.editions["ASCE 7-22"]));
        assert!(!eds.contains(&ix.library.editions["ASCE 7-16"]));
        let is = ix.provision("ASCE 7-16", "7.3.3").unwrap();
        let w = g.edges_at(&is, Some(kinds::WITHDRAWS)).unwrap();
        assert_eq!(w.len(), 1);
        assert!(w[0].attr("note").unwrap().contains("risk-targeted"));
    }
}
