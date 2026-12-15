//! Typed calls to this suite's HTTP API. See `suite_project::client`.

use std::fmt::Display;

use ses_ports::client::{ApiClient, ApiError};

use crate::dto::*;

pub const BASE: &str = "/api/analysis";

pub fn calculators() -> String {
    format!("{BASE}/calculators")
}

pub fn project_runs(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/runs")
}

pub fn run(id: impl Display) -> String {
    format!("{BASE}/runs/{id}")
}

pub fn run_history(id: impl Display) -> String {
    format!("{BASE}/runs/{id}/history")
}

pub fn project_criteria(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/criteria")
}

/// The code library (verify screen).
pub fn code_library() -> String {
    format!("{BASE}/codes")
}

pub fn code_flagged(edition: Option<&str>) -> String {
    match edition {
        Some(e) => format!("{BASE}/codes/flagged?edition={}", encode(e)),
        None => format!("{BASE}/codes/flagged"),
    }
}

pub fn code_outline(edition: &str) -> String {
    format!("{BASE}/codes/editions/{}/outline", encode(edition))
}

pub fn code_item(node: impl Display) -> String {
    format!("{BASE}/codes/items/{node}")
}

/// The audit textbooks (ADR 0069).
pub fn books() -> String {
    format!("{BASE}/books")
}

pub fn book(method: &str) -> String {
    format!("{BASE}/books/{}", encode(method))
}

pub async fn mark_book(api: &ApiClient, method: &str, body: &MarkInput) -> Result<BookView, ApiError> {
    api.post(&format!("{}/marks", book(method)), body).await
}

/// Escape a query value (edition ids have spaces, JSON pointers slashes).
fn encode(s: &str) -> String {
    s.replace('%', "%25")
        .replace(' ', "%20")
        .replace('/', "%2F")
        .replace('&', "%26")
        .replace('+', "%2B")
        .replace('#', "%23")
        .replace('?', "%3F")
        .replace('=', "%3D")
}

pub async fn check_code_item(
    api: &ApiClient,
    node: impl Display + Send,
    body: &CheckInput,
) -> Result<CheckRec, ApiError> {
    api.post(&format!("{}/checks", code_item(node)), body).await
}

/// The project's last site-data fill, for an exposure category.
/// Where a criteria input goes (ADR 0062). `field` is its JSON pointer in
/// the criteria record, `choices` its option ids when it is a dropdown,
/// `pick` the building criterion it stores, if any.
pub fn criteria_used_by(project: impl Display, field: &str, choices: &[String], pick: &str) -> String {
    format!(
        "{BASE}/projects/{project}/criteria/used-by?field={}&choices={}&pick={}",
        encode(field),
        encode(&choices.join(",")),
        encode(pick)
    )
}

pub fn site_data(project: impl Display, exposure: &str) -> String {
    format!("{BASE}/projects/{project}/site-data?exposure={}", encode(exposure))
}

/// Fetch site data from the coordinates (slow: terrain images).
pub async fn fill_site_data(
    api: &ApiClient,
    project: impl Display + Send,
    exposure: &str,
    body: &SiteFillRequest,
) -> Result<SiteDataDto, ApiError> {
    api.post(&site_data(project, exposure), body).await
}

pub fn seismic_lookup() -> String {
    format!("{BASE}/seismic-lookup")
}

pub async fn create_run(
    api: &ApiClient,
    project: impl Display + Send,
    body: &NewRun,
) -> Result<RunDto, ApiError> {
    api.post(&project_runs(project), body).await
}

pub async fn update_run(
    api: &ApiClient,
    id: impl Display + Send,
    body: &SaveRun,
) -> Result<RunDto, ApiError> {
    api.put(&run(id), body).await
}

/// [`update_run`], refused (409) unless the run is still at `revision`.
pub async fn update_run_at(
    api: &ApiClient,
    id: impl Display + Send,
    revision: u64,
    body: &SaveRun,
) -> Result<RunDto, ApiError> {
    let path = format!("{}?{}", run(id), ses_ports::ExpectVersion::query(revision));
    api.put(&path, body).await
}

pub async fn delete_run(api: &ApiClient, id: impl Display + Send) -> Result<(), ApiError> {
    api.delete(&run(id)).await
}

pub async fn get_criteria(
    api: &ApiClient,
    project: impl Display + Send,
) -> Result<CriteriaDto, ApiError> {
    api.get(&project_criteria(project)).await
}

pub async fn save_criteria(
    api: &ApiClient,
    project: impl Display + Send,
    body: &SaveCriteria,
) -> Result<CriteriaDto, ApiError> {
    api.put(&project_criteria(project), body).await
}

pub async fn lookup_seismic(
    api: &ApiClient,
    body: &SeismicLookupRequest,
) -> Result<SeismicLookupResponse, ApiError> {
    api.post(&seismic_lookup(), body).await
}

/// The project's shared criteria values (nodes calculators link to).
pub fn project_criteria_values(project: impl Display) -> String {
    format!("{}/values", project_criteria(project))
}

pub async fn criteria_values(
    api: &ApiClient,
    project: impl Display + Send,
) -> Result<Vec<CriteriaValueDto>, ApiError> {
    api.get(&project_criteria_values(project)).await
}
