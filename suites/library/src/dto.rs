//! Wire shapes. JSON on the HTTP boundary only; the graph stores CBOR.

use serde::{Deserialize, Serialize};
use ses_ports::{CatalogProduct, NodeRef};

/// One edition of a document: which file it is, and what it is called.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditionDto {
    pub id: NodeRef,
    pub version: u64,
    /// Counts up in the library. A project's own edition has the number of
    /// the one it was made from.
    pub number: u32,
    /// As printed, such as `C-C-2024`. May be blank.
    pub name: String,
    /// When it was issued, as typed. May be blank.
    pub issued: String,
    pub filename: String,
    pub media: String,
    pub byte_len: u64,
    pub sha256: String,
    /// Every file of a set, the main one first: `filename`, `media`,
    /// `byte_len` and `sha256` are its. Empty for a single file.
    #[serde(default)]
    pub set: Vec<PartDto>,
    pub added_at: i64,
    /// What was read out of the main file.
    #[serde(default)]
    pub read: ReadDto,
    /// Made in one project and seen only there.
    pub own: bool,
    pub can_edit: bool,
}

/// What SES read out of a file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadDto {
    /// It is still to be read. Ask again in a moment.
    pub waiting: bool,
    /// Pages of a PDF. 0 for a file that has none.
    pub pages: u32,
    /// Width and height of a photo, pixels.
    pub pixels: Option<[u32; 2]>,
    /// There is a small picture of it.
    pub picture: bool,
    /// Why it was not read to the end. Blank when it was.
    pub problem: String,
}

/// What a search inside files found, the best first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchDto {
    pub found: Vec<FoundDto>,
    /// There are more files than are listed.
    pub more: bool,
    /// Files still to be read. A search now can miss what they say.
    pub waiting: usize,
}

/// A file that says what was searched for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundDto {
    pub doc: NodeRef,
    /// The project's copy, in a search on one project.
    pub filing: Option<NodeRef>,
    pub title: String,
    pub edition: EditionDto,
    /// The first places.
    pub places: Vec<PlaceDto>,
    /// How many pages say it in all.
    pub pages: usize,
}

/// A page that says what was searched for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceDto {
    /// Which file of a set. Blank: the main one.
    pub file: String,
    /// Counts from 1. 0 for a file without pages.
    pub page: u32,
    /// What the page calls itself, such as a sheet of a workbook.
    pub name: String,
    pub before: String,
    pub hit: String,
    pub after: String,
}

/// One file of a set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartDto {
    /// Folders and name, with `/` between.
    pub path: String,
    pub media: String,
    pub byte_len: u64,
}

/// The files of an upload that belong together, sent in pieces before. The
/// main one is first. This is the body of a request with `transfer=set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentFile {
    pub path: String,
    pub transfer: String,
}

/// The size of a file and all that belongs to it.
pub fn whole_size(main: u64, set: &[PartDto]) -> u64 {
    if set.is_empty() { main } else { set.iter().map(|p| p.byte_len).sum() }
}

impl EditionDto {
    /// Every file name, to search in.
    pub fn names(&self) -> String {
        self.set.iter().skip(1).fold(self.filename.clone(), |all, p| format!("{all} {}", p.path))
    }

    /// What a person calls it.
    pub fn label(&self) -> String {
        let name = if self.name.is_empty() { format!("Edition {}", self.number) } else { self.name.clone() };
        if self.own { format!("{name}, changed on this project") } else { name }
    }
}

/// An edition's label, as the form edits it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditionDraft {
    pub name: String,
    pub issued: String,
}

/// What a new edition is sent with, besides its bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewEdition {
    pub filename: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub issued: String,
    /// The edition it was made from. Blank: the latest.
    pub from: Option<NodeRef>,
    /// Start with the products of that edition. Their numbers still have to
    /// be checked against the new file.
    #[serde(default)]
    pub copy_products: bool,
}

/// A document in the library, with its latest edition and without its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocDto {
    pub id: NodeRef,
    pub version: u64,
    pub title: String,
    /// Any project may file this document.
    pub shared: bool,
    pub tags: Vec<String>,
    /// The caller may rename it, retag it, and add an edition.
    pub can_edit: bool,
    /// The latest edition.
    pub edition: EditionDto,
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
    /// Where it sits on the project, with `/` between. Blank: in no folder.
    #[serde(default)]
    pub folder: String,
    /// Who is editing it now.
    #[serde(default)]
    pub held: Option<MarkedBy>,
    /// Who froze it. It stays at its edition.
    #[serde(default)]
    pub frozen: Option<MarkedBy>,
    pub doc: DocDto,
    /// The edition this project is fixed to.
    pub edition: EditionDto,
    /// The latest edition, when it came after the project's. Nothing changes
    /// until someone on the project takes it.
    pub newer: Option<EditionDto>,
}

