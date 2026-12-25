//! Typed calls to this suite's HTTP API (feature `client`).

use std::fmt::Display;
use std::time::Duration;

use ses_ports::client::{ApiClient, ApiError};
use ses_ports::{CatalogProduct, ExpectVersion, NodeRef};

use crate::PIECE_BYTES;
use crate::dto::*;

pub const BASE: &str = "/api/library";

pub fn docs(query: &str) -> String {
    format!("{BASE}/docs?q={}", escape(query))
}

pub fn doc(id: impl Display) -> String {
    format!("{BASE}/docs/{id}")
}

pub fn doc_file(id: impl Display) -> String {
    format!("{BASE}/docs/{id}/file")
}

/// The pages of a PDF: `SheetsDto`.
pub fn doc_sheets(id: impl Display) -> String {
    format!("{BASE}/docs/{id}/sheets")
}

/// One tile of a page as a PNG. Pages count from 1, tiles from the top left.
pub fn doc_tile(id: impl Display, page: u32, level: u32, x: u32, y: u32) -> String {
    format!("{BASE}/docs/{id}/sheets/{page}/{level}/{x}/{y}")
}

pub fn doc_products(id: impl Display) -> String {
    format!("{BASE}/docs/{id}/products")
}

pub fn project_files(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/files")
}

pub fn project_products(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/products")
}

pub fn filing(id: impl Display) -> String {
    format!("{BASE}/files/{id}")
}

pub fn marks(filing: impl Display, page: u32) -> String {
    format!("{BASE}/files/{filing}/marks/{page}")
}

/// The symbols people made that may be placed on a project: `Vec<Kept>`.
pub fn symbols(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/symbols")
}

/// Every version of a symbol, oldest first: `Vec<SymbolVersion>`.
pub fn symbol_history(project: impl Display, symbol: impl Display) -> String {
    format!("{BASE}/projects/{project}/symbols/{symbol}/history")
}

/// PUT a `SaveSymbol`, answered with `Kept`. `version` 0: a new one.
pub fn save_symbol(project: impl Display, symbol: impl Display, version: u32) -> String {
    format!("{BASE}/projects/{project}/symbols/{symbol}?version={version}")
}

/// Say what this window shows and does: `Seat`, answered with `Taken`.
pub fn live(filing: impl Display) -> String {
    format!("{BASE}/files/{filing}/live")
}

/// Everyone else on the set: `Live`. Held until something moves.
pub fn hear_live(filing: impl Display, seat: u32, after: u64) -> String {
    format!("{BASE}/files/{filing}/live?seat={seat}&after={after}")
}

pub fn leave_live(filing: impl Display, seat: u32) -> String {
    format!("{BASE}/files/{filing}/live/{seat}")
}

pub fn mark_history(filing: impl Display, page: u32, mark: impl Display) -> String {
    format!("{BASE}/files/{filing}/marks/{page}/{mark}/history")
}

/// How many marks each marked page has.
pub fn mark_counts(filing: impl Display) -> String {
    format!("{BASE}/files/{filing}/marks")
}

pub fn scales(filing: impl Display, page: u32) -> String {
    format!("{BASE}/files/{filing}/scales/{page}")
}

pub fn written_scales(filing: impl Display, page: u32) -> String {
    format!("{BASE}/files/{filing}/scales/{page}/written")
}

pub fn sizing(thing: impl Display) -> String {
    format!("{BASE}/things/{thing}/sizing")
}

