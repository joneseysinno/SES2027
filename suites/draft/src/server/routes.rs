use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{NodeRef, Principal, SesError};

use super::DraftService;
use crate::dto::*;

type S = State<Arc<DraftService>>;
type Who = Extension<Principal>;

/// Routes for the drafting suite, mounted at `/api/draft`. The caller's
/// `Principal` must already be in the request extensions.
pub fn router(service: Arc<DraftService>) -> Router {
    Router::new()
        .route("/starters", get(starters))
        .route("/projects/{id}/assemblies", get(list).post(create))
        .route("/assemblies/{id}", get(get_one).put(save).delete(delete))
        .route("/assemblies/{id}/relations", get(relations))
        .route("/assemblies/{id}/view", get(view))
        .route("/assemblies/{id}/scene", get(scene))
        .route("/assemblies/{id}/slice", post(slice))
        .route("/assemblies/{id}/similar", post(similar))
        .route(
            "/assemblies/{id}/parts/{mark}",
            axum::routing::patch(edit_part),
        )
        .route("/assemblies/{id}/parts/{mark}/move", post(move_part))
        .route("/library", get(library).post(add_library_item))
        .route(
            "/library/{id}",
            axum::routing::put(save_library_item).delete(delete_library_item),
        )
        .route("/protos", get(list_protos))
        .route("/projects/{id}/protos", get(project_protos))
        .route("/projects/{id}/protos/variations", post(new_variation))
        .route("/projects/{id}/protos/copy", post(copy_proto))
        .route("/projects/{id}/protos/sources", get(proto_sources))
        .route("/projects/{id}/protos/graph", get(proto_graph))
        .route("/projects/{id}/protos/edit", post(edit_proto))
        .route("/projects/{id}/drawn/things/{thing}/graph", get(thing_graph))
        .route("/projects/{id}/drawn/things/{thing}/split", post(split_member))
        .route("/projects/{id}/protos/take", post(take_proto_update))
        .route("/projects/{id}/protos/to-office", post(proto_to_office))
        .route("/projects/{id}/drawn", get(drawn))
        .route("/projects/{id}/drawn/levels", post(add_level))
        .route("/projects/{id}/drawn/draw", post(draw))
        .route("/projects/{id}/drawn/connect", post(connect))
        .route("/projects/{id}/drawn/section", get(section))
        .route("/projects/{id}/drawn/systems", post(set_system))
        .route("/projects/{id}/drawn/systems/new", post(new_system))
        .route("/projects/{id}/drawn/assemblies/new", post(new_assembly))
        .route("/projects/{id}/drawn/assemblies/move", post(move_into_assembly))
        .route("/projects/{id}/drawn/named/{node}", post(change_named))
        .route("/projects/{id}/drawn/named/{node}/takes", post(system_takes))
        .route("/projects/{id}/drawn/delete", post(delete_drawn))
        .route("/projects/{id}/drawn/several", post(edit_several))
        .route("/projects/{id}/drawn/several/shared", post(several))
        .route("/projects/{id}/drawn/bring", post(bring))
        .route("/projects/{id}/drawn/built", post(new_built))
        .route("/projects/{id}/drawn/edit", post(edit_drawn))
        .route("/projects/{id}/drawn/follow", get(follow_system))
        .route("/projects/{id}/drawn/things/{thing}", get(thing_props))
        .route("/projects/{id}/drawn/things/{thing}/values", post(set_thing_values))
        .route("/projects/{id}/drawn/wall-sheets", get(wall_sheets))
        .route("/projects/{id}/drawn/things/{thing}/wall-check", post(set_wall_check))
        .route("/projects/{id}/drawn/things/{thing}/proto", post(change_thing_proto))
        .route("/projects/{id}/drawn/things/{thing}/update", post(update_thing))
        .route("/projects/{id}/drawn/things/{thing}/variation", post(save_variation))
        .route("/projects/{id}/drawn/things/{thing}/place", post(place_thing))
        .route("/projects/{id}/drawn/things/{thing}/delete", post(delete_thing))
        .route("/projects/{id}/drawn/things/{thing}/handle", post(drag_handle))
        .route("/projects/{id}/drawn/things/{thing}/sizes", post(keep_sizes))
        .route("/projects/{id}/drawn/things/{thing}/verify", post(verify_thing))
        .route("/projects/{id}/drawn/things/{thing}/size", get(thing_sizes).post(resize_thing))
        .route("/projects/{id}/drawn/undo", post(drawn_undo))
        .route("/projects/{id}/drawn/propose", post(propose_scan))
        .route("/projects/{id}/drawn/underlay", get(drawn_underlay))
        .route("/projects/{id}/drawn/sheets", get(drawn_sheets))
        .route("/projects/{id}/drawn/sheets/move", post(move_sheet))
        .route("/projects/{id}/drawn/things/{thing}/check", post(check_proposed))
        .route("/projects/{id}/drawn/redo", post(drawn_redo))
        .route("/projects/{id}/drawn/sheet.svg", get(drawn_sheet_svg))
        .route("/projects/{id}/drawn/sheet.pdf", get(drawn_sheet_pdf))
        .route("/projects/{id}/drawn/scene", get(drawn_scene))
        .route("/projects/{id}/tree", get(get_tree).put(save_tree))
        .route("/projects/{id}/building", post(edit_building))
        .route("/projects/{id}/building/scene", get(building_scene))
        .route("/projects/{id}/sheets/{number}", get(sheet_svg))
        .route(
            "/projects/{id}/designs",
            get(list_designs).post(create_design),
        )
        .route(
            "/designs/{id}",
            get(get_design).put(save_design).delete(delete_design),
        )
        .route(
            "/projects/{id}/drawings",
            get(list_drawings).post(create_drawing),
        )
        .route("/projects/{id}/model-drawing", post(model_drawing))
        .route(
            "/drawings/{id}",
            get(get_drawing).put(save_drawing).delete(delete_drawing),
        )
        .route("/scan-kinds", get(scan_kinds))
        .route(
            "/projects/{id}/scans",
            get(list_scans)
                .post(create_scan)
                .layer(axum::extract::DefaultBodyLimit::max(super::scan::MAX_PDF)),
        )
        .route("/scans/{id}", get(get_scan).delete(delete_scan))
        .route("/scans/{id}/pdfs", post(add_pdf).layer(axum::extract::DefaultBodyLimit::max(super::scan::MAX_PDF)))
        .route("/pictures/squared", post(squared_picture).layer(axum::extract::DefaultBodyLimit::max(super::scan::MAX_PDF)))
        .route("/scans/{id}/overlay", post(overlay_scan).layer(axum::extract::DefaultBodyLimit::max(super::scan::MAX_PDF)))
        .route("/scans/{id}/review", get(get_review).put(save_review))
        .route("/scans/{id}/split", post(split_find))
        .route("/scans/{id}/join/{find}", post(join_find))
        .route("/scans/{id}/views/{view}/sheets", get(view_sheets))
        .route("/scans/{id}/frame", post(frame_scan))
        .route("/scans/{id}/combine", post(combine_scan))
        .route("/scans/{id}/finds", post(add_find))
        .route("/scans/{id}/sheets", get(scan_sheets))
        .route("/scans/{id}/sheets/pick", post(pick_on_sheet))
        .route("/scans/{id}/sheets/size", get(piece_sizes).post(resize_piece))
        .route("/scans/{id}/member-checks", post(start_member_checks))
        .route("/scans/{id}/scene", get(scan_scene))
        // The learner (ADR 0058).
        .route("/scans/{id}/learned", get(scan_learned))
        .route("/scans/{id}/profile", axum::routing::put(set_scan_profile))
        .route("/read-profiles", get(list_profiles))
        .route("/read-profiles/{id}", axum::routing::put(edit_profile))
        .with_state(service)
}

