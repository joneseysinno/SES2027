//! Typed calls to this suite's HTTP API (feature `client`).

use std::fmt::Display;

use ses_ports::NodeRef;
use ses_ports::client::{ApiClient, ApiError};

use crate::dto::*;
use crate::geom::V3;

pub const BASE: &str = "/api/draft";

pub fn assemblies(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/assemblies")
}

pub fn assembly(id: impl Display) -> String {
    format!("{BASE}/assemblies/{id}")
}

/// Marks are letters, digits and dashes in practice; escape the rest so a
/// mark can never change the path.
fn part(id: NodeRef, mark: &str) -> String {
    let mut m = String::new();
    for b in mark.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' {
            m.push(b as char);
        } else {
            m.push_str(&format!("%{b:02X}"));
        }
    }
    format!("{}/parts/{m}", assembly(id))
}

pub async fn starters(api: &ApiClient) -> Result<Vec<StarterDto>, ApiError> {
    api.get(&format!("{BASE}/starters")).await
}

pub async fn list(api: &ApiClient, project: NodeRef) -> Result<Vec<AssemblySummary>, ApiError> {
    api.get(&assemblies(project)).await
}

pub async fn create(
    api: &ApiClient,
    project: NodeRef,
    body: &NewAssembly,
) -> Result<AssemblyDto, ApiError> {
    api.post(&assemblies(project), body).await
}

pub async fn get(api: &ApiClient, id: NodeRef) -> Result<AssemblyDto, ApiError> {
    api.get(&assembly(id)).await
}

pub async fn save(
    api: &ApiClient,
    id: NodeRef,
    body: &SaveAssembly,
) -> Result<AssemblyDto, ApiError> {
    api.put(&assembly(id), body).await
}

pub async fn delete(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&assembly(id)).await
}

pub async fn relations(api: &ApiClient, id: NodeRef) -> Result<RelationsDto, ApiError> {
    api.get(&format!("{}/relations", assembly(id))).await
}

pub async fn view(api: &ApiClient, id: NodeRef, spacing: Option<f64>) -> Result<ViewDto, ApiError> {
    match spacing {
        Some(s) => api.get(&format!("{}/view?spacing={s}", assembly(id))).await,
        None => api.get(&format!("{}/view", assembly(id))).await,
    }
}

pub async fn slice(
    api: &ApiClient,
    id: NodeRef,
    body: &SliceRequest,
) -> Result<SliceDto, ApiError> {
    api.post(&format!("{}/slice", assembly(id)), body).await
}

pub async fn similar(
    api: &ApiClient,
    id: NodeRef,
    body: &SimilarQuery,
) -> Result<Vec<SimilarHit>, ApiError> {
    api.post(&format!("{}/similar", assembly(id)), body).await
}

pub async fn move_part(
    api: &ApiClient,
    id: NodeRef,
    mark: &str,
    revision: u32,
    by: V3,
) -> Result<AssemblyDto, ApiError> {
    api.post(
        &format!("{}/move", part(id, mark)),
        &MovePart { revision, by },
    )
    .await
}

pub async fn edit_part(
    api: &ApiClient,
    id: NodeRef,
    mark: &str,
    body: &EditPart,
) -> Result<AssemblyDto, ApiError> {
    api.patch(&part(id, mark), body).await
}

// --- building drafting ----------------------------------------------------

pub fn library_path() -> String {
    format!("{BASE}/library")
}

pub fn tree_path(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/tree")
}

/// The drafting window's scene for a field assembly.
pub fn assembly_scene(id: impl Display) -> String {
    format!("{BASE}/assemblies/{id}/scene")
}

/// The drafting window's scene for a project's building.
pub fn building_scene(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/building/scene")
}

/// Where one sheet of a project's set is served as SVG.
pub fn sheet_path(project: impl Display, number: &str) -> String {
    format!("{BASE}/projects/{project}/sheets/{number}")
}

