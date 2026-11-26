use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Extension, Json, Router};
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{NodeRef, Principal, SesError};

use super::AnalysisService;
use crate::dto::*;

type S = State<Arc<AnalysisService>>;

pub fn router(service: Arc<AnalysisService>) -> Router {
    Router::new()
        .route("/calculators", get(calculators))
        .route("/projects/{id}/runs", get(list_runs).post(create_run))
        .route("/runs/{id}", get(get_run))
        .with_state(service)
}

async fn calculators(State(s): S) -> Json<Vec<CalculatorInfo>> {
    Json(s.calculators())
}

async fn list_runs(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<RunDto>>, SesError> {
    blocking(s, move |svc| svc.list_runs(&p, id)).await
}

async fn create_run(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(body): Json<NewRun>,
) -> Result<(StatusCode, Json<RunDto>), SesError> {
    let run = blocking_raw(s, move |svc| svc.create_run(&p, id, body)).await?;
    Ok((StatusCode::CREATED, Json(run)))
}

async fn get_run(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<RunDto>, SesError> {
    blocking(s, move |svc| svc.get_run(&p, id)).await
}