// --- drawings read from a PDF (ADR 0051) --------------------------------------

#[derive(Deserialize)]
struct ScanName {
    #[serde(default)]
    name: String,
    /// The PDF's file name, as kept in the project's files.
    #[serde(default)]
    file: String,
    #[serde(default)]
    version: Option<u64>,
    /// For a picture: how wide and deep the building on it is, ft.
    #[serde(default)]
    width_ft: Option<f64>,
    #[serde(default)]
    depth_ft: Option<f64>,
    /// The box round it, `left,top,right,bottom`, 0 to 1.
    #[serde(default)]
    frame: String,
    /// Drawn by hand.
    #[serde(default)]
    sketch: bool,
    /// Quarter turns clockwise.
    #[serde(default)]
    turns: u8,
    /// Which plan ([`crate::scan::PICTURE_PLANS`]).
    #[serde(default)]
    plan: Option<u8>,
}

impl ScanName {
    fn about(&self) -> Result<crate::scan::PictureAbout, SesError> {
        let frame = if self.frame.is_empty() {
            None
        } else {
            let v: Vec<f64> = self.frame.split(',').filter_map(|v| v.parse().ok()).filter(|v: &f64| v.is_finite()).collect();
            Some(<[f64; 4]>::try_from(v).map_err(|_| SesError::Invalid("The box round the building is four numbers.".into()))?)
        };
        Ok(crate::scan::PictureAbout { size_ft: [self.width_ft, self.depth_ft], frame, sketch: self.sketch, turns: self.turns, plan: self.plan })
    }
}

