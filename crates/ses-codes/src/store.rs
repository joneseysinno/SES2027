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
        /// File key (`asce-7-22`); set on editions the document library owns.
        #[n(2)]
        key: Option<String>,
        #[n(3)]
        units: Option<String>,
        #[n(4)]
        scope: Option<String>,
        /// Printed order in the library; `None` for seed-only editions.
        #[n(5)]
        seq: Option<u32>,
    },
    #[n(1)]
    Quantity {
        #[n(0)]
        id: String,
        #[n(1)]
        name: String,
        #[n(2)]
        unit: String,
        #[n(3)]
        seq: Option<u32>,
    },
    #[n(2)]
    Symbol {
        #[n(0)]
        edition: String,
        #[n(1)]
        text: String,
        #[n(2)]
        note: String,
        /// The variable name formulas use for it (`fc` for `f′c`).
        #[n(3)]
        var: Option<String>,
        #[n(4)]
        seq: Option<u32>,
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
        /// The number as written (`26.10-1`); `loc` is the canonical locator.
        #[n(7)]
        num: Option<String>,
        /// Printed order within the edition.
        #[n(8)]
        seq: Option<u32>,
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
        #[n(1)]
        seq: Option<u32>,
    },
    /// Fingerprint of the code library sources last written.
    #[n(7)]
    Stamp {
        #[n(0)]
        hash: u64,
    },
    /// A table key (ADR 0106): one value of one axis, shared by every
    /// table that keys on it (`species` `DF-L`, `property` `Fb`, `duration`
    /// `ten_years`). What a material higraph is drawn over.
    #[n(8)]
    Key {
        #[n(0)]
        axis: String,
        #[n(1)]
        text: String,
    },
    /// One table cell (ADR 0106). Its keys and its table are the
    /// `code.cell` hyperedge, not fields: the record holds the number.
    #[n(9)]
    Cell {
        #[n(0)]
        edition: String,
        #[n(1)]
        loc: String,
        #[n(2)]
        index: u16,
        /// Identity of the row within the table (a hash of its keys).
        #[n(3)]
        ident: u64,
        /// Printed order of the row.
        #[n(4)]
        seq: u32,
        /// The column (an output symbol).
        #[n(5)]
        output: String,
        #[n(6)]
        value: Option<f64>,
        /// Still to be checked against the printed copy.
        #[n(7)]
        verify: bool,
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
            LibRec::Formula {
                edition,
                loc,
                index,
                ..
            } => format!("f:{edition}/{loc}#{index}"),
            LibRec::Lookup {
                edition,
                loc,
                index,
                ..
            } => format!("l:{edition}/{loc}#{index}"),
            LibRec::Bundle { id, .. } => format!("b:{id}"),
            LibRec::Stamp { .. } => "stamp".into(),
            LibRec::Key { axis, text } => format!("k:{axis}/{text}"),
            LibRec::Cell {
                edition,
                loc,
                index,
                ident,
                output,
                ..
            } => format!("c:{edition}/{loc}#{index}/{ident:016x}/{output}"),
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

/// The library index, seeded into the graph on first use, then kept until
/// the code library changes (`Graph::stamp`), so quantities a later
/// document import adds are seen without a restart. One per service that
/// writes values.
#[derive(Default)]
pub struct LibraryCache {
    seeded: std::sync::atomic::AtomicBool,
    index: ses_ports::Derived<LibraryIndex>,
}

impl LibraryCache {
    pub fn get(&self, graph: &dyn Graph) -> GraphResult<std::sync::Arc<LibraryIndex>> {
        use std::sync::atomic::Ordering;
        if !self.seeded.load(Ordering::Acquire) {
            seed(graph, &crate::LIBRARY)?;
            self.seeded.store(true, Ordering::Release);
        }
        // Read back everything stored, so quantities the document library
        // added (`quantities.code`: wind.kzt, soil.lateral_bearing...) are
        // known too, not only the Rust seed's.
        self.index.get(graph, &[CODE_LIBRARY.id], LibraryIndex::load)
    }
}

/// The quantity id a library node denotes or is.
pub fn quantity_id(graph: &dyn Graph, node: &NodeRef) -> GraphResult<Option<String>> {
    Ok(match graph.get_cbor::<LibRec>(node)? {
        Some(LibRec::Quantity { id, .. }) => Some(id),
        _ => None,
    })
}

/// Fill in what the database lacks from the built-in starter library.
///
/// The database is the master copy of the library (ADR 0007): once a
/// record exists, this never overwrites it, so an import or an edit made
/// in SES is not undone at the next start. Returns how many ops were
/// applied (0 when nothing was missing) and the index.
pub fn seed(graph: &dyn Graph, lib: &Library) -> GraphResult<(usize, LibraryIndex)> {
    let _lock = graph.command();
    let mut w = Writer::open(graph)?;
    let mut index = LibraryIndex::default();
    for e in lib.editions {
        let (node, _) = w.ensure_missing(LibRec::Edition {
            id: e.id.into(),
            title: e.title.into(),
            key: None,
            units: None,
            scope: None,
            seq: None,
        })?;
        index.editions.insert(e.id.into(), node);
    }
    for q in lib.quantities {
        let (node, _) = w.ensure_missing(LibRec::Quantity {
            id: q.id.into(),
            name: q.name.into(),
            unit: q.unit.into(),
            seq: None,
        })?;
        index.quantities.insert(q.id.into(), node);
    }
    for s in lib.symbols {
        let (node, created) = w.ensure_missing(LibRec::Symbol {
            edition: s.edition.into(),
            text: s.text.into(),
            note: s.note.into(),
            var: None,
            seq: None,
        })?;
        index
            .symbols
            .insert(format!("{}/{}", s.edition, s.text), node);
        let (Some(edition), Some(quantity)) = (
            index.editions.get(s.edition).copied(),
            index.quantity(s.denotes),
        ) else {
            continue;
        };
        if created {
            w.symbol_edges(node, edition, quantity)?;
        }
    }
    let n = w.ops.len();
    if n > 0 {
        graph.apply(w.ops)?;
    }
    Ok((n, index))
}

/// Builds the ops that make library records and relationships what the
/// caller wants, at their content-addressed ids ([`crate::ids`]).
///
/// A record found at an older, randomly allocated id is moved: its edges
/// are unlinked and the node deleted, and it is written again at its
/// content address. (Shared values that pointed at a moved quantity get
/// their `code.denotes` back on their next save.)
pub(crate) struct Writer<'g> {
    pub(crate) graph: &'g dyn Graph,
    /// key → (where it is stored, what is stored)
    pub(crate) existing: HashMap<String, (NodeRef, LibRec)>,
    /// Nodes written in this command; they have no edges yet.
    pub(crate) fresh: std::collections::HashSet<NodeRef>,
    pub(crate) ops: Vec<Op>,
    /// Items checked in the office: [`Writer::ensure`] leaves them as they
    /// are, and lists their keys in `kept`.
    pub(crate) keep: std::collections::HashSet<NodeRef>,
    pub(crate) kept: Vec<String>,
}

