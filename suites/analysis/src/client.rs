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

pub async fn create_run(
    api: &ApiClient,
    project: impl Display + Send,
    body: &NewRun,
) -> Result<RunDto, ApiError> {
    api.post(&project_runs(project), body).await
}