async fn scan_kinds(State(s): S) -> Json<Vec<crate::scan::KindChoice>> {
    Json(s.scan_kinds())
}

async fn list_scans(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<Vec<crate::scan::ScanSummary>>, SesError> {
    blocking(s, move |svc| svc.list_scans(&p, project)).await
}

/// The body is the PDF, or the picture, itself.
async fn create_scan(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Query(q): Query<ScanName>,
    body: axum::body::Bytes,
) -> Result<(StatusCode, Json<crate::scan::ScanDto>), SesError> {
    let out = blocking_raw(s, move |svc| {
        if q.file.trim().is_empty() { svc.create_scan(&p, project, &q.name, &body) } else { svc.create_scan_from(&p, project, &q.name, &q.file, &body, q.about()?) }
    })
    .await?;
    Ok((StatusCode::CREATED, Json(out)))
}

/// The body is one more PDF for the set.
async fn add_pdf(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(q): Query<ScanName>,
    body: axum::body::Bytes,
) -> Result<Json<crate::scan::ScanDto>, SesError> {
    let out = blocking_raw(s, move |svc| svc.add_pdf(&p, id, q.version, &q.file, &body, q.about()?)).await?;
    Ok(Json(out))
}

/// The body is a picture; the answer is it squared up, as a data address.
async fn squared_picture(State(s): S, Extension(_p): Who, Query(q): Query<ScanName>, body: axum::body::Bytes) -> Result<Json<String>, SesError> {
    Ok(Json(blocking_raw(s, move |svc| svc.squared_picture(&body, q.turns)).await?))
}

/// The body is the PDF or picture to lay over the set (ADR 0178).
async fn overlay_scan(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(q): Query<ScanName>,
    body: axum::body::Bytes,
) -> Result<Json<crate::scan::overlay::OverlayDto>, SesError> {
    let out = blocking_raw(s, move |svc| svc.overlay_scan(&p, id, &q.file, &body, q.about()?)).await?;
    Ok(Json(out))
}

async fn get_scan(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<crate::scan::ScanDto>, SesError> {
    blocking(s, move |svc| svc.get_scan(&p, id)).await
}

async fn delete_scan(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_scan(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_review(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<crate::scan::ReviewDto>, SesError> {
    blocking(s, move |svc| svc.get_review(&p, id)).await
}

async fn save_review(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(v): Query<ses_ports::ExpectVersion>,
    Json(body): Json<crate::scan::ScanReview>,
) -> Result<Json<crate::scan::ReviewDto>, SesError> {
    blocking(s, move |svc| svc.save_review(&p, id, v.version, body)).await
}

async fn add_find(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(v): Query<ses_ports::ExpectVersion>,
    Json(body): Json<crate::scan::AddFind>,
) -> Result<Json<crate::scan::ReviewDto>, SesError> {
    blocking(s, move |svc| svc.add_find(&p, id, v.version, body)).await
}

async fn split_find(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(v): Query<ses_ports::ExpectVersion>,
    Json(body): Json<crate::scan::SplitFind>,
) -> Result<Json<crate::scan::ReviewDto>, SesError> {
    blocking(s, move |svc| svc.split_find(&p, id, v.version, body)).await
}

async fn join_find(
    State(s): S,
    Extension(p): Who,
    Path((id, find)): Path<(NodeRef, NodeRef)>,
    Query(v): Query<ses_ports::ExpectVersion>,
) -> Result<Json<crate::scan::ReviewDto>, SesError> {
    blocking(s, move |svc| svc.join_find(&p, id, v.version, find)).await
}

async fn view_sheets(
    State(s): S,
    Extension(p): Who,
    Path((id, view)): Path<(NodeRef, NodeRef)>,
) -> Result<Json<Vec<crate::scan::SheetPicture>>, SesError> {
    blocking(s, move |svc| svc.view_sheets(&p, id, view)).await
}

async fn frame_scan(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(v): Query<ses_ports::ExpectVersion>,
) -> Result<Json<crate::scan::BuildDto>, SesError> {
    blocking(s, move |svc| {
        svc.frame_scan(&p, id, v.version)
            .map(|(review, notes)| crate::scan::BuildDto { review, notes })
    })
    .await
}

async fn combine_scan(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(v): Query<ses_ports::ExpectVersion>,
) -> Result<Json<crate::scan::BuildDto>, SesError> {
    blocking(s, move |svc| {
        let notes = svc.combine_views(&p, id, v.version)?;
        Ok(crate::scan::BuildDto { review: svc.get_review(&p, id)?, notes })
    })
    .await
}

#[derive(serde::Deserialize)]
struct SheetsQuery {
    #[serde(default)]
    more: bool,
}

async fn scan_sheets(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(q): Query<SheetsQuery>,
) -> Result<Json<Vec<crate::scan::SheetSvg>>, SesError> {
    blocking(s, move |svc| svc.scan_sheets(&p, id, q.more)).await
}

/// Show or hide a piece on a sheet, or put it back.
async fn pick_on_sheet(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<crate::scan::SheetPick>,
) -> Result<Json<()>, SesError> {
    blocking(s, move |svc| svc.pick_on_sheet(&p, id, &body)).await
}

#[derive(serde::Deserialize)]
struct PieceQuery {
    piece: String,
}

async fn piece_sizes(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(q): Query<PieceQuery>,
) -> Result<Json<crate::scan::PieceSizes>, SesError> {
    blocking(s, move |svc| svc.piece_sizes(&p, id, &q.piece)).await
}

/// Change a piece's size, on the analysis sheet that sizes it.
async fn resize_piece(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<crate::scan::PieceResize>,
) -> Result<Json<()>, SesError> {
    blocking(s, move |svc| svc.resize_piece(&p, id, &body)).await
}

async fn start_member_checks(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<String>>, SesError> {
    blocking(s, move |svc| svc.start_member_checks(&p, id)).await
}

async fn scan_scene(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<ses_view::Scene>, SesError> {
    blocking(s, move |svc| svc.scan_scene(&p, id)).await
}

async fn list_protos(State(s): S) -> Result<Json<Vec<ProtoDto>>, SesError> {
    blocking(s, move |svc| svc.protos()).await
}

async fn new_variation(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<NewVariation>,
) -> Result<Json<Vec<ProtoDto>>, SesError> {
    blocking(s, move |svc| svc.new_variation(&p, project, body)).await
}

async fn project_protos(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>) -> Result<Json<Vec<ProtoDto>>, SesError> {
    blocking(s, move |svc| svc.project_protos(&p, project)).await
}

async fn proto_sources(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>) -> Result<Json<Vec<ProtoSourceDto>>, SesError> {
    blocking(s, move |svc| svc.proto_sources(&p, project)).await
}

#[derive(Deserialize)]
struct GraphQuery {
    proto: String,
    #[serde(default)]
    depth: Option<usize>,
}

async fn proto_graph(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Query(q): Query<GraphQuery>,
) -> Result<Json<ses_bigraph::Bigraph>, SesError> {
    blocking(s, move |svc| svc.proto_graph(&p, project, &q.proto, q.depth.unwrap_or(2))).await
}

async fn edit_proto(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<ProtoEditRequest>,
) -> Result<Json<Vec<ProtoDto>>, SesError> {
    blocking(s, move |svc| svc.edit_proto(&p, project, body)).await
}

async fn thing_graph(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
) -> Result<Json<ses_bigraph::Bigraph>, SesError> {
    blocking(s, move |svc| svc.thing_graph(&p, project, &thing)).await
}

async fn split_member(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<SplitRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.split_member(&p, project, &thing, body)).await
}

async fn drawn_sheets(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>) -> Result<Json<Vec<SheetDto>>, SesError> {
    blocking(s, move |svc| svc.drawn_sheets(&p, project)).await
}

async fn move_sheet(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<MoveSheetRequest>,
) -> Result<Json<Vec<SheetDto>>, SesError> {
    blocking(s, move |svc| svc.move_sheet(&p, project, body)).await
}

async fn copy_proto(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<ProtoAction>,
) -> Result<Json<Vec<ProtoDto>>, SesError> {
    blocking(s, move |svc| svc.copy_proto(&p, project, body)).await
}

async fn take_proto_update(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<ProtoAction>,
) -> Result<Json<Vec<ProtoDto>>, SesError> {
    blocking(s, move |svc| svc.take_proto_update(&p, project, body)).await
}

async fn proto_to_office(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<ProtoAction>,
) -> Result<Json<Vec<ProtoDto>>, SesError> {
    blocking(s, move |svc| svc.proto_to_office(&p, project, body)).await
}

async fn drawn(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.drawn_model(&p, project)).await
}

async fn add_level(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<NewLevel>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.add_level(&p, project, body)).await
}

async fn draw(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<DrawRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.draw(&p, project, body)).await
}

async fn connect(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<ConnectRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.connect(&p, project, body)).await
}

async fn section(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Query(q): Query<JunctionQuery>,
) -> Result<Json<SectionDto>, SesError> {
    blocking(s, move |svc| svc.section(&p, project, q)).await
}

async fn drawn_sheet_svg(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<axum::response::Response, SesError> {
    use axum::response::IntoResponse;
    let svg = blocking_raw(s, move |svc| svc.sheet(&p, project)).await?;
    Ok(([(axum::http::header::CONTENT_TYPE, "image/svg+xml")], svg).into_response())
}

async fn drawn_sheet_pdf(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<axum::response::Response, SesError> {
    use axum::response::IntoResponse;
    let pdf = blocking_raw(s, move |svc| svc.sheet_pdf(&p, project)).await?;
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "application/pdf"),
            (axum::http::header::CONTENT_DISPOSITION, "attachment; filename=\"S1.pdf\""),
        ],
        pdf,
    )
        .into_response())
}

