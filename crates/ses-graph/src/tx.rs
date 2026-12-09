//! `Graph::apply`: check everything, build every claim, assert, commit once.
use ses_ports::Graph as _;

use std::collections::HashMap;
use std::time::Instant;

use infinite_db::Claim;
use ses_ports::{Edge, EdgeId, Endpoint, GraphError, GraphResult, NodeRef, Op};

use crate::{GraphDb, SESSION_COMMITS, claims, storage};

/// What a successful command changes in the in-memory catalog.
enum Effect {
    Put(NodeRef, Vec<u8>, Vec<ses_ports::Tag>),
    Delete(NodeRef),
}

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
        if let Some(other) = self
            .revisions(node)
            .iter()
            .find(|c| c.scope().0 != node.space as u64)
        {
            return Err(GraphError::Invalid(format!(
                "{node} reuses an id that already belongs to scope {}",
                other.scope().0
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
        let mut effects: Vec<Effect> = Vec::new();
        let mut created: Vec<EdgeId> = Vec::new();
        let mut live: HashMap<NodeRef, bool> = HashMap::new();
        let mut edges: HashMap<EdgeId, Option<Edge>> = HashMap::new();
        let mut links_changed = false;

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
                    live.insert(node, true);
                    effects.push(Effect::Put(node, payload, tags));
                }
                Op::Delete { node } => {
                    let is_live = match live.get(&node) {
                        Some(l) => *l,
                        None => self.latest_payload(&node).is_some(),
                    };
                    if is_live {
                        let name = self.space_name(node.space)?;
                        out.push(claims::node_tombstone(&node, name));
                        live.insert(node, false);
                        effects.push(Effect::Delete(node));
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
                    edges.insert(id, Some(edge));
                    created.push(id);
                    links_changed = true;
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
                    edges.insert(edge.id, Some(edge));
                    links_changed = true;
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
                    edges.insert(edge.id, Some(edge));
                    links_changed = true;
                }
                Op::Unlink(id) => {
                    let prev = match edges.get(&id) {
                        Some(e) => e.clone(),
                        None => self.edge(id)?,
                    };
                    if let Some(prev) = prev {
                        out.push(claims::link_tombstone(&prev));
                        edges.insert(id, None);
                        links_changed = true;
                    }
                }
            }
        }

        if out.is_empty() {
            return Ok(created);
        }

        // 3. Assert and commit as one intent.
        self.write(out)?;
        if links_changed {
            self.seal_now();
        }

        // 4. Bring the in-memory catalog up to date.
        let mut catalog = self.catalog.write();
        for effect in effects {
            match effect {
                Effect::Put(node, payload, tags) => catalog.put(node, &payload, &tags),
                Effect::Delete(node) => catalog.delete(node),
            }
        }
        Ok(created)
    }

    fn new_edge_id(&self, pending: &HashMap<EdgeId, Option<Edge>>) -> GraphResult<EdgeId> {
        use rand::Rng;
        let mut rng = rand::thread_rng();
        for _ in 0..16 {
            let id = EdgeId(rng.r#gen());
            if id.0 != 0
                && !pending.contains_key(&id)
                && self
                    .db
                    .fetch(
                        infinite_db::NodeId::from_raw(id.0),
                        infinite_db::ReadView::Live,
                    )
                    .is_empty()
            {
                return Ok(id);
            }
        }
        Err(GraphError::Storage(
            "could not allocate a free edge id".into(),
        ))
    }

    /// Assert every claim in the long-lived session and commit once. On any
    /// failure the session (and whatever it had asserted) is thrown away and
    /// a fresh one opened, so a half-built command can never ride along with
    /// the next commit.
    fn write(&self, out: Vec<Claim>) -> GraphResult<()> {
        let mut writer = self.writer.lock();
        let count = out.len();
        let started = Instant::now();
        let result: GraphResult<()> = (|| {
            for claim in out {
                let rev = self
                    .db
                    .assert_claim(&writer.session, claim)
                    .map_err(storage)?;
                writer.last = Some(rev);
            }
            self.db.commit(&writer.session).map_err(storage)?;
            Ok(())
        })();
        if let Err(e) = result {
            tracing::error!("ledger write failed, opening a new write session: {e}");
            writer.session = self.db.open_session().map_err(storage)?;
            writer.commits = 0;
            writer.last = None;
            return Err(e);
        }
        self.note_commit(started.elapsed(), count);
        writer.commits += 1;
        if writer.commits >= SESSION_COMMITS {
            self.rotate(&mut writer);
        }
        Ok(())
    }

    /// Retire the session log once it is fully applied, then start a new
    /// session. Without this the session WAL grows for the life of the
    /// process (feedback F-4).
    fn rotate(&self, writer: &mut crate::Writer) {
        let Some(last) = writer.last else { return };
        let id = writer.session.id();
        let inner = self.db.inner();
        let retired = self
            .db
            .seal(std::time::Duration::from_secs(5))
            .map_err(storage)
            .and_then(|_| inner.mark_session_wal_sealed(id, last).map_err(storage))
            .and_then(|_| {
                inner
                    .mark_session_wal_collision_evaluated_through(id, last)
                    .map_err(storage)
            })
            .and_then(|_| {
                inner
                    .mark_session_wal_replication_confirmed_through(id, last)
                    .map_err(storage)
            })
            .and_then(|_| inner.retire_session_wal(id).map_err(storage));
        match retired {
            Ok(true) => {}
            Ok(false) => tracing::warn!("session log {} not retired yet", id.0),
            Err(e) => tracing::warn!("session log {} not retired: {e}", id.0),
        }
        match self.db.open_session() {
            Ok(session) => {
                writer.session = session;
                writer.commits = 0;
                writer.last = None;
            }
            Err(e) => tracing::warn!("could not open a new write session: {e}"),
        }
    }
}