pub async fn get_tree(api: &ApiClient, project: NodeRef) -> Result<TreeDto, ApiError> {
    api.get(&tree_path(project)).await
}

pub async fn save_tree(
    api: &ApiClient,
    project: NodeRef,
    body: &SaveTree,
) -> Result<TreeDto, ApiError> {
    api.put(&tree_path(project), body).await
}

/// Change a number of the building from the drawing view.
pub async fn edit_building(
    api: &ApiClient,
    project: NodeRef,
    body: &BuildingEdit,
) -> Result<TreeDto, ApiError> {
    api.post(&format!("{BASE}/projects/{project}/building"), body)
        .await
}

pub async fn library(api: &ApiClient) -> Result<Vec<LibraryEntry>, ApiError> {
    api.get(&library_path()).await
}

pub async fn add_library_item(
    api: &ApiClient,
    body: &SaveLibraryItem,
) -> Result<LibraryEntry, ApiError> {
    api.post(&library_path(), body).await
}

pub async fn save_library_item(
    api: &ApiClient,
    id: NodeRef,
    body: &SaveLibraryItem,
) -> Result<LibraryEntry, ApiError> {
    api.put(&format!("{}/{id}", library_path()), body).await
}

pub async fn delete_library_item(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&format!("{}/{id}", library_path())).await
}

// --- designs (ADR 0027) -------------------------------------------------------

pub fn designs(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/designs")
}

pub fn design(id: impl Display) -> String {
    format!("{BASE}/designs/{id}")
}

pub async fn create_design(
    api: &ApiClient,
    project: NodeRef,
    body: &NewDesign,
) -> Result<DesignDto, ApiError> {
    api.post(&designs(project), body).await
}

pub async fn get_design(api: &ApiClient, id: NodeRef) -> Result<DesignDto, ApiError> {
    api.get(&design(id)).await
}

pub async fn save_design(
    api: &ApiClient,
    id: NodeRef,
    body: &SaveDesign,
) -> Result<DesignDto, ApiError> {
    api.put(&design(id), body).await
}

pub async fn delete_design(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&design(id)).await
}

// --- drawings made by pulling (ADR 0128) --------------------------------------

pub fn drawings(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/drawings")
}

pub fn drawing(id: impl Display) -> String {
    format!("{BASE}/drawings/{id}")
}

pub async fn create_drawing(api: &ApiClient, project: NodeRef, body: &NewDrawing) -> Result<DrawingDto, ApiError> {
    api.post(&drawings(project), body).await
}

/// What is pulled in the project's model (started on first use).
pub fn model_drawing_path(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/model-drawing")
}

pub async fn model_drawing(api: &ApiClient, project: NodeRef) -> Result<DrawingDto, ApiError> {
    api.post(&model_drawing_path(project), &serde_json::json!({})).await
}

pub async fn get_drawing(api: &ApiClient, id: NodeRef) -> Result<DrawingDto, ApiError> {
    api.get(&drawing(id)).await
}

pub async fn save_drawing(api: &ApiClient, id: NodeRef, body: &SaveDrawing) -> Result<DrawingDto, ApiError> {
    api.put(&drawing(id), body).await
}

pub async fn delete_drawing(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&drawing(id)).await
}

// --- drawings read from a PDF (ADR 0051) --------------------------------------

pub fn scans(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/scans")
}

pub fn scan(id: impl Display) -> String {
    format!("{BASE}/scans/{id}")
}

/// The takeoff a scanned set built, as the drafting window draws it.
pub fn scan_scene(id: impl Display) -> String {
    format!("{BASE}/scans/{id}/scene")
}

pub async fn scan_kinds(api: &ApiClient) -> Result<Vec<crate::scan::KindChoice>, ApiError> {
    api.get(&format!("{BASE}/scan-kinds")).await
}