async fn thing_props(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
) -> Result<Json<ThingPropsDto>, SesError> {
    blocking(s, move |svc| svc.thing_props(&p, project, &thing)).await
}

async fn keep_sizes(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<crate::dto::KeepSizesRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.keep_sizes(&p, project, &thing, body)).await
}

async fn verify_thing(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<crate::dto::VerifyRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.verify_thing(&p, project, &thing, body)).await
}

async fn thing_sizes(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
) -> Result<Json<crate::scan::PieceSizes>, SesError> {
    blocking(s, move |svc| svc.thing_sizes(&p, project, &thing)).await
}

async fn resize_thing(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<crate::dto::ResizeThing>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.resize_thing(&p, project, &thing, body.size.as_deref())).await
}

async fn set_system(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<SetSystemRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.set_system(&p, project, body)).await
}

async fn new_system(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>, Json(body): Json<crate::dto::NewSystem>) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.new_system(&p, project, body)).await
}

async fn new_assembly(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>, Json(body): Json<crate::dto::NewDrawnAssembly>) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.new_assembly(&p, project, body)).await
}

async fn move_into_assembly(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>, Json(body): Json<crate::dto::MoveIntoAssembly>) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.move_into_assembly(&p, project, body)).await
}

async fn change_named(
    State(s): S,
    Extension(p): Who,
    Path((project, node)): Path<(NodeRef, NodeRef)>,
    Json(body): Json<crate::dto::ChangeNamed>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.change_named(&p, project, node, body)).await
}

