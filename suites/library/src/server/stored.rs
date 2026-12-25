//! What the ledger says the file store holds, for the server's `files`,
//! `backup` and `restore` commands (ADR 0198).

use ses_ports::blobs::BlobHash;
use ses_ports::{Graph, GraphExt, NodeRef, SesError, SesResult, cbor, spaces};

use super::store::{BlobNode, DocNode};
use crate::kinds;

/// One file the ledger names.
pub struct StoredFile {
    pub hash: BlobHash,
    pub size: u64,
    /// Its bytes are still in the ledger, not in the store.
    pub in_ledger: bool,
    /// What a person calls it.
    pub title: String,
}

/// Every file the ledger names. Reads one record at a time: an old one
/// holds a whole file.
pub fn stored_files(graph: &dyn Graph) -> SesResult<Vec<StoredFile>> {
    let mut out = Vec::new();
    for (id, doc) in graph.list_records::<DocNode>(spaces::LIBRARY_DOC)? {
        let Some(blob) = graph.follow(&id, kinds::STORES, "blob")? else {
            continue;
        };
        let in_ledger = graph.get_record::<BlobNode>(&blob)?.is_some_and(|blob| blob.bytes.is_some());
        out.push(StoredFile { hash: doc.sha256.parse()?, size: doc.byte_len, in_ledger, title: doc.title });
    }
    Ok(out)
}

/// A record that held its file, taken apart.
pub struct TakenOut {
    pub hash: BlobHash,
    pub bytes: Vec<u8>,
    /// The record without the bytes.
    pub payload: Vec<u8>,
}

/// Take the bytes out of a stored record. `None` for any other record, and
/// for one that holds no bytes.
pub fn take_out(node: &NodeRef, payload: &[u8]) -> SesResult<Option<TakenOut>> {
    if node.space != spaces::LIBRARY_BLOB.id {
        return Ok(None);
    }
    let bad = |e: String| SesError::Internal(format!("the record {node} of a file cannot be read: {e}"));
    let mut record: BlobNode = cbor::decode(payload).map_err(|e| bad(e.to_string()))?;
    let Some(bytes) = record.bytes.take() else {
        return Ok(None);
    };
    record.size = Some(bytes.len() as u64);
    Ok(Some(TakenOut {
        hash: record.sha256.parse()?,
        payload: cbor::encode(&record).map_err(|e| bad(e.to_string()))?,
        bytes,
    }))
}