pub async fn list_scans(api: &ApiClient, project: NodeRef) -> Result<Vec<crate::scan::ScanSummary>, ApiError> {
    api.get(&scans(project)).await
}

/// Send a PDF to be read. `name` names the set.
fn query_text(t: &str) -> String {
    let mut q = String::new();
    for b in t.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' {
            q.push(b as char);
        } else {
            q.push_str(&format!("%{b:02X}"));
        }
    }
    q
}

pub async fn create_scan(api: &ApiClient, project: NodeRef, name: &str, pdf: Vec<u8>) -> Result<crate::scan::ScanDto, ApiError> {
    api.post_bytes(&format!("{}?name={}", scans(project), query_text(name)), "application/pdf", pdf).await
}

/// Read the PDF `file` as a new set (kept in the project's files too).
pub async fn create_scan_from(api: &ApiClient, project: NodeRef, name: &str, file: &str, bytes: Vec<u8>, about: crate::scan::PictureAbout) -> Result<crate::scan::ScanDto, ApiError> {
    api.post_bytes(&format!("{}?name={}&file={}{}", scans(project), query_text(name), query_text(file), about_text(about)), "application/octet-stream", bytes).await
}

/// What a person said about a picture, as query text.
fn about_text(about: crate::scan::PictureAbout) -> String {
    let [w, d] = about.size_ft;
    let part = |k: &str, v: Option<f64>| v.map(|v| format!("&{k}={v}")).unwrap_or_default();
    let frame = about.frame.map(|[a, b, c, d]| format!("&frame={a:.5},{b:.5},{c:.5},{d:.5}")).unwrap_or_default();
    part("width_ft", w) + &part("depth_ft", d) + &frame + &format!("&sketch={}&turns={}", about.sketch, about.turns) + &about.plan.map(|p| format!("&plan={p}")).unwrap_or_default()
}

/// A picture squared up and turned `turns` quarters, as a data address to show.
pub async fn squared_picture(api: &ApiClient, bytes: Vec<u8>, turns: u8) -> Result<String, ApiError> {
    api.post_bytes(&format!("{BASE}/pictures/squared?turns={turns}"), "application/octet-stream", bytes).await
}

/// Lay a PDF or a picture over a set and list where they disagree (ADR
/// 0178). Nothing is saved.
pub async fn overlay_scan(api: &ApiClient, id: NodeRef, file: &str, bytes: Vec<u8>, about: crate::scan::PictureAbout) -> Result<crate::scan::overlay::OverlayDto, ApiError> {
    api.post_bytes(&format!("{}/overlay?file={}{}", scan(id), query_text(file), about_text(about)), "application/octet-stream", bytes).await
}

/// Read one more PDF into a set (ADR 0064).
pub async fn add_pdf(api: &ApiClient, id: NodeRef, version: Option<u64>, file: &str, bytes: Vec<u8>, about: crate::scan::PictureAbout) -> Result<crate::scan::ScanDto, ApiError> {
    let v = version.map(|v| format!("&version={v}")).unwrap_or_default();
    api.post_bytes(&format!("{}/pdfs?file={}{v}{}", scan(id), query_text(file), about_text(about)), "application/octet-stream", bytes).await
}

pub async fn get_scan(api: &ApiClient, id: NodeRef) -> Result<crate::scan::ScanDto, ApiError> {
    api.get(&scan(id)).await
}

pub async fn delete_scan(api: &ApiClient, id: NodeRef) -> Result<(), ApiError> {
    api.delete(&scan(id)).await
}

pub async fn get_review(api: &ApiClient, id: NodeRef) -> Result<crate::scan::ReviewDto, ApiError> {
    api.get(&format!("{}/review", scan(id))).await
}

pub async fn save_review(api: &ApiClient, id: NodeRef, version: u64, body: &crate::scan::ScanReview) -> Result<crate::scan::ReviewDto, ApiError> {
    api.put(&format!("{}/review?version={version}", scan(id)), body).await
}

