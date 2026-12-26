//! Records, content-addressed ids, and the small checks the service shares.
//!
//! Field numbers are forever: add new ones, never reuse. A reference to
//! another node is an edge, written beside the record.

use ses_ports::migrate::{content_id, link_id};
use ses_ports::blobs::StoredBlob;
use ses_ports::{Endpoint, NewEdge, NodeRef, Op, Record, SesResult, Tag, spaces};

use crate::dto::QuantityInput;

pub(super) const TAG_SHARED: u32 = 16;

const MAX_TAG: usize = 40;
const MAX_TAGS: usize = 24;
const MAX_TITLE: usize = 200;
const MAX_NOTE: usize = 2000;
const MAX_NAME: usize = 80;
const MAX_DEPTH: usize = 12;
const MAX_PAGE: usize = 80;
const MAX_KIND: usize = 120;
const MAX_QUANTITIES: usize = 40;

pub(super) fn blob_id(sha_hex: &str) -> NodeRef {
    NodeRef::new(
        spaces::LIBRARY_BLOB.id,
        content_id(&format!("library.blob/v1/{sha_hex}")),
    )
}

/// What names a file: its hash. A set is named by all its files and where
/// they sit, so the same drawing with one other reference is another file.
pub(super) fn key_of(sha256: &str, set: &[PartNode]) -> String {
    let Some((main, beside)) = set.split_first() else {
        return sha256.to_string();
    };
    let line = |p: &PartNode| format!("{}\n{}\n", p.sha256, p.path);
    let mut beside: Vec<String> = beside.iter().map(line).collect();
    beside.sort();
    format!("set-{:032x}", content_id(&format!("library.set/v1\n{}{}", line(main), beside.concat())))
}

/// A document made by `place` (a project, or the office) from a first file.
/// `n` tells apart office documents that began as the same file: one may have
/// been taken back since.
pub(super) fn doc_id(place: Option<NodeRef>, key: &str, n: u32) -> NodeRef {
    let place = place.map_or_else(|| "office".to_string(), |project| project.to_string());
    NodeRef::new(
        spaces::LIBRARY_DOC.id,
        content_id(&format!("library.doc/v2/{place}/{n}/{key}")),
    )
}

/// `project` is the one it belongs to, when one does. The same file is one
/// edition of a document, however often it is sent. `key` is [`key_of`] it.
pub(super) fn edition_id(doc: NodeRef, project: Option<NodeRef>, key: &str) -> NodeRef {
    let project = project.map_or_else(String::new, |project| project.to_string());
    NodeRef::new(
        spaces::LIBRARY_EDITION.id,
        content_id(&format!("library.edition/v1/{doc}/{project}/{key}")),
    )
}

pub(super) fn filing_id(project: NodeRef, doc: NodeRef) -> NodeRef {
    NodeRef::new(
        spaces::LIBRARY_FILING.id,
        content_id(&format!("library.file/v1/{project}/{doc}")),
    )
}

/// `at` is the edition that states it. A product from before editions has the
/// document's id here, so look one up by its edges, never by this.
pub(super) fn product_id(at: NodeRef, designation: &str) -> NodeRef {
    NodeRef::new(
        spaces::CATALOG_PRODUCT.id,
        content_id(&format!(
            "library.product/v1/{at}/{}",
            designation.trim().to_lowercase()
        )),
    )
}

pub(super) fn value_id(product: NodeRef, name: &str) -> NodeRef {
    NodeRef::new(
        spaces::CATALOG_VALUE.id,
        content_id(&format!(
            "library.value/v1/{product}/{}",
            name.trim().to_lowercase()
        )),
    )
}

pub(super) fn use_id(thing: NodeRef) -> NodeRef {
    NodeRef::new(
        spaces::CATALOG_USE.id,
        content_id(&format!("library.use/v1/{thing}")),
    )
}

/// The same address `ses_system::kind_node` uses. A test checks they match.
pub(super) fn kind_node(path: &str) -> NodeRef {
    NodeRef::new(
        spaces::KIND_LIBRARY.id,
        content_id(&format!("ses.kind/v1/{path}")),
    )
}

pub(super) fn edge(kind: &str, ends: &[(&str, NodeRef)]) -> ses_ports::Edge {
    let new = NewEdge::new(
        kind,
        ends.iter()
            .map(|(role, node)| Endpoint::new(*role, *node))
            .collect(),
    );
    ses_ports::Edge {
        id: link_id(&new),
        kind: new.kind,
        endpoints: new.endpoints,
        attrs: new.attrs,
    }
}