async fn system_takes(
    State(s): S,
    Extension(p): Who,
    Path((project, node)): Path<(NodeRef, NodeRef)>,
    Json(body): Json<crate::dto::SystemTakes>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.system_takes(&p, project, node, body)).await
}

async fn delete_drawn(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>, Json(body): Json<crate::dto::DeleteDrawn>) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.delete_drawn(&p, project, body)).await
}

async fn several(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>, Json(body): Json<Several>) -> Result<Json<SeveralDto>, SesError> {
    blocking(s, move |svc| svc.several(&p, project, body)).await
}

async fn edit_several(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>, Json(body): Json<EditSeveral>) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.edit_several(&p, project, body)).await
}

async fn bring(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>, Json(body): Json<crate::dto::Bring>) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.bring(&p, project, body)).await
}

async fn new_built(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>, Json(body): Json<crate::dto::NewBuilt>) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.new_built(&p, project, body)).await
}

async fn edit_drawn(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>, Json(body): Json<crate::dto::EditRequest>) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.edit_drawn(&p, project, body)).await
}

#[derive(serde::Deserialize)]
struct FollowQuery {
    system: ses_ports::SystemFunction,
}

async fn follow_system(State(s): S, Extension(p): Who, Path(project): Path<NodeRef>, Query(q): Query<FollowQuery>) -> Result<Json<crate::dto::FollowDto>, SesError> {
    blocking(s, move |svc| svc.follow_system(&p, project, &q.system)).await
}

