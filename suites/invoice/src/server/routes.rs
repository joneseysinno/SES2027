use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{NodeRef, Principal, SesError};

use super::InvoiceService;
use crate::dto::*;

type S = State<Arc<InvoiceService>>;
type Who = Extension<Principal>;

pub fn router(service: Arc<InvoiceService>) -> Router {
    Router::new()
        .route("/rates", get(list_rates))
        .route("/projects/{id}/rate", get(get_rate).put(set_rate))
        .route("/projects/{id}/rates", get(project_rates))
        .route("/projects/{id}/rates/{class}", delete(clear_class_rate))
        .route("/rates-for", post(rates_for))
        .route("/rate-classes", get(rate_classes))
        .route("/rate-schedule", get(rate_schedule).put(set_rate_schedule))
        .route("/invoices", get(list_invoices).post(create_invoice))
        .route("/invoices/{id}", get(get_invoice).delete(discard_invoice))
        .route("/invoices/{id}/issue", post(issue_invoice))
        .route("/invoices/{id}/void", post(void_invoice))
        .route("/invoices/{id}/payments", post(record_payment))
        .route("/invoices/{id}/payments/{payment}", delete(reverse_payment))
        .route("/invoices/{id}/pdf", get(invoice_pdf))
        .with_state(service)
}

#[derive(Deserialize)]
struct ListQuery {
    project: Option<NodeRef>,
}

async fn list_rates(State(s): S, Extension(p): Who) -> Result<Json<Vec<RateDto>>, SesError> {
    blocking(s, move |svc| svc.list_rates(&p)).await
}

async fn get_rate(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<Option<RateDto>>, SesError> {
    blocking(s, move |svc| svc.get_rate(&p, id)).await
}

async fn set_rate(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SetRate>,
) -> Result<Json<RateDto>, SesError> {
    blocking(s, move |svc| svc.set_rate(&p, id, body)).await
}

async fn project_rates(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<ProjectRates>, SesError> {
    blocking(s, move |svc| svc.project_rates(&p, id)).await
}

async fn clear_class_rate(
    State(s): S,
    Extension(p): Who,
    Path((id, class)): Path<(NodeRef, String)>,
) -> Result<Json<ProjectRates>, SesError> {
    blocking(s, move |svc| svc.clear_class_rate(&p, id, &class)).await
}

async fn rates_for(
    State(s): S,
    Extension(p): Who,
    Json(asks): Json<Vec<ses_ports::focus::RateAsk>>,
) -> Result<Json<Vec<Option<rust_decimal::Decimal>>>, SesError> {
    blocking(s, move |svc| svc.rates_for(&p, &asks)).await
}

async fn rate_classes(State(s): S) -> Result<Json<Vec<String>>, SesError> {
    blocking(s, move |svc| svc.rate_class_names()).await
}

async fn rate_schedule(State(s): S, Extension(p): Who) -> Result<Json<RateSchedule>, SesError> {
    blocking(s, move |svc| svc.rate_schedule(&p)).await
}

async fn set_rate_schedule(
    State(s): S,
    Extension(p): Who,
    Query(expect): Query<ses_ports::ExpectVersion>,
    Json(body): Json<RateSchedule>,
) -> Result<Json<RateSchedule>, SesError> {
    blocking(s, move |svc| svc.set_rate_schedule_at(&p, body, expect)).await
}

async fn list_invoices(
    State(s): S,
    Extension(p): Who,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<InvoiceSummary>>, SesError> {
    blocking(s, move |svc| svc.list_invoices(&p, q.project)).await
}

async fn create_invoice(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<NewInvoice>,
) -> Result<(StatusCode, Json<InvoiceDetail>), SesError> {
    let out = blocking_raw(s, move |svc| svc.create_draft(&p, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn get_invoice(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<InvoiceDetail>, SesError> {
    blocking(s, move |svc| svc.get_invoice(&p, id)).await
}

async fn discard_invoice(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.discard_draft(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn issue_invoice(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<IssueInvoice>,
) -> Result<Json<InvoiceDetail>, SesError> {
    blocking(s, move |svc| svc.issue(&p, id, body)).await
}

async fn void_invoice(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<VoidInvoice>,
) -> Result<Json<InvoiceDetail>, SesError> {
    blocking(s, move |svc| svc.void(&p, id, body)).await
}

async fn record_payment(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<NewPayment>,
) -> Result<(StatusCode, Json<InvoiceDetail>), SesError> {
    let out = blocking_raw(s, move |svc| svc.record_payment(&p, id, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn reverse_payment(
    State(s): S,
    Extension(p): Who,
    Path((id, payment)): Path<(NodeRef, NodeRef)>,
) -> Result<Json<InvoiceDetail>, SesError> {
    blocking(s, move |svc| svc.reverse_payment(&p, id, payment)).await
}

async fn invoice_pdf(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Response, SesError> {
    let (name, bytes) = blocking_raw(s, move |svc| svc.pdf(&p, id)).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/pdf".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        bytes,
    )
        .into_response())
}