pub(super) fn edge_attr(
    kind: &str,
    ends: &[(&str, NodeRef)],
    key: &str,
    value: &str,
) -> ses_ports::Edge {
    let mut edge = edge(kind, ends);
    // The id must include the attribute, the same way `link_id` does.
    let new = NewEdge::new(kind, edge.endpoints.clone()).attr(key, value);
    edge.id = link_id(&new);
    edge.attrs.insert(key.to_string(), value.to_string());
    edge
}

/// Drop edges of `kind` that are not `keep`, then link `keep`.
pub(super) fn relink(existing: &[ses_ports::Edge], keep: ses_ports::Edge) -> Vec<Op> {
    let mut ops: Vec<Op> = existing
        .iter()
        .filter(|e| e.id != keep.id)
        .map(|e| Op::Unlink(e.id))
        .collect();
    ops.push(Op::LinkAs(keep));
    ops
}

pub(super) fn unlink_all(existing: &[ses_ports::Edge]) -> Vec<Op> {
    existing.iter().map(|e| Op::Unlink(e.id)).collect()
}

pub(super) fn check_size(len: u64) -> Result<(), String> {
    if len == 0 {
        return Err("The file is empty".into());
    }
    if len > crate::MAX_FILE_BYTES {
        return Err(format!(
            "A file can be at most {} GB",
            crate::MAX_FILE_BYTES >> 30
        ));
    }
    Ok(())
}

/// Split a comma-separated tag box into the stored list.
pub(super) fn tags_of(raw: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for part in raw.split([',', ';']) {
        let tag = part.split_whitespace().collect::<Vec<_>>().join(" ");
        if tag.is_empty() {
            continue;
        }
        if tag.chars().count() > MAX_TAG {
            return Err(format!("Tag \"{tag}\" is longer than {MAX_TAG} characters"));
        }
        if tag.chars().any(|c| c.is_control()) {
            return Err("A tag cannot contain a control character".into());
        }
        if seen.insert(tag.to_lowercase()) {
            out.push(tag);
        }
        if out.len() > MAX_TAGS {
            return Err(format!("A file can have at most {MAX_TAGS} tags"));
        }
    }
    Ok(out)
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn clean_title(title: &str, filename: &str) -> Result<String, String> {
    let typed = collapse(title);
    let title = if typed.is_empty() {
        let stem = filename
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(filename);
        let stem = collapse(stem);
        if stem.is_empty() {
            "Document".into()
        } else {
            stem
        }
    } else {
        typed
    };
    if title.chars().count() > MAX_TITLE {
        return Err(format!("A title can be at most {MAX_TITLE} characters"));
    }
    Ok(title)
}

pub(super) fn clean_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let safe: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .take(180)
        .collect();
    if safe.is_empty() {
        "document".into()
    } else {
        safe
    }
}

/// Where a file sits in its set. Every program that opens the set makes
/// folders by this, so it can only lead down.
pub(super) fn clean_path(raw: &str) -> Result<String, String> {
    let mut parts = Vec::new();
    for part in raw.split(['/', '\\']).filter(|part| !part.is_empty() && *part != ".") {
        // Windows drops dots and spaces at the end of a name.
        let part = clean_filename(part).trim_end_matches(['.', ' ']).to_string();
        if part.is_empty() {
            return Err(format!("\"{raw}\" is not a place for a file"));
        }
        parts.push(part);
    }
    if parts.is_empty() || parts.len() > MAX_DEPTH {
        return Err(format!("\"{raw}\" is not a place for a file"));
    }
    Ok(parts.join("/"))
}

/// A folder of a project, as [`clean_path`] writes it. Blank: none.
pub(super) fn clean_folder(raw: &str) -> Result<String, String> {
    let parts: Vec<&str> = raw.split(['/', '\\']).map(str::trim).filter(|part| !part.is_empty()).collect();
    if parts.is_empty() {
        return Ok(String::new());
    }
    clean_path(&parts.join("/")).map_err(|_| format!("\"{}\" cannot be a folder here", raw.trim()))
}

/// The places of a set's files, cleaned, the main file's first.
pub(super) fn clean_paths<'a>(raw: impl Iterator<Item = &'a str>) -> Result<Vec<String>, String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for raw in raw {
        let path = clean_path(raw)?;
        // Two names that differ in capitals are one file on Windows.
        if !seen.insert(path.to_lowercase()) {
            return Err(format!("Two files are called {path}"));
        }
        out.push(path);
        if out.len() > crate::MAX_SET_FILES {
            return Err(format!("At most {} files can be kept together", crate::MAX_SET_FILES));
        }
    }
    Ok(out)
}

