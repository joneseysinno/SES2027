//! Routes mounted at `/api/library`.

use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::blobs::UploadId;
use ses_ports::{CatalogProduct, ExpectVersion, NodeRef, Principal, SesError};

use super::range::{self, Wanted};
use super::{Incoming, LibraryService};
use super::store;
use crate::MAX_DIRECT_BYTES;
use crate::dto::*;
use crate::live::{Live, Seat, Taken};
use crate::symbol::{Kept, SaveSymbol, SymbolVersion};
use crate::markup::{Behind, CarriedMarks, Carry, Change, Changed, InPdf, MarkVersion, PageMarks, Review, ScalesDto, SheetScales};

type S = State<Arc<LibraryService>>;
type Who = Extension<Principal>;

pub fn router(service: Arc<LibraryService>) -> Router {
    Router::new()
        .route("/docs", get(list_docs))
        .route("/uploads", post(upload_shared))
        .route("/transfers", post(begin_transfer))
        .route(
            "/transfers/{id}",
            get(get_transfer).patch(append_transfer).delete(cancel_transfer),
        )
        .route("/docs/{id}", get(get_doc).patch(update_doc))
        .route("/docs/{id}/editions", get(doc_editions).post(add_edition))
        // Under a document: its latest edition.
        .route("/docs/{id}/file", get(open_file))
        .route("/docs/{id}/sheets", get(sheets))
        .route("/docs/{id}/sheets/{page}/{level}/{x}/{y}", get(tile))
        .route("/docs/{id}/products", get(products).post(create_product))
        .route("/editions/{id}", get(get_edition).patch(update_edition))
        .route("/editions/{id}/file", get(open_file))
        .route("/editions/{id}/picture", get(picture))
        .route("/search", get(search))
        .route("/projects/{id}/search", get(search_project))
        .route("/editions/{id}/sheets", get(sheets))
        .route("/editions/{id}/sheets/{page}/{level}/{x}/{y}", get(tile))
        .route("/editions/{id}/products", get(products).post(create_product))
        .route("/offers", get(list_offers).post(make_offer))
        .route("/offers/{id}/file", get(open_file))
        .route("/offers/{id}/answer", post(answer_offer))
        .route(
            "/products/{id}",
            axum::routing::put(update_product).delete(delete_product),
        )
        .route("/projects/{id}/files", get(project_files))
        .route("/projects/{id}/cited", get(cited))
        .route("/projects/{id}/submittal", get(submittal).post(keep_submittal))
        .route("/projects/{id}/submittal.pdf", get(submittal_pdf))
        .route("/files/{id}/uses", get(filing_uses))
        .route("/docs/{id}/uses", get(doc_uses))
        .route("/projects/{id}/copies", post(copy_to_project))
        .route("/projects/{id}/moves", post(move_files))
        .route("/projects/{id}/folders", post(move_folder))
        .route("/projects/{id}/symbols", get(symbols))
        .route("/projects/{id}/symbols/{symbol}", axum::routing::put(save_symbol))
        .route("/projects/{id}/symbols/{symbol}/history", get(symbol_history))
        .route("/projects/{id}/uploads", post(upload_to_project))
        .route("/projects/{id}/products", get(project_products))
        .route(
            "/files/{id}",
            get(get_filing).patch(update_filing).delete(unfile),
        )
        .route("/files/{id}/live/{edition}", get(hear_live).post(say_live))
        .route("/files/{id}/live/{edition}/{seat}", axum::routing::delete(leave_live))
        .route("/files/{id}/editions", get(filing_editions).post(save_edition))
        .route("/files/{id}/edition", axum::routing::put(use_edition))
        .route("/files/{id}/hold", axum::routing::put(hold).delete(let_go))
        .route("/files/{id}/freeze", axum::routing::put(freeze).delete(unfreeze))
        .route("/files/{id}/offer", post(offer_filing))
        .route("/files/{id}/marks", get(mark_counts))
        .route("/files/{id}/in-pdf", get(in_pdf).post(bring_in))
        .route("/files/{id}/marked", get(marked))
        .route("/files/{id}/review", get(review))
        .route("/files/{id}/forward", get(behind).post(carry))
        .route("/files/{id}/marks/{page}", get(marks).post(change_marks))
        .route("/files/{id}/marks/{page}/{mark}/history", get(mark_history))
        .route("/files/{id}/scales/{page}", get(scales).put(save_scales))
        .route("/files/{id}/scales/{page}/written", get(written_scales))
        .route(
            "/things/{id}/sizing",
            get(get_sizing).put(set_sizing).delete(clear_sizing),
        )
        .layer(axum::extract::DefaultBodyLimit::max(MAX_DIRECT_BYTES))
        .with_state(service)
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    tags: String,
}

