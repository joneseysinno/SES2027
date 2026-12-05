//! Writing the library into the graph.
//!
//! Each edition, quantity and symbol is one node in [`crate::CODE_LIBRARY`]
//! (compact CBOR), and the structure is edges: `code.scope` (edition →
//! symbol) and `code.denotes` (symbol → quantity). [`seed`] runs at every
//! start and only writes what is missing or different, so a second start
//! writes nothing, and a changed name is a new revision of the same node.

use std::collections::HashMap;

use minicbor::{Decode, Encode};
use ses_ports::{Endpoint, Graph, GraphExt, GraphResult, NewEdge, NodeRef, Op};

use crate::CODE_LIBRARY;
use crate::library::Library;
use crate::registry::kinds;

/// Payload of a library node.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub enum LibRec {
    #[n(0)]
    Edition {
        #[n(0)]
        id: String,
        #[n(1)]
        title: String,
    },
    #[n(1)]
    Quantity {
        #[n(0)]
        id: String,
        #[n(1)]
        name: String,
        #[n(2)]
        unit: String,
    },
    #[n(2)]
    Symbol {
        #[n(0)]
        edition: String,
        #[n(1)]
        text: String,
        #[n(2)]
        note: String,
    },
    /// A citable provision (chapter, section, table, equation, figure) of
    /// one edition. Its place is a `code.contains` edge; see
    /// [`crate::document`].
    #[n(3)]
    Provision {
        #[n(0)]
        edition: String,
        #[n(1)]
        loc: String,
        /// [`crate::outline::Kind::code`].
        #[n(2)]
        kind: u8,
        #[n(3)]
        title: String,
        /// Number or title not yet checked against a licensed copy.
        #[n(4)]
        verify: bool,
        /// What changed against the predecessor edition (ours, paraphrased).
        #[n(5)]
        change: Option<String>,
        /// Advisory note (ours).
        #[n(6)]
        note: Option<String>,
    },
    /// Interior equation of a provision: our encoding, `out = expression`.
    #[n(4)]
    Formula {
        #[n(0)]
        edition: String,
        #[n(1)]
        loc: String,
        #[n(2)]
        index: u16,
        #[n(3)]
        expr: String,
        #[n(4)]
        unit_system: Option<String>,
        #[n(5)]
        goldens: Vec<GoldenRec>,
    },
    /// Interior table lookup of a provision.
    #[n(5)]
    Lookup {
        #[n(0)]
        edition: String,
        #[n(1)]
        loc: String,
        #[n(2)]
        index: u16,
        #[n(3)]
        axes: Vec<String>,
        #[n(4)]
        outputs: Vec<String>,
        #[n(5)]
        rows: Vec<RowRec>,
    },
    /// An adoption bundle (D-CG14); its editions are `code.adopts` edges.
    #[n(6)]
    Bundle {
        #[n(0)]
        id: String,
    },
    /// Fingerprint of the code library sources last written.
    #[n(7)]
    Stamp {
        #[n(0)]
        hash: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct GoldenRec {
    #[n(0)]
    pub names: Vec<String>,
    #[n(1)]
    pub values: Vec<f64>,
    #[n(2)]
    pub output: f64,
    #[n(3)]
    pub tol: f64,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RowRec {
    #[n(0)]
    pub keys: Vec<String>,
    #[n(1)]
    pub values: Vec<Option<f64>>,
    #[n(2)]
    pub verify: bool,
}

impl LibRec {
    /// The natural key a seed matches on.
    pub fn key(&self) -> String {
        match self {
            LibRec::Edition { id, .. } => format!("e:{id}"),
            LibRec::Quantity { id, .. } => format!("q:{id}"),
            LibRec::Symbol { edition, text, .. } => format!("s:{edition}/{text}"),
            LibRec::Provision { edition, loc, .. } => format!("p:{edition}/{loc}"),
            LibRec::Formula { edition, loc, index, .. } => format!("f:{edition}/{loc}#{index}"),
            LibRec::Lookup { edition, loc, index, .. } => format!("l:{edition}/{loc}#{index}"),
            LibRec::Bundle { id } => format!("b:{id}"),
            LibRec::Stamp { .. } => "stamp".into(),
        }
    }
}

/// Where the library landed: quantity id → node, for linking values.
#[derive(Debug, Clone, Default)]
pub struct LibraryIndex {
    pub quantities: HashMap<String, NodeRef>,
    pub editions: HashMap<String, NodeRef>,
    /// `edition/text` → node.
    pub symbols: HashMap<String, NodeRef>,
}

impl LibraryIndex {
    pub fn quantity(&self, id: &str) -> Option<NodeRef> {
        self.quantities.get(id).copied()
    }

    /// Read what is stored without writing anything.
    pub fn load(graph: &dyn Graph) -> GraphResult<Self> {
        let mut index = Self::default();
        for (node, bytes) in graph.list(CODE_LIBRARY)? {
            let Ok(rec) = ses_ports::cbor::decode::<LibRec>(&bytes) else {
                continue;
            };
            match rec {
                LibRec::Edition { id, .. } => {
                    index.editions.insert(id, node);
                }
                LibRec::Quantity { id, .. } => {
                    index.quantities.insert(id, node);
                }
                LibRec::Symbol { edition, text, .. } => {
                    index.symbols.insert(format!("{edition}/{text}"), node);
                }
                _ => {}
            }
        }
        Ok(index)
    }
}

/// The library index, seeded into the graph on first use and kept for the
/// life of the process. One per service that writes values.
#[derive(Default)]
pub struct LibraryCache(std::sync::Mutex<Option<std::sync::Arc<LibraryIndex>>>);

impl LibraryCache {
    pub fn get(&self, graph: &dyn Graph) -> GraphResult<std::sync::Arc<LibraryIndex>> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = slot.as_ref() {
            return Ok(index.clone());
        }
        let (_, index) = seed(graph, &crate::LIBRARY)?;
        let index = std::sync::Arc::new(index);
        *slot = Some(index.clone());
        Ok(index)
    }
}

/// The quantity id a library node denotes or is.
pub fn quantity_id(graph: &dyn Graph, node: &NodeRef) -> GraphResult<Option<String>> {
    Ok(match graph.get_cbor::<LibRec>(node)? {
        Some(LibRec::Quantity { id, .. }) => Some(id),
        _ => None,
    })
}

/// Make the stored library match `lib`. Returns how many ops were applied
/// (0 when it already matched) and the index.
pub fn seed(graph: &dyn Graph, lib: &Library) -> GraphResult<(usize, LibraryIndex)> {
    let _lock = graph.command();
    let mut existing: HashMap<String, (NodeRef, LibRec)> = HashMap::new();
    for (node, bytes) in graph.list(CODE_LIBRARY)? {
        if let Ok(rec) = ses_ports::cbor::decode::<LibRec>(&bytes) {
            existing.insert(rec.key(), (node, rec));
        }
    }
    let mut ops = Vec::new();
    let mut index = LibraryIndex::default();
    let ensure = |rec: LibRec, ops: &mut Vec<Op>| -> GraphResult<(NodeRef, bool)> {
        match existing.get(&rec.key()) {
            Some((node, old)) => {
                if *old != rec {
                    ops.push(Op::put_cbor(*node, &rec)?);
                }
                Ok((*node, false))
            }
            None => {
                let node = graph.alloc_node(CODE_LIBRARY)?;
                ops.push(Op::put_cbor(node, &rec)?);
                Ok((node, true))
            }
        }
    };
    for e in lib.editions {
        let (node, _) = ensure(
            LibRec::Edition { id: e.id.into(), title: e.title.into() },
            &mut ops,
        )?;
        index.editions.insert(e.id.into(), node);
    }
    for q in lib.quantities {
        let (node, _) = ensure(
            LibRec::Quantity { id: q.id.into(), name: q.name.into(), unit: q.unit.into() },
            &mut ops,
        )?;
        index.quantities.insert(q.id.into(), node);
    }
    for s in lib.symbols {
        let (node, new) = ensure(
            LibRec::Symbol { edition: s.edition.into(), text: s.text.into(), note: s.note.into() },
            &mut ops,
        )?;
        index.symbols.insert(format!("{}/{}", s.edition, s.text), node);
        let (Some(edition), Some(quantity)) =
            (index.editions.get(s.edition).copied(), index.quantity(s.denotes))
        else {
            continue;
        };
        // Edges: exactly one scope and one denotes, pointing where the
        // library says. Fix what differs; leave what matches.
        let edges = if new { Vec::new() } else { graph.edges_at(&node, None)? };
        relink(&edges, kinds::SCOPE, "edition", edition, || {
            NewEdge::new(kinds::SCOPE, vec![Endpoint::new("edition", edition), Endpoint::new("symbol", node)])
        }, &mut ops);
        relink(&edges, kinds::DENOTES, "quantity", quantity, || {
            NewEdge::new(kinds::DENOTES, vec![Endpoint::new("by", node), Endpoint::new("quantity", quantity)])
        }, &mut ops);
    }
    let n = ops.len();
    if n > 0 {
        graph.apply(ops)?;
    }
    Ok((n, index))
}

pub(crate) fn relink(
    edges: &[ses_ports::Edge],
    kind: &str,
    role: &str,
    want: NodeRef,
    make: impl FnOnce() -> NewEdge,
    ops: &mut Vec<Op>,
) {
    let of_kind: Vec<_> = edges.iter().filter(|e| e.kind == kind).collect();
    if of_kind.len() == 1 && of_kind[0].role(role) == Some(want) {
        return;
    }
    for e in of_kind {
        ops.push(Op::Unlink(e.id));
    }
    ops.push(Op::Link(make()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LIBRARY;
    use crate::library::{Edition, Quantity, Symbol};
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
        let (first, index) = seed(&g, &LIBRARY).unwrap();
        assert!(first > 0);
        let (second, again) = seed(&g, &LIBRARY).unwrap();
        assert_eq!(second, 0);
        assert_eq!(index.quantities, again.quantities);
        assert_eq!(index.quantities.len(), LIBRARY.quantities.len());
    }

    #[test]
    fn the_graph_answers_same_concept_across_codes() {
        // CG3 cross-code join, through stored edges only.
        let (_d, g) = graph();
        let (_, index) = seed(&g, &LIBRARY).unwrap();
        let denoted = |key: &str| {
            let sym = index.symbols[key];
            let q = g.follow(&sym, kinds::DENOTES, "quantity").unwrap().unwrap();
            quantity_id(&g, &q).unwrap().unwrap()
        };
        assert_eq!(denoted("ACI 318-19/f′c"), "concrete.fc");
        assert_eq!(denoted("ACI 318-19/f′c"), denoted("AISC 360-22/f′c"));
        assert_ne!(denoted("ACI 318-19/fy"), denoted("AISC 360-22/Fy"));
        // Every symbol of one edition, by walking scope edges.
        let asce = index.editions["ASCE 7-22"];
        let n = g.edges_at(&asce, Some(kinds::SCOPE)).unwrap().len();
        assert_eq!(n, LIBRARY.symbols.iter().filter(|s| s.edition == "ASCE 7-22").count());
    }

    #[test]
    fn a_changed_definition_is_a_new_revision_of_the_same_node() {
        let (_d, g) = graph();
        static V1: Library = Library {
            editions: &[Edition { id: "X 1", title: "x" }],
            quantities: &[
                Quantity { id: "a", name: "first", unit: "psi" },
                Quantity { id: "b", name: "b", unit: "psi" },
            ],
            symbols: &[Symbol { edition: "X 1", text: "s", denotes: "a", note: "" }],
        };
        static V2: Library = Library {
            editions: &[Edition { id: "X 1", title: "x" }],
            quantities: &[
                Quantity { id: "a", name: "renamed", unit: "psi" },
                Quantity { id: "b", name: "b", unit: "psi" },
            ],
            // Errata: the symbol denotes `b` after all.
            symbols: &[Symbol { edition: "X 1", text: "s", denotes: "b", note: "" }],
        };
        let (_, i1) = seed(&g, &V1).unwrap();
        let (_, i2) = seed(&g, &V2).unwrap();
        let a = i1.quantities["a"];
        assert_eq!(a, i2.quantities["a"]);
        assert_eq!(g.history(&a).unwrap().len(), 2, "the ledger keeps the old name");
        let sym = i2.symbols["X 1/s"];
        let denotes = g.edges_at(&sym, Some(kinds::DENOTES)).unwrap();
        assert_eq!(denotes.len(), 1);
        assert_eq!(denotes[0].role("quantity"), Some(i2.quantities["b"]));
    }
}
