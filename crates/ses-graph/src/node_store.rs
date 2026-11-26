use infinite_db::infinitedb_core::address::SpaceId;
use infinite_db::infinitedb_core::space::{SpaceConfig, SpaceError};
use infinite_db::{EngineError, InfiniteDb};
use rand::Rng;
use ses_ports::node::{ADDR_DIGITS, ADDR_MAX, spaces};
use ses_ports::{GraphError, GraphResult, NodeRef, SpaceDecl};

use crate::ids::point;
use crate::{GraphDb, storage};

impl GraphDb {
    pub(crate) fn check_declared(&self, space: u16) -> GraphResult<()> {
        if self.declared.read().contains_key(&space) {
            Ok(())
        } else {
            Err(GraphError::UndeclaredSpace(space))
        }
    }

    pub(crate) fn retrying<T>(
        &self,
        mut f: impl FnMut() -> Result<T, EngineError>,
    ) -> GraphResult<T> {
        let mut attempts = 0;
        loop {
            match f() {
                Ok(v) => return Ok(v),
                Err(e) if e.is_retryable() && attempts < 8 => {
                    attempts += 1;
                    self.db.sync_derivation();
                    let wait = e.retry_hint_ms().unwrap_or(50).min(500);
                    std::thread::sleep(std::time::Duration::from_millis(wait));
                }
                Err(e) => return Err(storage(e)),
            }
        }
    }

    pub(crate) fn read_node(&self, node: &NodeRef) -> GraphResult<Option<Vec<u8>>> {
        self.check_declared(node.space)?;
        let p = point(node);
        let records = self
            .db
            .query_bbox(SpaceId(node.space as u64), p.clone(), p, None)
            .map_err(storage)?;
        let latest = records.into_iter().max_by_key(|r| r.revision);
        Ok(match latest {
            Some(r) if !r.tombstone => Some(r.data),
            _ => None,
        })
    }

    pub(crate) fn write_node(&self, node: &NodeRef, payload: Vec<u8>) -> GraphResult<()> {
        self.retrying(|| {
            self.db
                .insert(SpaceId(node.space as u64), point(node), payload.clone())
                .map(|_| ())
        })
    }

    pub(crate) fn erase_node(&self, node: &NodeRef) -> GraphResult<()> {
        self.retrying(|| {
            self.db
                .delete(SpaceId(node.space as u64), point(node))
                .map(|_| ())
        })
    }

    pub(crate) fn declare_spaces(&self, decls: &[SpaceDecl]) -> GraphResult<()> {
        let _guard = self.lock.lock();
        for decl in decls {
            if decl.id == 0 || decl.id > spaces::MAX_SPACE_ID {
                return Err(GraphError::Invalid(format!(
                    "space id {} for '{}' must be between 1 and {}",
                    decl.id,
                    decl.name,
                    spaces::MAX_SPACE_ID
                )));
            }
            {
                let declared = self.declared.read();
                if let Some(existing) = declared.get(&decl.id) {
                    if existing == decl {
                        continue;
                    }
                    return Err(GraphError::Invalid(format!(
                        "space id {} is claimed by both '{}' and '{}'",
                        decl.id, existing.name, decl.name
                    )));
                }
                if let Some(existing) = declared.values().find(|d| d.name == decl.name) {
                    return Err(GraphError::Invalid(format!(
                        "space name '{}' is used by ids {} and {}",
                        decl.name, existing.id, decl.id
                    )));
                }
            }
            let cfg = SpaceConfig::new(SpaceId(decl.id as u64), decl.name, ADDR_DIGITS)
                .with_bits_per_dim(7)
                .with_shard_bits(0)
                .without_error_space();
            register_ignoring_duplicates(&self.db, cfg)?;
            self.declared.write().insert(decl.id, *decl);
        }
        Ok(())
    }

    pub(crate) fn alloc_free_node(&self, space: SpaceDecl) -> GraphResult<NodeRef> {
        self.check_declared(space.id)?;
        let mut rng = rand::thread_rng();
        for _ in 0..16 {
            let addr = rng.r#gen::<u64>() & ADDR_MAX;
            if addr == 0 {
                continue;
            }
            let node = NodeRef::new(space.id, addr);
            if self.read_node(&node)?.is_none() {
                return Ok(node);
            }
        }
        Err(GraphError::Storage(
            "could not allocate a free node address".into(),
        ))
    }

    pub(crate) fn list_space(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, Vec<u8>)>> {
        self.check_declared(space.id)?;
        let records = self
            .db
            .query(SpaceId(space.id as u64), None)
            .map_err(storage)?;
        let mut out: Vec<(NodeRef, Vec<u8>)> = records
            .into_iter()
            .filter(|r| !r.tombstone)
            .filter_map(|r| {
                NodeRef::from_digits(space.id, &r.address.point.coords).map(|n| (n, r.data))
            })
            .collect();
        out.sort_by_key(|(n, _)| *n);
        Ok(out)
    }
}

pub(crate) fn register_ignoring_duplicates(db: &InfiniteDb, cfg: SpaceConfig) -> GraphResult<()> {
    match db.register_space(cfg) {
        Ok(()) => Ok(()),
        Err(EngineError::RegistrySpace(SpaceError::DuplicateId(_)))
        | Err(EngineError::RegistrySpace(SpaceError::DuplicateName(_))) => Ok(()),
        Err(e) => Err(storage(e)),
    }
}