#[derive(Deserialize)]
struct UploadQuery {
    #[serde(default)]
    filename: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    shared: bool,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    file_tags: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    folder: String,
    #[serde(default)]
    edition: String,
    #[serde(default)]
    issued: String,
}

/// How the bytes of a request come.
#[derive(Deserialize)]
struct Sent {
    /// They came in pieces before; the body is empty. `set`: several files
    /// did, and the body lists them as [`SentFile`]s.
    transfer: Option<String>,
}

impl Sent {
    fn incoming(&self, body: Bytes) -> Result<Incoming, SesError> {
        match &self.transfer {
            Some(set) if set == "set" => {
                let files: Vec<SentFile> = serde_json::from_slice(&body).map_err(|e| SesError::Invalid(format!("The list of files cannot be read: {e}")))?;
                let files = files.into_iter().map(|f| Ok((f.path, f.transfer.parse()?)));
                Ok(Incoming::Set(files.collect::<Result<_, SesError>>()?))
            }
            Some(id) => Ok(Incoming::Transfer(id.parse()?)),
            None => Ok(Incoming::Bytes(body.to_vec())),
        }
    }
}

impl UploadQuery {
    fn meta(&self) -> UploadMeta {
        UploadMeta {
            filename: self.filename.clone(),
            title: self.title.clone(),
            shared: self.shared,
            tags: self.tags.clone(),
            file_tags: self.file_tags.clone(),
            note: self.note.clone(),
            folder: self.folder.clone(),
            edition: self.edition.clone(),
            issued: self.issued.clone(),
        }
    }
}

async fn list_docs(
    State(s): S,
    Extension(p): Who,
    Query(q): Query<SearchQuery>,
) -> Result<Json<Vec<DocDto>>, SesError> {
    blocking(s, move |svc| svc.docs(&p, &q.q)).await
}

async fn upload_shared(
    State(s): S,
    Extension(p): Who,
    Query(q): Query<UploadQuery>,
    Query(sent): Query<Sent>,
    body: Bytes,
) -> Result<(StatusCode, Json<DocDto>), SesError> {
    let meta = q.meta();
    let from = sent.incoming(body)?;
    let out = blocking_raw(s, move |svc| svc.upload_shared(&p, &meta, from)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn get_doc(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<DocDto>, SesError> {
    blocking(s, move |svc| svc.doc(&p, id)).await
}

async fn update_doc(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<DocDraft>,
) -> Result<Json<DocDto>, SesError> {
    let version = expect.version.unwrap_or(0);
    blocking(s, move |svc| svc.update_doc(&p, id, version, &body)).await
}

/// Which file of a set. Left out: the main one.
#[derive(Deserialize)]
struct WhichPart {
    #[serde(default)]
    part: usize,
}

async fn open_file(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(which): Query<WhichPart>,
    asked: HeaderMap,
) -> Result<Response, SesError> {
    let file = blocking_raw(s.clone(), move |svc| svc.open_part(&p, id, which.part)).await?;
    // The bytes under one hash never change, so the hash is the tag.
    let tag = format!("\"{}\"", file.sha256);
    let (status, part) = match range::wanted(&asked, &tag, file.size) {
        Wanted::Unchanged => {
            return Ok((StatusCode::NOT_MODIFIED, [(header::ETAG, tag)]).into_response());
        }
        Wanted::Nowhere => {
            let size = format!("bytes */{}", file.size);
            return Ok((StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, size)]).into_response());
        }
        Wanted::Whole => (StatusCode::OK, 0..file.size),
        Wanted::Part(part) => (StatusCode::PARTIAL_CONTENT, part),
    };
    let mut answer = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, &file.media)
        .header(header::CONTENT_DISPOSITION, store::disposition(&file.filename))
        // A browser must not guess another type and run it.
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, tag)
        .header(header::CONTENT_LENGTH, part.end - part.start);
    if status == StatusCode::PARTIAL_CONTENT {
        let place = format!("bytes {}-{}/{}", part.start, part.end - 1, file.size);
        answer = answer.header(header::CONTENT_RANGE, place);
    }
    // A piece at a time, so a large file is never all in memory.
    let file = Arc::new(file);
    let pieces = futures_util::stream::try_unfold(part, move |left| {
        let (s, file) = (s.clone(), file.clone());
        async move {
            if left.is_empty() {
                return Ok(None);
            }
            let (from, len) = (left.start, (left.end - left.start).min(1 << 20));
            let piece = blocking_raw(s, move |svc| svc.read_part(&file, from, len)).await?;
            if piece.len() as u64 != len {
                return Err(SesError::Internal("the stored file is shorter than its record".into()));
            }
            Ok(Some((Bytes::from(piece), from + len..left.end)))
        }
    });
    answer
        .body(Body::from_stream(pieces))
        .map_err(|e| SesError::Internal(e.to_string()))
}