async fn set_thing_values(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<SetValuesRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.set_thing_values(&p, project, &thing, body)).await
}

async fn wall_sheets(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<Vec<WallSheetDto>>, SesError> {
    blocking(s, move |svc| svc.wall_sheets(&p, project)).await
}

async fn set_wall_check(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<WallCheckRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.set_wall_check(&p, project, &thing, body)).await
}

async fn change_thing_proto(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<ChangeProtoRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.change_thing_proto(&p, project, &thing, body)).await
}

#[derive(Deserialize)]
struct AtRevision {
    revision: u64,
}

async fn update_thing(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<AtRevision>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.update_thing(&p, project, &thing, body.revision)).await
}

async fn place_thing(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<PlaceRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.place_thing(&p, project, &thing, body)).await
}

async fn delete_thing(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<AtRevision>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.delete_thing(&p, project, &thing, body.revision)).await
}

async fn drag_handle(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<DragRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.drag_handle(&p, project, &thing, body)).await
}

async fn propose_scan(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<ProposeRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.propose_scan(&p, project, body)).await
}

async fn check_proposed(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<CheckProposedRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.check_proposed(&p, project, &thing, body.right, body.revision)).await
}

async fn drawn_underlay(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<Vec<[f64; 6]>>, SesError> {
    blocking(s, move |svc| svc.drawn_underlay(&p, project)).await
}

async fn drawn_undo(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.undo(&p, project)).await
}

