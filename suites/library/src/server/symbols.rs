//! Symbols people make (ADR 0206). One record a symbol; the ledger keeps
//! every version, and a placed symbol names the one it was made from.

use std::collections::BTreeSet;

use ses_ports::{GraphExt, NodeRef, Op, Principal, Record, Role, SesError, SesResult, now_ms, spaces};

use super::service::LibraryService;
use super::store;
use crate::kinds;
use crate::markup::Shape;
use crate::symbol::{Keep, Kept, SaveSymbol, Symbol, SymbolVersion, Symbols, is_shipped};

const MAX_BYTES: usize = 200_000;

/// `library.sheet_symbol`.
#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
struct SymbolNode {
    /// The definition, written as in `symbols.json`.
    #[n(0)]
    definition: String,
    #[n(1)]
    keep: u8,
    #[n(2)]
    retired: bool,
    #[n(3)]
    changed_ms: i64,
}

impl Record for SymbolNode {}

/// Stored numbers: add at the end, never change one.
const KEEPS: [Keep; 3] = [Keep::Mine, Keep::Project, Keep::Office];

impl SymbolNode {
    fn keep(&self) -> Keep {
        KEEPS.get(usize::from(self.keep)).copied().unwrap_or(Keep::Mine)
    }

    fn symbol(&self) -> SesResult<Symbol> {
        serde_json::from_str(&self.definition).map_err(|e| SesError::Internal(format!("a symbol cannot be read: {e}")))
    }
}

/// The node of a symbol someone made: its id is the node's.
fn node_of(id: &str) -> Option<NodeRef> {
    id.parse::<NodeRef>().ok().filter(|n| n.space == spaces::SHEET_SYMBOL.id)
}

pub(super) fn register_documents(docs: &ses_ports::Documents) {
    docs.register_node(spaces::SHEET_SYMBOL, |n| crate::keys::symbol(n));
}