async fn begin_transfer(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<TransferStart>,
) -> Result<(StatusCode, Json<TransferDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.begin_transfer(&p, body.size)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn get_transfer(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<String>,
) -> Result<Json<TransferDto>, SesError> {
    let id: UploadId = id.parse()?;
    blocking(s, move |svc| svc.transfer(&p, id)).await
}

#[derive(Deserialize)]
struct Offset {
    offset: u64,
}

async fn append_transfer(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<String>,
    Query(at): Query<Offset>,
    body: Bytes,
) -> Result<Json<TransferDto>, SesError> {
    let id: UploadId = id.parse()?;
    blocking(s, move |svc| svc.append_transfer(&p, id, at.offset, &body)).await
}

async fn cancel_transfer(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<String>,
) -> Result<StatusCode, SesError> {
    let id: UploadId = id.parse()?;
    blocking_raw(s, move |svc| svc.cancel_transfer(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A small picture of an edition, PNG or JPEG.
async fn picture(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Response, SesError> {
    let picture = blocking_raw(s, move |svc| svc.picture(&p, id)).await?;
    let media = if picture.starts_with(&[0xFF, 0xD8]) { "image/jpeg" } else { "image/png" };
    Ok(([(header::CONTENT_TYPE, media)], picture).into_response())
}

async fn search(State(s): S, Extension(p): Who, Query(q): Query<SearchQuery>) -> Result<Json<SearchDto>, SesError> {
    blocking(s, move |svc| svc.search(&p, None, &q.q)).await
}

async fn search_project(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<SearchDto>, SesError> {
    blocking(s, move |svc| svc.search(&p, Some(id), &q.q)).await
}

async fn sheets(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<SheetsDto>, SesError> {
    blocking(s, move |svc| svc.sheets(&p, id)).await
}

#[derive(Deserialize)]
struct HowDrawn {
    #[serde(default)]
    bare: bool,
}

async fn tile(
    State(s): S,
    Extension(p): Who,
    Path((id, page, level, x, y)): Path<(NodeRef, u32, u32, u32, u32)>,
    Query(how): Query<HowDrawn>,
) -> Result<Response, SesError> {
    let png = blocking_raw(s, move |svc| svc.tile(&p, id, page, level, [x, y], how.bare)).await?;
    Ok(([(header::CONTENT_TYPE, "image/png")], png.as_ref().clone()).into_response())
}

async fn products(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<CatalogProduct>>, SesError> {
    blocking(s, move |svc| svc.products_of(&p, id)).await
}

async fn create_product(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<ProductBody>,
) -> Result<(StatusCode, Json<CatalogProduct>), SesError> {
    let out = blocking_raw(s, move |svc| svc.create_product(&p, id, &body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn update_product(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<ProductBody>,
) -> Result<Json<CatalogProduct>, SesError> {
    let version = expect.version.unwrap_or(0);
    blocking(s, move |svc| svc.update_product(&p, id, version, &body)).await
}

async fn delete_product(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_product(&p, id, expect.version)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn project_files(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<FileList>, SesError> {
    blocking(s, move |svc| svc.files_of(&p, id, &q.q, &q.tags)).await
}

async fn copy_to_project(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<CopyTo>,
) -> Result<(StatusCode, Json<Vec<ProjectFile>>), SesError> {
    let out = blocking_raw(s, move |svc| svc.copy_to_project(&p, id, &body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn move_files(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<MoveFiles>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.move_files(&p, id, &body)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn move_folder(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<MoveFolder>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.move_folder(&p, id, &body)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn doc_editions(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Json<Vec<EditionDto>>, SesError> {
    blocking(s, move |svc| svc.editions(&p, id)).await
}

async fn add_edition(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(meta): Query<NewEdition>,
    Query(sent): Query<Sent>,
    body: Bytes,
) -> Result<(StatusCode, Json<DocDto>), SesError> {
    let from = sent.incoming(body)?;
    let out = blocking_raw(s, move |svc| svc.add_edition(&p, id, &meta, from)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn get_edition(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Json<EditionDto>, SesError> {
    blocking(s, move |svc| svc.edition(&p, id)).await
}

async fn update_edition(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<EditionDraft>,
) -> Result<Json<EditionDto>, SesError> {
    let version = expect.version.unwrap_or(0);
    blocking(s, move |svc| svc.update_edition(&p, id, version, &body)).await
}

async fn filing_editions(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Json<Vec<EditionDto>>, SesError> {
    blocking(s, move |svc| svc.editions_of_filing(&p, id)).await
}

async fn save_edition(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(meta): Query<NewEdition>,
    Query(sent): Query<Sent>,
    body: Bytes,
) -> Result<(StatusCode, Json<Saved>), SesError> {
    let from = sent.incoming(body)?;
    let out = blocking_raw(s, move |svc| svc.save_edition(&p, id, &meta, from)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

#[derive(Deserialize)]
struct CitedQuery {
    code: String,
    #[serde(default)]
    page: String,
    /// The calculation, when it is saved.
    #[serde(default)]
    sheet: String,
}

async fn cited(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>, Query(q): Query<CitedQuery>) -> Result<Json<CitedDto>, SesError> {
    blocking(s, move |svc| svc.cited(&p, id, &q.code, &q.page, q.sheet.parse().ok())).await
}

async fn submittal(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>, Query(ask): Query<SubmittalAsk>) -> Result<Json<SubmittalDto>, SesError> {
    blocking(s, move |svc| svc.submittal(&p, id, ask.all)).await
}

async fn submittal_pdf(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>, Query(ask): Query<SubmittalAsk>) -> Result<Response, SesError> {
    let pdf = blocking_raw(s, move |svc| svc.submittal_pdf(&p, id, &ask)).await?;
    Ok(([(header::CONTENT_TYPE, "application/pdf"), (header::CACHE_CONTROL, "no-store")], pdf).into_response())
}

async fn keep_submittal(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>, Json(ask): Json<SubmittalAsk>) -> Result<Json<ProjectFile>, SesError> {
    blocking(s, move |svc| svc.keep_submittal(&p, id, &ask)).await
}

async fn filing_uses(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Json<Vec<UseDto>>, SesError> {
    blocking(s, move |svc| svc.uses_of_filing(&p, id)).await
}

async fn doc_uses(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Json<Vec<UseDto>>, SesError> {
    blocking(s, move |svc| svc.uses_of_doc(&p, id)).await
}

async fn hold(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Json<ProjectFile>, SesError> {
    blocking(s, move |svc| svc.hold(&p, id)).await
}

async fn let_go(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Json<ProjectFile>, SesError> {
    blocking(s, move |svc| svc.let_go(&p, id)).await
}

async fn freeze(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Json<ProjectFile>, SesError> {
    blocking(s, move |svc| svc.freeze(&p, id)).await
}

async fn unfreeze(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Json<ProjectFile>, SesError> {
    blocking(s, move |svc| svc.unfreeze(&p, id)).await
}

async fn use_edition(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<UseEdition>,
) -> Result<Json<ProjectFile>, SesError> {
    let version = expect.version.unwrap_or(0);
    blocking(s, move |svc| svc.use_edition(&p, id, version, body.edition)).await
}

async fn list_offers(State(s): S, Extension(p): Who) -> Result<Json<Vec<OfferDto>>, SesError> {
    blocking(s, move |svc| svc.offers(&p)).await
}

async fn make_offer(
    State(s): S,
    Extension(p): Who,
    Query(offer): Query<NewOffer>,
    Query(sent): Query<Sent>,
    body: Bytes,
) -> Result<(StatusCode, Json<OfferDto>), SesError> {
    let from = sent.incoming(body)?;
    let out = blocking_raw(s, move |svc| svc.offer(&p, &offer, from)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn offer_filing(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<NewOffer>,
) -> Result<(StatusCode, Json<OfferDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.offer_filing(&p, id, &body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn answer_offer(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<OfferAnswer>,
) -> Result<Json<OfferDto>, SesError> {
    let version = expect.version.unwrap_or(0);
    blocking(s, move |svc| svc.answer_offer(&p, id, version, &body)).await
}

async fn upload_to_project(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(q): Query<UploadQuery>,
    Query(sent): Query<Sent>,
    body: Bytes,
) -> Result<(StatusCode, Json<ProjectFile>), SesError> {
    let meta = q.meta();
    let from = sent.incoming(body)?;
    let out = blocking_raw(s, move |svc| svc.upload_to_project(&p, id, &meta, from)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn project_products(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<CatalogProduct>>, SesError> {
    blocking(s, move |svc| svc.products_for_project(&p, id)).await
}

async fn get_filing(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<ProjectFile>, SesError> {
    blocking(s, move |svc| svc.filing(&p, id)).await
}

async fn update_filing(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<FilingDraft>,
) -> Result<Json<ProjectFile>, SesError> {
    let version = expect.version.unwrap_or(0);
    blocking(s, move |svc| svc.update_filing(&p, id, version, &body)).await
}

async fn unfile(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.unfile(&p, id, expect.version)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The edition a sheet is of. Left out: the one the project is at.
#[derive(serde::Deserialize)]
struct AtEdition {
    edition: Option<NodeRef>,
}

async fn mark_counts(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(at): Query<AtEdition>,
) -> Result<Json<Vec<(u32, usize)>>, SesError> {
    blocking(s, move |svc| svc.mark_counts(&p, id, at.edition)).await
}

async fn marks(
    State(s): S,
    Extension(p): Who,
    Path((id, page)): Path<(NodeRef, u32)>,
    Query(at): Query<AtEdition>,
) -> Result<Json<PageMarks>, SesError> {
    blocking(s, move |svc| svc.marks(&p, id, at.edition, page)).await
}

async fn symbols(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Json<Vec<Kept>>, SesError> {
    blocking(s, move |svc| svc.symbols(&p, id)).await
}

async fn symbol_history(
    State(s): S,
    Extension(p): Who,
    Path((project, symbol)): Path<(NodeRef, NodeRef)>,
) -> Result<Json<Vec<SymbolVersion>>, SesError> {
    blocking(s, move |svc| svc.symbol_history(&p, project, symbol)).await
}

async fn save_symbol(
    State(s): S,
    Extension(p): Who,
    Path((project, symbol)): Path<(NodeRef, NodeRef)>,
    Query(v): Query<ExpectVersion>,
    Json(body): Json<SaveSymbol>,
) -> Result<Json<Kept>, SesError> {
    blocking(s, move |svc| svc.save_symbol(&p, project, symbol, v.version.unwrap_or(0), body)).await
}

#[derive(Deserialize)]
struct HearQuery {
    seat: u32,
    #[serde(default)]
    after: u64,
}

/// Held until someone else on the set moves (ADR 0204).
async fn hear_live(
    State(s): S,
    Extension(p): Who,
    Path((id, edition)): Path<(NodeRef, NodeRef)>,
    Query(q): Query<HearQuery>,
) -> Result<Json<Live>, SesError> {
    let who = p.clone();
    blocking_raw(s.clone(), move |svc| svc.may_hear(&who, id, edition)).await?;
    Ok(Json(s.hear_live(&p, id, edition, q.seat, q.after).await))
}

async fn say_live(
    State(s): S,
    Extension(p): Who,
    Path((id, edition)): Path<(NodeRef, NodeRef)>,
    Json(body): Json<Seat>,
) -> Result<Json<Taken>, SesError> {
    blocking(s, move |svc| svc.say_live(&p, id, edition, body)).await
}

async fn leave_live(State(s): S, Extension(p): Who, Path((id, edition, seat)): Path<(NodeRef, NodeRef, u32)>) -> StatusCode {
    s.leave_live(&p, id, edition, seat);
    StatusCode::NO_CONTENT
}

async fn in_pdf(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>, Query(at): Query<AtEdition>) -> Result<Json<InPdf>, SesError> {
    blocking(s, move |svc| svc.in_pdf(&p, id, at.edition)).await
}

async fn bring_in(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>, Query(at): Query<AtEdition>) -> Result<Json<InPdf>, SesError> {
    blocking(s, move |svc| svc.bring_in(&p, id, at.edition)).await
}

async fn marked(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>, Query(at): Query<AtEdition>) -> Result<Response, SesError> {
    let pdf = blocking_raw(s, move |svc| svc.with_marks(&p, id, at.edition)).await?;
    Ok(([(header::CONTENT_TYPE, "application/pdf"), (header::CACHE_CONTROL, "no-store")], pdf).into_response())
}

async fn review(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>, Query(at): Query<AtEdition>) -> Result<Json<Review>, SesError> {
    blocking(s, move |svc| svc.review(&p, id, at.edition)).await
}

async fn behind(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>, Query(at): Query<AtEdition>) -> Result<Json<Behind>, SesError> {
    blocking(s, move |svc| svc.behind(&p, id, at.edition)).await
}

async fn carry(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>, Query(at): Query<AtEdition>, Json(body): Json<Carry>) -> Result<Json<CarriedMarks>, SesError> {
    blocking(s, move |svc| svc.carry(&p, id, at.edition, &body)).await
}

async fn mark_history(
    State(s): S,
    Extension(p): Who,
    Path((id, page, mark)): Path<(NodeRef, u32, NodeRef)>,
) -> Result<Json<Vec<MarkVersion>>, SesError> {
    blocking(s, move |svc| svc.mark_history(&p, id, page, mark)).await
}

async fn change_marks(
    State(s): S,
    Extension(p): Who,
    Path((id, page)): Path<(NodeRef, u32)>,
    Query(at): Query<AtEdition>,
    Json(body): Json<Vec<Change>>,
) -> Result<Json<Changed>, SesError> {
    blocking(s, move |svc| svc.change_marks(&p, id, at.edition, page, &body)).await
}

async fn scales(
    State(s): S,
    Extension(p): Who,
    Path((id, page)): Path<(NodeRef, u32)>,
    Query(at): Query<AtEdition>,
) -> Result<Json<ScalesDto>, SesError> {
    blocking(s, move |svc| svc.scales(&p, id, at.edition, page)).await
}

async fn save_scales(
    State(s): S,
    Extension(p): Who,
    Path((id, page)): Path<(NodeRef, u32)>,
    Query(at): Query<AtEdition>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<SheetScales>,
) -> Result<Json<ScalesDto>, SesError> {
    let version = expect.version.unwrap_or(0);
    blocking(s, move |svc| svc.save_scales(&p, id, at.edition, page, version, &body)).await
}

async fn written_scales(
    State(s): S,
    Extension(p): Who,
    Path((id, page)): Path<(NodeRef, u32)>,
    Query(at): Query<AtEdition>,
) -> Result<Json<Vec<f64>>, SesError> {
    blocking(s, move |svc| svc.written_scales(&p, id, at.edition, page)).await
}

async fn get_sizing(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<Option<SizingDto>>, SesError> {
    blocking(s, move |svc| svc.sizing(&p, id)).await
}

async fn set_sizing(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<SetSizing>,
) -> Result<Json<SizingDto>, SesError> {
    let version = expect.version.unwrap_or(0);
    blocking(s, move |svc| svc.set_sizing(&p, id, body.product, version)).await
}

async fn clear_sizing(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
) -> Result<StatusCode, SesError> {
    let version = expect.version.unwrap_or(0);
    blocking_raw(s, move |svc| svc.clear_sizing(&p, id, version)).await?;
    Ok(StatusCode::NO_CONTENT)
}
