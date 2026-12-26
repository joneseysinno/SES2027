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
    /// The document.
    pub doc: NodeRef,
    /// The edition of it that is these bytes. Read the file by this: the
    /// document may get other editions later (ADR 0203).
    pub edition: NodeRef,
    /// The project's filing of it.
    pub filing: NodeRef,
}

pub trait ProjectFiles: Send + Sync {
    /// Keep `bytes` as `filename` on `project`, with `tags` on both the
    /// document and the project's filing. The same bytes kept twice are
    /// one document. Its type is read from the bytes.
    fn keep(&self, p: &Principal, project: NodeRef, filename: &str, tags: &[String], bytes: Vec<u8>) -> SesResult<KeptFile>;

    /// The bytes of a file kept on `project`. `file` is an edition here and
    /// below. A document is read as its first edition, which is the only one
    /// it had when callers still remembered documents.
    fn bytes(&self, p: &Principal, project: NodeRef, file: NodeRef) -> SesResult<Vec<u8>>;

    /// The name, type and size of a file kept on `project`.
    fn about(&self, p: &Principal, project: NodeRef, file: NodeRef) -> SesResult<FileAbout>;

    /// `len` bytes from `offset`, fewer at the end: for a reader that opens
    /// one page of a large file.
    fn part(&self, p: &Principal, project: NodeRef, file: NodeRef, offset: u64, len: u64) -> SesResult<Vec<u8>>;
}

/// What a reader needs to know before it asks for parts of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileAbout {
    pub filename: String,
    pub media: String,
    pub size: u64,
    /// SHA-256 in hex. The bytes under one hash never change, so anything
    /// worked out from them can be kept by it.
    pub sha256: String,
}

/// No file store (tests, or a server without the library suite).
pub struct NoFiles;

impl ProjectFiles for NoFiles {
    fn keep(&self, _: &Principal, _: NodeRef, _: &str, _: &[String], _: Vec<u8>) -> SesResult<KeptFile> {
        Err(SesError::NotFound("There is no file library on this server.".into()))
    }
    fn bytes(&self, _: &Principal, _: NodeRef, _: NodeRef) -> SesResult<Vec<u8>> {
        Err(SesError::NotFound("There is no file library on this server.".into()))
    }
    fn about(&self, _: &Principal, _: NodeRef, _: NodeRef) -> SesResult<FileAbout> {
        Err(SesError::NotFound("There is no file library on this server.".into()))
    }
    fn part(&self, _: &Principal, _: NodeRef, _: NodeRef, _: u64, _: u64) -> SesResult<Vec<u8>> {
        Err(SesError::NotFound("There is no file library on this server.".into()))
    }
}
