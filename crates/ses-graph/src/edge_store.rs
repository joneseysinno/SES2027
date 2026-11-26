use std::collections::HashSet;

use infinite_db::infinitedb_core::address::{RevisionId, SpaceId};
use infinite_db::infinitedb_core::hyperedge::{
    Directionality, EndpointPolarity, EndpointRef, EndpointRole, Hyperedge, HyperedgeId,
    HyperedgeKind,
};
use ses_ports::{Edge, EdgeId, Endpoint, GraphError, GraphResult, NodeRef};

use crate::ids::{point, split_edge_id};
use crate::{storage, GraphDb, EDGE_SPACE};

impl GraphDb {
    pub(crate) fn to_hyperedge(&self, edge: &Edge) -> Hyperedge {
        Hyperedge {
            id: HyperedgeId(edge.id.0),
            kind: HyperedgeKind::new(edge.kind.clone()),
            endpoints: edge
                .endpoints
                .iter()
                .map(|ep| {
                    EndpointRef::new(
                        EndpointRole::new(ep.role.clone()),
                        SpaceId(ep.node.space as u64),
                        point(&ep.node),
                    )
                    .with_polarity(EndpointPolarity::Neutral)
                })
                .collect(),
            weight_milli: None,
            metadata: edge.attrs.clone(),
            valid_from: RevisionId::ZERO,
            valid_to: None,
            directionality: Directionality::Undirected,
            authoring_frame: None,
            computation: None,
        }
    }

    pub(crate) fn from_hyperedge(h: &Hyperedge) -> Option<Edge> {
        let mut endpoints = Vec::with_capacity(h.endpoints.len());
        for ep in &h.endpoints {
            let space = u16::try_from(ep.space.0).ok()?;
            let node = NodeRef::from_digits(space, &ep.node.coords)?;
            endpoints.push(Endpoint {
                role: ep.role.0.clone(),
                node,
            });
        }
        Some(Edge {
            id: EdgeId(h.id.0),
            kind: h.kind.0.clone(),
            endpoints,
            attrs: h.metadata.clone(),
        })
    }

    pub(crate) fn validate_endpoints(&self, kind: &str, endpoints: &[Endpoint]) -> GraphResult<()> {
        if kind.trim().is_empty() {
            return Err(GraphError::Invalid("edge kind is empty".into()));
        }
        if endpoints.len() < 2 {
            return Err(GraphError::Invalid(format!(
                "edge '{kind}' needs at least two endpoints"
            )));
        }
        for ep in endpoints {
            if ep.role.trim().is_empty() {
                return Err(GraphError::Invalid(format!(
                    "edge '{kind}' has an endpoint without a role"
                )));
            }
            self.check_declared(ep.node.space)?;
        }
        Ok(())
    }

    pub(crate) fn write_edge(&self, edge: &Edge) -> GraphResult<()> {
        let hyperedge = self.to_hyperedge(edge);
        self.retrying(|| {
            self.db
                .insert_hyperedge(EDGE_SPACE, hyperedge.clone())
                .map(|_| ())
        })
    }

    pub(crate) fn erase_edge(&self, id: EdgeId) -> GraphResult<()> {
        self.retrying(|| {
            self.db
                .delete_hyperedge(EDGE_SPACE, HyperedgeId(id.0))
                .map(|_| ())
        })
    }

    pub(crate) fn slots_used_at(&self, node: &NodeRef) -> GraphResult<HashSet<u64>> {
        Ok(self
            .edges_at_node(node, None)?
            .into_iter()
            .map(|e| split_edge_id(e.id.0).1)
            .collect())
    }

    pub(crate) fn edges_at_node(
        &self,
        node: &NodeRef,
        kind: Option<&str>,
    ) -> GraphResult<Vec<Edge>> {
        self.check_declared(node.space)?;
        let probe = EndpointRef::new(
            EndpointRole::new("probe"),
            SpaceId(node.space as u64),
            point(node),
        );
        let found = self
            .db
            .query_hyperedges_for_endpoint(EDGE_SPACE, &probe, None)
            .map_err(storage)?;
        let mut seen = HashSet::new();
        let mut out: Vec<Edge> = found
            .iter()
            .filter(|h| h.valid_to.is_none())
            .filter(|h| kind.map_or(true, |k| h.kind.0 == k))
            .filter_map(Self::from_hyperedge)
            .filter(|e| e.touches(node))
            .filter(|e| seen.insert(e.id))
            .collect();
        out.sort_by_key(|e| e.id);
        Ok(out)
    }

    pub(crate) fn fetch_edge(&self, id: EdgeId) -> GraphResult<Option<Edge>> {
        let found = self
            .db
            .fetch_hyperedge_by_id(EDGE_SPACE, HyperedgeId(id.0), None)
            .map_err(storage)?;
        Ok(found.as_ref().and_then(Self::from_hyperedge))
    }
}
