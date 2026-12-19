//! How SES nodes and relationships are written as infinite-db claims.
//!
//! | SES                  | Claim                                                        |
//! |----------------------|--------------------------------------------------------------|
//! | node `space.id`      | id = `id`, scope = `space`, kind = `ses.<space name>`, payload = suite bytes |
//! | delete node          | tombstone revision of the same id                            |
//! | relationship         | id = edge id, scope = [`LINK_SPACE_ID`], kind = `ses.link.<kind>`, directed |
//! | relationship end     | endpoint: role, node id, tag [`TAG_SPACE`] = the node's space; the first end is the tail, the rest are heads |
//! | relationship attrs   | payload in the small codec below                             |
//!
//! | node tags            | claim tags (`u32 → u64`), keys from `Tag::FIRST_KEY` up      |
//!
//! Node payloads are stored as the suites hand them over: CBOR records
//! (`Op::put_record`), or JSON from suites not yet moved (ADR 0036).

use std::collections::BTreeMap;

use infinite_db::claim::Endpoint as ClaimEnd;
use infinite_db::kind::{Directionality, Polarity, Role};
use infinite_db::tags::{TagId, TagSet};
use infinite_db::{Claim, Kind, NodeId, RevisionId, SpaceId};
use ses_ports::node::spaces::LINK_SPACE_ID;
use ses_ports::{Edge, EdgeId, Endpoint, GraphError, GraphResult, NodeRef};

/// Endpoint tag that carries the SES space of the node at that end, so a
/// relationship can be read back into [`NodeRef`]s without another lookup.
pub(crate) const TAG_SPACE: TagId = TagId(1);

const NODE_KIND_PREFIX: &str = "ses.";
pub(crate) const LINK_KIND_PREFIX: &str = "ses.link.";
/// First byte of a relationship payload. Bump when the layout changes.
const ATTRS_V1: u8 = 1;

pub(crate) fn node_id(node: &NodeRef) -> NodeId {
    NodeId::from_raw(node.id)
}

pub(crate) fn link_scope() -> SpaceId {
    SpaceId(LINK_SPACE_ID as u64)
}

pub(crate) fn node_kind(space_name: &str) -> Kind {
    Kind::new(format!("{NODE_KIND_PREFIX}{space_name}"))
}

pub(crate) fn node_claim(
    node: &NodeRef,
    space_name: &str,
    payload: Vec<u8>,
    tags: &[ses_ports::Tag],
) -> Claim {
    let claim = Claim::new(
        node_id(node),
        RevisionId::ZERO,
        SpaceId(node.space as u64),
        node_kind(space_name),
    )
    .with_payload(payload);
    if tags.is_empty() {
        return claim;
    }
    let mut set = TagSet::new();
    for t in tags {
        set.insert(TagId(t.key), t.value);
    }
    claim.with_tags(set)
}

/// The SES tags on a node claim (graph-reserved keys left out).
pub(crate) fn node_tags(claim: &Claim) -> Vec<ses_ports::Tag> {
    claim
        .tags()
        .iter()
        .filter(|(id, _)| id.0 >= ses_ports::Tag::FIRST_KEY)
        .map(|(id, v)| ses_ports::Tag::number(id.0, v))
        .collect()
}

pub(crate) fn node_tombstone(node: &NodeRef, space_name: &str) -> Claim {
    Claim::new(
        node_id(node),
        RevisionId::ZERO,
        SpaceId(node.space as u64),
        node_kind(space_name),
    )
    .with_tombstone(true)
}

pub(crate) fn link_claim(edge: &Edge) -> Claim {
    let ends = edge
        .endpoints
        .iter()
        .enumerate()
        .map(|(i, ep)| {
            let mut tags = TagSet::new();
            tags.insert(TAG_SPACE, ep.node.space as u64);
            ClaimEnd::new(Role::new(ep.role.clone()), node_id(&ep.node))
                .with_polarity(if i == 0 {
                    Polarity::Tail
                } else {
                    Polarity::Head
                })
                .with_tags(tags)
        })
        .collect();
    Claim::new(
        NodeId::from_raw(edge.id.0),
        RevisionId::ZERO,
        link_scope(),
        Kind::new(format!("{LINK_KIND_PREFIX}{}", edge.kind)),
    )
    .with_directionality(Directionality::Directed)
    .with_endpoints(ends)
    .with_payload(encode_attrs(&edge.attrs))
}

pub(crate) fn link_tombstone(edge: &Edge) -> Claim {
    Claim::new(
        NodeId::from_raw(edge.id.0),
        RevisionId::ZERO,
        link_scope(),
        Kind::new(format!("{LINK_KIND_PREFIX}{}", edge.kind)),
    )
    .with_tombstone(true)
}

