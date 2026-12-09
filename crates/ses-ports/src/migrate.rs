//! One-time conversion of records stored as JSON into graph-native records
//! (ADR 0036). Suites own their old record shapes, so each suite declares a
//! [`Converter`] per space it moved; `ses-graph`'s copy-and-convert replays
//! the whole ledger through them into a fresh ledger.

use crate::graph::{EdgeId, NewEdge, Tag};
use crate::node::{NodeRef, SpaceDecl};

/// One stored revision converted: the new payload, its tags, and the
/// relationships that replace references the old record held as fields.
pub struct Converted {
    pub payload: Vec<u8>,
    pub tags: Vec<Tag>,
    /// Written once per node (same id every revision). When a later revision
    /// points elsewhere, the earlier relationship of that kind is removed.
    pub links: Vec<NewEdge>,
}

impl Converted {
    pub fn with_link(mut self, edge: NewEdge) -> Self {
        self.links.push(edge);
        self
    }
}

/// The id a converted relationship gets: a content address of its kind and
/// endpoints, so replaying several revisions never makes duplicates.
pub fn link_id(edge: &NewEdge) -> EdgeId {
    let mut text = edge.kind.clone();
    for e in &edge.endpoints {
        text.push('|');
        text.push_str(&e.role);
        text.push('=');
        text.push_str(&e.node.to_string());
    }
    let a = fnv(0xcbf2_9ce4_8422_2325, text.as_bytes());
    let b = fnv(0x6c62_272e_07bb_0142, text.as_bytes());
    // Never 0 (reserved).
    EdgeId((((a as u128) << 64) | b as u128).max(1))
}

fn fnv(seed: u64, bytes: &[u8]) -> u64 {
    let mut h = seed;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// How one space's JSON revisions become records.
#[derive(Clone, Copy)]
pub struct Converter {
    pub space: SpaceDecl,
    /// Called for every revision whose payload is not CBOR yet. Must check
    /// its own work (decode the result and compare with the input) and
    /// answer `Err` rather than lose anything: an error stops the migration
    /// and leaves the old ledger in use.
    pub convert: fn(NodeRef, &[u8]) -> Result<Converted, String>,
}

impl Converter {
    /// Converter for a space whose old JSON shape `J` maps onto record `R`.
    /// `back` turns the new record into the old shape again; the migration
    /// is refused unless `back(to(json))` serializes to the same JSON value
    /// as the stored one, so nothing the old record held can be dropped
    /// silently.
    pub fn check<J, R>(bytes: &[u8], to: impl Fn(J) -> R, back: impl Fn(&R) -> J) -> Result<Converted, String>
    where
        J: serde::de::DeserializeOwned + serde::Serialize,
        R: crate::graph::Record,
    {
        let stored: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|e| format!("not JSON: {e}"))?;
        let old: J = serde_json::from_value(stored.clone()).map_err(|e| e.to_string())?;
        // Compare in the old shape's own normal form (defaults filled in).
        let normal = serde_json::to_value(&old).map_err(|e| e.to_string())?;
        let rec = to(old);
        let payload = crate::cbor::encode(&rec).map_err(|e| e.to_string())?;
        let decoded: R = crate::cbor::decode(&payload).map_err(|e| e.to_string())?;
        let again = serde_json::to_value(back(&decoded)).map_err(|e| e.to_string())?;
        if again != normal {
            return Err(format!(
                "conversion would change the record\n  stored:    {normal}\n  converted: {again}"
            ));
        }
        Ok(Converted {
            tags: decoded.tags(),
            payload,
            links: Vec::new(),
        })
    }
}
