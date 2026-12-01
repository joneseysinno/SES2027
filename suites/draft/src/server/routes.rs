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
        .route("/assemblies/{id}/slice", post(slice))
        .route("/assemblies/{id}/similar", post(similar))
        .route(
            "/assemblies/{id}/parts/{mark}",
            axum::routing::patch(edit_part),
        )
        .route("/assemblies/{id}/parts/{mark}/move", post(move_part))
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
