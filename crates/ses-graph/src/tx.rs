use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use ses_ports::{Edge, EdgeId, GraphError, GraphResult, NodeRef, Op};

use crate::ids::make_edge_id;
use crate::{GraphDb, SLOT_COUNT};

pub(crate) enum Undo {
    RestoreNode {
        node: NodeRef,
        /// Payload and version before the command.
        prev: Option<(Vec<u8>, u64)>,
    },
    DeleteEdge(EdgeId),
    RestoreEdge(Edge),
}

impl GraphDb {
    pub(crate) fn rollback(&self, undo: Vec<Undo>) {
        for step in undo.into_iter().rev() {
            let result = match step {
                Undo::RestoreNode {
                    node,
                    prev: Some((bytes, version)),
                } => self.write_node(&node, bytes, version),
                Undo::RestoreNode { node, prev: None } => self.erase_node(&node),
                Undo::DeleteEdge(id) => self.erase_edge(id),
                Undo::RestoreEdge(edge) => self.write_edge(&edge),
            };
            if let Err(e) = result {
                tracing::error!("rollback step failed: {e}");
            }
        }
    }

    fn snapshot(&self, node: &NodeRef, version: u64) -> GraphResult<Option<(Vec<u8>, u64)>> {
        Ok(self.read_node(node)?.map(|bytes| (bytes, version)))
    }

    pub(crate) fn apply_ops(&self, ops: Vec<Op>) -> GraphResult<Vec<EdgeId>> {
        let _guard = self.lock.lock();

        for op in &ops {
            match op {
                Op::Put { node, payload } => {
                    self.check_declared(node.space)?;
                    if payload.is_empty() {
                        return Err(GraphError::Invalid("node payload is empty".into()));
                    }
                }
                Op::Delete { node } => self.check_declared(node.space)?,
                Op::Expect { node, version } => {
                    let now = self.node_version(node)?;
                    if now != *version {
                        return Err(GraphError::Stale(format!(
                            "{node} changed since it was read (version {now}, expected {version}). Reload and try again."
                        )));
                    }
                }
                Op::Link(new) => self.validate_endpoints(&new.kind, &new.endpoints)?,
                Op::UpdateEdge(edge) => self.validate_endpoints(&edge.kind, &edge.endpoints)?,
                Op::Unlink(_) => {}
            }
        }

        let mut undo: Vec<Undo> = Vec::new();
        let mut created: Vec<EdgeId> = Vec::new();
        let mut touched: HashSet<NodeRef> = HashSet::new();
        let mut slots: HashMap<NodeRef, HashSet<u64>> = HashMap::new();

        let result: GraphResult<()> = (|| {
            for op in ops {
                match op {
                    Op::Expect { .. } => {}
                    Op::Put { node, payload } => {
                        let version = self.node_version(&node)?;
                        if touched.insert(node) {
                            undo.push(Undo::RestoreNode {
                                node,
                                prev: self.snapshot(&node, version)?,
                            });
                        }
                        self.write_node(&node, payload, version + 1)?;
                    }
                    Op::Delete { node } => {
                        if touched.insert(node) {
                            let version = self.node_version(&node)?;
                            undo.push(Undo::RestoreNode {
                                node,
                                prev: self.snapshot(&node, version)?,
                            });
                        }
                        self.erase_node(&node)?;
                    }
                    Op::Link(new) => {
                        for ep in &new.endpoints {
                            if !slots.contains_key(&ep.node) {
                                let used: HashSet<u64> = self
                                    .edges_at_node(&ep.node, None)?
                                    .into_iter()
                                    .map(|e| crate::ids::split_edge_id(e.id.0).1)
                                    .collect();
                                slots.insert(ep.node, used);
                            }
                        }
                        let counter = self.next_counter.fetch_add(1, Ordering::SeqCst);
                        let slot = (0..SLOT_COUNT)
                            .map(|i| (counter + i) % SLOT_COUNT)
                            .find(|s| new.endpoints.iter().all(|ep| !slots[&ep.node].contains(s)))
                            .ok_or_else(|| {
                                GraphError::Capacity(format!(
                                    "'{}' cannot be linked: a record already has the maximum {} relationships",
                                    new.kind, SLOT_COUNT
                                ))
                            })?;
                        let id = EdgeId(make_edge_id(counter, slot));
                        for ep in &new.endpoints {
                            slots.get_mut(&ep.node).map(|s| s.insert(slot));
                        }
                        let edge = Edge {
                            id,
                            kind: new.kind,
                            endpoints: new.endpoints,
                            attrs: new.attrs,
                        };
                        undo.push(Undo::DeleteEdge(id));
                        self.write_edge(&edge)?;
                        created.push(id);
                    }
                    Op::UpdateEdge(edge) => {
                        let prev = self.fetch_edge(edge.id)?.ok_or_else(|| {
                            GraphError::Invalid(format!("edge {} does not exist", edge.id.0))
                        })?;
                        if prev.endpoints != edge.endpoints || prev.kind != edge.kind {
                            return Err(GraphError::Invalid(
                                "an edge update may change attributes only".into(),
                            ));
                        }
                        undo.push(Undo::RestoreEdge(prev));
                        self.write_edge(&edge)?;
                    }
                    Op::Unlink(id) => {
                        if let Some(prev) = self.fetch_edge(id)? {
                            undo.push(Undo::RestoreEdge(prev));
                            self.erase_edge(id)?;
                        }
                    }
                }
            }
            Ok(())
        })();

        match result {
            Ok(()) => Ok(created),
            Err(e) => {
                self.rollback(undo);
                Err(e)
            }
        }
    }
}