async fn drawn_redo(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.redo(&p, project)).await
}

async fn save_variation(
    State(s): S,
    Extension(p): Who,
    Path((project, thing)): Path<(NodeRef, String)>,
    Json(body): Json<VariationRequest>,
) -> Result<Json<DrawnDto>, SesError> {
    blocking(s, move |svc| svc.save_variation(&p, project, &thing, body)).await
}

async fn drawn_scene(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<ses_view::Scene>, SesError> {
    blocking(s, move |svc| svc.drawn_scene(&p, project)).await
}

async fn starters(State(s): S) -> Json<Vec<StarterDto>> {
    Json(s.starters())
}

async fn list(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<Vec<AssemblySummary>>, SesError> {
    blocking(s, move |svc| svc.list(&p, project)).await
}

async fn create(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<NewAssembly>,
) -> Result<(StatusCode, Json<AssemblyDto>), SesError> {
    let out = blocking_raw(s, move |svc| svc.create(&p, project, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn get_one(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<AssemblyDto>, SesError> {
    blocking(s, move |svc| svc.get(&p, id)).await
}

async fn save(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SaveAssembly>,
) -> Result<Json<AssemblyDto>, SesError> {
    blocking(s, move |svc| svc.save(&p, id, body)).await
}

async fn delete(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn relations(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<RelationsDto>, SesError> {
    blocking(s, move |svc| svc.relations(&p, id)).await
}

#[derive(Deserialize)]
struct ViewQuery {
    #[serde(default)]
    spacing: Option<f64>,
}

async fn view(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(q): Query<ViewQuery>,
) -> Result<Json<ViewDto>, SesError> {
    blocking(s, move |svc| svc.view(&p, id, q.spacing)).await
}

async fn scene(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<ses_view::Scene>, SesError> {
    blocking(s, move |svc| svc.scene(&p, id)).await
}

async fn building_scene(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<ses_view::Scene>, SesError> {
    blocking(s, move |svc| svc.building_scene(&p, project)).await
}

async fn slice(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SliceRequest>,
) -> Result<Json<SliceDto>, SesError> {
    blocking(s, move |svc| svc.slice(&p, id, body)).await
}

async fn similar(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SimilarQuery>,
) -> Result<Json<Vec<SimilarHit>>, SesError> {
    blocking(s, move |svc| svc.similar(&p, id, body)).await
}

async fn edit_part(
    State(s): S,
    Extension(p): Who,
    Path((id, mark)): Path<(NodeRef, String)>,
    Json(body): Json<EditPart>,
) -> Result<Json<AssemblyDto>, SesError> {
    blocking(s, move |svc| svc.edit_part(&p, id, &mark, body)).await
}

async fn move_part(
    State(s): S,
    Extension(p): Who,
    Path((id, mark)): Path<(NodeRef, String)>,
    Json(body): Json<MovePart>,
) -> Result<Json<AssemblyDto>, SesError> {
    blocking(s, move |svc| svc.move_part(&p, id, &mark, body)).await
}

// --- building drafting ----------------------------------------------------

async fn library(State(s): S, Extension(p): Who) -> Result<Json<Vec<LibraryEntry>>, SesError> {
    blocking(s, move |svc| svc.library(&p)).await
}

async fn add_library_item(
    State(s): S,
    Extension(p): Who,
    Json(body): Json<SaveLibraryItem>,
) -> Result<(StatusCode, Json<LibraryEntry>), SesError> {
    let out = blocking_raw(s, move |svc| svc.add_library_item(&p, body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn save_library_item(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SaveLibraryItem>,
) -> Result<Json<LibraryEntry>, SesError> {
    blocking(s, move |svc| svc.save_library_item(&p, id, body)).await
}

async fn delete_library_item(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_library_item(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_tree(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<TreeDto>, SesError> {
    blocking(s, move |svc| svc.get_tree(&p, project)).await
}

async fn edit_building(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<BuildingEdit>,
) -> Result<Json<TreeDto>, SesError> {
    blocking(s, move |svc| svc.edit_building(&p, project, body)).await
}

async fn save_tree(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<SaveTree>,
) -> Result<Json<TreeDto>, SesError> {
    blocking(s, move |svc| svc.save_tree(&p, project, body)).await
}

/// One sheet of the project's set ("S-1") as an SVG document, for
/// documents and printing.
async fn sheet_svg(
    State(s): S,
    Extension(p): Who,
    Path((project, number)): Path<(NodeRef, String)>,
) -> Result<([(axum::http::header::HeaderName, &'static str); 1], String), SesError> {
    let svg = blocking_raw(s, move |svc| svc.sheet_svg(&p, project, &number)).await?;
    Ok(([(axum::http::header::CONTENT_TYPE, "image/svg+xml")], svg))
}

async fn list_designs(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<Vec<DesignSummary>>, SesError> {
    blocking(s, move |svc| svc.list_designs(&p, project)).await
}

async fn create_design(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<NewDesign>,
) -> Result<Json<DesignDto>, SesError> {
    blocking(s, move |svc| svc.create_design(&p, project, body)).await
}

async fn get_design(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<DesignDto>, SesError> {
    blocking(s, move |svc| svc.get_design(&p, id)).await
}

async fn save_design(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SaveDesign>,
) -> Result<Json<DesignDto>, SesError> {
    blocking(s, move |svc| svc.save_design(&p, id, body)).await
}

async fn delete_design(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_design(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- drawings made by pulling (ADR 0128) --------------------------------------

async fn list_drawings(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<Vec<DrawingSummary>>, SesError> {
    blocking(s, move |svc| svc.list_drawings(&p, project)).await
}

async fn create_drawing(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
    Json(body): Json<NewDrawing>,
) -> Result<Json<DrawingDto>, SesError> {
    blocking(s, move |svc| svc.create_drawing(&p, project, body)).await
}

async fn model_drawing(
    State(s): S,
    Extension(p): Who,
    Path(project): Path<NodeRef>,
) -> Result<Json<DrawingDto>, SesError> {
    blocking(s, move |svc| svc.model_drawing(&p, project)).await
}

async fn get_drawing(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<Json<DrawingDto>, SesError> {
    blocking(s, move |svc| svc.get_drawing(&p, id)).await
}

async fn save_drawing(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<SaveDrawing>,
) -> Result<Json<DrawingDto>, SesError> {
    blocking(s, move |svc| svc.save_drawing(&p, id, body)).await
}

async fn delete_drawing(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
) -> Result<StatusCode, SesError> {
    blocking_raw(s, move |svc| svc.delete_drawing(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- the learner (ADR 0058) ---------------------------------------------------

async fn scan_learned(State(s): S, Extension(p): Who, Path(id): Path<NodeRef>) -> Result<Json<crate::learn::LearnedDto>, SesError> {
    blocking(s, move |svc| svc.learned(&p, id)).await
}

async fn set_scan_profile(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Json(body): Json<crate::learn::SetProfile>,
) -> Result<Json<crate::learn::LearnedDto>, SesError> {
    blocking(s, move |svc| svc.set_scan_profile(&p, id, body)).await
}

async fn list_profiles(State(s): S, Extension(p): Who) -> Result<Json<Vec<crate::learn::ProfileDto>>, SesError> {
    blocking(s, move |svc| svc.list_profiles(&p)).await
}

async fn edit_profile(
    State(s): S,
    Extension(p): Who,
    Path(id): Path<NodeRef>,
    Query(v): Query<ses_ports::ExpectVersion>,
    Json(body): Json<crate::learn::EditProfile>,
) -> Result<Json<crate::learn::ProfileDto>, SesError> {
    blocking(s, move |svc| svc.edit_profile(&p, id, v.version, body)).await
}
