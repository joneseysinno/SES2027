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
