//! What SES keeps in memory beside the ledger: which nodes are live in each
//! space, the tag index for [`ses_ports::Graph::find_tag`] (read from claim
//! tags, never from payloads), and the legacy JSON field indexes for
//! [`ses_ports::Graph::find`], which go with the JSON records (ADR 0036).
//!
//! infinite-db 0.5 has no "live ids of a scope" read and treats payloads as
//! opaque, so these two answers are SES's own. Both are rebuilt from the
//! ledger at open (one bootstrap read) and kept current by `apply`. A field
//! index is built the first time someone asks `find` for that field, so only
//! fields that are actually searched cost memory.
//!
//! See `docs/infinite-db/feedback.md` (F-3, F-6) for the engine/reader
//! changes that would let this module shrink.

use std::collections::{BTreeSet, HashMap};

use infinite_db::Claim;
use serde_json::Value;
use ses_ports::{NodeRef, Tag};
use ses_ports::node::spaces::RESERVED_SPACE_MIN;

#[derive(Default)]
pub(crate) struct Catalog {
    live: HashMap<u16, BTreeSet<NodeRef>>,
    fields: HashMap<(u16, String), FieldIndex>,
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

#[derive(Default)]
pub(crate) struct FieldIndex {
    by_value: HashMap<String, BTreeSet<NodeRef>>,
    by_node: HashMap<NodeRef, String>,
}

impl FieldIndex {
    fn set(&mut self, node: NodeRef, value: Option<String>) {
        if let Some(old) = self.by_node.remove(&node)
            && let Some(set) = self.by_value.get_mut(&old)
        {
            set.remove(&node);
            if set.is_empty() {
                self.by_value.remove(&old);
            }
        }
        if let Some(value) = value {
            self.by_value.entry(value.clone()).or_default().insert(node);
            self.by_node.insert(node, value);
        }
    }

    pub(crate) fn lookup(&self, value: &str) -> Vec<NodeRef> {
        self.by_value
            .get(value)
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

    pub(crate) fn field(&self, space: u16, field: &str) -> Option<&FieldIndex> {
        self.fields.get(&(space, field.to_string()))
    }

    pub(crate) fn add_field(
        &mut self,
        space: u16,
        field: &str,
        rows: Vec<(NodeRef, Option<String>)>,
    ) {
        let mut index = FieldIndex::default();
        for (node, value) in rows {
            index.set(node, value);
        }
        self.fields.insert((space, field.to_string()), index);
    }

    pub(crate) fn put(&mut self, node: NodeRef, payload: &[u8], tags: &[Tag]) {
        self.live.entry(node.space).or_default().insert(node);
        self.tags.set(node, tags);
        let parsed = parse(payload);
        for ((space, field), index) in self.fields.iter_mut() {
            if *space == node.space {
                index.set(node, parsed.as_ref().and_then(|v| field_value(v, field)));
            }
        }
    }

    pub(crate) fn delete(&mut self, node: NodeRef) {
        if let Some(set) = self.live.get_mut(&node.space) {
            set.remove(&node);
        }
        self.tags.set(node, &[]);
        for ((space, _), index) in self.fields.iter_mut() {
            if *space == node.space {
                index.set(node, None);
            }
        }
    }
}

pub(crate) fn parse(payload: &[u8]) -> Option<Value> {
    serde_json::from_slice(payload).ok()
}

/// The text a field is found by: a top-level scalar, or one nested object
/// level under a dotted name (`site.city`). Arrays and nulls are not
/// indexed. Numbers and booleans are found by their JSON text, so
/// `find(.., "minutes", "60")` matches both `60` and `"60"`.
pub(crate) fn field_value(value: &Value, field: &str) -> Option<String> {
    let Value::Object(map) = value else {
        return None;
    };
    let found = match map.get(field) {
        Some(v) => v,
        None => {
            let (outer, inner) = field.split_once('.')?;
            match map.get(outer)? {
                Value::Object(nested) => nested.get(inner)?,
                _ => return None,
            }
        }
    };
    match found {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_values_cover_scalars_and_one_nested_level() {
        let v: Value = serde_json::json!({
            "code": "WCS101", "n": 60, "ok": true, "none": null,
            "site": { "city": "Logan", "deep": { "x": 1 } }, "list": [1, 2]
        });
        assert_eq!(field_value(&v, "code").as_deref(), Some("WCS101"));
        assert_eq!(field_value(&v, "n").as_deref(), Some("60"));
        assert_eq!(field_value(&v, "ok").as_deref(), Some("true"));
        assert_eq!(field_value(&v, "site.city").as_deref(), Some("Logan"));
        assert_eq!(field_value(&v, "none"), None);
        assert_eq!(field_value(&v, "site.deep"), None);
        assert_eq!(field_value(&v, "list"), None);
    }
}
