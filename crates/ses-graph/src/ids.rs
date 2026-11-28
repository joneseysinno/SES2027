use std::collections::BTreeMap;

use ses_ports::NodeRef;

/// Pack a monotonically increasing counter and a 14-bit slot into an edge id.
///
/// Kept so edge ids stay stable across engines and tests. The slot bit is no
/// longer required by the storage index.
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

pub(crate) fn node_id(node: &NodeRef) -> String {
    node.to_string()
}

pub(crate) fn parse_node_id(id: &str) -> Option<NodeRef> {
    id.parse().ok()
}

pub(crate) fn edge_key(id: u64) -> String {
    format!("e:{id:016x}")
}

pub(crate) fn parse_edge_key(id: &str) -> Option<u64> {
    id.strip_prefix("e:")
        .and_then(|hex| u64::from_str_radix(hex, 16).ok())
}

/// Attributes helper for tests and callers building edges by hand.
pub fn attrs<const N: usize>(pairs: [(&str, &str); N]) -> BTreeMap<String, String> {
    pairs
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}
