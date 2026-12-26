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

/// The file of a document's latest edition.
pub fn doc_file(id: impl Display) -> String {
    format!("{BASE}/docs/{id}/file")
}

pub fn doc_editions(id: impl Display) -> String {
    format!("{BASE}/docs/{id}/editions")
}

pub fn edition(id: impl Display) -> String {
    format!("{BASE}/editions/{id}")
}

pub fn edition_products(id: impl Display) -> String {
    format!("{BASE}/editions/{id}/products")
}

pub fn filing_editions(id: impl Display) -> String {
    format!("{BASE}/files/{id}/editions")
}

pub fn offers() -> String {
    format!("{BASE}/offers")
}

/// A small picture of an edition. There is one when `ReadDto::picture`.
pub fn picture(edition: impl Display) -> String {
    format!("{BASE}/editions/{edition}/picture")
}

/// Search inside the files of a project, or of the library: `SearchDto`.
pub fn search(project: Option<NodeRef>, words: &str) -> String {
    let at = project.map(|p| format!("/projects/{p}")).unwrap_or_default();
    format!("{BASE}{at}/search?q={}", escape(words))
}

/// The pages of a PDF, an edition: `SheetsDto`.
pub fn sheets(edition: impl Display) -> String {
    format!("{BASE}/editions/{edition}/sheets")
}

