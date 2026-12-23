use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{CorrectTime, ExpectVersion, LogTime, NodeRef, Principal, SesError, TimeRevision};

use super::PlanService;
use crate::dto::*;

type S = State<Arc<PlanService>>;
type Who = Extension<Principal>;

/// Routes for the planning suite, mounted at `/api/plan`. The caller's
/// `Principal` must already be in the request extensions.
pub fn router(service: Arc<PlanService>) -> Router {
    Router::new()
        .route("/departments", get(departments))
        .route("/templates", get(list_templates).post(create_template))
        .route(
            "/templates/{id}",
            get(get_template).put(update_template).delete(delete_template),
        )
        .route("/templates/{id}/duplicate", post(duplicate_template))
        .route("/templates/{id}/archive", post(archive_template))
        .route("/projects", post(create_project))
        .route("/projects/{id}", get(plan))
        .route("/projects/{id}/apply", post(apply_template))
        .route("/projects/{id}/tasks", post(add_task))
        .route("/projects/{id}/phases", axum::routing::put(set_phases))
        .route("/projects/{id}/reschedule", post(reschedule))
        .route("/projects/{id}/save-as-template", post(save_as_template))
        .route(
            "/tasks/{id}",
            axum::routing::patch(edit_task).delete(remove_task),
        )
        .route("/tasks/{id}/about/{link}", axum::routing::delete(unlink_about))
        .route("/tasks/{id}/time", post(log_time))
        .route(
            "/time/{id}",
            axum::routing::put(correct_time).delete(remove_time),
        )
        .route("/time/{id}/history", get(time_history))
        .route("/my-work", get(my_work))
        .with_state(service)
}

async fn departments() -> Json<Vec<String>> {
    Json(DEPARTMENTS.iter().map(|d| d.to_string()).collect())
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    archived: bool,
}

async fn list_templates(
    State(s): S,
    Extension(p): Who,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<TemplateDto>>, SesError> {
    blocking(s, move |svc| svc.list_templates(&p, q.archived)).await
}

async fn create_template(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<TemplateBody>,
) -> Result<(StatusCode, Json<TemplateDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.create_template(&p, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn get_template(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<TemplateDto>, SesError> {
    blocking(s, move |svc| svc.get_template(&p, id)).await
}

async fn update_template(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<TemplateBody>,
) -> Result<Json<TemplateDto>, SesError> {
    blocking(s, move |svc| svc.update_template_at(&p, id, body, expect)).await
}

async fn delete_template(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_template(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn duplicate_template(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<DuplicateTemplate>,
) -> Result<(StatusCode, Json<TemplateDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.duplicate_template(&p, id, body.name)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn archive_template(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<ArchiveTemplate>,
) -> Result<Json<TemplateDto>, SesError> {
    blocking(s, move |svc| svc.archive_template(&p, id, body.archived)).await
}

async fn create_project(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<NewPlannedProject>,
) -> Result<(StatusCode, Json<PlanDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.create_project(&p, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn plan(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.plan(&p, id)).await
}

async fn apply_template(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<ApplyTemplate>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.apply_template(&p, id, body)).await
}

async fn add_task(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<NewPlanTask>,
) -> Result<(StatusCode, Json<PlanDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.add_task(&p, id, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn set_phases(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<SetPhases>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.set_phases_at(&p, id, body.phases, expect)).await
}

async fn reschedule(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<Reschedule>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.reschedule_at(&p, id, &body.start, expect)).await
}

async fn save_as_template(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SaveAsTemplate>,
) -> Result<(StatusCode, Json<TemplateDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.save_as_template(&p, id, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn edit_task(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<EditPlanTask>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.edit_task_at(&p, id, body, expect)).await
}

async fn remove_task(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.remove_task(&p, id)).await
}

async fn unlink_about(
    State(s): S,
    Extension(p): Who,
    Path((id, link)): Path<(NodeRef, String)>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.unlink_about(&p, id, &link)).await
}

async fn my_work(State(s): S, Extension(p): Who) -> Result<Json<Vec<MyWorkItem>>, SesError> {
    blocking(s, move |svc| svc.my_work(&p)).await
}

async fn log_time(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<LogTime>,
) -> Result<(StatusCode, Json<PlanDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.log_time(&p, id, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn correct_time(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<CorrectTime>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.correct_time(&p, id, body)).await
}

async fn remove_time(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.remove_time(&p, id)).await
}

async fn time_history(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<TimeRevision>>, SesError> {
    blocking(s, move |svc| svc.time_history(&p, id)).await
}
