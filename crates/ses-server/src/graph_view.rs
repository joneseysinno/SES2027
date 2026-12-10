//! The node editor's routes (ADR 0038, step G3), mounted at `/api/graph`.
//!
//! The scene is read-only view state: it is built for each request from
//! the sources the composition root lists, and never stored. Edits go to
//! the suite that owns the link (step G5).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Serialize;
use ses_graphview::{AxisDecl, GraphHub, LinkDecl, SceneReply, SceneRequest};
use ses_ports::http::blocking;
use ses_ports::{NodeRef, Principal, SesError};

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
