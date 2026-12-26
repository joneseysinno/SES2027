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

/// The project's bearing and lateral systems (ADR 0144).
pub fn project_systems(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/systems")
}

/// The roofs, walls and floors of the 3D model (ADR 0218).
pub fn project_drawn_shape(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/drawn-shape")
}

/// Start a shear wall sheet for every wood wall in the lateral system that
/// has no lateral check (ADR 0147).
pub async fn start_lateral_checks(api: &ApiClient, project: impl Display) -> Result<StartedChecksDto, ApiError> {
    api.post(&format!("{}/lateral/start-checks", project_systems(project)), &serde_json::json!({})).await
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

pub async fn set_proven(api: &ApiClient, method: &str, body: &ProvenInput) -> Result<BookView, ApiError> {
    api.post(&format!("{}/proven", book(method)), body).await
}

/// Where a sheet stands in the audit. `sheet` is the run, or the project
/// for a criteria sheet.
pub fn sheet_audit(method: &str, sheet: impl Display) -> String {
    format!("{}/sheets/{sheet}", book(method))
}

pub async fn check_sheet(
    api: &ApiClient,
    method: &str,
    sheet: impl Display,
    body: &SheetCheckInput,
) -> Result<SheetAudit, ApiError> {
    api.post(&sheet_audit(method, sheet), body).await
}

/// Sheets picked for a check, in every project the reader can open.
pub fn picked_sheets() -> String {
    format!("{BASE}/picked-sheets")
}

/// Engineers' own views of results.
pub fn office_defaults() -> String {
    format!("{BASE}/office-defaults")
}

/// Refused (409) unless they are still at `version`.
pub async fn save_office_defaults(api: &ApiClient, body: &ses_criteria::OfficeDefaults, version: u64) -> Result<OfficeDefaultsDto, ApiError> {
    api.put(&format!("{}?{}", office_defaults(), ses_ports::ExpectVersion::query(version)), body).await
}

pub fn result_views() -> String {
    format!("{BASE}/result-views")
}

pub fn result_view(id: impl Display) -> String {
    format!("{BASE}/result-views/{id}")
}

pub async fn create_result_view(api: &ApiClient, slice: &ses_report::Slice) -> Result<ResultViewDto, ApiError> {
    api.post(&result_views(), slice).await
}

pub async fn save_result_view(
    api: &ApiClient,
    id: impl Display,
    version: u64,
    slice: &ses_report::Slice,
) -> Result<ResultViewDto, ApiError> {
    api.put(&format!("{}?{}", result_view(id), ses_ports::ExpectVersion::query(version)), slice).await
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