impl LibraryService {
    /// The symbols people made that `p` may place on this project.
    pub fn symbols(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<Kept>> {
        self.read_project(p, project)?;
        let mut out = Vec::new();
        for (id, node) in self.graph.list_records::<SymbolNode>(spaces::SHEET_SYMBOL)? {
            let maker = self.maker(&id)?;
            let of = self.graph.follow(&id, kinds::SYMBOL_FOR, "project")?;
            let seen = match node.keep() {
                Keep::Mine => maker == p.person,
                Keep::Project => of == Some(project),
                Keep::Office => true,
            };
            if seen {
                out.push(Kept { symbol: node.symbol()?, keep: node.keep(), retired: node.retired, maker, can_change: self.may_keep(p, project, maker, node.keep())? });
            }
        }
        out.sort_by(|a, b| a.symbol.name.to_lowercase().cmp(&b.symbol.name.to_lowercase()));
        Ok(out)
    }

    fn maker(&self, id: &NodeRef) -> SesResult<NodeRef> {
        self.graph.follow(id, kinds::SYMBOL_BY, "person")?.ok_or_else(|| SesError::Internal(format!("{id}: a symbol with no maker")))
    }

    fn may_keep(&self, p: &Principal, project: NodeRef, maker: NodeRef, keep: Keep) -> SesResult<bool> {
        Ok(match keep {
            Keep::Mine => maker == p.person,
            Keep::Project => self.read_project(p, project)?.work,
            Keep::Office => p.has_any(&[Role::Admin, Role::Engineer]),
        })
    }

    /// Keep a symbol, as a new version if there is one. `version` is the one
    /// it was changed from, 0 for a new symbol.
    pub fn save_symbol(&self, p: &Principal, project: NodeRef, id: NodeRef, version: u64, body: SaveSymbol) -> SesResult<Kept> {
        if id.space != spaces::SHEET_SYMBOL.id {
            return Err(SesError::Invalid("That is not a symbol".into()));
        }
        let was: Option<SymbolNode> = self.graph.get_record(&id)?;
        let maker = if was.is_some() { self.maker(&id)? } else { p.person };
        let refuse = || SesError::Forbidden("Only an engineer can change the office's symbols, and only people on a project can change its own".into());
        if !self.may_keep(p, project, maker, body.keep)? {
            return Err(refuse());
        }
        if let Some(was) = &was {
            // Another project's symbol is changed from that project.
            let of = self.graph.follow(&id, kinds::SYMBOL_FOR, "project")?;
            if !self.may_keep(p, project, maker, was.keep())? || (was.keep() == Keep::Project && of != Some(project)) {
                return Err(refuse());
            }
        }
        let mut symbol = body.symbol;
        symbol.id = id.to_string();
        symbol.version = u32::try_from(version + 1).map_err(|_| SesError::Invalid("That is too many versions".into()))?;
        symbol.check().map_err(SesError::Invalid)?;
        let definition = serde_json::to_string(&symbol).map_err(|e| SesError::Internal(e.to_string()))?;
        if definition.len() > MAX_BYTES {
            return Err(SesError::Invalid("That is too much for one symbol".into()));
        }
        let node = SymbolNode { definition, keep: KEEPS.iter().position(|k| *k == body.keep).unwrap_or(0) as u8, retired: body.retired, changed_ms: now_ms() };
        let mut ops = vec![Op::Expect { node: id, version }, Op::put_record(id, &node)?];
        if was.is_none() {
            ops.push(Op::LinkAs(store::edge(kinds::SYMBOL_BY, &[("symbol", id), ("person", maker)])));
        }
        let last = store::edge(kinds::SYMBOL_LAST, &[("symbol", id), ("person", p.person)]);
        ops.extend(store::relink(&self.graph.edges_at(&id, Some(kinds::SYMBOL_LAST))?, last));
        let of = self.graph.edges_at(&id, Some(kinds::SYMBOL_FOR))?;
        if body.keep == Keep::Project {
            ops.extend(store::relink(&of, store::edge(kinds::SYMBOL_FOR, &[("symbol", id), ("project", project)])));
        } else {
            ops.extend(of.iter().map(|e| Op::Unlink(e.id)));
        }
        self.graph.apply(ops)?;
        Ok(Kept { symbol, keep: body.keep, retired: body.retired, maker, can_change: true })
    }

    /// Every version of a symbol `p` may place here, oldest first.
    pub fn symbol_history(&self, p: &Principal, project: NodeRef, id: NodeRef) -> SesResult<Vec<SymbolVersion>> {
        if !self.symbols(p, project)?.iter().any(|k| k.symbol.id == id.to_string()) {
            return Err(SesError::NotFound("There is no such symbol here".into()));
        }
        let mut out = Vec::new();
        for copy in self.graph.history_claims(&id)? {
            let node: SymbolNode = ses_ports::cbor::decode(&copy.payload)?;
            let by = self.graph.as_of(&copy)?.follow(&id, kinds::SYMBOL_LAST, "person")?;
            let by = by.ok_or_else(|| SesError::Internal(format!("{id}: a version with no author")))?;
            out.push(SymbolVersion { symbol: node.symbol()?, by, at_ms: node.changed_ms });
        }
        Ok(out)
    }

    /// The definitions these marks were made from. Whoever may read a sheet
    /// may see how its symbols are drawn, kept for them or not.
    pub(super) fn symbols_of<'a>(&self, shapes: impl IntoIterator<Item = &'a Shape>) -> SesResult<Symbols> {
        let wanted: BTreeSet<(&str, u32)> = shapes.into_iter().filter_map(|s| s.symbol.as_ref()).map(|s| (s.id.as_str(), s.version)).collect();
        let mut out = Vec::new();
        for (id, version) in wanted.into_iter().filter(|(id, _)| !is_shipped(id)) {
            let Some(node) = node_of(id) else { continue };
            // Never deleted, so the versions count from one.
            let copies = self.graph.history(&node)?;
            if let Some(bytes) = (version as usize).checked_sub(1).and_then(|i| copies.get(i)) {
                out.push(ses_ports::cbor::decode::<SymbolNode>(bytes)?.symbol()?);
            }
        }
        Ok(Symbols(out))
    }
}
