//! What was read out of a stored file: its pages, its words, a small picture
//! (ADR 0223). A reading can always be made again from the file, so it is
//! kept beside the ledger and never in it.

use minicbor::{Decode, Encode};

use crate::SesResult;
use crate::blobs::BlobHash;

#[derive(Debug, Clone, Default, PartialEq, Encode, Decode)]
pub struct Reading {
    /// Pages of a PDF. 0 for a file that has none.
    #[n(0)]
    pub pages: u32,
    /// Width and height of a photo, pixels.
    #[n(1)]
    pub pixels: Option<[u32; 2]>,
    /// The words, page by page: a page of a PDF, a sheet of a workbook, a
    /// slide. A file without pages is one.
    #[n(2)]
    pub words: Vec<PageWords>,
    /// Why it was not read to the end, for a person. Blank when it was.
    #[n(3)]
    pub problem: String,
}

#[derive(Debug, Clone, Default, PartialEq, Encode, Decode)]
pub struct PageWords {
    /// What the page calls itself, such as a sheet's name. Mostly blank.
    #[n(0)]
    pub name: String,
    #[n(1)]
    pub words: String,
}

/// Gives `len` bytes of a file from an offset, fewer at the end.
pub type Bytes<'a> = dyn FnMut(u64, u64) -> SesResult<Vec<u8>> + Send + 'a;

/// Reads files of the types it knows. A file may be broken or made to do
/// harm: that is a `problem` of the reading. An error is ours, such as a
/// file the store cannot give, and is worth another try.
pub trait FileReader: Send + Sync {
    /// Goes up when files should be read again.
    fn version(&self) -> u32;
    fn reads(&self, media: &str) -> bool;
    /// The reading, and a small PNG or JPEG of the file. Empty: no picture.
    fn read(&self, media: &str, size: u64, bytes: &mut Bytes<'_>) -> SesResult<(Reading, Vec<u8>)>;
}

/// Keeps what was made from a stored file. All of it may be deleted.
pub trait DerivedStore: Send + Sync {
    /// `what` names the thing made, with the version of what made it.
    fn get(&self, file: &BlobHash, what: &str) -> SesResult<Option<Vec<u8>>>;
    fn put(&self, file: &BlobHash, what: &str, bytes: &[u8]) -> SesResult<()>;
}