/// Add what a person drew (ADR 0060, 0173).
pub async fn add_find(api: &ApiClient, id: NodeRef, version: u64, body: &crate::scan::AddFind) -> Result<crate::scan::ReviewDto, ApiError> {
    api.post(&format!("{}/finds?version={version}", scan(id)), body).await
}

/// Split a find in two (ADR 0173).
pub async fn split_find(api: &ApiClient, id: NodeRef, version: u64, body: &crate::scan::SplitFind) -> Result<crate::scan::ReviewDto, ApiError> {
    api.post(&format!("{}/split?version={version}", scan(id)), body).await
}

/// Put a split piece back into the one beside it (ADR 0173).
pub async fn join_find(api: &ApiClient, id: NodeRef, version: u64, find: NodeRef) -> Result<crate::scan::ReviewDto, ApiError> {
    api.post_empty(&format!("{}/join/{find}?version={version}", scan(id))).await
}

/// Where a view's original sheets are (ADR 0173).
pub fn view_sheets(id: NodeRef, view: NodeRef) -> String {
    format!("{}/views/{view}/sheets", scan(id))
}

/// Propose the structure (ADR 0052) as a view of finds to check.
pub async fn frame_scan(api: &ApiClient, id: NodeRef, version: u64) -> Result<crate::scan::BuildDto, ApiError> {
    api.post_empty(&format!("{}/frame?version={version}", scan(id))).await
}

/// Plans of one storey on several sheets become one drawing (ADR 0068).
pub async fn combine_scan(api: &ApiClient, id: NodeRef, version: u64) -> Result<crate::scan::BuildDto, ApiError> {
    api.post_empty(&format!("{}/combine?version={version}", scan(id))).await
}

/// Start an analysis sheet for each beam mark without one (ADR 0158).
pub async fn start_member_checks(api: &ApiClient, id: NodeRef) -> Result<Vec<String>, ApiError> {
    api.post_empty(&format!("{}/member-checks", scan(id))).await
}

/// The structural sheets, drawn; `more` with what could still be shown.
pub fn sheets(id: impl Display, more: bool) -> String {
    format!("{}/sheets?more={more}", scan(id))
}

pub async fn scan_sheets(api: &ApiClient, id: NodeRef) -> Result<Vec<crate::scan::SheetSvg>, ApiError> {
    api.get(&sheets(id, false)).await
}

/// The sizes a piece can be, from its analysis sheet (ADR 0175).
pub async fn piece_sizes(api: &ApiClient, id: NodeRef, piece: &str) -> Result<crate::scan::PieceSizes, ApiError> {
    api.get(&format!("{}/sheets/size?piece={piece}", scan(id))).await
}

pub async fn resize_piece(api: &ApiClient, id: NodeRef, body: &crate::scan::PieceResize) -> Result<(), ApiError> {
    api.post(&format!("{}/sheets/size", scan(id)), body).await
}

/// Show or hide a piece on one sheet, or put it back (ADR 0171).
pub async fn pick_on_sheet(api: &ApiClient, id: NodeRef, body: &crate::scan::SheetPick) -> Result<(), ApiError> {
    api.post(&format!("{}/sheets/pick", scan(id)), body).await
}

// --- the learner (ADR 0058) ---------------------------------------------------

/// What the learner makes of a set.
pub fn scan_learned(id: impl Display) -> String {
    format!("{BASE}/scans/{id}/learned")
}

pub async fn set_scan_profile(api: &ApiClient, id: NodeRef, body: &crate::learn::SetProfile) -> Result<crate::learn::LearnedDto, ApiError> {
    api.put(&format!("{}/profile", scan(id)), body).await
}

pub fn read_profiles() -> String {
    format!("{BASE}/read-profiles")
}

