//! The node editor's routes (ADR 0038, step G3), mounted at `/api/graph`.
//!
//! The scene is read-only view state: it is built for each request from
//! the sources the composition root lists, and never stored. Edits go to
//! the suite that owns the link (step G5).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::{Deserialize, Serialize};
use ses_graphview::{AxisDecl, DrawnLink, GraphHub, LinkDecl, SceneReply, SceneRequest};
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{EdgeId, NodeRef, Principal, SesError};

#[derive(Serialize)]
struct Declarations {
    suites: Vec<&'static str>,
    axes: Vec<AxisDecl>,
    links: Vec<LinkDecl>,
}

pub fn router(hub: Arc<GraphHub>) -> Router {
    Router::new()
        .route("/declarations", get(declarations))
        .route("/projects/{id}/scene", post(scene))
        .route("/projects/{id}/offers", post(offers))
        .route("/projects/{id}/links", post(link))
        .route("/projects/{id}/unlink", post(unlink))
        .with_state(hub)
}

async fn declarations(State(hub): State<Arc<GraphHub>>) -> Json<Declarations> {
    let (axes, links) = hub.declarations();
    Json(Declarations {
        suites: hub.suites(),
        axes,
        links,
    })
}

async fn scene(
    State(hub): State<Arc<GraphHub>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(req): Json<SceneRequest>,
) -> Result<Json<SceneReply>, SesError> {
    blocking(hub, move |hub| hub.scene(&p, id, &req)).await
}

#[derive(Deserialize)]
struct Ends {
    from: NodeRef,
    to: NodeRef,
}

/// What a person may draw from one card to another.
async fn offers(
    State(hub): State<Arc<GraphHub>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(ends): Json<Ends>,
) -> Result<Json<Vec<LinkDecl>>, SesError> {
    blocking(hub, move |hub| hub.offers(&p, id, ends.from, ends.to)).await
}

/// Draw a link; the suite that owns its kind decides.
async fn link(
    State(hub): State<Arc<GraphHub>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(drawn): Json<DrawnLink>,
) -> Result<StatusCode, SesError> {
    blocking_raw(hub, move |hub| hub.link(&p, id, &drawn)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Unlink {
    edge: EdgeId,
}

/// Take a link away; the suite that owns its kind decides.
async fn unlink(
    State(hub): State<Arc<GraphHub>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(body): Json<Unlink>,
) -> Result<StatusCode, SesError> {
    blocking_raw(hub, move |hub| hub.unlink(&p, id, body.edge)).await?;
    Ok(StatusCode::NO_CONTENT)
}
