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
) -> Result<TemplateDto, ApiError> {
    api.post(&format!("{}/duplicate", template(id)), &DuplicateTemplate { name })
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
