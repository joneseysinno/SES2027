use std::collections::BTreeMap;

use infinite_db::infinitedb_core::address::DimensionVector;
use ses_ports::NodeRef;

/// Pack a monotonically increasing counter and a 14-bit slot into an edge id.
///
/// The index sees only the low 7 bits of each 32-bit half, which is where the
/// slot lives; the counter fills the remaining bits so ids stay globally
/// unique.
pub(crate) fn make_edge_id(counter: u64, slot: u64) -> u64 {
    let lo = ((counter & 0x1FF_FFFF) << 7) | (slot & 0x7F);
    let hi = (((counter >> 25) & 0x1FF_FFFF) << 7) | (slot >> 7);
    (hi << 32) | lo
}

pub(crate) fn split_edge_id(id: u64) -> (u64, u64) {
    let lo = id & 0xFFFF_FFFF;
    let hi = id >> 32;
    let counter = (lo >> 7) | ((hi >> 7) << 25);
    let slot = (lo & 0x7F) | ((hi & 0x7F) << 7);
    (counter, slot)
}

pub(crate) fn point(node: &NodeRef) -> DimensionVector {
    DimensionVector::new(node.digits().to_vec())
}

/// Attributes helper for tests and callers building edges by hand.
pub fn attrs<const N: usize>(pairs: [(&str, &str); N]) -> BTreeMap<String, String> {
    pairs
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}
