//! `Graph::apply`: check everything, build every claim, assert, commit once.
use ses_ports::Graph as _;

use std::collections::HashMap;
use std::time::Instant;

use infinite_db::Claim;
use ses_ports::{Edge, EdgeId, Endpoint, GraphError, GraphResult, NodeRef, Op};

use crate::{GraphDb, claims, storage};

impl GraphDb {
    fn validate_endpoints(&self, kind: &str, endpoints: &[Endpoint]) -> GraphResult<()> {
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

    /// An id belongs to one space for life. Refuse a Put that would reuse
    /// another space's id (or a relationship's).
    fn check_id_owner(&self, node: &NodeRef) -> GraphResult<()> {
        if self.owned_elsewhere(node) {
            return Err(GraphError::Invalid(format!(
                "{node} reuses an id that already belongs to another scope"
            )));
        }
        Ok(())
    }

    pub(crate) fn apply_ops(&self, ops: Vec<Op>) -> GraphResult<Vec<EdgeId>> {
        let _guard = self.lock.lock();

        // 1. Check every step against what is stored now.
        for op in &ops {
            match op {
                Op::Put { node, payload, tags } => {
                    self.check_declared(node.space)?;
                    if let Some(t) = tags.iter().find(|t| t.key < ses_ports::Tag::FIRST_KEY) {
                        return Err(GraphError::Invalid(format!(
                            "tag key {} is reserved for the graph",
                            t.key
                        )));
                    }
                    if payload.is_empty() {
                        return Err(GraphError::Invalid("node payload is empty".into()));
                    }
                    self.check_id_owner(node)?;
                }
                Op::Delete { node } => self.check_declared(node.space)?,
                Op::Expect { node, version } => {
                    self.check_declared(node.space)?;
                    let now = self.count_version(node);
                    if now != *version {
                        return Err(GraphError::Stale(format!(
                            "{node} changed since it was read (version {now}, expected {version}). Reload and try again."
                        )));
                    }
                }
                Op::Link(new) => self.validate_endpoints(&new.kind, &new.endpoints)?,
                Op::LinkAs(edge) => {
                    self.validate_endpoints(&edge.kind, &edge.endpoints)?;
                    if edge.id.0 == 0 {
                        return Err(GraphError::Invalid("edge id 0 is reserved".into()));
                    }
                }
                Op::UpdateEdge(edge) => self.validate_endpoints(&edge.kind, &edge.endpoints)?,
                Op::Unlink(_) => {}
            }
        }

        // 2. Build the claims. `live` and `edges` overlay this command's own
        //    earlier steps, which the ledger cannot show before the commit.
        let mut out: Vec<Claim> = Vec::new();
        let mut created: Vec<EdgeId> = Vec::new();
        let mut live: HashMap<NodeRef, bool> = HashMap::new();
        let mut edges: HashMap<EdgeId, Option<Edge>> = HashMap::new();
        // Spaces this command changes, for `Graph::stamp`.
        let mut touched: std::collections::HashSet<u16> = Default::default();
        let ends = |t: &mut std::collections::HashSet<u16>, e: &Edge| {
            t.extend(e.endpoints.iter().map(|ep| ep.node.space));
        };

        for op in ops {
            match op {
                Op::Expect { .. } => {}
                Op::Put {
                    node,
                    payload,
                    tags,
                } => {
                    let name = self.space_name(node.space)?;
                    out.push(claims::node_claim(&node, name, payload.clone(), &tags));
                    touched.insert(node.space);
                    live.insert(node, true);
                }
                Op::Delete { node } => {
                    let is_live = match live.get(&node) {
                        Some(l) => *l,
                        None => self.latest_payload(&node).is_some(),
                    };
                    if is_live {
                        let name = self.space_name(node.space)?;
                        out.push(claims::node_tombstone(&node, name));
                        touched.insert(node.space);
                        live.insert(node, false);
                    }
                }
                Op::Link(new) => {
                    let id = self.new_edge_id(&edges)?;
                    let edge = Edge {
                        id,
                        kind: new.kind,
                        endpoints: new.endpoints,
                        attrs: new.attrs,
                    };
                    out.push(claims::link_claim(&edge));
                    ends(&mut touched, &edge);
                    edges.insert(id, Some(edge));
                    created.push(id);
                }
                Op::LinkAs(edge) => {
                    let prev = match edges.get(&edge.id) {
                        Some(e) => e.clone(),
                        None => self.edge(edge.id)?,
                    };
                    match prev {
                        Some(prev) if prev == edge => continue,
                        Some(prev) if prev.endpoints != edge.endpoints || prev.kind != edge.kind => {
                            return Err(GraphError::Invalid(format!(
                                "edge {:x} already links other nodes",
                                edge.id.0
                            )));
                        }
                        Some(_) => {}
                        None => created.push(edge.id),
                    }
                    out.push(claims::link_claim(&edge));
                    ends(&mut touched, &edge);
                    edges.insert(edge.id, Some(edge));
                }
                Op::UpdateEdge(edge) => {
                    let prev = match edges.get(&edge.id) {
                        Some(e) => e.clone(),
                        None => self.edge(edge.id)?,
                    }
                    .ok_or_else(|| {
                        GraphError::Invalid(format!("edge {:x} does not exist", edge.id.0))
                    })?;
                    if prev.endpoints != edge.endpoints || prev.kind != edge.kind {
                        return Err(GraphError::Invalid(
                            "an edge update may change attributes only".into(),
                        ));
                    }
                    out.push(claims::link_claim(&edge));
                    ends(&mut touched, &edge);
                    edges.insert(edge.id, Some(edge));
                }
                Op::Unlink(id) => {
                    let prev = match edges.get(&id) {
                        Some(e) => e.clone(),
                        None => self.edge(id)?,
                    };
                    if let Some(prev) = prev {
                        out.push(claims::link_tombstone(&prev));
                        ends(&mut touched, &prev);
                        edges.insert(id, None);
                    }
                }
            }
        }

        if out.is_empty() {
            return Ok(created);
        }

        // 3. Assert and commit as one intent.
        self.write(out)?;
        self.bump_stamps(&touched);
        self.wake_followers();
        Ok(created)
    }

    fn new_edge_id(&self, pending: &HashMap<EdgeId, Option<Edge>>) -> GraphResult<EdgeId> {
        use rand::Rng;
        let mut rng = rand::thread_rng();
        for _ in 0..16 {
            let id = EdgeId(rng.r#gen());
            if id.0 != 0
                && !pending.contains_key(&id)
                && self.db.revision_count(
                    infinite_db::NodeId::from_raw(id.0),
                    infinite_db::ReadView::Live,
                    false,
                ) == 0
            {
                return Ok(id);
            }
        }
        Err(GraphError::Storage(
            "could not allocate a free edge id".into(),
        ))
    }

    /// One long-lived session. On failure, discard the pending claims and keep it.
    fn write(&self, out: Vec<Claim>) -> GraphResult<()> {
        let session = self.session.lock();
        let count = out.len();
        let started = Instant::now();
        let result: GraphResult<()> = (|| {
            self.db.assert_claims(&session, out).map_err(storage)?;
            self.db.commit(&session).map_err(storage)?;
            Ok(())
        })();
        if let Err(e) = result {
            tracing::error!("ledger write failed, discarding the pending intent: {e}");
            let _ = session.discard();
            return Err(e);
        }
        self.note_commit(started.elapsed(), count);
        Ok(())
    }
}
