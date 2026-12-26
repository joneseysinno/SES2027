use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{NodeRef, Principal, SesError};

use super::AnalysisService;
use crate::dto::*;

type S = State<Arc<AnalysisService>>;

pub fn router(service: Arc<AnalysisService>) -> Router {
    Router::new()
        .route("/calculators", get(calculators))
        .route("/seismic-lookup", post(seismic_lookup))
        .route("/projects/{id}/runs", get(list_runs).post(create_run))
        .route(
            "/projects/{id}/criteria",
            get(get_criteria).put(save_criteria),
        )
        .route("/projects/{id}/systems", get(systems))
        .route("/projects/{id}/drawn-shape", get(drawn_shape))
        .route("/projects/{id}/systems/lateral/start-checks", post(start_lateral_checks))
        .route("/projects/{id}/criteria/values", get(criteria_values))
        .route("/projects/{id}/criteria/used-by", get(criteria_used_by))
        .route("/projects/{id}/site-data", get(site_data).post(fill_site_data))
        .route(
            "/runs/{id}",
            get(get_run).put(update_run).delete(delete_run),
        )
        .route("/runs/{id}/history", get(list_run_history))
        .route("/codes", get(code_library))
        .route("/codes/flagged", get(code_flagged))
        .route("/codes/editions/{id}/outline", get(code_outline))
        .route("/codes/items/{node}", get(code_item))
        .route("/codes/items/{node}/checks", post(check_code_item))
        .route("/books", get(books))
        .route("/books/{method}", get(book))
        .route("/books/{method}/marks", post(mark_book))
        .route("/books/{method}/proven", post(set_proven))
        .route("/books/{method}/sheets/{sheet}", get(sheet_audit).post(check_sheet))
        .route("/picked-sheets", get(picked_sheets))
        .route("/office-defaults", get(office_defaults).put(save_office_defaults))
        .route("/result-views", get(result_views).post(create_result_view))
        .route(
            "/result-views/{id}",
            get(result_view).put(save_result_view).delete(delete_result_view),
        )
        .with_state(service)
}

async fn calculators(State(s): S) -> Json<Vec<CalculatorInfo>> {
    Json(s.calculators())
}

