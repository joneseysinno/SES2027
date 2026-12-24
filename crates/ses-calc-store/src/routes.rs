//! `/api/calc`: calc nodes, independent of which suite shows them.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use ses_calc::MethodInfo;
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{ExpectVersion, NodeRef, Principal, SesError};

use crate::CalcStore;
use crate::dto::*;

type S = State<Arc<CalcStore>>;

pub fn router(store: Arc<CalcStore>) -> Router {
    Router::new()
        .route("/methods", get(methods))
        .route("/methods/{id}/schema", get(schema))
        .route("/methods/{id}/sketch", post(sketch))
        .route("/methods/{id}/views", post(views))
        .route("/projects/{id}/nodes", get(list).post(create))
        .route("/nodes/{id}", get(get_node).put(save).delete(delete))
        .route("/nodes/{id}/history", get(history))
        .route("/nodes/{id}/page", get(page))
        .route("/nodes/{id}/upgrade", get(upgrade_preview).post(upgrade))
        .route("/nodes/{id}/issue", post(issue))
        .route("/nodes/{id}/own", post(use_values))
        .route("/nodes/{id}/links", get(get_links).put(set_links))
        .route("/nodes/{id}/links/auto", post(auto_link))
        .route("/sources/{id}/dependents", get(dependents))
        .route("/sources/{id}/used-by", get(used_by))
        .route("/projects/{id}/checks", post(create_check))
        .route("/projects/{id}/slots", get(slots))
        .route("/projects/{id}/run", post(run_flows))
        .route("/projects/{id}/refresh", post(refresh))
        .route("/projects/{id}/sheets", get(sheet_plan).post(make_sheets))
        .route("/projects/{id}/sheets/rule", get(sheet_rule).put(save_sheet_rule))
        .route("/nodes/{id}/covers", get(covers))
        .route("/nodes/{id}/alternates", get(get_alternates).put(set_alternates))
        .route("/nodes/{id}/tries", get(get_tries).put(set_tries))
        .route("/projects/{id}/schedule", get(schedule))
        .route("/things/{id}/checks", get(checks_of))
        .with_state(store)
}

/// Do `f` to a calc, then bring what reads it up to date.
async fn then_refresh(
    store: Arc<CalcStore>,
    p: Principal,
    f: impl FnOnce(&CalcStore, &Principal) -> ses_ports::SesResult<CalcNodeDto> + Send + 'static,
) -> Result<Json<CalcNodeDto>, SesError> {
    let by = p.clone();
    let node = blocking_raw(store.clone(), move |st| f(st, &p)).await?;
    store.changed(&by, node.project);
    Ok(Json(node))
}

