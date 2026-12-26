//! What the ledger says the file store holds, for the server's `files`,
//! `backup` and `restore` commands (ADR 0198).

use std::collections::HashSet;

use ses_ports::blobs::BlobHash;
use ses_ports::{Graph, GraphExt, NodeRef, SesError, SesResult, cbor, spaces};

use super::store::{self, BlobNode, DocNode, EditionNode, OfferNode};

/// One file the ledger names.
pub struct StoredFile {
    pub hash: BlobHash,
    pub size: u64,
    /// Its bytes are still in the ledger, not in the store.
    pub in_ledger: bool,
    /// What a person calls it.
    pub title: String,
}

/// Every file the ledger names, once. Reads one record at a time: an old one
/// holds a whole file.
pub fn stored_files(graph: &dyn Graph) -> SesResult<Vec<StoredFile>> {
    // A document names its first edition itself, so a ledger from before
    // editions is read whole too.
    let mut named = Vec::new();
    for (_, doc) in graph.list_records::<DocNode>(spaces::LIBRARY_DOC)? {
        named.push((doc.sha256, doc.byte_len, doc.title));
    }
    for (_, edition) in graph.list_records::<EditionNode>(spaces::LIBRARY_EDITION)? {
        named.extend(edition.set.into_iter().flatten().map(|part| (part.sha256, part.byte_len, part.path)));
        named.push((edition.sha256, edition.byte_len, edition.filename));
    }
    for (_, offer) in graph.list_records::<OfferNode>(spaces::LIBRARY_OFFER)? {
        named.extend(offer.set.into_iter().flatten().map(|part| (part.sha256, part.byte_len, part.path)));
        named.push((offer.sha256, offer.byte_len, offer.title));
    }
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    for (sha256, size, title) in named {
        let hash: BlobHash = sha256.parse()?;
        if seen.insert(hash) {
            let in_ledger = graph.get_record::<BlobNode>(&store::blob_id(&sha256))?.is_some_and(|blob| blob.bytes.is_some());
            out.push(StoredFile { hash, size, in_ledger, title });
        }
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
