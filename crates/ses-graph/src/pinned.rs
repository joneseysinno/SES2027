//! [`Graph::pinned`] and [`Graph::as_of`]: every read at one sealed cut.
//!
//! The cut is taken once. Each read below is the live read with
//! `ReadView::Sealed(&cut)` in place of `ReadView::Live`, so a page built
//! from one `Pinned` sees one moment of the ledger. `Pinned` holds only a
//! shared reference and an immutable cut, so it is `Send + Sync` and
//! threads may read it at once.

use infinite_db::{ReadView, SealedCut};
use ses_ports::{
    Edge, EdgeId, Graph, GraphError, GraphResult, Guard, HistoryClaim, NodeRef, Op, SpaceDecl,
};

use crate::{GraphDb, claims, storage};

pub(crate) struct Pinned<'a> {
    pub(crate) g: &'a GraphDb,
    pub(crate) cut: SealedCut,
}

impl Pinned<'_> {
    fn view(&self) -> ReadView<'_> {
        ReadView::Sealed(&self.cut)
    }
}

fn read_only() -> GraphError {
    GraphError::Invalid("a pinned read is read-only".into())
}

impl Graph for Pinned<'_> {
    fn declare(&self, spaces: &[SpaceDecl]) -> GraphResult<()> {
        self.g.declare(spaces)
    }

    fn alloc_node(&self, _space: SpaceDecl) -> GraphResult<NodeRef> {
        Err(read_only())
    }

    fn get(&self, node: &NodeRef) -> GraphResult<Option<Vec<u8>>> {
        self.g.check_declared(node.space)?;
        Ok(self.g.payload_at(node, self.view()))
    }

    fn version(&self, node: &NodeRef) -> GraphResult<u64> {
        self.g.check_declared(node.space)?;
        let id = claims::node_id(node);
        let view = self.view();
        if self
            .g
            .db
            .fetch_latest(id, view)
            .is_some_and(|c| c.scope().0 != node.space as u64)
        {
            return Ok(0);
        }
        Ok(self.g.db.revision_count(id, view, true))
    }

    fn history(&self, node: &NodeRef) -> GraphResult<Vec<Vec<u8>>> {
        Ok(self
            .history_claims(node)?
            .into_iter()
            .map(|c| c.payload)
            .collect())
    }

    fn history_claims(&self, node: &NodeRef) -> GraphResult<Vec<HistoryClaim>> {
        self.g.check_declared(node.space)?;
        Ok(self.g.history_claims_at(node, self.view()))
    }

    fn pinned(&self) -> GraphResult<Box<dyn Graph + '_>> {
        Ok(Box::new(Pinned {
            g: self.g,
            cut: self.cut.clone(),
        }))
    }

    fn as_of(&self, at: &HistoryClaim) -> GraphResult<Box<dyn Graph + '_>> {
        self.g.as_of(at)
    }

    fn get_many(&self, nodes: &[NodeRef]) -> GraphResult<Vec<Option<Vec<u8>>>> {
        let view = self.view();
        nodes
            .iter()
            .map(|node| {
                self.g.check_declared(node.space)?;
                Ok(self.g.payload_at(node, view))
            })
            .collect()
    }

    fn list(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, Vec<u8>)>> {
        self.g.list_at(space, self.view())
    }

    fn find_tag(&self, space: SpaceDecl, tag: ses_ports::Tag) -> GraphResult<Vec<NodeRef>> {
        self.g.find_tag_at(space, tag, self.view())
    }

    fn edges_at(&self, node: &NodeRef, kind: Option<&str>) -> GraphResult<Vec<Edge>> {
        self.g.check_declared(node.space)?;
        self.g.edges_at_view(node, kind, self.view())
    }

    fn edge(&self, id: EdgeId) -> GraphResult<Option<Edge>> {
        Ok(self.g.edge_at(id, self.view()))
    }

    fn apply(&self, _ops: Vec<Op>) -> GraphResult<Vec<EdgeId>> {
        Err(read_only())
    }

    fn command(&self) -> Box<dyn Guard + '_> {
        self.g.command()
    }

    fn higraph(
        &self,
        spec: &ses_ports::lens::HigraphSpec,
    ) -> GraphResult<ses_ports::lens::HigraphView> {
        crate::lens::read_at(self.g, spec, self.cut.clone())
    }
}

impl GraphDb {
    /// A pinned read at the current commit.
    pub(crate) fn pin_now(&self) -> GraphResult<Pinned<'_>> {
        let cut = self.db.seal(crate::SEAL_DEADLINE).map_err(storage)?;
        Ok(Pinned { g: self, cut })
    }
}
