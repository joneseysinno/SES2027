//! What SES keeps in memory beside the ledger: which nodes are live in each
//! space, and the tag index for [`ses_ports::Graph::find_tag`] (read from
//! claim tags, never from payloads; ADR 0036 removed the JSON field index).
//!
//! infinite-db 0.5 has no "live ids of a scope" read, so these answers are
//! SES's own. Both are rebuilt from the ledger at open (one bootstrap read)
//! and kept current by `apply`.
//!
//! See `docs/infinite-db/feedback.md` (F-3, F-6) for the engine/reader
//! changes that would let this module shrink.

use std::collections::{BTreeSet, HashMap};

use infinite_db::Claim;
use ses_ports::{NodeRef, Tag};
use ses_ports::node::spaces::RESERVED_SPACE_MIN;

#[derive(Default)]
pub(crate) struct Catalog {
    live: HashMap<u16, BTreeSet<NodeRef>>,
    tags: TagIndex,
}

/// Live nodes by (space, tag key, tag value), from the claims' own tags.
#[derive(Default)]
pub(crate) struct TagIndex {
    by_tag: HashMap<(u16, Tag), BTreeSet<NodeRef>>,
    by_node: HashMap<NodeRef, Vec<Tag>>,
}

impl TagIndex {
    fn set(&mut self, node: NodeRef, tags: &[Tag]) {
        if let Some(old) = self.by_node.remove(&node) {
            for t in old {
                if let Some(set) = self.by_tag.get_mut(&(node.space, t)) {
                    set.remove(&node);
                    if set.is_empty() {
                        self.by_tag.remove(&(node.space, t));
                    }
                }
            }
        }
        if !tags.is_empty() {
            for t in tags {
                self.by_tag.entry((node.space, *t)).or_default().insert(node);
            }
            self.by_node.insert(node, tags.to_vec());
        }
    }

    fn lookup(&self, space: u16, tag: Tag) -> Vec<NodeRef> {
        self.by_tag
            .get(&(space, tag))
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default()
    }
}

impl Catalog {
    /// Live nodes from every claim the ledger holds (any order).
    pub(crate) fn from_claims(claims: &[Claim]) -> Self {
        // Latest revision per id decides whether the node is live.
        let mut latest: HashMap<u128, &Claim> = HashMap::new();
        for claim in claims {
            let Ok(space) = u16::try_from(claim.scope().0) else {
                continue;
            };
            if space == 0 || space >= RESERVED_SPACE_MIN {
                continue;
            }
            latest
                .entry(claim.id().raw())
                .and_modify(|cur| {
                    if claim.revision() > cur.revision() {
                        *cur = claim;
                    }
                })
                .or_insert(claim);
        }
        let mut catalog = Catalog::default();
        for (id, claim) in latest {
            if !claim.tombstone() {
                let space = claim.scope().0 as u16;
                let node = NodeRef::new(space, id);
                catalog.live.entry(space).or_default().insert(node);
                catalog.tags.set(node, &crate::claims::node_tags(claim));
            }
        }
        catalog
    }

    pub(crate) fn live(&self, space: u16) -> Vec<NodeRef> {
        self.live
            .get(&space)
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default()
    }

    pub(crate) fn tagged(&self, space: u16, tag: Tag) -> Vec<NodeRef> {
        self.tags.lookup(space, tag)
    }

    pub(crate) fn put(&mut self, node: NodeRef, tags: &[Tag]) {
        self.live.entry(node.space).or_default().insert(node);
        self.tags.set(node, tags);
    }

    pub(crate) fn delete(&mut self, node: NodeRef) {
        if let Some(set) = self.live.get_mut(&node.space) {
            set.remove(&node);
        }
        self.tags.set(node, &[]);
    }
}
