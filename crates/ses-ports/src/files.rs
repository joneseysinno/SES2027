//! How a suite keeps a file it was handed in the project's files, without
//! naming the library suite's types.
//!
//! The library suite keeps every outside document once (by its bytes) and
//! files it onto projects with tags (ADR 0053). A suite that takes in a
//! file for its own work, such as a drawing set read into finds, hands the
//! bytes over through this port so the file shows in the project's files
//! too, and asks for them back when it reads the set again.

use crate::error::{SesError, SesResult};
use crate::node::NodeRef;
use crate::roles::Principal;

/// A file kept on a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeptFile {
    /// The document (the bytes, kept once).
    pub doc: NodeRef,
    /// The project's filing of it.
    pub filing: NodeRef,
}

pub trait ProjectFiles: Send + Sync {
    /// Keep `bytes` as `filename` on `project`, with `tags` on both the
    /// document and the project's filing. The same bytes kept twice are
    /// one document.
    fn keep(&self, p: &Principal, project: NodeRef, filename: &str, media: &str, tags: &[String], bytes: Vec<u8>) -> SesResult<KeptFile>;

    /// The bytes of a document kept on `project`.
    fn bytes(&self, p: &Principal, project: NodeRef, doc: NodeRef) -> SesResult<Vec<u8>>;
}

/// No file store (tests, or a server without the library suite).
pub struct NoFiles;

impl ProjectFiles for NoFiles {
    fn keep(&self, _: &Principal, _: NodeRef, _: &str, _: &str, _: &[String], _: Vec<u8>) -> SesResult<KeptFile> {
        Err(SesError::NotFound("There is no file library on this server.".into()))
    }
    fn bytes(&self, _: &Principal, _: NodeRef, _: NodeRef) -> SesResult<Vec<u8>> {
        Err(SesError::NotFound("There is no file library on this server.".into()))
    }
}