pub(super) fn clean_note(note: &str) -> Result<String, String> {
    let note = note.trim().to_string();
    if note.chars().count() > MAX_NOTE {
        return Err(format!("A note can be at most {MAX_NOTE} characters"));
    }
    Ok(note)
}

/// An edition's name or issue date.
pub(super) fn clean_label(raw: &str) -> Result<String, String> {
    let label = collapse(raw);
    if label.chars().count() > MAX_NAME {
        return Err(format!("An edition's name and date can be at most {MAX_NAME} characters each"));
    }
    Ok(label)
}

pub(super) fn clean_designation(raw: &str) -> Result<String, String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err("A product needs a designation".into());
    }
    if name.chars().count() > MAX_NAME {
        return Err(format!(
            "A designation can be at most {MAX_NAME} characters"
        ));
    }
    Ok(name)
}

pub(super) fn clean_page(raw: &str) -> Result<String, String> {
    let page = raw.trim().to_string();
    if page.chars().count() > MAX_PAGE {
        return Err(format!("A page can be at most {MAX_PAGE} characters"));
    }
    Ok(page)
}

/// Empty is allowed. A path must be the library's shape (`member/beam`).
pub(super) fn clean_kind(raw: &str) -> Result<String, String> {
    let path = raw.trim().to_string();
    if path.is_empty() {
        return Ok(path);
    }
    if path.chars().count() > MAX_KIND {
        return Err(format!("A kind path can be at most {MAX_KIND} characters"));
    }
    let ok = path.split('/').all(|part| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    });
    if !ok {
        return Err("A kind is a path like member/beam".into());
    }
    Ok(path)
}

pub(super) fn clean_quantities(raw: &[QuantityInput]) -> Result<Vec<QuantityInput>, String> {
    if raw.len() > MAX_QUANTITIES {
        return Err(format!(
            "A product can have at most {MAX_QUANTITIES} quantities"
        ));
    }
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for q in raw {
        let name = q.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err("A quantity needs a name".into());
        }
        if name.chars().count() > MAX_TAG {
            return Err(format!("Quantity \"{name}\" is too long"));
        }
        let amount = q.amount.trim();
        if amount.is_empty() {
            return Err(format!("{name} needs a number"));
        }
        if amount
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .is_none()
        {
            return Err(format!("\"{amount}\" is not a number"));
        }
        let unit = q.unit.trim().to_string();
        if unit.chars().count() > 24 {
            return Err(format!("{name} has a unit that is too long"));
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(format!("{name} is listed twice"));
        }
        out.push(QuantityInput {
            name,
            amount: amount.to_string(),
            unit,
        });
    }
    Ok(out)
}

pub(super) fn disposition(filename: &str) -> String {
    let ascii: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii() && c != '"' && c != '\\' && !c.is_control() {
                c
            } else {
                '_'
            }
        })
        .collect();
    let ascii = if ascii.is_empty() {
        "document".to_string()
    } else {
        ascii
    };
    format!("attachment; filename=\"{ascii}\"")
}

pub(super) fn wanted_tags(raw: &str) -> Vec<String> {
    raw.split([',', ';'])
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

/// `filename`, `media`, `byte_len` and `sha256` are the first edition's and
/// never change. Which file a document is now is its latest edition.
#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct DocNode {
    #[n(0)]
    pub(super) title: String,
    #[n(1)]
    pub(super) filename: String,
    #[n(2)]
    pub(super) media: String,
    #[n(3)]
    pub(super) byte_len: u64,
    #[n(4)]
    pub(super) sha256: String,
    #[n(5)]
    pub(super) shared: bool,
    #[n(6)]
    pub(super) tags: Vec<String>,
    #[n(7)]
    pub(super) added_at: i64,
}

impl Record for DocNode {
    fn tags(&self) -> Vec<Tag> {
        vec![Tag::flag(TAG_SHARED, self.shared)]
    }
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct EditionNode {
    #[n(0)]
    pub(super) number: u32,
    #[n(1)]
    pub(super) name: String,
    #[n(2)]
    pub(super) issued: String,
    #[n(3)]
    pub(super) filename: String,
    #[n(4)]
    pub(super) media: String,
    #[n(5)]
    pub(super) byte_len: u64,
    #[n(6)]
    pub(super) sha256: String,
    #[n(7)]
    pub(super) added_at: i64,
    /// Every file of a set, the main one first: the fields above are its.
    /// `None` for a single file.
    #[n(8)]
    pub(super) set: Option<Vec<PartNode>>,
}

impl Record for EditionNode {}

impl EditionNode {
    pub(super) fn stored(&self) -> SesResult<Stored> {
        Stored::of(&self.sha256, self.byte_len, &self.media, &self.set)
    }