async fn refresh(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<RefreshDto>, SesError> {
    blocking(s, move |st| st.refresh(&p, id)).await
}

async fn methods(State(s): S) -> Json<Vec<MethodInfo>> {
    Json(s.methods())
}

async fn schema(
    State(s): S,
    Path(id): Path<String>,
) -> Result<Json<ses_calc::Schema>, SesError> {
    blocking(s, move |st| st.schema(&id)).await
}

async fn sketch(
    State(s): S,
    Path(id): Path<String>,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<ses_calc::Sketch>, SesError> {
    blocking(s, move |st| st.sketch(&id, &input)).await
}

async fn views(
    State(s): S,
    Path(id): Path<String>,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<Vec<ses_calc::sketch::View>>, SesError> {
    blocking(s, move |st| st.views(&id, &input)).await
}

async fn list(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<CalcNodeDto>>, SesError> {
    blocking(s, move |st| st.list(&p, id)).await
}

async fn create(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(body): Json<NewNode>,
) -> Result<(StatusCode, Json<CalcNodeDto>), SesError> {
    let node = then_refresh(s, p, move |st, p| st.create(p, id, body)).await?;
    Ok((StatusCode::CREATED, node))
}

async fn create_check(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(body): Json<NewCheck>,
) -> Result<(StatusCode, Json<CalcNodeDto>), SesError> {
    let node = blocking_raw(s, move |st| st.create_check(&p, id, body)).await?;
    Ok((StatusCode::CREATED, Json(node)))
}

async fn run_flows(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<FlowRunDto>, SesError> {
    blocking(s, move |st| st.run_flows(&p, id)).await
}

async fn sheet_plan(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<SheetPlanDto>, SesError> {
    blocking(s, move |st| st.sheet_plan(&p, id)).await
}

async fn make_sheets(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<SheetRunDto>, SesError> {
    blocking(s, move |st| st.make_sheets(&p, id)).await
}

async fn sheet_rule(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<SheetRuleState>, SesError> {
    blocking(s, move |st| {
        st.sheet_rule(&p, id)
            .map(|(rule, revision)| SheetRuleState { rule, revision })
    })
    .await
}

async fn save_sheet_rule(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<SheetRuleDto>,
) -> Result<Json<SheetRuleState>, SesError> {
    blocking(s, move |st| {
        st.save_sheet_rule(&p, id, body, expect)
            .map(|(rule, revision)| SheetRuleState { rule, revision })
    })
    .await
}

async fn covers(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<CoversDto>, SesError> {
    blocking(s, move |st| st.covers(&p, id)).await
}

async fn slots(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<SlotDto>>, SesError> {
    blocking(s, move |st| st.slots(&p, id)).await
}

async fn checks_of(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<CalcNodeDto>>, SesError> {
    blocking(s, move |st| st.checks_of(&p, id)).await
}

async fn get_node(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<CalcNodeDto>, SesError> {
    blocking(s, move |st| st.get(&p, id)).await
}

/// The calc's page as a bigraph with its dual run (ADR 0100); `null` when
/// the method does not describe its page yet.
async fn page(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Option<crate::dto::PageDto>>, SesError> {
    blocking(s, move |st| st.page(&p, id)).await
}

async fn save(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<SaveNode>,
) -> Result<Json<CalcNodeDto>, SesError> {
    then_refresh(s, p, move |st, p| st.save(p, id, body, expect)).await
}

async fn delete(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    let by = p.clone();
    let project = blocking_raw(s.clone(), move |st| {
        let project = st.project_of_calc(id)?;
        st.delete(&p, id)?;
        Ok(project)
    })
    .await?;
    s.changed(&by, project);
    Ok(StatusCode::NO_CONTENT)
}

async fn history(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<HistoryEntryDto>>, SesError> {
    blocking(s, move |st| st.history(&p, id)).await
}

async fn upgrade_preview(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<UpgradePreviewDto>, SesError> {
    blocking(s, move |st| st.upgrade_preview(&p, id)).await
}

async fn upgrade(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
) -> Result<Json<CalcNodeDto>, SesError> {
    then_refresh(s, p, move |st, p| st.upgrade(p, id, expect)).await
}

async fn issue(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(body): Json<IssueBody>,
) -> Result<Json<CalcNodeDto>, SesError> {
    blocking(s, move |st| st.issue(&p, id, body)).await
}

async fn use_values(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<CalcNodeDto>, SesError> {
    blocking(s, move |st| st.use_values(&p, id)).await
}

async fn dependents(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<DependentDto>>, SesError> {
    blocking(s, move |st| st.dependents_of(&p, id)).await
}

async fn used_by(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<ses_ports::describe::UseNode>, SesError> {
    blocking(s, move |st| st.used_by_tree(&p, id)).await
}

async fn get_links(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<LinkDto>>, SesError> {
    blocking(s, move |st| st.get(&p, id).map(|n| n.links)).await
}

async fn set_links(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<SetLinks>,
) -> Result<Json<CalcNodeDto>, SesError> {
    then_refresh(s, p, move |st, p| st.set_links(p, id, body, expect)).await
}

async fn auto_link(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
) -> Result<Json<CalcNodeDto>, SesError> {
    then_refresh(s, p, move |st, p| st.auto_link(p, id, expect)).await
}

async fn get_alternates(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<AlternatesState>, SesError> {
    blocking(s, move |st| st.alternates(&p, id)).await
}

async fn set_alternates(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<SetAlternates>,
) -> Result<Json<AlternatesState>, SesError> {
    blocking(s, move |st| st.set_alternates(&p, id, body, expect)).await
}

async fn get_tries(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<TriesState>, SesError> {
    blocking(s, move |st| st.tries(&p, id)).await
}

async fn set_tries(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<SetTries>,
) -> Result<Json<TriesState>, SesError> {
    blocking(s, move |st| st.set_tries(&p, id, body, expect)).await
}

async fn schedule(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<ScheduleDto>, SesError> {
    blocking(s, move |st| st.schedule(&p, id)).await
}
