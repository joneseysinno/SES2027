//! Typed calls to this suite's HTTP API.
//!
//! Paths and requests live here so a screen, a CLI, or another toolkit can
//! use them without knowing Dioxus. `use_get` takes the path functions; button
//! handlers take the async functions.

use std::fmt::Display;

use ses_ports::NodeRef;
use ses_ports::client::{ApiClient, ApiError};

use crate::dto::*;

pub const BASE: &str = "/api/project";

pub fn clients() -> String {
    format!("{BASE}/clients")
}

pub fn contact(id: impl Display) -> String {
    format!("{BASE}/clients/{id}")
}

/// Path for the next free project code after `prefix` (`WCS` -> `WCS251`).
pub fn next_code(prefix: &str) -> String {
    let safe: String = prefix
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    format!("{BASE}/next-code/{safe}")
}

pub fn projects() -> String {
    format!("{BASE}/projects")
}

pub fn project(id: impl Display) -> String {
    format!("{BASE}/projects/{id}")
}

pub fn project_activity(id: impl Display) -> String {
    format!("{BASE}/projects/{id}/activity")
}

pub fn project_time(id: impl Display) -> String {
    format!("{BASE}/projects/{id}/time")
}

pub fn my_time() -> String {
    format!("{BASE}/time/mine")
}

pub fn pending_time() -> String {
    format!("{BASE}/time/pending")
}

pub async fn create_client(api: &ApiClient, body: &NewClient) -> Result<ClientDto, ApiError> {
    api.post(&clients(), body).await
}

pub async fn update_client(
    api: &ApiClient,
    id: NodeRef,
    body: &NewClient,
) -> Result<ClientDto, ApiError> {
    api.put(&contact(id), body).await
}

/// [`update_client`], refused (409) unless the contact is still at `version`.
pub async fn update_client_at(
    api: &ApiClient,
    id: NodeRef,
    version: u64,
    body: &NewClient,
) -> Result<ClientDto, ApiError> {
    let path = format!("{}?{}", contact(id), ses_ports::ExpectVersion::query(version));
    api.put(&path, body).await
}

pub async fn delete_client(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&contact(id)).await
}

/// Check (`dry_run`) or run a bulk import.
pub async fn import_clients(
    api: &ApiClient,
    body: &ImportContacts,
) -> Result<ImportReport, ApiError> {
    api.post(&format!("{BASE}/clients/import"), body).await
}

pub async fn next_code_for(api: &ApiClient, prefix: &str) -> Result<NextCode, ApiError> {
    api.get(&next_code(prefix)).await
}

pub async fn create_project(api: &ApiClient, body: &NewProject) -> Result<ProjectDto, ApiError> {
    api.post(&projects(), body).await
}

pub async fn set_project_status(
    api: &ApiClient,
    id: NodeRef,
    status: ProjectStatus,
) -> Result<ProjectDto, ApiError> {
    api.post(
        &format!("{BASE}/projects/{id}/status"),
        &SetProjectStatus { status },
    )
    .await
}

pub async fn add_member(
    api: &ApiClient,
    project: NodeRef,
    body: &NewMember,
) -> Result<Vec<MemberDto>, ApiError> {
    api.post(&format!("{BASE}/projects/{project}/members"), body)
        .await
}

pub async fn remove_member(
    api: &ApiClient,
    project: NodeRef,
    person: NodeRef,
) -> Result<(), ApiError> {
    api.delete(&format!("{BASE}/projects/{project}/members/{person}"))
        .await
}

pub async fn create_task(
    api: &ApiClient,
    project: NodeRef,
    body: &NewTask,
) -> Result<TaskDto, ApiError> {
    api.post(&format!("{BASE}/projects/{project}/tasks"), body)
        .await
}

pub async fn set_task_status(
    api: &ApiClient,
    task: NodeRef,
    status: TaskStatus,
) -> Result<TaskDto, ApiError> {
    api.post(
        &format!("{BASE}/tasks/{task}/status"),
        &SetTaskStatus { status },
    )
    .await
}

pub async fn assign_task(
    api: &ApiClient,
    task: NodeRef,
    body: &AssignTask,
) -> Result<TaskDto, ApiError> {
    api.post(&format!("{BASE}/tasks/{task}/assign"), body).await
}

pub async fn create_time(api: &ApiClient, body: &NewTimeEntry) -> Result<TimeEntryDto, ApiError> {
    api.post(&format!("{BASE}/time"), body).await
}

pub async fn submit_time(api: &ApiClient, id: NodeRef) -> Result<TimeEntryDto, ApiError> {
    api.post_empty(&format!("{BASE}/time/{id}/submit")).await
}

pub async fn approve_time(api: &ApiClient, id: NodeRef) -> Result<TimeEntryDto, ApiError> {
    api.post_empty(&format!("{BASE}/time/{id}/approve")).await
}

pub async fn reject_time(
    api: &ApiClient,
    id: NodeRef,
    reason: String,
) -> Result<TimeEntryDto, ApiError> {
    api.post(&format!("{BASE}/time/{id}/reject"), &RejectTime { reason })
        .await
}

pub async fn delete_time(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&format!("{BASE}/time/{id}")).await
}