/// Send a file in pieces, so a large one is never all in memory and a lost
/// connection costs one piece. `read` gives the bytes at an offset, `wait`
/// sleeps between tries, `progress` hears how much is held. Answers the
/// transfer to name in [`upload_to_project`] or [`upload_shared`].
pub async fn send_file(
    api: &ApiClient,
    size: u64,
    mut read: impl AsyncFnMut(u64, usize) -> Result<Vec<u8>, ApiError>,
    wait: impl AsyncFn(Duration),
    mut progress: impl FnMut(u64),
) -> Result<String, ApiError> {
    let start: TransferDto = api.post(&format!("{BASE}/transfers"), &TransferStart { size }).await?;
    let path = format!("{BASE}/transfers/{}", start.id);
    let mut held = start.held;
    let mut failed = 0;
    let gave_up = loop {
        if held == size {
            return Ok(start.id);
        }
        let want = (size - held).min(PIECE_BYTES as u64) as usize;
        let piece = match read(held, want).await {
            Ok(piece) if piece.len() == want => piece,
            Ok(_) => break ApiError { status: 0, message: "The file changed while it was being sent. Choose it again.".into() },
            Err(e) => break e,
        };
        match api.patch_bytes::<TransferDto>(&format!("{path}?offset={held}"), piece).await {
            Ok(now) => {
                (held, failed) = (now.held, 0);
                progress(held);
            }
            // The server was out of reach, or holds more than we heard of:
            // ask it where to go on.
            Err(e) if (matches!(e.status, 0 | 409) || e.status >= 500) && failed < TRIES => {
                failed += 1;
                wait(Duration::from_secs(1 << failed)).await;
                if let Ok(now) = api.get::<TransferDto>(&path).await {
                    held = now.held;
                }
            }
            Err(e) => break e,
        }
    };
    let _ = api.delete(&path).await;
    Err(gave_up)
}

/// About a minute in all.
const TRIES: u32 = 5;

pub async fn upload_to_project(
    api: &ApiClient,
    project: NodeRef,
    meta: &UploadMeta,
    transfer: &str,
) -> Result<ProjectFile, ApiError> {
    let path = upload_path(&format!("{BASE}/projects/{project}/uploads"), meta);
    api.post_raw(&format!("{path}&transfer={transfer}"), "application/octet-stream", Vec::new()).await
}

pub async fn upload_shared(
    api: &ApiClient,
    meta: &UploadMeta,
    transfer: &str,
) -> Result<DocDto, ApiError> {
    let path = upload_path(&format!("{BASE}/uploads"), meta);
    api.post_raw(&format!("{path}&transfer={transfer}"), "application/octet-stream", Vec::new()).await
}

pub async fn file_on(
    api: &ApiClient,
    project: NodeRef,
    body: &FileOn,
) -> Result<ProjectFile, ApiError> {
    api.post(&project_files(project), body).await
}

pub async fn update_filing(
    api: &ApiClient,
    id: NodeRef,
    version: u64,
    draft: &FilingDraft,
) -> Result<ProjectFile, ApiError> {
    api.patch(
        &format!("{}?{}", filing(id), ExpectVersion::query(version)),
        draft,
    )
    .await
}

pub async fn update_doc(
    api: &ApiClient,
    id: NodeRef,
    version: u64,
    draft: &DocDraft,
) -> Result<DocDto, ApiError> {
    api.patch(
        &format!("{}?{}", doc(id), ExpectVersion::query(version)),
        draft,
    )
    .await
}

pub async fn unfile(api: &ApiClient, id: NodeRef, version: u64) -> Result<(), ApiError> {
    api.delete(&format!("{}?{}", filing(id), ExpectVersion::query(version)))
        .await
}

pub async fn open_doc(api: &ApiClient, id: NodeRef) -> Result<Vec<u8>, ApiError> {
    api.get_bytes(&doc_file(id)).await
}

pub async fn create_product(
    api: &ApiClient,
    doc: NodeRef,
    body: &ProductBody,
) -> Result<CatalogProduct, ApiError> {
    api.post(&doc_products(doc), body).await
}

pub async fn delete_product(api: &ApiClient, id: NodeRef, version: u64) -> Result<(), ApiError> {
    api.delete(&format!(
        "{BASE}/products/{id}?{}",
        ExpectVersion::query(version)
    ))
    .await
}

fn upload_path(path: &str, meta: &UploadMeta) -> String {
    format!(
        "{path}?filename={}&title={}&media={}&shared={}&tags={}&file_tags={}&note={}",
        escape(&meta.filename),
        escape(&meta.title),
        escape(&meta.media),
        meta.shared,
        escape(&meta.tags),
        escape(&meta.file_tags),
        escape(&meta.note),
    )
}

fn escape(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
