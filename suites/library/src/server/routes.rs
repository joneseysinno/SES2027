//! Routes mounted at `/api/library`.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{CatalogProduct, ExpectVersion, NodeRef, Principal, SesError};

use super::LibraryService;
use super::store;
use crate::MAX_FILE_BYTES;
use crate::dto::*;
use crate::markup::{Change, Changed, PageMarks, ScalesDto, SheetScales};

type S = State<Arc<LibraryService>>;
type Who = Extension<Principal>;

pub fn router(service: Arc<LibraryService>) -> Router {
    Router::new()
        .route("/docs", get(list_docs))
        .route("/uploads", post(upload_shared))
        .route("/docs/{id}", get(get_doc).patch(update_doc))
        .route("/docs/{id}/file", get(open_doc))
        .route("/docs/{id}/sheets", get(doc_sheets))
        .route("/docs/{id}/sheets/{page}/{level}/{x}/{y}", get(doc_tile))
        .route(
            "/docs/{id}/products",
            get(doc_products).post(create_product),
        )
        .route(
            "/products/{id}",
            axum::routing::put(update_product).delete(delete_product),
        )
        .route("/projects/{id}/files", get(project_files).post(file_on))
        .route("/projects/{id}/uploads", post(upload_to_project))
        .route("/projects/{id}/products", get(project_products))
        .route(
            "/files/{id}",
            get(get_filing).patch(update_filing).delete(unfile),
        )
        .route("/files/{id}/marks", get(mark_counts))
        .route("/files/{id}/marks/{page}", get(marks).post(change_marks))
        .route("/files/{id}/scales/{page}", get(scales).put(save_scales))
        .route("/files/{id}/scales/{page}/written", get(written_scales))
        .route(
            "/things/{id}/sizing",
            get(get_sizing).put(set_sizing).delete(clear_sizing),
        )
        .layer(axum::extract::DefaultBodyLimit::max(MAX_FILE_BYTES))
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
    media: String,
    #[serde(default)]
    shared: bool,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    file_tags: String,
    #[serde(default)]
    note: String,
}

impl UploadQuery {
    fn meta(&self) -> UploadMeta {
        UploadMeta {
            filename: self.filename.clone(),
            title: self.title.clone(),
            media: self.media.clone(),
            shared: self.shared,
            tags: self.tags.clone(),
            file_tags: self.file_tags.clone(),
            note: self.note.clone(),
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
    body: Bytes,
) -> Result<(StatusCode, Json<DocDto>), SesError> {
    let meta = q.meta();
    let bytes = body.to_vec();
    let out = blocking_raw(s, move |svc| svc.upload_shared(&p, &meta, bytes)).await?;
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

async fn open_doc(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Response, SesError> {
    let (name, media, bytes) = blocking_raw(s, move |svc| svc.open(&p, id)).await?;
    Ok((
        [
            (header::CONTENT_TYPE, media),
            (header::CONTENT_DISPOSITION, store::disposition(&name)),
        ],
        bytes,
    )
        .into_response())
}

async fn doc_sheets(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<SheetsDto>, SesError> {
    blocking(s, move |svc| svc.sheets(&p, id)).await
}

async fn doc_tile(
    State(s): S,
    Extension(p): Who,
    Path((id, page, level, x, y)): Path<(NodeRef, u32, u32, u32, u32)>,
) -> Result<Response, SesError> {
    let png = blocking_raw(s, move |svc| svc.tile(&p, id, page, level, [x, y])).await?;
    Ok(([(header::CONTENT_TYPE, "image/png")], png.as_ref().clone()).into_response())
}

async fn doc_products(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<CatalogProduct>>, SesError> {
    blocking(s, move |svc| svc.products_of_doc(&p, id)).await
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

async fn file_on(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<FileOn>,
) -> Result<(StatusCode, Json<ProjectFile>), SesError> {
    let out = blocking_raw(s, move |svc| svc.file_on(&p, id, &body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn upload_to_project(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(q): Query<UploadQuery>,
    body: Bytes,
) -> Result<(StatusCode, Json<ProjectFile>), SesError> {
    let meta = q.meta();
    let bytes = body.to_vec();
    let out = blocking_raw(s, move |svc| svc.upload_to_project(&p, id, &meta, bytes)).await?;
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

async fn mark_counts(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<(u32, usize)>>, SesError> {
    blocking(s, move |svc| svc.mark_counts(&p, id)).await
}

async fn marks(
    State(s): S,
    Extension(p): Who,
    Path((id, page)): Path<(NodeRef, u32)>,
) -> Result<Json<PageMarks>, SesError> {
    blocking(s, move |svc| svc.marks(&p, id, page)).await
}

async fn change_marks(
    State(s): S,
    Extension(p): Who,
    Path((id, page)): Path<(NodeRef, u32)>,
    Json(body): Json<Vec<Change>>,
) -> Result<Json<Changed>, SesError> {
    blocking(s, move |svc| svc.change_marks(&p, id, page, &body)).await
}

async fn scales(
    State(s): S,
    Extension(p): Who,
    Path((id, page)): Path<(NodeRef, u32)>,
) -> Result<Json<ScalesDto>, SesError> {
    blocking(s, move |svc| svc.scales(&p, id, page)).await
}

async fn save_scales(
    State(s): S,
    Extension(p): Who,
    Path((id, page)): Path<(NodeRef, u32)>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<SheetScales>,
) -> Result<Json<ScalesDto>, SesError> {
    let version = expect.version.unwrap_or(0);
    blocking(s, move |svc| svc.save_scales(&p, id, page, version, &body)).await
}

async fn written_scales(
    State(s): S,
    Extension(p): Who,
    Path((id, page)): Path<(NodeRef, u32)>,
) -> Result<Json<Vec<f64>>, SesError> {
    blocking(s, move |svc| svc.written_scales(&p, id, page)).await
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
