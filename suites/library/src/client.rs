//! Typed calls to this suite's HTTP API (feature `client`).

use std::fmt::Display;

use ses_ports::client::{ApiClient, ApiError};
use ses_ports::{CatalogProduct, ExpectVersion, NodeRef};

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

pub async fn upload_to_project(
    api: &ApiClient,
    project: NodeRef,
    meta: &UploadMeta,
    bytes: Vec<u8>,
) -> Result<ProjectFile, ApiError> {
    api.post_raw(
        &upload_path(&format!("{BASE}/projects/{project}/uploads"), meta),
        "application/octet-stream",
        bytes,
    )
    .await
}

pub async fn upload_shared(
    api: &ApiClient,
    meta: &UploadMeta,
    bytes: Vec<u8>,
) -> Result<DocDto, ApiError> {
    api.post_raw(
        &upload_path(&format!("{BASE}/uploads"), meta),
        "application/octet-stream",
        bytes,
    )
    .await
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
