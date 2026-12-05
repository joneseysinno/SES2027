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

use ses_ports::{Endpoint, Graph, GraphExt, GraphResult, NewEdge, NodeRef, Op};

use crate::CODE_LIBRARY;
use crate::diff::{self, Change};
use crate::outline::{Catalog, SOURCES, catalog};
use crate::registry::kinds;
use crate::store::{GoldenRec, LibRec, LibraryIndex, RowRec, relink, seed};

/// Bump when the stored shape changes, so a restart rewrites the library.
const SCHEMA: u64 = 1;

/// Edge kinds this module owns (reconciled per subject node).
pub const MANAGED: &[&str] = &[
    kinds::CONTAINS,
    kinds::INTERIOR,
    kinds::USES,
    kinds::SUPERSEDES,
    kinds::WITHDRAWS,
    kinds::ADOPTS,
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
                LibRec::Bundle { id } => {
                    index.bundles.insert(id.clone(), node);
                }
                _ => {}
            }
        }
        Ok(index)
    }
}

/// Make the stored document match the shipped catalog. Returns the number
/// of ops applied (0 when the stamp matched) and the index.
pub fn seed_document(graph: &dyn Graph) -> GraphResult<(usize, CodeIndex)> {
    seed_catalog(graph, catalog(), sources_hash())
}

