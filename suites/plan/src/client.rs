//! Typed calls to this suite's HTTP API (feature `client`).

use std::fmt::Display;

use ses_ports::{ExpectVersion, NodeRef};
use ses_ports::client::{ApiClient, ApiError};

use crate::dto::*;

pub const BASE: &str = "/api/plan";

pub fn templates(archived: bool) -> String {
    if archived {
        format!("{BASE}/templates?archived=true")
    } else {
        format!("{BASE}/templates")
    }
}

pub fn template(id: impl Display) -> String {
    format!("{BASE}/templates/{id}")
}

pub fn plan(project: impl Display) -> String {
    format!("{BASE}/projects/{project}")
}

pub fn my_work() -> String {
    format!("{BASE}/my-work")
}

/// The caller's approvals on every project.
pub fn reviews() -> String {
    format!("{BASE}/reviews")
}

pub fn review(task: impl Display) -> String {
    format!("{BASE}/reviews/{task}")
}

/// Where the caller left off on a card.
pub fn left_off(task: impl Display) -> String {
    format!("{BASE}/tasks/{task}/left-off")
}

pub async fn set_left_off(api: &ApiClient, task: NodeRef, note: String) -> Result<LeftOff, ApiError> {
    api.put(&left_off(task), &LeftOff { note, at: None }).await
}

/// Leave an approval undecided: what was seen, and a note to oneself.
pub async fn leave_review(api: &ApiClient, task: NodeRef, body: &LeaveReview) -> Result<(), ApiError> {
    api.post_unit(&review(task), body).await
}

/// `task` is the approval, or a step just before one.
pub async fn tell_reviewer(api: &ApiClient, task: NodeRef, says: String) -> Result<PlanDto, ApiError> {
    api.post(&format!("{}/said", review(task)), &TellReviewer { says }).await
}

pub async fn create_template(api: &ApiClient, body: &TemplateBody) -> Result<TemplateDto, ApiError> {
    api.post(&templates(false), body).await
}

pub async fn update_template(
    api: &ApiClient,
    id: NodeRef,
    revision: u64,
    body: &TemplateBody,
) -> Result<TemplateDto, ApiError> {
    api.put(&format!("{}?{}", template(id), ExpectVersion::query(revision)), body).await
}

pub async fn duplicate_template(
    api: &ApiClient,
    id: NodeRef,
    name: Option<String>,
    owner: Owner,
) -> Result<TemplateDto, ApiError> {
    api.post(&format!("{}/duplicate", template(id)), &DuplicateTemplate { name, owner })
        .await
}

pub async fn archive_template(
    api: &ApiClient,
    id: NodeRef,
    archived: bool,
) -> Result<TemplateDto, ApiError> {
    api.post(&format!("{}/archive", template(id)), &ArchiveTemplate { archived })
        .await
}

pub async fn delete_template(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&template(id)).await
}

pub async fn create_project(api: &ApiClient, body: &NewPlannedProject) -> Result<PlanDto, ApiError> {
    api.post(&format!("{BASE}/projects"), body).await
}

pub async fn apply_template(
    api: &ApiClient,
    project: NodeRef,
    body: &ApplyTemplate,
) -> Result<PlanDto, ApiError> {
    api.post(&format!("{}/apply", plan(project)), body).await
}

pub async fn add_task(
    api: &ApiClient,
    project: NodeRef,
    body: &NewPlanTask,
) -> Result<PlanDto, ApiError> {
    api.post(&format!("{}/tasks", plan(project)), body).await
}

pub async fn set_phases(
    api: &ApiClient,
    project: NodeRef,
    revision: u64,
    phases: Vec<Phase>,
) -> Result<PlanDto, ApiError> {
    let url = format!("{}/phases?{}", plan(project), ExpectVersion::query(revision));
    api.put(&url, &SetPhases { phases }).await
}

pub async fn reschedule(
    api: &ApiClient,
    project: NodeRef,
    revision: u64,
    start: String,
) -> Result<PlanDto, ApiError> {
    let url = format!("{}/reschedule?{}", plan(project), ExpectVersion::query(revision));
    api.post(&url, &Reschedule { start }).await
}

pub async fn save_as_template(
    api: &ApiClient,
    project: NodeRef,
    body: &SaveAsTemplate,
) -> Result<TemplateDto, ApiError> {
    api.post(&format!("{}/save-as-template", plan(project)), body)
        .await
}

/// Changes one or more fields. When the edit replaces a whole list, pass the
/// card's `revision`, so a list someone else changed is not overwritten.
pub async fn edit_task(api: &ApiClient, task: NodeRef, body: &EditPlanTask) -> Result<PlanDto, ApiError> {
    api.patch(&format!("{BASE}/tasks/{task}"), body).await
}

