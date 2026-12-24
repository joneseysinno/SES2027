//! Typed calls to `/api/calc` (feature `client`).

use std::fmt::Display;

use ses_calc::MethodInfo;
use ses_ports::client::{ApiClient, ApiError};

use crate::dto::*;

pub const BASE: &str = "/api/calc";

pub fn methods() -> String {
    format!("{BASE}/methods")
}

pub fn schema(method: impl Display) -> String {
    format!("{BASE}/methods/{method}/schema")
}

pub fn sketch(method: impl Display) -> String {
    format!("{BASE}/methods/{method}/sketch")
}

pub fn project_nodes(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/nodes")
}

pub fn node(id: impl Display) -> String {
    format!("{BASE}/nodes/{id}")
}

pub fn history(id: impl Display) -> String {
    format!("{BASE}/nodes/{id}/history")
}

/// The calc's page as a bigraph (ADR 0100).
pub fn page(id: impl Display) -> String {
    format!("{BASE}/nodes/{id}/page")
}

pub fn upgrade(id: impl Display) -> String {
    format!("{BASE}/nodes/{id}/upgrade")
}

pub fn issue(id: impl Display) -> String {
    format!("{BASE}/nodes/{id}/issue")
}

pub fn own(id: impl Display) -> String {
    format!("{BASE}/nodes/{id}/own")
}

pub fn links(id: impl Display) -> String {
    format!("{BASE}/nodes/{id}/links")
}

pub fn dependents(source: impl Display) -> String {
    format!("{BASE}/sources/{source}/dependents")
}

/// What reads `source` (a shared value, a pick, a calc), as trees read along
/// graph links (ADR 0062).
pub fn used_by(source: impl Display) -> String {
    format!("{BASE}/sources/{source}/used-by")
}

pub async fn list_methods(api: &ApiClient) -> Result<Vec<MethodInfo>, ApiError> {
    api.get(&methods()).await
}

pub async fn create(
    api: &ApiClient,
    project: impl Display + Send,
    body: &NewNode,
) -> Result<CalcNodeDto, ApiError> {
    api.post(&project_nodes(project), body).await
}

/// Save, refused (409) unless the node is still at `revision`.
pub async fn save_at(
    api: &ApiClient,
    id: impl Display + Send,
    revision: u64,
    body: &SaveNode,
) -> Result<CalcNodeDto, ApiError> {
    let path = format!("{}?{}", node(id), ses_ports::ExpectVersion::query(revision));
    api.put(&path, body).await
}

pub async fn preview_upgrade(
    api: &ApiClient,
    id: impl Display + Send,
) -> Result<UpgradePreviewDto, ApiError> {
    api.get(&upgrade(id)).await
}

pub async fn accept_upgrade(
    api: &ApiClient,
    id: impl Display + Send,
    revision: u64,
) -> Result<CalcNodeDto, ApiError> {
    let path = format!(
        "{}?{}",
        upgrade(id),
        ses_ports::ExpectVersion::query(revision)
    );
    api.post_empty(&path).await
}

pub async fn delete(api: &ApiClient, id: impl Display + Send) -> Result<(), ApiError> {
    api.delete(&node(id)).await
}

pub async fn set_issued(
    api: &ApiClient,
    id: impl Display + Send,
    issued: bool,
) -> Result<CalcNodeDto, ApiError> {
    api.post(&issue(id), &IssueBody { issued }).await
}

/// The example values are this member's own (ADR 0166).
pub async fn use_values(api: &ApiClient, id: impl Display + Send) -> Result<CalcNodeDto, ApiError> {
    api.post_empty(&own(id)).await
}

pub async fn list_dependents(
    api: &ApiClient,
    source: impl Display + Send,
) -> Result<Vec<DependentDto>, ApiError> {
    api.get(&dependents(source)).await
}

/// Link or unlink inputs to shared values; refused (409) unless the node is
/// still at `revision`.
pub async fn set_links(
    api: &ApiClient,
    id: impl Display + Send,
    revision: u64,
    body: &SetLinks,
) -> Result<CalcNodeDto, ApiError> {
    let path = format!("{}?{}", links(id), ses_ports::ExpectVersion::query(revision));
    api.put(&path, body).await
}

/// Link every input that has exactly one matching value in the project.
pub async fn auto_link(
    api: &ApiClient,
    id: impl Display + Send,
    revision: u64,
) -> Result<CalcNodeDto, ApiError> {
    let path = format!("{}/auto?{}", links(id), ses_ports::ExpectVersion::query(revision));
    api.post_empty(&path).await
}

// --- Member sheets (ADR 0049) ---------------------------------------------

/// The grouper's plan for a project (GET), or apply it (POST).
pub fn sheets(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/sheets")
}

pub fn sheet_rule(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/sheets/rule")
}

pub fn covers(id: impl Display) -> String {
    format!("{BASE}/nodes/{id}/covers")
}

pub fn things_checks(thing: impl Display) -> String {
    format!("{BASE}/things/{thing}/checks")
}

pub async fn make_sheets(
    api: &ApiClient,
    project: impl Display + Send,
) -> Result<SheetRunDto, ApiError> {
    api.post_empty(&sheets(project)).await
}

/// Save the rule; refused (409) unless it is still at `revision`.
pub async fn save_sheet_rule(
    api: &ApiClient,
    project: impl Display + Send,
    revision: u64,
    rule: &SheetRuleDto,
) -> Result<SheetRuleState, ApiError> {
    let path = format!(
        "{}?{}",
        sheet_rule(project),
        ses_ports::ExpectVersion::query(revision)
    );
    api.put(&path, rule).await
}

// --- Alternates and schedules (ADR 0079) ----------------------------------

/// The alternates a sheet offers (GET), or replace them (PUT).
pub fn alternates(id: impl Display) -> String {
    format!("{BASE}/nodes/{id}/alternates")
}

/// The families a sheet's sizing table tries (GET), or replace them (PUT).
pub fn tries(id: impl Display) -> String {
    format!("{BASE}/nodes/{id}/tries")
}

/// Replace a sheet's tries; refused (409) unless still at `revision`.
pub async fn set_tries(api: &ApiClient, id: impl Display + Send, revision: u64, body: &SetTries) -> Result<TriesState, ApiError> {
    let path = format!("{}?{}", tries(id), ses_ports::ExpectVersion::query(revision));
    api.put(&path, body).await
}

/// A project's schedules: each sheet's choice and its alternates.
pub fn schedule(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/schedule")
}

/// Replace a sheet's alternates; refused (409) unless the offer is still at
/// `revision`.
pub async fn set_alternates(
    api: &ApiClient,
    id: impl Display + Send,
    revision: u64,
    body: &SetAlternates,
) -> Result<AlternatesState, ApiError> {
    let path = format!("{}?{}", alternates(id), ses_ports::ExpectVersion::query(revision));
    api.put(&path, body).await
}
