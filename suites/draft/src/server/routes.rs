use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{NodeRef, Principal, SesError};

use super::DraftService;
use crate::dto::*;

type S = State<Arc<DraftService>>;
type Who = Extension<Principal>;

/// Routes for the drafting suite, mounted at `/api/draft`. The caller's
/// `Principal` must already be in the request extensions.
pub fn router(service: Arc<DraftService>) -> Router {
    Router::new()
        .route("/starters", get(starters))
        .route("/projects/{id}/assemblies", get(list).post(create))
        .route("/assemblies/{id}", get(get_one).put(save).delete(delete))
        .route("/assemblies/{id}/relations", get(relations))
        .route("/assemblies/{id}/view", get(view))
        .route("/assemblies/{id}/scene", get(scene))
        .route("/assemblies/{id}/slice", post(slice))
        .route("/assemblies/{id}/similar", post(similar))
        .route(
            "/assemblies/{id}/parts/{mark}",
            axum::routing::patch(edit_part),
        )
        .route("/assemblies/{id}/parts/{mark}/move", post(move_part))
        .route("/library", get(library).post(add_library_item))
        .route(
            "/library/{id}",
            axum::routing::put(save_library_item).delete(delete_library_item),
        )
        .route("/projects/{id}/tree", get(get_tree).put(save_tree))
        .route("/projects/{id}/building", post(edit_building))
        .route("/projects/{id}/building/scene", get(building_scene))
        .route("/projects/{id}/sheets/{number}", get(sheet_svg))
        .route(
            "/projects/{id}/designs",
            get(list_designs).post(create_design),
        )
        .route(
            "/designs/{id}",
            get(get_design).put(save_design).delete(delete_design),
        )
        .with_state(service)
}

async fn starters(State(s): S) -> Json<Vec<StarterDto>> {
    Json(s.starters())
}

async fn list(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<Vec<AssemblySummary>>, SesError> {
    blocking(s, move |svc| svc.list(&p, project)).await
}

async fn create(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<NewAssembly>,
) -> Result<(StatusCode, Json<AssemblyDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.create(&p, project, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn get_one(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<AssemblyDto>, SesError> {
    blocking(s, move |svc| svc.get(&p, id)).await
}

async fn save(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SaveAssembly>,
) -> Result<Json<AssemblyDto>, SesError> {
    blocking(s, move |svc| svc.save(&p, id, body)).await
}

async fn delete(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn relations(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<RelationsDto>, SesError> {
    blocking(s, move |svc| svc.relations(&p, id)).await
}

#[derive(Deserialize)]
struct ViewQuery {
    #[serde(default)]
    spacing: Option<f64>,
}

async fn view(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(q): Query<ViewQuery>,
) -> Result<Json<ViewDto>, SesError> {
    blocking(s, move |svc| svc.view(&p, id, q.spacing)).await
}

async fn scene(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<ses_view::Scene>, SesError> {
    blocking(s, move |svc| svc.scene(&p, id)).await
}

async fn building_scene(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<ses_view::Scene>, SesError> {
    blocking(s, move |svc| svc.building_scene(&p, project)).await
}

async fn slice(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SliceRequest>,
) -> Result<Json<SliceDto>, SesError> {
    blocking(s, move |svc| svc.slice(&p, id, body)).await
}

async fn similar(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SimilarQuery>,
) -> Result<Json<Vec<SimilarHit>>, SesError> {
    blocking(s, move |svc| svc.similar(&p, id, body)).await
}

async fn edit_part(
    State(s): S,
    Extension(p): Who,
    Path((id, mark)): Path<(NodeRef, String)>,
    Json(body): Json<EditPart>,
) -> Result<Json<AssemblyDto>, SesError> {
    blocking(s, move |svc| svc.edit_part(&p, id, &mark, body)).await
}

async fn move_part(
    State(s): S,
    Extension(p): Who,
    Path((id, mark)): Path<(NodeRef, String)>,
    Json(body): Json<MovePart>,
) -> Result<Json<AssemblyDto>, SesError> {
    blocking(s, move |svc| svc.move_part(&p, id, &mark, body)).await
}

// --- building drafting ----------------------------------------------------

async fn library(State(s): S, Extension(p): Who) -> Result<Json<Vec<LibraryEntry>>, SesError> {
    blocking(s, move |svc| svc.library(&p)).await
}

async fn add_library_item(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<SaveLibraryItem>,
) -> Result<(StatusCode, Json<LibraryEntry>), SesError> {
    let out = blocking_raw(s, move |svc| svc.add_library_item(&p, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn save_library_item(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SaveLibraryItem>,
) -> Result<Json<LibraryEntry>, SesError> {
    blocking(s, move |svc| svc.save_library_item(&p, id, body)).await
}

async fn delete_library_item(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_library_item(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_tree(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<TreeDto>, SesError> {
    blocking(s, move |svc| svc.get_tree(&p, project)).await
}

async fn edit_building(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<BuildingEdit>,
) -> Result<Json<TreeDto>, SesError> {
    blocking(s, move |svc| svc.edit_building(&p, project, body)).await
}

async fn save_tree(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<SaveTree>,
) -> Result<Json<TreeDto>, SesError> {
    blocking(s, move |svc| svc.save_tree(&p, project, body)).await
}

/// One sheet of the project's set ("S-1") as an SVG document, for
/// documents and printing.
async fn sheet_svg(
    State(s): S,
    Extension(p): Who,
    Path((project, number)): Path<(NodeRef, String)>,
) -> Result<([(axum::http::header::HeaderName, &'static str); 1], String), SesError> {
    let svg = blocking_raw(s, move |svc| svc.sheet_svg(&p, project, &number)).await?;
    Ok(([(axum::http::header::CONTENT_TYPE, "image/svg+xml")], svg))
}

async fn list_designs(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<Vec<DesignSummary>>, SesError> {
    blocking(s, move |svc| svc.list_designs(&p, project)).await
}

async fn create_design(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<NewDesign>,
) -> Result<Json<DesignDto>, SesError> {
    blocking(s, move |svc| svc.create_design(&p, project, body)).await
}

async fn get_design(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<DesignDto>, SesError> {
    blocking(s, move |svc| svc.get_design(&p, id)).await
}

async fn save_design(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SaveDesign>,
) -> Result<Json<DesignDto>, SesError> {
    blocking(s, move |svc| svc.save_design(&p, id, body)).await
}

async fn delete_design(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_design(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
