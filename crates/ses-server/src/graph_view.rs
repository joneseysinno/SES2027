//! The node editor's routes (ADR 0038, step G3), mounted at `/api/graph`.
//!
//! The scene is read-only view state: it is built for each request from
//! the sources the composition root lists, and never stored. Edits go to
//! the suite that owns the link (step G5). Saved views are kept per
//! project (`ses_graphview::views`).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde::{Deserialize, Serialize};
use ses_graphview::views::{self, SavedView};
use ses_graphview::{AxisDecl, DrawnLink, GraphHub, LinkDecl, SceneReply, SceneRequest};
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{ChangeLog, EdgeId, Graph, NodeRef, Principal, SesError};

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
        .route("/projects/{id}/model", post(model))
        .route("/projects/{id}/offers", post(offers))
        .route("/projects/{id}/links", post(link))
        .route("/projects/{id}/unlink", post(unlink))
        .route("/projects/{id}/around/{node}", get(around))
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

/// The project's graph as places and links, for the 3D graph editor
/// (ADR 0110): the same request as the scene, no layout in the reply.
async fn model(
    State(hub): State<Arc<GraphHub>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(req): Json<SceneRequest>,
) -> Result<Json<ses_graph3d::GraphModel>, SesError> {
    blocking(hub, move |hub| hub.model(&p, id, &req)).await
}

/// One node and everything one step from it (the drafting window's right
/// click).
async fn around(
    State(hub): State<Arc<GraphHub>>,
    Extension(p): Extension<Principal>,
    Path((id, node)): Path<(NodeRef, NodeRef)>,
) -> Result<Json<ses_ports::describe::Around>, SesError> {
    blocking(hub, move |hub| hub.around(&p, id, node)).await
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

/// What the saved-view routes need.
pub struct Views {
    pub hub: Arc<GraphHub>,
    pub graph: Arc<dyn Graph>,
    pub changes: Arc<dyn ChangeLog>,
}

/// `/api/graph/projects/{id}/views`: list and save; `.../views/{view}`:
/// delete. Anyone who can read the project may keep views of it.
pub fn views_router(state: Arc<Views>) -> Router {
    Router::new()
        .route("/projects/{id}/views", get(list_views).post(save_view))
        .route("/projects/{id}/views/{view}", delete(delete_view))
        .with_state(state)
}

async fn list_views(
    State(s): State<Arc<Views>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<SavedView>>, SesError> {
    blocking(s, move |s| {
        s.hub.readable(&p, id)?;
        views::list(s.graph.as_ref(), id)
    })
    .await
}

async fn save_view(
    State(s): State<Arc<Views>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(view): Json<SavedView>,
) -> Result<Json<SavedView>, SesError> {
    blocking(s, move |s| {
        s.hub.readable(&p, id)?;
        views::save(s.graph.as_ref(), s.changes.as_ref(), id, &view)
    })
    .await
}

async fn delete_view(
    State(s): State<Arc<Views>>,
    Extension(p): Extension<Principal>,
    Path((id, view)): Path<(NodeRef, NodeRef)>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |s| {
        s.hub.readable(&p, id)?;
        views::delete(s.graph.as_ref(), s.changes.as_ref(), id, view)
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
