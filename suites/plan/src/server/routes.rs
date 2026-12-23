use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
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
        .route("/templates/{id}/owner", put(set_owner))
        .route("/templates/{id}/required", put(set_required))
        .route("/templates/{id}/update", get(template_update).post(take_template_update))
        .route("/templates/{id}/package", get(export_template))
        .route("/packages", post(import_template))
        .route("/catalog", get(catalog))
        .route("/replay", post(replay))
        .route("/estimates", post(estimates))
        .route("/projects/{id}/runs/{run}/update", get(run_update).post(take_run_update))
        .route("/projects/{id}/offers", post(take_offer))
        .route("/projects/{id}/leads", put(set_lead))
        .route("/tasks/{id}/decide", post(decide))
        .route("/projects", post(create_project))
        .route("/projects/{id}", get(plan))
        .route("/projects/{id}/apply", post(apply_template))
        .route("/projects/{id}/tasks", post(add_task))
        .route("/projects/{id}/phases", put(set_phases))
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
            put(correct_time).delete(remove_time),
        )
        .route("/time/{id}/history", get(time_history))
        .route("/my-work", get(my_work))
        .route("/tasks/{id}/left-off", get(left_off).put(set_left_off))
        .route("/reviews", get(reviews))
        .route("/reviews/{task}", get(review).post(leave_review))
        .route("/reviews/{task}/said", post(tell_reviewer))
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
    let out = blocking_raw(s, move |svc| svc.duplicate_template(&p, id, body.name, body.owner)).await?;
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

async fn reviews(State(s): S, Extension(p): Who) -> Result<Json<Vec<ReviewItem>>, SesError> {
    blocking(s, move |svc| svc.reviews(&p)).await
}

async fn review(
    State(s): S,
    Extension(p): Who,
    Path(task): Path<NodeRef>,
) -> Result<Json<ReviewDto>, SesError> {
    blocking(s, move |svc| svc.review(&p, task)).await
}

async fn left_off(
    State(s): S,
    Extension(p): Who,
    Path(task): Path<NodeRef>,
) -> Result<Json<LeftOff>, SesError> {
    blocking(s, move |svc| svc.left_off(&p, task)).await
}

async fn set_left_off(
    State(s): S,
    Extension(p): Who,
    Path(task): Path<NodeRef>,
    Json(body): Json<LeftOff>,
) -> Result<Json<LeftOff>, SesError> {
    blocking(s, move |svc| svc.set_left_off(&p, task, &body.note)).await
}

async fn leave_review(
    State(s): S,
    Extension(p): Who,
    Path(task): Path<NodeRef>,
    Json(body): Json<LeaveReview>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.leave_review(&p, task, body)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn tell_reviewer(
    State(s): S,
    Extension(p): Who,
    Path(task): Path<NodeRef>,
    Json(body): Json<TellReviewer>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.tell_reviewer(&p, task, &body.says)).await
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

async fn catalog(State(s): S) -> Json<Catalog> {
    Json(s.catalog())
}

async fn set_owner(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SetOwner>,
) -> Result<Json<TemplateDto>, SesError> {
    blocking(s, move |svc| svc.set_owner(&p, id, body.owner)).await
}

async fn set_required(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SetRequired>,
) -> Result<Json<TemplateDto>, SesError> {
    blocking(s, move |svc| svc.set_required(&p, id, body.version)).await
}

async fn template_update(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<TemplateUpdate>, SesError> {
    blocking(s, move |svc| svc.template_update(&p, id)).await
}

async fn take_template_update(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<TakeUpdate>,
) -> Result<Json<TemplateDto>, SesError> {
    blocking(s, move |svc| svc.take_template_update(&p, id, body.to, expect)).await
}

async fn export_template(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<ExportDto>, SesError> {
    blocking(s, move |svc| svc.export_template(&p, id)).await
}

async fn import_template(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<ImportPackage>,
) -> Result<(StatusCode, Json<Imported>), SesError> {
    let out = blocking_raw(s, move |svc| svc.import_template(&p, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn replay(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<TryWorkflow>,
) -> Result<Json<Vec<ReplayJob>>, SesError> {
    blocking(s, move |svc| svc.replay(&p, body)).await
}

async fn estimates(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<TryWorkflow>,
) -> Result<Json<Vec<Estimate>>, SesError> {
    blocking(s, move |svc| svc.estimates(&p, body)).await
}

async fn run_update(
    State(s): S,
    Extension(p): Who,
    Path((id, run)): Path<(NodeRef, u32)>,
) -> Result<Json<RunUpdate>, SesError> {
    blocking(s, move |svc| svc.run_update(&p, id, run)).await
}

async fn take_run_update(
    State(s): S,
    Extension(p): Who,
    Path((id, run)): Path<(NodeRef, u32)>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<TakeRunUpdate>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.take_run_update(&p, id, run, body, expect)).await
}

async fn take_offer(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<TakeOffer>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.take_offer(&p, id, body)).await
}

async fn set_lead(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SetLead>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.set_lead(&p, id, body)).await
}

async fn decide(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<Decide>,
) -> Result<Json<PlanDto>, SesError> {
    blocking(s, move |svc| svc.decide(&p, id, body, expect)).await
}