pub async fn edit_task_at(
    api: &ApiClient,
    task: NodeRef,
    revision: u64,
    body: &EditPlanTask,
) -> Result<PlanDto, ApiError> {
    api.patch(&format!("{BASE}/tasks/{task}?{}", ExpectVersion::query(revision)), body)
        .await
}

/// Take away what a task is about; `key` from [`AboutLink::key`].
pub async fn unlink_about(api: &ApiClient, task: NodeRef, key: &str) -> Result<PlanDto, ApiError> {
    api.delete_json(&format!("{BASE}/tasks/{task}/about/{key}")).await
}

pub async fn remove_task(api: &ApiClient, task: NodeRef) -> Result<PlanDto, ApiError> {
    api.delete_json(&format!("{BASE}/tasks/{task}")).await
}

/// Time typed in by hand on a card; answers the whole plan.
pub async fn log_time(
    api: &ApiClient,
    task: NodeRef,
    body: &ses_ports::LogTime,
) -> Result<PlanDto, ApiError> {
    api.post(&format!("{BASE}/tasks/{task}/time"), body).await
}

/// Correct one of your own time entries; answers the whole plan.
pub async fn correct_time(
    api: &ApiClient,
    entry: NodeRef,
    body: &ses_ports::CorrectTime,
) -> Result<PlanDto, ApiError> {
    api.put(&format!("{BASE}/time/{entry}"), body).await
}

pub async fn remove_time(api: &ApiClient, entry: NodeRef) -> Result<PlanDto, ApiError> {
    api.delete_json(&format!("{BASE}/time/{entry}")).await
}

pub fn time_history(entry: impl Display) -> String {
    format!("{BASE}/time/{entry}/history")
}

pub fn catalog() -> String {
    format!("{BASE}/catalog")
}

/// GET what a copy's source would change; POST [`TakeUpdate`] takes it.
pub fn template_update(id: impl Display) -> String {
    format!("{BASE}/templates/{id}/update")
}

pub fn template_package(id: impl Display) -> String {
    format!("{BASE}/templates/{id}/package")
}

/// GET what a run's newest version would change; POST [`TakeRunUpdate`].
pub fn run_update(project: impl Display, run: u32) -> String {
    format!("{BASE}/projects/{project}/runs/{run}/update")
}

pub async fn set_owner(api: &ApiClient, id: NodeRef, owner: Owner) -> Result<TemplateDto, ApiError> {
    api.put(&format!("{}/owner", template(id)), &SetOwner { owner }).await
}

pub async fn set_required(api: &ApiClient, id: NodeRef, version: u32) -> Result<TemplateDto, ApiError> {
    api.put(&format!("{}/required", template(id)), &SetRequired { version }).await
}

pub async fn take_template_update(
    api: &ApiClient,
    id: NodeRef,
    revision: u64,
    to: u32,
) -> Result<TemplateDto, ApiError> {
    let url = format!("{}?{}", template_update(id), ExpectVersion::query(revision));
    api.post(&url, &TakeUpdate { to }).await
}

pub async fn import_package(api: &ApiClient, body: &ImportPackage) -> Result<Imported, ApiError> {
    api.post(&format!("{BASE}/packages"), body).await
}

pub async fn replay(api: &ApiClient, body: &TryWorkflow) -> Result<Vec<ReplayJob>, ApiError> {
    api.post(&format!("{BASE}/replay"), body).await
}

pub async fn estimates(api: &ApiClient, body: &TryWorkflow) -> Result<Vec<Estimate>, ApiError> {
    api.post(&format!("{BASE}/estimates"), body).await
}

/// `revision` is the plan's.
pub async fn take_run_update(
    api: &ApiClient,
    project: NodeRef,
    revision: u64,
    run: u32,
    body: &TakeRunUpdate,
) -> Result<PlanDto, ApiError> {
    let url = format!("{}?{}", run_update(project, run), ExpectVersion::query(revision));
    api.post(&url, body).await
}

pub async fn take_offer(api: &ApiClient, project: NodeRef, body: &TakeOffer) -> Result<PlanDto, ApiError> {
    api.post(&format!("{}/offers", plan(project)), body).await
}

pub async fn set_lead(api: &ApiClient, project: NodeRef, body: &SetLead) -> Result<PlanDto, ApiError> {
    api.put(&format!("{}/leads", plan(project)), body).await
}

/// `revision` is the card's.
pub async fn decide(api: &ApiClient, task: NodeRef, revision: u64, body: &Decide) -> Result<PlanDto, ApiError> {
    let url = format!("{BASE}/tasks/{task}/decide?{}", ExpectVersion::query(revision));
    api.post(&url, body).await
}