impl<'g> Writer<'g> {
    pub(crate) fn open(graph: &'g dyn Graph) -> GraphResult<Self> {
        let mut existing = HashMap::new();
        for (node, bytes) in graph.list(CODE_LIBRARY)? {
            if let Ok(rec) = ses_ports::cbor::decode::<LibRec>(&bytes) {
                existing.insert(rec.key(), (node, rec));
            }
        }
        Ok(Self {
            graph,
            existing,
            fresh: Default::default(),
            ops: Vec::new(),
            keep: Default::default(),
            kept: Vec::new(),
        })
    }

    /// Retire a record stored at a non-content id; returns its payload.
    fn retire_legacy(&mut self, key: &str) -> GraphResult<Option<LibRec>> {
        let target = crate::ids::node(key);
        match self.existing.get(key) {
            Some((node, rec)) if *node != target => {
                let (node, rec) = (*node, rec.clone());
                for e in self.graph.edges_at(&node, None)? {
                    self.ops.push(Op::Unlink(e.id));
                }
                self.ops.push(Op::Delete { node });
                self.existing.remove(key);
                Ok(Some(rec))
            }
            _ => Ok(None),
        }
    }

    fn write(&mut self, key: String, rec: LibRec) -> GraphResult<NodeRef> {
        let node = crate::ids::node(&key);
        self.ops.push(Op::put_cbor(node, &rec)?);
        self.fresh.insert(node);
        self.existing.insert(key, (node, rec));
        Ok(node)
    }

    /// The record for `rec`'s key, written when missing or different.
    pub(crate) fn ensure(&mut self, rec: LibRec) -> GraphResult<NodeRef> {
        let key = rec.key();
        self.retire_legacy(&key)?;
        match self.existing.get(&key) {
            Some((node, old)) => {
                let node = *node;
                if *old != rec && self.keep.contains(&node) {
                    self.kept.push(key);
                } else if *old != rec {
                    self.ops.push(Op::put_cbor(node, &rec)?);
                    self.existing.insert(key, (node, rec));
                }
                Ok(node)
            }
            None => self.write(key, rec),
        }
    }

    /// The record for `rec`'s key, written only when the database has none.
    /// Returns the node and whether it was created.
    pub(crate) fn ensure_missing(&mut self, rec: LibRec) -> GraphResult<(NodeRef, bool)> {
        let key = rec.key();
        if let Some(old) = self.retire_legacy(&key)? {
            return Ok((self.write(key, old)?, true));
        }
        match self.existing.get(&key) {
            Some((node, _)) => Ok((*node, false)),
            None => Ok((self.write(key, rec)?, true)),
        }
    }

    /// The stored record for a key.
    pub(crate) fn get(&self, key: &str) -> Option<&LibRec> {
        self.existing.get(key).map(|(_, r)| r)
    }

