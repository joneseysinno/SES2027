//! Typed calls to this suite's HTTP API (feature `client`).

use std::fmt::Display;

use ses_ports::NodeRef;
use ses_ports::client::{ApiClient, ApiError};

use crate::dto::*;
use crate::geom::V3;

pub const BASE: &str = "/api/draft";

pub fn assemblies(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/assemblies")
}

pub fn assembly(id: impl Display) -> String {
    format!("{BASE}/assemblies/{id}")
}

/// Marks are letters, digits and dashes in practice; escape the rest so a
/// mark can never change the path.
fn part(id: NodeRef, mark: &str) -> String {
    let mut m = String::new();
    for b in mark.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' {
            m.push(b as char);
        } else {
            m.push_str(&format!("%{b:02X}"));
        }
    }
    format!("{}/parts/{m}", assembly(id))
}

pub async fn starters(api: &ApiClient) -> Result<Vec<StarterDto>, ApiError> {
    api.get(&format!("{BASE}/starters")).await
}

pub async fn list(api: &ApiClient, project: NodeRef) -> Result<Vec<AssemblySummary>, ApiError> {
    api.get(&assemblies(project)).await
}

pub async fn create(
    api: &ApiClient,
    project: NodeRef,
    body: &NewAssembly,
) -> Result<AssemblyDto, ApiError> {
    api.post(&assemblies(project), body).await
}

pub async fn get(api: &ApiClient, id: NodeRef) -> Result<AssemblyDto, ApiError> {
    api.get(&assembly(id)).await
}

pub async fn save(
    api: &ApiClient,
    id: NodeRef,
    body: &SaveAssembly,
) -> Result<AssemblyDto, ApiError> {
    api.put(&assembly(id), body).await
}

pub async fn delete(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&assembly(id)).await
}

pub async fn relations(api: &ApiClient, id: NodeRef) -> Result<RelationsDto, ApiError> {
    api.get(&format!("{}/relations", assembly(id))).await
}

pub async fn view(api: &ApiClient, id: NodeRef, spacing: Option<f64>) -> Result<ViewDto, ApiError> {
    match spacing {
        Some(s) => api.get(&format!("{}/view?spacing={s}", assembly(id))).await,
        None => api.get(&format!("{}/view", assembly(id))).await,
    }
}

pub async fn slice(
    api: &ApiClient,
    id: NodeRef,
    body: &SliceRequest,
) -> Result<SliceDto, ApiError> {
    api.post(&format!("{}/slice", assembly(id)), body).await
}

pub async fn similar(
    api: &ApiClient,
    id: NodeRef,
    body: &SimilarQuery,
) -> Result<Vec<SimilarHit>, ApiError> {
    api.post(&format!("{}/similar", assembly(id)), body).await
}

pub async fn move_part(
    api: &ApiClient,
    id: NodeRef,
    mark: &str,
    revision: u32,
    by: V3,
) -> Result<AssemblyDto, ApiError> {
    api.post(
        &format!("{}/move", part(id, mark)),
        &MovePart { revision, by },
    )
    .await
}

pub async fn edit_part(
    api: &ApiClient,
    id: NodeRef,
    mark: &str,
    body: &EditPart,
) -> Result<AssemblyDto, ApiError> {
    api.patch(&part(id, mark), body).await
}

// --- building drafting ----------------------------------------------------

pub fn library_path() -> String {
    format!("{BASE}/library")
}

pub fn drawings_path(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/drawings")
}

pub fn drawing_path(id: impl Display) -> String {
    format!("{BASE}/drawings/{id}")
}

pub async fn library(api: &ApiClient) -> Result<Vec<LibraryEntry>, ApiError> {
    api.get(&library_path()).await
}

pub async fn add_library_item(
    api: &ApiClient,
    body: &SaveLibraryItem,
) -> Result<LibraryEntry, ApiError> {
    api.post(&library_path(), body).await
}

pub async fn save_library_item(
    api: &ApiClient,
    id: NodeRef,
    body: &SaveLibraryItem,
) -> Result<LibraryEntry, ApiError> {
    api.put(&format!("{}/{id}", library_path()), body).await
}

pub async fn delete_library_item(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&format!("{}/{id}", library_path())).await
}

pub async fn create_drawing(
    api: &ApiClient,
    project: NodeRef,
    body: &NewDrawing,
) -> Result<DrawingDto, ApiError> {
    api.post(&drawings_path(project), body).await
}

pub async fn get_drawing(api: &ApiClient, id: NodeRef) -> Result<DrawingDto, ApiError> {
    api.get(&drawing_path(id)).await
}

pub async fn save_drawing(
    api: &ApiClient,
    id: NodeRef,
    body: &SaveDrawing,
) -> Result<DrawingDto, ApiError> {
    api.put(&drawing_path(id), body).await
}

pub async fn delete_drawing(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&drawing_path(id)).await
}