async fn list_runs(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<RunDto>>, SesError> {
    blocking(s, move |svc| svc.list_runs(&p, id)).await
}

async fn systems(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<SystemDto>>, SesError> {
    blocking(s, move |svc| svc.systems(&p, id)).await
}

async fn drawn_shape(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<ses_criteria::parts::drawn::DrawnShape>, SesError> {
    blocking(s, move |svc| svc.drawn_shape(&p, id)).await
}

async fn start_lateral_checks(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<StartedChecksDto>, SesError> {
    blocking(s, move |svc| svc.start_lateral_checks(&p, id)).await
}

async fn create_run(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(body): Json<NewRun>,
) -> Result<(StatusCode, Json<RunDto>), SesError> {
    let run = blocking_raw(s, move |svc| svc.create_run(&p, id, body)).await?;
    Ok((StatusCode::CREATED, Json(run)))
}

async fn get_run(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<RunDto>, SesError> {
    blocking(s, move |svc| svc.get_run(&p, id)).await
}

async fn update_run(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ses_ports::ExpectVersion>,
    Json(body): Json<SaveRun>,
) -> Result<Json<RunDto>, SesError> {
    blocking(s, move |svc| svc.update_run_at(&p, id, body, expect)).await
}

async fn delete_run(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_run(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_run_history(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<HistoryEntryDto>>, SesError> {
    blocking(s, move |svc| svc.list_run_history(&p, id)).await
}

async fn get_criteria(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<CriteriaDto>, SesError> {
    blocking(s, move |svc| svc.get_criteria(&p, id)).await
}

async fn save_criteria(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(body): Json<SaveCriteria>,
) -> Result<Json<CriteriaDto>, SesError> {
    blocking(s, move |svc| svc.save_criteria(&p, id, body)).await
}

async fn criteria_values(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<CriteriaValueDto>>, SesError> {
    blocking(s, move |svc| svc.criteria_values(&p, id)).await
}

async fn criteria_used_by(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(q): Query<UsedByQuery>,
) -> Result<Json<ses_ports::describe::UseNode>, SesError> {
    blocking(s, move |svc| svc.criteria_used_by(&p, id, q)).await
}

async fn site_data(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(q): Query<SiteDataQuery>,
) -> Result<Json<SiteDataDto>, SesError> {
    blocking(s, move |svc| svc.site_data(&p, id, q)).await
}

async fn fill_site_data(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(q): Query<SiteDataQuery>,
    Json(body): Json<SiteFillRequest>,
) -> Result<Json<SiteDataDto>, SesError> {
    blocking(s, move |svc| svc.fill_site_data(&p, id, body, q)).await
}

async fn seismic_lookup(
    State(s): S,
    Extension(p): Extension<Principal>,
    Json(body): Json<SeismicLookupRequest>,
) -> Result<Json<SeismicLookupResponse>, SesError> {
    blocking(s, move |svc| svc.seismic_lookup(&p, body)).await
}

async fn code_library(State(s): S) -> Result<Json<LibrarySummary>, SesError> {
    blocking(s, move |svc| svc.code_library()).await
}

#[derive(serde::Deserialize)]
struct EditionQuery {
    edition: Option<String>,
}

async fn code_flagged(
    State(s): S,
    Query(q): Query<EditionQuery>,
) -> Result<Json<Vec<FlaggedItem>>, SesError> {
    blocking(s, move |svc| svc.code_flagged(q.edition.as_deref())).await
}

async fn code_outline(
    State(s): S,
    Path(id): Path<String>,
) -> Result<Json<Vec<OutlineRow>>, SesError> {
    blocking(s, move |svc| svc.code_outline(&id)).await
}

async fn code_item(State(s): S, Path(node): Path<NodeRef>) -> Result<Json<ItemView>, SesError> {
    blocking(s, move |svc| svc.code_item(node)).await
}

async fn check_code_item(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(node): Path<NodeRef>,
    Json(body): Json<CheckInput>,
) -> Result<(StatusCode, Json<CheckRec>), SesError> {
    let rec = blocking_raw(s, move |svc| svc.check_code_item(&p, node, body)).await?;
    Ok((StatusCode::CREATED, Json(rec)))
}

async fn books(State(s): S) -> Result<Json<Vec<BookSummary>>, SesError> {
    blocking(s, move |svc| svc.books()).await
}

async fn book(State(s): S, Path(method): Path<String>) -> Result<Json<BookView>, SesError> {
    blocking(s, move |svc| svc.book(&method)).await
}

async fn mark_book(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(method): Path<String>,
    Json(body): Json<MarkInput>,
) -> Result<Json<BookView>, SesError> {
    blocking(s, move |svc| svc.mark_book(&p, &method, body)).await
}

async fn set_proven(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(method): Path<String>,
    Json(body): Json<ProvenInput>,
) -> Result<Json<BookView>, SesError> {
    blocking(s, move |svc| svc.set_proven(&p, &method, body)).await
}

async fn sheet_audit(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path((method, sheet)): Path<(String, NodeRef)>,
) -> Result<Json<SheetAudit>, SesError> {
    blocking(s, move |svc| svc.sheet_audit(&p, &method, sheet)).await
}

async fn check_sheet(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path((method, sheet)): Path<(String, NodeRef)>,
    Json(body): Json<SheetCheckInput>,
) -> Result<Json<SheetAudit>, SesError> {
    blocking(s, move |svc| svc.check_sheet(&p, &method, sheet, body)).await
}

async fn picked_sheets(State(s): S, Extension(p): Extension<Principal>) -> Result<Json<Vec<PickedSheet>>, SesError> {
    blocking(s, move |svc| svc.picked_sheets(&p)).await
}

async fn office_defaults(State(s): S) -> Result<Json<OfficeDefaultsDto>, SesError> {
    blocking(s, move |svc| svc.office_defaults()).await
}

async fn save_office_defaults(
    State(s): S,
    Extension(p): Extension<Principal>,
    Query(expect): Query<ses_ports::ExpectVersion>,
    Json(body): Json<ses_criteria::OfficeDefaults>,
) -> Result<Json<OfficeDefaultsDto>, SesError> {
    blocking(s, move |svc| svc.save_office_defaults(&p, body, expect)).await
}

async fn result_views(State(s): S) -> Result<Json<Vec<ResultViewDto>>, SesError> {
    blocking(s, move |svc| svc.result_views()).await
}

async fn result_view(State(s): S, Path(id): Path<NodeRef>) -> Result<Json<ResultViewDto>, SesError> {
    blocking(s, move |svc| svc.result_view(id)).await
}

async fn create_result_view(
    State(s): S,
    Extension(p): Extension<Principal>,
    Json(body): Json<ses_report::Slice>,
) -> Result<Json<ResultViewDto>, SesError> {
    blocking(s, move |svc| svc.create_result_view(&p, &body)).await
}

async fn save_result_view(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ses_ports::ExpectVersion>,
    Json(body): Json<ses_report::Slice>,
) -> Result<Json<ResultViewDto>, SesError> {
    blocking(s, move |svc| svc.save_result_view(&p, id, &body, expect)).await
}

async fn delete_result_view(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_result_view(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