/// One tile of a page as a PNG. Pages count from 1, tiles from the top left.
/// `bare`: without the marks that were in the PDF.
pub fn tile(edition: impl Display, page: u32, level: u32, x: u32, y: u32, bare: bool) -> String {
    format!("{BASE}/editions/{edition}/sheets/{page}/{level}/{x}/{y}?bare={bare}")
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

/// The marks on a page of an edition. Without one, of the edition the
/// project is at.
pub fn marks(filing: impl Display, edition: Option<NodeRef>, page: u32) -> String {
    let path = format!("{BASE}/files/{filing}/marks/{page}");
    edition.map_or(path.clone(), |e| format!("{path}?edition={e}"))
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
pub fn live(filing: impl Display, edition: impl Display) -> String {
    format!("{BASE}/files/{filing}/live/{edition}")
}

/// Everyone else on the set: `Live`. Held until something moves.
pub fn hear_live(filing: impl Display, edition: impl Display, seat: u32, after: u64) -> String {
    format!("{BASE}/files/{filing}/live/{edition}?seat={seat}&after={after}")
}

pub fn leave_live(filing: impl Display, edition: impl Display, seat: u32) -> String {
    format!("{BASE}/files/{filing}/live/{edition}/{seat}")
}

pub fn mark_history(filing: impl Display, page: u32, mark: impl Display) -> String {
    format!("{BASE}/files/{filing}/marks/{page}/{mark}/history")
}

/// The marks other programs left in the PDF; post to bring them in.
pub fn in_pdf(filing: impl Display, edition: impl Display) -> String {
    format!("{BASE}/files/{filing}/in-pdf?edition={edition}")
}

/// The PDF with everyone's marks in it.
pub fn marked(filing: impl Display, edition: impl Display) -> String {
    format!("{BASE}/files/{filing}/marked?edition={edition}")
}

/// Every mark of an edition, and who one can be assigned to: `Review`.
pub fn review(filing: impl Display, edition: impl Display) -> String {
    format!("{BASE}/files/{filing}/review?edition={edition}")
}

/// Marks on earlier issues that are not on this one: `Behind`; post a
/// `Carry` to bring them.
pub fn forward(filing: impl Display, edition: impl Display) -> String {
    format!("{BASE}/files/{filing}/forward?edition={edition}")
}

/// How many marks each marked page of an edition has.
pub fn mark_counts(filing: impl Display, edition: impl Display) -> String {
    format!("{BASE}/files/{filing}/marks?edition={edition}")
}

pub fn scales(filing: impl Display, edition: impl Display, page: u32) -> String {
    format!("{BASE}/files/{filing}/scales/{page}?edition={edition}")
}

pub fn written_scales(filing: impl Display, edition: impl Display, page: u32) -> String {
    format!("{BASE}/files/{filing}/scales/{page}/written?edition={edition}")
}

/// Where a document that a calculation names is: `CitedDto`.
pub fn cited(project: impl Display, code: &str, page: &str, sheet: &str) -> String {
    format!("{BASE}/projects/{project}/cited?code={}&page={}&sheet={}", escape(code), escape(page), escape(sheet))
}

/// The calculations that take numbers from a project's file: `Vec<UseDto>`.
pub fn filing_uses(id: impl Display) -> String {
    format!("{BASE}/files/{id}/uses")
}

/// The same for a document, on every project.
pub fn doc_uses(id: impl Display) -> String {
    format!("{BASE}/docs/{id}/uses")
}

/// What a submittal would hold: `SubmittalDto`.
pub fn submittal(project: impl Display, all: bool) -> String {
    format!("{BASE}/projects/{project}/submittal?all={all}")
}

/// The submittal as a PDF.
pub fn submittal_pdf(project: impl Display, ask: &SubmittalAsk) -> String {
    format!("{BASE}/projects/{project}/submittal.pdf?all={}&date={}&leave={}", ask.all, escape(&ask.date), escape(&ask.leave))
}

/// Make the submittal and put it in the project's files.
pub async fn keep_submittal(api: &ApiClient, project: NodeRef, ask: &SubmittalAsk) -> Result<ProjectFile, ApiError> {
    api.post(&format!("{BASE}/projects/{project}/submittal"), ask).await
}

pub fn sizing(thing: impl Display) -> String {
    format!("{BASE}/things/{thing}/sizing")
}

/// Send a file in pieces, so a large one is never all in memory and a lost
/// connection costs one piece. `read` gives the bytes at an offset, `wait`
/// sleeps between tries, `progress` hears how much is held. Answers the
/// transfer to name in a [`Sent`].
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
    sent: &Sent,
) -> Result<ProjectFile, ApiError> {
    post_file(api, &upload_path(&format!("{BASE}/projects/{project}/uploads"), meta), sent).await
}

pub async fn upload_shared(
    api: &ApiClient,
    meta: &UploadMeta,
    sent: &Sent,
) -> Result<DocDto, ApiError> {
    post_file(api, &upload_path(&format!("{BASE}/uploads"), meta), sent).await
}

/// What was sent in pieces before, and is to become one item.
#[derive(Debug, Clone, PartialEq)]
pub enum Sent {
    /// One file: its transfer.
    File(String),
    /// Files that belong together, the main one first.
    Set(Vec<SentFile>),
}

async fn post_file<T: serde::de::DeserializeOwned>(api: &ApiClient, path: &str, sent: &Sent) -> Result<T, ApiError> {
    match sent {
        Sent::File(transfer) => api.post_raw(&format!("{path}&transfer={transfer}"), "application/octet-stream", Vec::new()).await,
        Sent::Set(files) => api.post(&format!("{path}&transfer=set"), files).await,
    }
}

pub async fn copy_to_project(api: &ApiClient, project: NodeRef, body: &CopyTo) -> Result<Vec<ProjectFile>, ApiError> {
    api.post(&format!("{BASE}/projects/{project}/copies"), body).await
}

pub async fn move_files(api: &ApiClient, project: NodeRef, body: &MoveFiles) -> Result<(), ApiError> {
    api.post_unit(&format!("{BASE}/projects/{project}/moves"), body).await
}

pub async fn move_folder(api: &ApiClient, project: NodeRef, body: &MoveFolder) -> Result<(), ApiError> {
    api.post_unit(&format!("{BASE}/projects/{project}/folders"), body).await
}

/// A new edition of a document.
pub async fn add_edition(api: &ApiClient, doc: NodeRef, meta: &NewEdition, sent: &Sent) -> Result<DocDto, ApiError> {
    post_file(api, &edition_path(&doc_editions(doc), meta), sent).await
}

/// Save a changed file on a project.
pub async fn save_edition(api: &ApiClient, filing: NodeRef, meta: &NewEdition, sent: &Sent) -> Result<Saved, ApiError> {
    post_file(api, &edition_path(&filing_editions(filing), meta), sent).await
}

/// Say that this person edits a file, or still does.
pub async fn hold(api: &ApiClient, id: NodeRef) -> Result<ProjectFile, ApiError> {
    api.put(&format!("{}/hold", filing(id)), &()).await
}

pub async fn let_go(api: &ApiClient, id: NodeRef) -> Result<ProjectFile, ApiError> {
    api.delete_json(&format!("{}/hold", filing(id))).await
}

pub async fn freeze(api: &ApiClient, id: NodeRef) -> Result<ProjectFile, ApiError> {
    api.put(&format!("{}/freeze", filing(id)), &()).await
}

pub async fn unfreeze(api: &ApiClient, id: NodeRef) -> Result<ProjectFile, ApiError> {
    api.delete_json(&format!("{}/freeze", filing(id))).await
}

pub async fn use_edition(api: &ApiClient, id: NodeRef, version: u64, edition: NodeRef) -> Result<ProjectFile, ApiError> {
    api.put(&format!("{}/edition?{}", filing(id), ExpectVersion::query(version)), &UseEdition { edition }).await
}

pub async fn update_edition(api: &ApiClient, id: NodeRef, version: u64, draft: &EditionDraft) -> Result<EditionDto, ApiError> {
    api.patch(&format!("{}?{}", edition(id), ExpectVersion::query(version)), draft).await
}

/// Offer an uploaded file to the shared library.
pub async fn offer(api: &ApiClient, offer: &NewOffer, sent: &Sent) -> Result<OfferDto, ApiError> {
    let mut path = format!(
        "{}?filename={}&title={}&tags={}&name={}&issued={}&note={}",
        offers(),
        escape(&offer.filename),
        escape(&offer.title),
        escape(&offer.tags),
        escape(&offer.name),
        escape(&offer.issued),
        escape(&offer.note),
    );
    if let Some(doc) = offer.doc {
        path.push_str(&format!("&doc={doc}"));
    }
    post_file(api, &path, sent).await
}

/// Offer a project's file to the shared library.
pub async fn offer_filing(api: &ApiClient, id: NodeRef, offer: &NewOffer) -> Result<OfferDto, ApiError> {
    api.post(&format!("{}/offer", filing(id)), offer).await
}

pub async fn answer_offer(api: &ApiClient, id: NodeRef, version: u64, answer: &OfferAnswer) -> Result<OfferDto, ApiError> {
    api.post(&format!("{}/{id}/answer?{}", offers(), ExpectVersion::query(version)), answer).await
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

/// File `part` of an edition, as [`EditionDto::set`] lists them. 0 is the
/// main one.
pub async fn open_edition(api: &ApiClient, id: NodeRef, part: usize) -> Result<Vec<u8>, ApiError> {
    api.get_bytes(&format!("{}/file?part={part}", edition(id))).await
}

pub async fn open_offer(api: &ApiClient, id: NodeRef, part: usize) -> Result<Vec<u8>, ApiError> {
    api.get_bytes(&format!("{}/{id}/file?part={part}", offers())).await
}

pub async fn create_product(
    api: &ApiClient,
    edition: NodeRef,
    body: &ProductBody,
) -> Result<CatalogProduct, ApiError> {
    api.post(&edition_products(edition), body).await
}

pub async fn delete_product(api: &ApiClient, id: NodeRef, version: u64) -> Result<(), ApiError> {
    api.delete(&format!(
        "{BASE}/products/{id}?{}",
        ExpectVersion::query(version)
    ))
    .await
}

fn edition_path(path: &str, meta: &NewEdition) -> String {
    let mut path = format!(
        "{path}?filename={}&name={}&issued={}&copy_products={}",
        escape(&meta.filename),
        escape(&meta.name),
        escape(&meta.issued),
        meta.copy_products,
    );
    if let Some(from) = meta.from {
        path.push_str(&format!("&from={from}"));
    }
    path
}

fn upload_path(path: &str, meta: &UploadMeta) -> String {
    format!(
        "{path}?filename={}&title={}&shared={}&tags={}&file_tags={}&note={}&folder={}&edition={}&issued={}",
        escape(&meta.filename),
        escape(&meta.title),
        meta.shared,
        escape(&meta.tags),
        escape(&meta.file_tags),
        escape(&meta.note),
        escape(&meta.folder),
        escape(&meta.edition),
        escape(&meta.issued),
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
