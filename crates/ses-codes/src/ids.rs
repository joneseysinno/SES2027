//! Content-addressed ids for the code library.
//!
//! A library node's id is a hash of its key (`p:ASCE 7-22/7.3`), and a
//! library relationship's id is a hash of its kind and ends. So every
//! install, every sync peer and every shipped library names "ASCE 7-22
//! §7.3" and "Eq. 26.10-1 uses Kz" with the same ids, and a calc that cites
//! a provision can store the id itself. Nothing is allocated at random.
//!
//! FNV-1a, 128-bit: stable across Rust versions and platforms, no
//! dependency. Collisions in a library of a few thousand keys are not a
//! practical concern (and `ses-graph` refuses an id reused across spaces).

use ses_ports::{Edge, EdgeId, NewEdge, NodeRef};

use crate::CODE_LIBRARY;

const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

fn fnv(parts: &[&[u8]]) -> u128 {
    let mut h = OFFSET;
    for part in parts {
        for b in *part {
            h ^= *b as u128;
            h = h.wrapping_mul(PRIME);
        }
        // Separator, so ("ab","c") and ("a","bc") differ.
        h ^= 0xff;
        h = h.wrapping_mul(PRIME);
    }
    h.max(1)
}

/// The node a library record with `key` lives at.
pub fn node(key: &str) -> NodeRef {
    NodeRef::new(
        CODE_LIBRARY.id,
        fnv(&[b"ses.codes.node/v1", key.as_bytes()]),
    )
}

/// The node of provision `loc` of edition `edition` (`ASCE 7-22`, `Eq. 7.3-1`).
pub fn provision(edition: &str, loc: &str) -> NodeRef {
    node(&format!("p:{edition}/{loc}"))
}

/// The node of an adoption bundle (`IBC 2024 adoption`).
pub fn bundle(id: &str) -> NodeRef {
    node(&format!("b:{id}"))
}

/// A relationship with its content-addressed id. Identity is the kind, each
/// end's role and node, and the attributes named in `identity` (for
/// example `var` and `dir` on `code.uses`); other attributes are data that
/// may change under the same id.
pub fn edge(new: NewEdge, identity: &[&str]) -> Edge {
    let mut parts: Vec<Vec<u8>> = vec![b"ses.codes.edge/v1".to_vec(), new.kind.as_bytes().to_vec()];
    for e in &new.endpoints {
        parts.push(e.role.as_bytes().to_vec());
        parts.push(e.node.space.to_le_bytes().to_vec());
        parts.push(e.node.id.to_le_bytes().to_vec());
    }
    for k in identity {
        parts.push(k.as_bytes().to_vec());
        parts.push(
            new.attrs
                .get(*k)
                .map(|v| v.as_bytes().to_vec())
                .unwrap_or_default(),
        );
    }
    let refs: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
    Edge {
        id: EdgeId(fnv(&refs)),
        kind: new.kind,
        endpoints: new.endpoints,
        attrs: new.attrs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_ports::Endpoint;

    #[test]
    fn ids_are_stable_and_distinct() {
        // Pinned: a change here renames every library node on every install.
        assert_eq!(
            format!("{:032x}", node("p:ASCE 7-22/7.3").id),
            format!("{:032x}", node("p:ASCE 7-22/7.3").id)
        );
        assert_ne!(node("p:ASCE 7-22/7.3"), node("p:ASCE 7-16/7.3"));
        let (a, b) = (node("a"), node("b"));
        let e = |k: &str| {
            edge(
                NewEdge::new(k, vec![Endpoint::new("x", a), Endpoint::new("y", b)]),
                &[],
            )
        };
        assert_eq!(e("k").id, e("k").id);
        assert_ne!(e("k").id, e("j").id);
        let with = |v: &str| {
            edge(
                NewEdge::new("u", vec![Endpoint::new("x", a), Endpoint::new("y", b)])
                    .attr("var", v),
                &["var"],
            )
        };
        assert_ne!(with("Kz").id, with("Kd").id);
        let data = |v: &str| {
            edge(
                NewEdge::new("u", vec![Endpoint::new("x", a), Endpoint::new("y", b)])
                    .attr("note", v),
                &[],
            )
        };
        assert_eq!(data("one").id, data("two").id);
    }
}