pub async fn edit_profile(api: &ApiClient, id: NodeRef, body: &crate::learn::EditProfile) -> Result<crate::learn::ProfileDto, ApiError> {
    api.put(&format!("{}/{id}", read_profiles()), body).await
}

// --- a model drawn from prototypes (ADR 0086, 0088) -------------------------

/// The office prototype library (systems a tool can draw, then
/// connections).
pub fn protos() -> String {
    format!("{BASE}/protos")
}

/// A project's library (ADR 0101): its own copies, then the office's it
/// may copy in.
pub fn project_protos(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/protos")
}

/// One prototype of the project's library as a bigraph (ADR 0102).
pub fn proto_graph(project: impl Display, proto: &str) -> String {
    format!("{BASE}/projects/{project}/protos/graph?proto={}&depth=2", proto.replace('/', "%2F"))
}

/// A drawn thing as a bigraph: its prototype's, with its own values and
/// split members.
pub fn thing_graph(project: impl Display, thing: &str) -> String {
    format!("{BASE}/projects/{project}/drawn/things/{thing}/graph")
}

/// Change a prototype of the project's library through its graph.
pub async fn edit_proto(api: &ApiClient, project: NodeRef, body: &ProtoEditRequest) -> Result<Vec<ProtoDto>, ApiError> {
    api.post(&format!("{}/edit", project_protos(project)), body).await
}

/// Split one member out of a drawn thing's pattern.
pub async fn split_member(api: &ApiClient, project: NodeRef, thing: &str, body: &SplitRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/split", drawn_thing(project, thing)), body).await
}

/// The drawing sets' sheets hung in the model (ADR 0103).
pub fn drawn_sheets(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/drawn/sheets")
}

/// Move a hung sheet relative to where it hangs.
pub async fn move_sheet(api: &ApiClient, project: NodeRef, body: &MoveSheetRequest) -> Result<Vec<SheetDto>, ApiError> {
    api.post(&format!("{}/move", drawn_sheets(project)), body).await
}

/// Other projects a prototype can be copied from.
pub fn proto_sources(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/protos/sources")
}

/// Copy a prototype into the project (from the office, or another project).
pub async fn copy_proto(api: &ApiClient, project: NodeRef, body: &ProtoAction) -> Result<Vec<ProtoDto>, ApiError> {
    api.post(&format!("{}/copy", project_protos(project)), body).await
}

/// Take the newer version of what the project's copy came from.
pub async fn take_proto_update(api: &ApiClient, project: NodeRef, body: &ProtoAction) -> Result<Vec<ProtoDto>, ApiError> {
    api.post(&format!("{}/take", project_protos(project)), body).await
}

/// Save the project's copy to the office library.
pub async fn proto_to_office(api: &ApiClient, project: NodeRef, body: &ProtoAction) -> Result<Vec<ProtoDto>, ApiError> {
    api.post(&format!("{}/to-office", project_protos(project)), body).await
}

/// A project's drawn model: levels and what is drawn on them.
/// The project's drawn model, now.
pub async fn drawn_model(api: &ApiClient, project: NodeRef) -> Result<DrawnDto, ApiError> {
    api.get(&drawn(project)).await
}

pub fn drawn(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/drawn")
}

/// The drawn model in 3D, each thing as its members.
pub fn drawn_scene(project: impl Display) -> String {
    format!("{BASE}/projects/{project}/drawn/scene")
}

pub async fn add_level(
    api: &ApiClient,
    project: NodeRef,
    body: &NewLevel,
) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/levels", drawn(project)), body).await
}

pub async fn draw(
    api: &ApiClient,
    project: NodeRef,
    body: &DrawRequest,
) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/draw", drawn(project)), body).await
}

/// Join a junction's two things with a detail (ADR 0089).
pub async fn connect(
    api: &ApiClient,
    project: NodeRef,
    body: &ConnectRequest,
) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/connect", drawn(project)), body).await
}