    pub(super) fn key(&self) -> String {
        key_of(&self.sha256, self.set.as_deref().unwrap_or_default())
    }
}

/// One file of a set.
#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct PartNode {
    /// Folders and name, with `/` between.
    #[n(0)]
    pub(super) path: String,
    #[n(1)]
    pub(super) media: String,
    #[n(2)]
    pub(super) byte_len: u64,
    #[n(3)]
    pub(super) sha256: String,
}

/// What was taken in: one file, or a set. The bytes are in the file store.
#[derive(Clone, Debug)]
pub(super) struct Stored {
    pub(super) main: StoredBlob,
    /// Read from the main file.
    pub(super) media: String,
    /// Every file of a set, the main one first. Empty for a single file.
    pub(super) set: Vec<PartNode>,
}

impl Stored {
    pub(super) fn of(sha256: &str, size: u64, media: &str, set: &Option<Vec<PartNode>>) -> SesResult<Self> {
        Ok(Self {
            main: StoredBlob { hash: sha256.parse()?, size },
            media: media.to_string(),
            set: set.clone().unwrap_or_default(),
        })
    }

    pub(super) fn sha256(&self) -> String {
        self.main.hash.to_string()
    }

    pub(super) fn key(&self) -> String {
        key_of(&self.sha256(), &self.set)
    }

    /// As a record keeps it.
    pub(super) fn set_node(&self) -> Option<Vec<PartNode>> {
        (!self.set.is_empty()).then(|| self.set.clone())
    }

    /// Every file once: hash, media type, size.
    pub(super) fn files(&self) -> Vec<(String, String, u64)> {
        let mut out = vec![(self.sha256(), self.media.clone(), self.main.size)];
        for part in &self.set {
            if !out.iter().any(|(sha256, ..)| *sha256 == part.sha256) {
                out.push((part.sha256.clone(), part.media.clone(), part.byte_len));
            }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct OfferNode {
    #[n(0)]
    pub(super) title: String,
    #[n(1)]
    pub(super) tags: Vec<String>,
    #[n(2)]
    pub(super) name: String,
    #[n(3)]
    pub(super) issued: String,
    #[n(4)]
    pub(super) filename: String,
    #[n(5)]
    pub(super) media: String,
    #[n(6)]
    pub(super) byte_len: u64,
    #[n(7)]
    pub(super) sha256: String,
    #[n(8)]
    pub(super) note: String,
    /// The name of the person who offered it.
    #[n(9)]
    pub(super) by: String,
    /// `None` until a keeper answers.
    #[n(10)]
    pub(super) accepted: Option<bool>,
    #[n(11)]
    pub(super) answer: String,
    #[n(12)]
    pub(super) made_at: i64,
    /// As in [`EditionNode`].
    #[n(13)]
    pub(super) set: Option<Vec<PartNode>>,
}

impl Record for OfferNode {}

/// That a file is held. Its bytes are in the file store under `sha256`
/// (ADR 0198). Records from before that hold the bytes themselves until
/// `ses-server files move` has run.
#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct BlobNode {
    #[n(0)]
    pub(super) sha256: String,
    #[n(1)]
    pub(super) media: String,
    #[n(2)]
    pub(super) bytes: Option<Vec<u8>>,
    #[n(3)]
    pub(super) size: Option<u64>,
}

impl Record for BlobNode {}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct FilingNode {
    #[n(0)]
    pub(super) tags: Vec<String>,
    #[n(1)]
    pub(super) note: String,
    #[n(2)]
    pub(super) filed_at: i64,
}

impl Record for FilingNode {}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct ProductNode {
    #[n(0)]
    pub(super) designation: String,
    #[n(1)]
    pub(super) page: String,
}

impl Record for ProductNode {}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct ValueNode {
    #[n(0)]
    pub(super) name: String,
    #[n(1)]
    pub(super) amount: String,
    #[n(2)]
    pub(super) unit: String,
}

impl Record for ValueNode {}

/// The use node carries nothing but its edges. A body is required, so it
/// holds the time it was chosen.
#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct UseNode {
    #[n(0)]
    pub(super) chosen_at: i64,
}

impl Record for UseNode {}
