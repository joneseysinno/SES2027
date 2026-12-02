use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{
    EditTimer, NodeRef, Principal, SesError, StartTimer, StopTimer, TimerDto, TimerOutcome,
};

use super::ProjectService;
use crate::dto::*;

type S = State<Arc<ProjectService>>;
type Who = Extension<Principal>;

/// Routes for the project suite. The caller's `Principal` must already be in
/// the request extensions (the server's auth layer puts it there).
pub fn router(service: Arc<ProjectService>) -> Router {
    Router::new()
        .route("/clients", get(list_clients).post(create_client))
        .route("/clients/import", post(import_clients))
        .route(
            "/clients/{id}",
            get(get_client).put(update_client).delete(delete_client),
        )
        .route("/next-code/{prefix}", get(next_code))
        .route("/projects", get(list_projects).post(create_project))
        .route("/projects/{id}", get(project_detail))
        .route("/projects/{id}/status", post(set_project_status))
        .route("/projects/{id}/members", post(add_member))
        .route("/projects/{id}/members/{person}", delete(remove_member))
        .route("/projects/{id}/tasks", post(create_task))
        .route("/projects/{id}/activity", get(project_activity))
        .route("/projects/{id}/time", get(project_time))
        .route("/tasks/{id}/assign", post(assign_task))
        .route("/tasks/{id}/status", post(set_task_status))
        .route("/time", post(create_time))
        .route("/time/mine", get(my_time))
        .route("/time/pending", get(pending_approvals))
        .route(
            "/time/{id}",
            axum::routing::put(update_time).delete(delete_time),
        )
        .route("/time/{id}/submit", post(submit_time))
        .route("/time/{id}/approve", post(approve_time))
        .route("/time/{id}/reject", post(reject_time))
        .route("/timer", get(my_timer).patch(edit_timer))
        .route("/timer/start", post(start_timer))
        .route("/timer/pause", post(pause_timer))
        .route("/timer/resume", post(resume_timer))
        .route("/timer/stop", post(stop_timer))
        .route("/timer/discard", post(discard_timer))
        .with_state(service)
}

async fn list_clients(State(s): S, Extension(p): Who) -> Result<Json<Vec<ClientDto>>, SesError> {
    blocking(s, move |svc| svc.list_clients(&p)).await
}