/// A mark someone put on a project's file, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkedBy {
    pub person: NodeRef,
    pub name: String,
    /// Unix milliseconds.
    pub at: i64,
}

/// What became of a changed file that was saved on a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    /// The edition it is now. Not the one `file` is at when someone else
    /// saved meanwhile, or is editing: then both are kept.
    pub saved: EditionDto,
    #[serde(flatten)]
    pub file: ProjectFile,
}

/// A project's files, and whether the caller may change the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileList {
    pub can_work: bool,
    /// The caller may change the shared library.
    pub can_keep: bool,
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

/// Copy library documents to a project, each at its latest edition. One the
/// project has already stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyTo {
    pub docs: Vec<NodeRef>,
    /// Tags for every copy, comma-separated.
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub note: String,
    /// As in [`ProjectFile`].
    #[serde(default)]
    pub folder: String,
}

/// Put files of a project in a folder. A folder is there while a file is in
/// it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveFiles {
    pub files: Vec<NodeRef>,
    /// Blank: out of any folder.
    pub to: String,
}

/// Rename a folder of a project, or put it in another. All that is in it
/// goes along.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveFolder {
    pub from: String,
    pub to: String,
}

/// Fix a project's file to another edition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UseEdition {
    pub edition: NodeRef,
}

/// Offer a file to the shared library. The bytes come beside it, or are a
/// project's file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewOffer {
    /// The shared document it is a new edition of. Absent: a new document.
    pub doc: Option<NodeRef>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub filename: String,
    /// The edition's name and issue date.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub issued: String,
    /// Why, for whoever decides.
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferState {
    Open,
    Accepted,
    Declined,
}

/// A file offered to the shared library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferDto {
    pub id: NodeRef,
    pub version: u64,
    pub title: String,
    pub tags: Vec<String>,
    pub filename: String,
    pub byte_len: u64,
    /// As in [`EditionDto`].
    #[serde(default)]
    pub set: Vec<PartDto>,
    pub name: String,
    pub issued: String,
    pub note: String,
    /// Who offered it.
    pub by: String,
    /// The shared document it is a new edition of.
    pub doc: Option<NodeRef>,
    pub state: OfferState,
    /// What the keeper said.
    pub answer: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferAnswer {
    pub accept: bool,
    #[serde(default)]
    pub answer: String,
}

/// What the upload form sends besides the bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadMeta {
    pub filename: String,
    pub title: String,
    pub shared: bool,
    /// Library tags, comma-separated.
    pub tags: String,
    /// Tags on this project's filing, comma-separated.
    pub file_tags: String,
    pub note: String,
    /// As in [`ProjectFile`]. A file the project has already stays where it is.
    pub folder: String,
    /// The first edition's name and issue date. May be blank.
    pub edition: String,
    pub issued: String,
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
    /// The edition that states the product, and its file.
    pub edition: String,
    pub filename: String,
}

/// Where a document that a calculation names is. All blank: SES has no such
/// file the person may read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitedDto {
    /// The project has it.
    pub file: Option<ProjectFile>,
    /// The page of the PDF, from 1. 0 when nothing tells.
    pub page: u32,
    /// The project has the document, but at another edition.
    pub other: Option<ProjectFile>,
    /// Only the library has it.
    pub library: Option<DocDto>,
}

/// A calculation that takes numbers from a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UseDto {
    pub project: NodeRef,
    /// Its code and name.
    pub project_name: String,
    pub sheet: NodeRef,
    pub title: String,
    pub method: String,
    pub issued: bool,
    pub cites: Vec<ses_ports::cite::Cite>,
    /// It names another edition than the one in use.
    pub other: bool,
}

/// What a submittal of a project would hold.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmittalDto {
    pub rows: Vec<SubmittalRow>,
    /// The caller may put it in the project's files.
    pub can_work: bool,
}

/// A product the calculations use, and the pages of its maker's document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmittalRow {
    /// Names the row in [`SubmittalAsk::leave`].
    pub key: String,
    /// Blank when the calculations name no model.
    pub product: String,
    /// The calculations, by their names.
    pub used: Vec<String>,
    /// One of them.
    pub sheet: NodeRef,
    pub cite: ses_ports::cite::Cite,
    /// The project's file. `None` when the row cannot be in the submittal.
    pub filing: Option<NodeRef>,
    /// Its title and edition.
    pub source: String,
    /// The pages of the PDF, from 1.
    pub pages: Vec<u32>,
    /// Why it cannot be in, or what to look at.
    pub note: String,
}

/// Which submittal to make.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmittalAsk {
    /// Keys of the rows to leave out, a line each.
    #[serde(default)]
    pub leave: String,
    /// Every page a calculation names, not only the one with the product.
    #[serde(default)]
    pub all: bool,
    /// Today, where the person is: `2026-12-26`.
    #[serde(default)]
    pub date: String,
}

/// Choose the product a thing is sized from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetSizing {
    pub product: NodeRef,
}