/// Text as it goes in a query.
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A detail's section cut at a junction (ADR 0090).
pub async fn section(
    api: &ApiClient,
    project: NodeRef,
    q: &JunctionQuery,
) -> Result<SectionDto, ApiError> {
    api.get(&format!(
        "{}/section?a={}&a_port={}&b={}&b_port={}",
        drawn(project),
        enc(&q.a),
        enc(&q.a_port),
        enc(&q.b),
        enc(&q.b_port)
    ))
    .await
}

/// The drawn model's permit sheet as a PDF (ADR 0092).
pub async fn sheet_pdf(api: &ApiClient, project: NodeRef) -> Result<Vec<u8>, ApiError> {
    api.get_bytes(&format!("{}/sheet.pdf", drawn(project))).await
}

fn drawn_thing(project: NodeRef, thing: &str) -> String {
    format!("{}/things/{thing}", drawn(project))
}

/// Put drawn things in a system, or take them out (ADR 0144).
pub async fn set_system(api: &ApiClient, project: NodeRef, body: &SetSystemRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/systems", drawn(project)), body).await
}

/// Name a system of the project's own (ADR 0188).
pub async fn new_system(api: &ApiClient, project: NodeRef, body: &NewSystem) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/systems/new", drawn(project)), body).await
}

/// Make an assembly of things, pieces and assemblies.
pub async fn new_assembly(api: &ApiClient, project: NodeRef, body: &NewDrawnAssembly) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/assemblies/new", drawn(project)), body).await
}

/// Move things into an assembly, or out of theirs.
pub async fn move_into_assembly(api: &ApiClient, project: NodeRef, body: &MoveIntoAssembly) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/assemblies/move", drawn(project)), body).await
}

/// Rename a named system or an assembly, or take it away.
pub async fn change_named(api: &ApiClient, project: NodeRef, id: &str, body: &ChangeNamed) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/named/{id}", drawn(project)), body).await
}

/// Have a named system take in what is alike by itself, or stop that.
pub async fn system_takes(api: &ApiClient, project: NodeRef, id: &str, body: &SystemTakes) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/named/{id}/takes", drawn(project)), body).await
}

/// Delete drawn things, and assemblies with what is in them.
pub async fn delete_drawn(api: &ApiClient, project: NodeRef, body: &DeleteDrawn) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/delete", drawn(project)), body).await
}

/// What several drawn things have in common.
pub async fn several(api: &ApiClient, project: NodeRef, body: &Several) -> Result<SeveralDto, ApiError> {
    api.post(&format!("{}/several/shared", drawn(project)), body).await
}

/// One change to several drawn things.
pub async fn edit_several(api: &ApiClient, project: NodeRef, body: &EditSeveral) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/several", drawn(project)), body).await
}

/// Bring a design, a loose drawing or a field assembly into the model.
pub async fn bring(api: &ApiClient, project: NodeRef, body: &Bring) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/bring", drawn(project)), body).await
}

/// Start an assembly in the model that is built part by part.
pub async fn new_built(api: &ApiClient, project: NodeRef, body: &NewBuilt) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/built", drawn(project)), body).await
}

/// Mirror, array, align, trim or extend what is drawn.
pub async fn edit_drawn(api: &ApiClient, project: NodeRef, body: &EditRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/edit", drawn(project)), body).await
}

/// A system in the order something passes through it.
pub async fn follow_system(api: &ApiClient, project: NodeRef, system: &ses_ports::SystemFunction) -> Result<FollowDto, ApiError> {
    api.get(&format!("{}/follow?system={}", drawn(project), enc(system.id()))).await
}

/// Verify a drawn thing, or take that back (ADR 0180).
pub async fn verify_thing(api: &ApiClient, project: NodeRef, thing: &str, body: &VerifyRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/verify", drawn_thing(project, thing)), body).await
}