async fn create_client(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<NewClient>,
) -> Result<(StatusCode, Json<ClientDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.create_client(&p, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn get_client(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<ClientDto>, SesError> {
    blocking(s, move |svc| svc.get_client(&p, id)).await
}

async fn update_client(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ses_ports::ExpectVersion>,
    Json(body): Json<NewClient>,
) -> Result<Json<ClientDto>, SesError> {
    blocking(s, move |svc| svc.update_client_at(&p, id, body, expect)).await
}

async fn delete_client(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_client(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn import_clients(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<ImportContacts>,
) -> Result<Json<ImportReport>, SesError> {
    blocking(s, move |svc| svc.import_clients(&p, body)).await
}

async fn next_code(
    State(s): S,
    Extension(p): Who,
    Path(prefix): Path<String>,
) -> Result<Json<NextCode>, SesError> {
    blocking(s, move |svc| svc.next_project_code(&p, &prefix)).await
}

async fn list_projects(State(s): S, Extension(p): Who) -> Result<Json<Vec<ProjectDto>>, SesError> {
    blocking(s, move |svc| svc.list_projects(&p)).await
}

async fn create_project(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<NewProject>,
) -> Result<(StatusCode, Json<ProjectDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.create_project(&p, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn project_detail(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<ProjectDetail>, SesError> {
    blocking(s, move |svc| svc.project_detail(&p, id)).await
}

async fn set_project_status(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SetProjectStatus>,
) -> Result<Json<ProjectDto>, SesError> {
    blocking(s, move |svc| svc.set_project_status(&p, id, body.status)).await
}

async fn add_member(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<NewMember>,
) -> Result<Json<Vec<MemberDto>>, SesError> {
    blocking(s, move |svc| svc.add_member(&p, id, body)).await
}

async fn remove_member(
    State(s): S,
    Extension(p): Who,
    Path((id, person)): Path<(NodeRef, NodeRef)>,
) -> Result<Json<Vec<MemberDto>>, SesError> {
    blocking(s, move |svc| svc.remove_member(&p, id, person)).await
}

async fn create_task(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<NewTask>,
) -> Result<(StatusCode, Json<TaskDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.create_task(&p, id, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn project_activity(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<ActivityDto>>, SesError> {
    blocking(s, move |svc| svc.project_activity(&p, id)).await
}

async fn project_time(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<TimeEntryDto>>, SesError> {
    blocking(s, move |svc| svc.project_time(&p, id)).await
}

async fn assign_task(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<AssignTask>,
) -> Result<Json<TaskDto>, SesError> {
    blocking(s, move |svc| svc.assign_task(&p, id, body.assignee)).await
}

async fn set_task_status(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SetTaskStatus>,
) -> Result<Json<TaskDto>, SesError> {
    blocking(s, move |svc| svc.set_task_status(&p, id, body.status)).await
}

async fn create_time(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<NewTimeEntry>,
) -> Result<(StatusCode, Json<TimeEntryDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.create_time(&p, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn my_time(State(s): S, Extension(p): Who) -> Result<Json<Vec<TimeEntryDto>>, SesError> {
    blocking(s, move |svc| svc.my_time(&p)).await
}

async fn pending_approvals(
    State(s): S,
    Extension(p): Who,
) -> Result<Json<Vec<TimeEntryDto>>, SesError> {
    blocking(s, move |svc| svc.pending_approvals(&p)).await
}

async fn update_time(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<UpdateTimeEntry>,
) -> Result<Json<TimeEntryDto>, SesError> {
    blocking(s, move |svc| svc.update_time(&p, id, body)).await
}

async fn delete_time(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_time(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn submit_time(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<TimeEntryDto>, SesError> {
    blocking(s, move |svc| svc.submit_time(&p, id)).await
}

async fn approve_time(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<TimeEntryDto>, SesError> {
    blocking(s, move |svc| svc.approve_time(&p, id)).await
}

async fn reject_time(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<RejectTime>,
) -> Result<Json<TimeEntryDto>, SesError> {
    blocking(s, move |svc| svc.reject_time(&p, id, &body.reason)).await
}

// --- timer ---------------------------------------------------------------

async fn my_timer(State(s): S, Extension(p): Who) -> Result<Json<Option<TimerDto>>, SesError> {
    blocking(s, move |svc| svc.my_timer(&p)).await
}

async fn start_timer(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<StartTimer>,
) -> Result<Json<TimerOutcome>, SesError> {
    blocking(s, move |svc| svc.start_timer(&p, body)).await
}

async fn pause_timer(State(s): S, Extension(p): Who) -> Result<Json<TimerOutcome>, SesError> {
    blocking(s, move |svc| svc.pause_timer(&p)).await
}

async fn resume_timer(State(s): S, Extension(p): Who) -> Result<Json<TimerOutcome>, SesError> {
    blocking(s, move |svc| svc.resume_timer(&p)).await
}

async fn edit_timer(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<EditTimer>,
) -> Result<Json<TimerOutcome>, SesError> {
    blocking(s, move |svc| svc.edit_timer(&p, body)).await
}

async fn stop_timer(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<StopTimer>,
) -> Result<Json<TimerOutcome>, SesError> {
    blocking(s, move |svc| svc.stop_timer(&p, body)).await
}

async fn discard_timer(State(s): S, Extension(p): Who) -> Result<Json<TimerOutcome>, SesError> {
    blocking(s, move |svc| svc.discard_timer(&p)).await
}
