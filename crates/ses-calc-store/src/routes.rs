//! `/api/calc`: calc nodes, independent of which suite shows them.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use ses_calc::MethodInfo;
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{ExpectVersion, NodeRef, Principal, SesError};

use crate::CalcStore;
use crate::dto::*;

type S = State<Arc<CalcStore>>;

pub fn router(store: Arc<CalcStore>) -> Router {
    Router::new()
        .route("/methods", get(methods))
        .route("/methods/{id}/schema", get(schema))
        .route("/methods/{id}/sketch", post(sketch))
        .route("/projects/{id}/nodes", get(list).post(create))
        .route("/nodes/{id}", get(get_node).put(save).delete(delete))
        .route("/nodes/{id}/history", get(history))
        .route("/nodes/{id}/upgrade", get(upgrade_preview).post(upgrade))
        .route("/nodes/{id}/issue", post(issue))
        .route("/sources/{id}/dependents", get(dependents))
        .with_state(store)
}

async fn methods(State(s): S) -> Json<Vec<MethodInfo>> {
    Json(s.methods())
}

async fn schema(
    State(s): S,
    Path(id): Path<String>,
) -> Result<Json<ses_calc::Schema>, SesError> {
    blocking(s, move |st| st.schema(&id)).await
}

async fn sketch(
    State(s): S,
    Path(id): Path<String>,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<ses_calc::Sketch>, SesError> {
    blocking(s, move |st| st.sketch(&id, &input)).await
}

async fn list(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<CalcNodeDto>>, SesError> {
    blocking(s, move |st| st.list(&p, id)).await
}

async fn create(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(body): Json<NewNode>,
) -> Result<(StatusCode, Json<CalcNodeDto>), SesError> {
    let node = blocking_raw(s, move |st| st.create(&p, id, body)).await?;
    Ok((StatusCode::CREATED, Json(node)))
}

async fn get_node(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<CalcNodeDto>, SesError> {
    blocking(s, move |st| st.get(&p, id)).await
}

async fn save(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<SaveNode>,
) -> Result<Json<CalcNodeDto>, SesError> {
    blocking(s, move |st| st.save(&p, id, body, expect)).await
}

async fn delete(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |st| st.delete(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn history(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<HistoryEntryDto>>, SesError> {
    blocking(s, move |st| st.history(&p, id)).await
}

async fn upgrade_preview(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<UpgradePreviewDto>, SesError> {
    blocking(s, move |st| st.upgrade_preview(&p, id)).await
}

async fn upgrade(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
) -> Result<Json<CalcNodeDto>, SesError> {
    blocking(s, move |st| st.upgrade(&p, id, expect)).await
}

async fn issue(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(body): Json<IssueBody>,
) -> Result<Json<CalcNodeDto>, SesError> {
    blocking(s, move |st| st.issue(&p, id, body)).await
}

async fn dependents(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<DependentDto>>, SesError> {
    blocking(s, move |st| st.dependents_of(&p, id)).await
}