/// Read a relationship back. `None` when the claim is not a live link.
pub(crate) fn edge_from_claim(claim: &Claim) -> Option<Edge> {
    if claim.tombstone() || claim.scope() != link_scope() {
        return None;
    }
    let kind = claim.kind().as_str().strip_prefix(LINK_KIND_PREFIX)?;
    let mut endpoints = Vec::with_capacity(claim.endpoints().len());
    for end in claim.endpoints() {
        let space = u16::try_from(end.tags().get(TAG_SPACE)?).ok()?;
        endpoints.push(Endpoint {
            role: end.role().as_str().to_string(),
            node: NodeRef::new(space, end.node().raw()),
        });
    }
    Some(Edge {
        id: EdgeId(claim.id().raw()),
        kind: kind.to_string(),
        endpoints,
        attrs: decode_attrs(claim.payload()).ok()?,
    })
}

/// `[version][count] ([key len][key][value len][value])*`, lengths as LEB128.
/// Smaller than JSON and needs no dependency; attrs are a handful of short
/// strings.
pub(crate) fn encode_attrs(attrs: &BTreeMap<String, String>) -> Vec<u8> {
    if attrs.is_empty() {
        return Vec::new();
    }
    let mut out = vec![ATTRS_V1];
    put_len(&mut out, attrs.len());
    for (k, v) in attrs {
        put_len(&mut out, k.len());
        out.extend_from_slice(k.as_bytes());
        put_len(&mut out, v.len());
        out.extend_from_slice(v.as_bytes());
    }
    out
}

pub(crate) fn decode_attrs(bytes: &[u8]) -> GraphResult<BTreeMap<String, String>> {
    let mut attrs = BTreeMap::new();
    if bytes.is_empty() {
        return Ok(attrs);
    }
    let bad = || GraphError::Codec("relationship attributes are malformed".into());
    if bytes[0] != ATTRS_V1 {
        return Err(GraphError::Codec(format!(
            "relationship attributes have unknown layout {}",
            bytes[0]
        )));
    }
    let mut at = 1;
    let count = get_len(bytes, &mut at).ok_or_else(bad)?;
    for _ in 0..count {
        let k = get_str(bytes, &mut at).ok_or_else(bad)?;
        let v = get_str(bytes, &mut at).ok_or_else(bad)?;
        attrs.insert(k, v);
    }
    Ok(attrs)
}

fn put_len(out: &mut Vec<u8>, mut n: usize) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn get_len(bytes: &[u8], at: &mut usize) -> Option<usize> {
    let mut n = 0usize;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*at)?;
        *at += 1;
        n |= ((byte & 0x7f) as usize) << shift;
        if byte & 0x80 == 0 {
            return Some(n);
        }
    }
    None
}

fn get_str(bytes: &[u8], at: &mut usize) -> Option<String> {
    let len = get_len(bytes, at)?;
    let end = at.checked_add(len)?;
    let s = std::str::from_utf8(bytes.get(*at..end)?).ok()?.to_string();
    *at = end;
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attrs_round_trip_and_stay_small() {
        let mut a = BTreeMap::new();
        a.insert("manager".to_string(), "true".to_string());
        a.insert("rate_class".to_string(), "Engineer III".to_string());
        let bytes = encode_attrs(&a);
        assert_eq!(decode_attrs(&bytes).unwrap(), a);
        let json = serde_json::to_vec(&a).unwrap();
        assert!(
            bytes.len() < json.len(),
            "{} vs {}",
            bytes.len(),
            json.len()
        );
        assert!(encode_attrs(&BTreeMap::new()).is_empty());
        assert!(decode_attrs(&[9, 0]).is_err());
        assert!(decode_attrs(&[ATTRS_V1, 1, 5, b'a']).is_err());
    }

    #[test]
    fn a_link_claim_reads_back_as_the_same_edge() {
        let mut attrs = BTreeMap::new();
        attrs.insert("n".to_string(), "1".to_string());
        let edge = Edge {
            id: EdgeId(u128::MAX - 7),
            kind: "project.member".into(),
            endpoints: vec![
                Endpoint::new("person", NodeRef::new(1, 5)),
                Endpoint::new("project", NodeRef::new(4, u128::MAX)),
            ],
            attrs,
        };
        let claim = link_claim(&edge);
        assert_eq!(claim.endpoints()[0].polarity(), Polarity::Tail);
        assert_eq!(claim.endpoints()[1].polarity(), Polarity::Head);
        assert_eq!(edge_from_claim(&claim), Some(edge.clone()));
        assert_eq!(edge_from_claim(&link_tombstone(&edge)), None);
    }
}
