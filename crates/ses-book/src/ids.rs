//! Content-addressed ids for the textbook: a book, topic or source is
//! named by its key on every install, so a mark made on one machine names
//! the same topic on another. FNV-1a 128 (no dependency, stable).

use ses_ports::{Edge, EdgeId, NewEdge, NodeRef};

use crate::BOOK_ITEM;

const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

pub(crate) fn fnv(parts: &[&[u8]]) -> u128 {
    let mut h = OFFSET;
    for part in parts {
        for b in *part {
            h ^= *b as u128;
            h = h.wrapping_mul(PRIME);
        }
        h ^= 0xff;
        h = h.wrapping_mul(PRIME);
    }
    h.max(1)
}

/// A 64-bit hash of text (the stamp, and the text a mark was made on).
pub fn hash64(parts: &[&str]) -> u64 {
    let bytes: Vec<&[u8]> = parts.iter().map(|s| s.as_bytes()).collect();
    let h = fnv(&bytes);
    (h as u64) ^ ((h >> 64) as u64)
}

fn node(key: &str) -> NodeRef {
    NodeRef::new(BOOK_ITEM.id, fnv(&[b"ses.book.node/v1", key.as_bytes()]))
}

/// The book of method `method` (`wood.beam`).
pub fn book(method: &str) -> NodeRef {
    node(&format!("b:{method}"))
}

/// Topic `key` (`statics`) of the book of `method`.
pub fn topic(method: &str, key: &str) -> NodeRef {
    node(&format!("t:{method}/{key}"))
}

/// A textbook (`breyer7`).
pub fn source(key: &str) -> NodeRef {
    node(&format!("s:{key}"))
}

/// The release stamp.
pub fn stamp() -> NodeRef {
    node("stamp")
}

/// An edge with an id from its kind, ends and the attributes in `identity`.
pub fn edge(new: NewEdge, identity: &[&str]) -> Edge {
    let mut parts: Vec<Vec<u8>> = vec![b"ses.book.edge/v1".to_vec(), new.kind.as_bytes().to_vec()];
    for e in &new.endpoints {
        parts.push(e.role.as_bytes().to_vec());
        parts.push(e.node.space.to_le_bytes().to_vec());
        parts.push(e.node.id.to_le_bytes().to_vec());
    }
    for k in identity {
        parts.push(k.as_bytes().to_vec());
        parts.push(new.attrs.get(*k).map(|v| v.as_bytes().to_vec()).unwrap_or_default());
    }
    let refs: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
    Edge { id: EdgeId(fnv(&refs)), kind: new.kind, endpoints: new.endpoints, attrs: new.attrs }
}