pub fn seed_catalog(
    graph: &dyn Graph,
    cat: &Catalog,
    hash: u64,
) -> GraphResult<(usize, CodeIndex)> {
    let (mut n, _) = seed(graph, &crate::LIBRARY)?;
    let _lock = graph.command();
    let mut existing: HashMap<String, (NodeRef, LibRec)> = HashMap::new();
    for (node, bytes) in graph.list(CODE_LIBRARY)? {
        if let Ok(rec) = ses_ports::cbor::decode::<LibRec>(&bytes) {
            existing.insert(rec.key(), (node, rec));
        }
    }
    if let Some((_, LibRec::Stamp { hash: h })) = existing.get("stamp")
        && *h == hash
    {
        drop(_lock);
        return Ok((n, CodeIndex::load(graph)?));
    }

    let mut w = Writer {
        graph,
        existing,
        fresh: Default::default(),
        ops: Vec::new(),
    };
    let mut index = CodeIndex {
        library: LibraryIndex::load(graph)?,
        ..Default::default()
    };
    // subject → wanted managed edges.
    let mut wanted: BTreeMap<NodeRef, Vec<NewEdge>> = BTreeMap::new();
    let mut want = |subject: NodeRef, e: NewEdge| wanted.entry(subject).or_default().push(e);

    // Quantities from quantities.code.
    for q in &cat.quantities {
        let node = w.ensure(LibRec::Quantity {
            id: q.id.clone(),
            name: q.name.clone(),
            unit: q.unit.clone(),
        })?;
        index.library.quantities.insert(q.id.clone(), node);
    }
    for ed in &cat.editions {
        // An edition the Rust seed already owns keeps its record.
        let ed_node = match index.library.editions.get(&ed.id) {
            Some(n) if crate::LIBRARY.edition(&ed.id).is_some() => *n,
            _ => w.ensure(LibRec::Edition {
                id: ed.id.clone(),
                title: ed.title.clone(),
            })?,
        };
        index.library.editions.insert(ed.id.clone(), ed_node);
        // Symbols: reuse a seed symbol of the same printed text, else own one.
        let mut var_node: HashMap<&str, NodeRef> = HashMap::new();
        for s in &ed.symbols {
            let key = format!("{}/{}", ed.id, s.text);
            let seeded = crate::LIBRARY
                .symbols
                .iter()
                .any(|x| x.edition == ed.id && x.text == s.text);
            let node = match index.library.symbols.get(&key) {
                Some(n) if seeded => *n,
                _ => w.ensure(LibRec::Symbol {
                    edition: ed.id.clone(),
                    text: s.text.clone(),
                    note: format!("var {}", s.var),
                })?,
            };
            index.library.symbols.insert(key, node);
            var_node.insert(s.var.as_str(), node);
            if !seeded && let Some(q) = index.library.quantity(&s.quantity) {
                let edges = if w.fresh.contains(&node) {
                    Vec::new()
                } else {
                    graph.edges_at(&node, None)?
                };
                relink(
                    &edges,
                    kinds::SCOPE,
                    "edition",
                    ed_node,
                    || {
                        NewEdge::new(
                            kinds::SCOPE,
                            vec![
                                Endpoint::new("edition", ed_node),
                                Endpoint::new("symbol", node),
                            ],
                        )
                    },
                    &mut w.ops,
                );
                relink(
                    &edges,
                    kinds::DENOTES,
                    "quantity",
                    q,
                    || {
                        NewEdge::new(
                            kinds::DENOTES,
                            vec![Endpoint::new("by", node), Endpoint::new("quantity", q)],
                        )
                    },
                    &mut w.ops,
                );
            }
        }
        for p in &ed.provisions {
            let node = w.ensure(LibRec::Provision {
                edition: ed.id.clone(),
                loc: p.loc.clone(),
                kind: p.kind.code(),
                title: p.title.clone(),
                verify: p.verify,
                change: p.change.clone(),
                note: p.note.clone(),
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
                        );
                    }
                }
            }
            for (i, l) in p.lookups.iter().enumerate() {
                let lnode = w.ensure(LibRec::Lookup {
                    edition: ed.id.clone(),
                    loc: p.loc.clone(),
                    index: i as u16,
                    axes: l.axes.clone(),
                    outputs: l.outputs.clone(),
                    rows: l
                        .rows
                        .iter()
                        .map(|r| RowRec {
                            keys: r.keys.clone(),
                            values: r.values.clone(),
                            verify: r.verify,
                        })
                        .collect(),
                })?;
                index
                    .lookups
                    .insert(format!("{}/{}#{i}", ed.id, p.loc), lnode);
                want(
                    lnode,
                    NewEdge::new(
                        kinds::INTERIOR,
                        vec![Endpoint::new("interior", lnode), Endpoint::new("of", node)],
                    ),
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
            want(new_node, e);
        }
        for w in diff::withdrawn(cat, ed) {
            let old_node = index.provisions[&format!("{pred}/{}", w.loc)];
            let mut e = NewEdge::new(
                kinds::WITHDRAWS,
                vec![Endpoint::new("old", old_node), Endpoint::new("by", new_ed)],
            );
            if let Some(n) = &w.note {
                e = e.attr("note", n.as_str());
            }
            want(old_node, e);
        }
    }
    for b in &cat.bundles {
        let node = w.ensure(LibRec::Bundle { id: b.id.clone() })?;
        index.bundles.insert(b.id.clone(), node);
        for ed in &b.editions {
            if let Some(e) = index.library.editions.get(ed) {
                want(
                    node,
                    NewEdge::new(
                        kinds::ADOPTS,
                        vec![Endpoint::new("bundle", node), Endpoint::new("edition", *e)],
                    ),
                );
            }
        }
    }
    // Reconcile managed edges per subject: unlink what differs, link what is missing.
    for (subject, edges) in wanted {
        let have: Vec<_> = if w.fresh.contains(&subject) {
            Vec::new()
        } else {
            graph
                .edges_at(&subject, None)?
                .into_iter()
                .filter(|e| e.subject() == Some(subject) && MANAGED.contains(&e.kind.as_str()))
                .collect()
        };
        let same = |h: &ses_ports::Edge, w: &NewEdge| {
            h.kind == w.kind
                && h.attrs == w.attrs
                && h.endpoints.len() == w.endpoints.len()
                && h.endpoints
                    .iter()
                    .zip(&w.endpoints)
                    .all(|(a, b)| a.role == b.role && a.node == b.node)
        };
        let mut matched = vec![false; edges.len()];
        for h in &have {
            match edges
                .iter()
                .enumerate()
                .position(|(i, e)| !matched[i] && same(h, e))
            {
                Some(i) => matched[i] = true,
                None => w.ops.push(Op::Unlink(h.id)),
            }
        }
        for (e, m) in edges.into_iter().zip(matched) {
            if !m {
                w.ops.push(Op::Link(e));
            }
        }
    }
    w.ensure(LibRec::Stamp { hash })?;
    n += w.ops.len();
    if !w.ops.is_empty() {
        graph.apply(w.ops)?;
    }
    Ok((n, index))
}

struct Writer<'g> {
    graph: &'g dyn Graph,
    existing: HashMap<String, (NodeRef, LibRec)>,
    fresh: std::collections::HashSet<NodeRef>,
    ops: Vec<Op>,
}

impl Writer<'_> {
    /// The node for `rec`'s key, written when missing or different.
    fn ensure(&mut self, rec: LibRec) -> GraphResult<NodeRef> {
        match self.existing.get(&rec.key()) {
            Some((node, old)) => {
                if *old != rec {
                    self.ops.push(Op::put_cbor(*node, &rec)?);
                }
                Ok(*node)
            }
            None => {
                let node = self.graph.alloc_node(CODE_LIBRARY)?;
                self.ops.push(Op::put_cbor(node, &rec)?);
                self.fresh.insert(node);
                self.existing.insert(rec.key(), (node, rec));
                Ok(node)
            }
        }
    }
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
