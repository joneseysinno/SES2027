//! Wire shapes. JSON on the HTTP boundary only; the graph stores CBOR.

use serde::{Deserialize, Serialize};
use ses_ports::{CatalogProduct, NodeRef};

/// A document in the library, without its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocDto {
    pub id: NodeRef,
    pub version: u64,
    pub title: String,
    pub filename: String,
    pub media: String,
    pub byte_len: u64,
    pub sha256: String,
    /// Any project may file this document.
    pub shared: bool,
    pub tags: Vec<String>,
    /// The caller may rename it, retag it, and edit its products.
    pub can_edit: bool,
}

/// The pages of a PDF, and how to ask for them in tiles (ADR 0195).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetsDto {
    /// Width and height of each page in points (1/72 in), as shown.
    pub pages: Vec<[f64; 2]>,
    /// A tile's side, pixels.
    pub tile: u32,
    /// Dots per inch of paper at each zoom level.
    pub dpi: Vec<f64>,
}

/// One document as a project has it filed, plus the project's own tags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFile {
    pub filing: NodeRef,
    pub version: u64,
    pub tags: Vec<String>,
    pub note: String,
    pub doc: DocDto,
}

/// A project's files, and whether the caller may change the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileList {
    pub can_work: bool,
    pub files: Vec<ProjectFile>,
}

/// The filing's own fields, as the form edits them. Tags are comma-separated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilingDraft {
    pub tags: String,
    pub note: String,
}

/// The document's own fields, as the form edits them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocDraft {
    pub title: String,
    pub tags: String,
    pub shared: bool,
}

/// File an existing library document onto a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileOn {
    pub doc: NodeRef,
    pub tags: String,
    pub note: String,
}

/// What the upload form sends besides the bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadMeta {
    pub filename: String,
    pub title: String,
    pub media: String,
    pub shared: bool,
    /// Library tags, comma-separated.
    pub tags: String,
    /// Tags on this project's filing, comma-separated.
    pub file_tags: String,
    pub note: String,
}

/// Say how large a file will be, to send it in pieces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferStart {
    pub size: u64,
}

/// A file on its way in. The next piece starts at `held`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferDto {
    pub id: String,
    pub size: u64,
    pub held: u64,
}

/// One number typed for a product.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuantityInput {
    pub name: String,
    pub amount: String,
    pub unit: String,
}

/// A product to record against a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductBody {
    pub designation: String,
    pub page: String,
    pub kind: String,
    pub quantities: Vec<QuantityInput>,
}

/// A thing sized from a catalog product, with enough to open the source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizingDto {
    pub version: u64,
    pub product: CatalogProduct,
    pub title: String,
    pub filename: String,
}

/// Choose the product a thing is sized from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetSizing {
    pub product: NodeRef,
}