    /// Make the relationships at `anchor` that `owned` selects exactly
    /// `wanted`: unlink the rest, link or re-attribute the wanted ones.
    pub(crate) fn reconcile(
        &mut self,
        anchor: NodeRef,
        owned: impl Fn(&ses_ports::Edge) -> bool,
        wanted: Vec<ses_ports::Edge>,
    ) -> GraphResult<()> {
        let have: Vec<ses_ports::Edge> = if self.fresh.contains(&anchor) {
            Vec::new()
        } else {
            self.graph
                .edges_at(&anchor, None)?
                .into_iter()
                .filter(|e| owned(e))
                .collect()
        };
        for h in &have {
            if !wanted
                .iter()
                .any(|w| w.id == h.id && w.endpoints == h.endpoints)
            {
                self.ops.push(Op::Unlink(h.id));
            }
        }
        for w in wanted {
            if !have.contains(&w) {
                self.ops.push(Op::LinkAs(w));
            }
        }
        Ok(())
    }

    /// A symbol's two relationships: the edition that defines it and the
    /// quantity it denotes.
    pub(crate) fn symbol_edges(
        &mut self,
        symbol: NodeRef,
        edition: NodeRef,
        quantity: NodeRef,
    ) -> GraphResult<()> {
        let scope = crate::ids::edge(
            NewEdge::new(
                kinds::SCOPE,
                vec![
                    Endpoint::new("edition", edition),
                    Endpoint::new("symbol", symbol),
                ],
            ),
            &[],
        );
        let denotes = crate::ids::edge(
            NewEdge::new(
                kinds::DENOTES,
                vec![
                    Endpoint::new("by", symbol),
                    Endpoint::new("quantity", quantity),
                ],
            ),
            &[],
        );
        self.reconcile(
            symbol,
            |e| {
                (e.kind == kinds::SCOPE && e.role("symbol") == Some(symbol))
                    || (e.kind == kinds::DENOTES && e.subject() == Some(symbol))
            },
            vec![scope, denotes],
        )
    }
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
        assert_eq!(
            n,
            LIBRARY
                .symbols
                .iter()
                .filter(|s| s.edition == "ASCE 7-22")
                .count()
        );
    }

    #[test]
    fn the_starter_library_never_overwrites_the_database() {
        let (_d, g) = graph();
        static V1: Library = Library {
            editions: &[Edition {
                id: "X 1",
                title: "x",
            }],
            quantities: &[
                Quantity {
                    id: "a",
                    name: "first",
                    unit: "psi",
                },
                Quantity {
                    id: "b",
                    name: "b",
                    unit: "psi",
                },
            ],
            symbols: &[Symbol {
                edition: "X 1",
                text: "s",
                denotes: "a",
                note: "",
            }],
        };
        static V2: Library = Library {
            editions: &[Edition {
                id: "X 1",
                title: "x",
            }],
            quantities: &[
                Quantity {
                    id: "a",
                    name: "renamed",
                    unit: "psi",
                },
                Quantity {
                    id: "b",
                    name: "b",
                    unit: "psi",
                },
                Quantity {
                    id: "c",
                    name: "new",
                    unit: "psi",
                },
            ],
            symbols: &[Symbol {
                edition: "X 1",
                text: "s",
                denotes: "b",
                note: "",
            }],
        };
        let (_, i1) = seed(&g, &V1).unwrap();
        let a = i1.quantities["a"];
        assert_eq!(a, crate::ids::node("q:a"), "content-addressed");
        let (n, i2) = seed(&g, &V2).unwrap();
        // Only the missing quantity is written; the database keeps its name
        // and its denotes edge (the database is the master copy).
        assert_eq!(n, 1);
        assert_eq!(i2.quantities["c"], crate::ids::node("q:c"));
        assert_eq!(g.history(&a).unwrap().len(), 1);
        let sym = i2.symbols["X 1/s"];
        let denotes = g.edges_at(&sym, Some(kinds::DENOTES)).unwrap();
        assert_eq!(denotes[0].role("quantity"), Some(a));

        // A change goes in as an edit: a new revision of the same node.
        let mut w = Writer::open(&g).unwrap();
        w.ensure(LibRec::Quantity {
            id: "a".into(),
            name: "renamed".into(),
            unit: "psi".into(),
            seq: None,
        })
        .unwrap();
        g.apply(w.ops).unwrap();
        assert_eq!(
            g.history(&a).unwrap().len(),
            2,
            "the ledger keeps the old name"
        );
    }

    #[test]
    fn records_at_old_random_ids_move_to_their_content_address() {
        let (_d, g) = graph();
        let old = g.alloc_node(CODE_LIBRARY).unwrap();
        let rec = LibRec::Quantity {
            id: "a".into(),
            name: "kept".into(),
            unit: "psi".into(),
            seq: None,
        };
        g.apply(vec![Op::put_cbor(old, &rec).unwrap()]).unwrap();
        static V: Library = Library {
            editions: &[],
            quantities: &[Quantity {
                id: "a",
                name: "starter",
                unit: "psi",
            }],
            symbols: &[],
        };
        let (_, ix) = seed(&g, &V).unwrap();
        assert_eq!(ix.quantities["a"], crate::ids::node("q:a"));
        assert!(g.get(&old).unwrap().is_none());
        assert_eq!(
            g.get_cbor::<LibRec>(&ix.quantities["a"]).unwrap(),
            Some(rec)
        );
    }
}
