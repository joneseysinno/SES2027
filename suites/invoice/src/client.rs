//! Typed calls to this suite's HTTP API. See `suite_project::client`.

use std::fmt::Display;

use ses_ports::NodeRef;
use ses_ports::client::{ApiClient, ApiError};

use crate::dto::*;

pub const BASE: &str = "/api/invoice";

pub fn rates() -> String {
    format!("{BASE}/rates")
}

pub fn project_rate(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/rate")
}

pub fn project_rates(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/rates")
}

pub fn rate_schedule() -> String {
    format!("{BASE}/rate-schedule")
}

pub fn rate_classes() -> String {
    format!("{BASE}/rate-classes")
}

pub async fn set_rate_schedule(api: &ApiClient, body: &RateSchedule) -> Result<RateSchedule, ApiError> {
    api.put(&rate_schedule(), body).await
}

/// [`set_rate_schedule`], refused (409) unless the schedule is still at `version`.
pub async fn set_rate_schedule_at(
    api: &ApiClient,
    version: u64,
    body: &RateSchedule,
) -> Result<RateSchedule, ApiError> {
    let path = format!("{}?{}", rate_schedule(), ses_ports::ExpectVersion::query(version));
    api.put(&path, body).await
}

/// Stop overriding the office rate for one type of work on a project.
pub async fn clear_class_rate(
    api: &ApiClient,
    project: impl Display,
    class: &str,
) -> Result<ProjectRates, ApiError> {
    api.delete_json(&format!("{}/{}", project_rates(project), encode(class)))
        .await
}

/// Just enough percent-encoding for a path segment (spaces, slashes ...).
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn invoices() -> String {
    format!("{BASE}/invoices")
}

pub fn invoices_for(project: impl Display) -> String {
    format!("{BASE}/invoices?project={project}")
}

pub fn invoice(id: impl Display) -> String {
    format!("{BASE}/invoices/{id}")
}

pub async fn set_rate(
    api: &ApiClient,
    project: impl Display + Send,
    body: &SetRate,
) -> Result<RateDto, ApiError> {
    api.put(&project_rate(project), body).await
}

pub async fn create_invoice(api: &ApiClient, body: &NewInvoice) -> Result<InvoiceDetail, ApiError> {
    api.post(&invoices(), body).await
}

pub async fn issue_invoice(
    api: &ApiClient,
    id: NodeRef,
    body: &IssueInvoice,
) -> Result<InvoiceDetail, ApiError> {
    api.post(&format!("{BASE}/invoices/{id}/issue"), body).await
}

pub async fn void_invoice(
    api: &ApiClient,
    id: NodeRef,
    reason: String,
) -> Result<InvoiceDetail, ApiError> {
    api.post(
        &format!("{BASE}/invoices/{id}/void"),
        &VoidInvoice { reason },
    )
    .await
}

pub async fn discard_invoice(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&invoice(id)).await
}

pub async fn record_payment(
    api: &ApiClient,
    id: NodeRef,
    body: &NewPayment,
) -> Result<InvoiceDetail, ApiError> {
    api.post(&format!("{BASE}/invoices/{id}/payments"), body)
        .await
}

pub async fn reverse_payment(
    api: &ApiClient,
    invoice_id: NodeRef,
    payment: NodeRef,
) -> Result<InvoiceDetail, ApiError> {
    api.delete_json(&format!("{BASE}/invoices/{invoice_id}/payments/{payment}"))
        .await
}

pub async fn invoice_pdf(api: &ApiClient, id: NodeRef) -> Result<Vec<u8>, ApiError> {
    api.get_bytes(&format!("{BASE}/invoices/{id}/pdf")).await
}
