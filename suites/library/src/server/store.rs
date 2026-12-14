//! Records, content-addressed ids, and the small checks the service shares.
//!
//! Field numbers are forever: add new ones, never reuse. A reference to
//! another node is an edge, written beside the record.

use ses_ports::migrate::{content_id, link_id};
use ses_ports::{Endpoint, NewEdge, NodeRef, Op, Record, Tag, spaces};

use crate::dto::QuantityInput;

pub(super) const TAG_SHARED: u32 = 16;

const MAX_TAG: usize = 40;
const MAX_TAGS: usize = 24;
const MAX_TITLE: usize = 200;
const MAX_NOTE: usize = 2000;
const MAX_NAME: usize = 80;
const MAX_PAGE: usize = 80;
const MAX_KIND: usize = 120;
const MAX_QUANTITIES: usize = 40;

pub(super) fn blob_id(sha_hex: &str) -> NodeRef {
    NodeRef::new(
        spaces::LIBRARY_BLOB.id,
        content_id(&format!("library.blob/v1/{sha_hex}")),
    )
}

pub(super) fn doc_id(sha_hex: &str) -> NodeRef {
    NodeRef::new(
        spaces::LIBRARY_DOC.id,
        content_id(&format!("library.doc/v1/{sha_hex}")),
    )
}

pub(super) fn filing_id(project: NodeRef, doc: NodeRef) -> NodeRef {
    NodeRef::new(
        spaces::LIBRARY_FILING.id,
        content_id(&format!("library.file/v1/{project}/{doc}")),
    )
}

pub(super) fn product_id(doc: NodeRef, designation: &str) -> NodeRef {
    NodeRef::new(
        spaces::CATALOG_PRODUCT.id,
        content_id(&format!(
            "library.product/v1/{doc}/{}",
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

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex_encode(Sha256::digest(bytes).as_slice())
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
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

pub(super) fn check_size(len: usize) -> Result<(), String> {
    if len == 0 {
        return Err("The file is empty".into());
    }
    if len > crate::MAX_FILE_BYTES {
        return Err(format!(
            "A file can be at most {} MB",
            crate::MAX_FILE_BYTES / 1024 / 1024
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

pub(super) fn clean_media(media: &str) -> String {
    let media = media.trim().to_ascii_lowercase();
    let ok = !media.is_empty()
        && media.len() <= 120
        && media
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '+' | '-' | '.'));
    if ok {
        media
    } else {
        "application/octet-stream".into()
    }
}

pub(super) fn clean_note(note: &str) -> Result<String, String> {
    let note = note.trim().to_string();
    if note.chars().count() > MAX_NOTE {
        return Err(format!("A note can be at most {MAX_NOTE} characters"));
    }
    Ok(note)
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
pub(super) struct BlobNode {
    #[n(0)]
    pub(super) sha256: String,
    #[n(1)]
    pub(super) media: String,
    #[n(2)]
    pub(super) bytes: Vec<u8>,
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