/// The sizes a verified thing can be, from its analysis sheet.
pub async fn thing_sizes(api: &ApiClient, project: NodeRef, thing: &str) -> Result<crate::scan::PieceSizes, ApiError> {
    api.get(&format!("{}/size", drawn_thing(project, thing))).await
}

pub async fn resize_thing(api: &ApiClient, project: NodeRef, thing: &str, body: &ResizeThing) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/size", drawn_thing(project, thing)), body).await
}

/// A drawn thing's properties (ADR 0093).
pub async fn thing_props(api: &ApiClient, project: NodeRef, thing: &str) -> Result<ThingPropsDto, ApiError> {
    api.get(&drawn_thing(project, thing)).await
}

pub async fn set_thing_values(api: &ApiClient, project: NodeRef, thing: &str, body: &SetValuesRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/values", drawn_thing(project, thing)), body).await
}

/// The project's shear wall sheets.
pub fn wall_sheets(project: impl std::fmt::Display) -> String {
    format!("{BASE}/projects/{project}/drawn/wall-sheets")
}

pub async fn set_wall_check(api: &ApiClient, project: NodeRef, wall: &str, body: &WallCheckRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/wall-check", drawn_thing(project, wall)), body).await
}

pub async fn change_thing_proto(api: &ApiClient, project: NodeRef, thing: &str, body: &ChangeProtoRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/proto", drawn_thing(project, thing)), body).await
}

pub async fn update_thing(api: &ApiClient, project: NodeRef, thing: &str, revision: u64) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/update", drawn_thing(project, thing)), &serde_json::json!({ "revision": revision })).await
}

pub async fn save_variation(api: &ApiClient, project: NodeRef, thing: &str, body: &VariationRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/variation", drawn_thing(project, thing)), body).await
}

pub async fn place_thing(api: &ApiClient, project: NodeRef, thing: &str, body: &PlaceRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/place", drawn_thing(project, thing)), body).await
}

pub async fn delete_thing(api: &ApiClient, project: NodeRef, thing: &str, revision: u64) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/delete", drawn_thing(project, thing)), &serde_json::json!({ "revision": revision })).await
}

/// Drag a handle of a drawn thing to a point (ADR 0095).
pub async fn drag_handle(api: &ApiClient, project: NodeRef, thing: &str, body: &DragRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/handle", drawn_thing(project, thing)), body).await
}

/// Propose a drawing set into the drawn model (ADR 0096).
pub async fn propose_scan(api: &ApiClient, project: NodeRef, body: &ProposeRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/propose", drawn(project)), body).await
}

/// The plans' lines under each proposed level (ADR 0096).
pub fn drawn_underlay(project: impl Display) -> String {
    format!("{}/underlay", drawn(project))
}

/// Say a proposed thing is right or not there (ADR 0096).
pub async fn check_proposed(api: &ApiClient, project: NodeRef, thing: &str, body: &CheckProposedRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/check", drawn_thing(project, thing)), body).await
}

/// Take back your last edit to the drawn model (ADR 0094).
pub async fn undo(api: &ApiClient, project: NodeRef) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{BASE}/projects/{project}/drawn/undo"), &serde_json::json!({})).await
}

/// Put back the edit last undone (ADR 0094).
pub async fn redo(api: &ApiClient, project: NodeRef) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{BASE}/projects/{project}/drawn/redo"), &serde_json::json!({})).await
}

/// A new variation of a library prototype (ADR 0093).
pub async fn new_variation(api: &ApiClient, project: NodeRef, body: &NewVariation) -> Result<Vec<ProtoDto>, ApiError> {
    api.post(&format!("{}/variations", project_protos(project)), body).await
}

/// Keep size options on a drafted thing; one is drawn (ADR 0110).
pub async fn keep_sizes(api: &ApiClient, project: NodeRef, thing: &str, body: &crate::dto::KeepSizesRequest) -> Result<DrawnDto, ApiError> {
    api.post(&format!("{}/sizes", drawn_thing(project, thing)), body).await
}
