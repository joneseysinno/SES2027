//! The drafting window (ADR 0025, 0026, 0027): the WebGPU view that will
//! replace the field view and the drawing view. It draws a scene (the
//! building, one field assembly, or a design made from scratch) from the
//! parts' own fields, over the work-plane grid.
//!
//! The window is Rust compiled to wasm (crates/ses-wgpu-web). The server
//! hands out the package at `/assets/wgpu/`; this component makes the
//! canvas, imports the module from there, and starts it. Mouse, keys,
//! drawing and the cursor chip run inside the wasm. What a tool makes comes
//! back here as a proposal, goes into the design document (the one save
//! path), and the new scene goes back to the window. A 3D mouse read by the
//! desktop shell (`ses_ui::devices`) is passed on here too.

use std::time::Duration;

use dioxus::document;
use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    DocSpec, DocStore, Ribbon, RibbonButton, RibbonGroup, Stored, use_action, use_api, use_doc,
    use_doc_store, use_get,
};
use ses_view::make::Made;
use suite_draft::client;
use suite_draft::design::Design;
use suite_draft::dto::{
    AssemblySummary, DesignDto, DesignSummary, DrawRequest, DrawingDto, DrawingSummary, DrawnDto,
    NewDesign, ProtoDto, SaveDesign, SaveDrawing,
};

use crate::design_panel::DesignPanel;
use crate::drawn_panel::DrawnPanel;
use crate::library::{Library, Shelf, Taken, ViewAsk};
use crate::node_card::{CARD_CSS, Context, NodeCard};
use crate::view::{DraftView, view_path};

const CANVAS: &str = "ses-wgpu-canvas";
const LABELS: &str = "ses-wgpu-labels";
const CHIP: &str = "ses-wgpu-chip";
const STATUS: &str = "ses-wgpu-status";

pub(crate) const WINDOW_CSS: &str = r#"
.dw3-wrap { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 10px; }
.dw3 { position: relative; height: calc(var(--view-h, 100vh) - 250px); min-height: 420px; border-radius: 8px; overflow: hidden; background: #17191d; }
.dw3 canvas { width: 100%; height: 100%; display: block; outline: none; cursor: crosshair; }
.dw3-chip { position: absolute; display: none; pointer-events: none; white-space: pre; font: 12px/1.45 ui-monospace, SFMono-Regular, Menlo, monospace; color: #eef2f8; background: rgba(10, 12, 16, 0.82); border: 1px solid rgba(255, 255, 255, 0.12); border-radius: 6px; padding: 4px 8px; }
.dw3-status { position: absolute; left: 10px; bottom: 8px; font-size: 12px; color: #9aa3b2; pointer-events: none; }
.dw3-keys { position: absolute; right: 10px; top: 8px; font-size: 11px; line-height: 1.5; color: #8a93a3; text-align: right; pointer-events: none; }
.dw3-src { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin-bottom: 8px; font-size: 12px; }
.dw3-tools { position: absolute; left: 10px; top: 8px; display: flex; gap: 4px; flex-wrap: wrap; }
.dw3-tools button { font-size: 12px; padding: 3px 9px; border-radius: 5px; border: 1px solid rgba(255,255,255,0.16); background: rgba(20,22,27,0.85); color: #d7dce5; cursor: pointer; }
.dw3-tools button.on { background: #f0b545; color: #17191d; border-color: #f0b545; }
.dw3-shape { font-size: 12px; width: 120px; padding: 3px 6px; border-radius: 5px; border: 1px solid rgba(255,255,255,0.25); background: rgba(20,22,27,0.9); color: #eef2f8; }
.dw3-tools button kbd { opacity: 0.6; font-size: 10px; margin-left: 4px; }
.dw3-note { color: var(--muted, #7a8494); font-size: 12px; }
.dw3-said { position: absolute; left: 10px; bottom: 28px; font-size: 12px; color: #f0c675; pointer-events: none; }
.dw3-msg { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; padding: 24px; color: #cfd6e2; font-size: 14px; text-align: center; }
.dw3-dev { display: flex; gap: 6px; align-items: center; font-size: 12px; color: var(--muted, #7a8494); }
.dw3-side { width: 340px; max-height: calc(var(--view-h, 100vh) - 250px); overflow: auto; font-size: 12px; }
.dw3-undo { display: flex; gap: 6px; margin-bottom: 6px; }
.dw3-side:focus { outline: none; }
.dw3-side h4 { margin: 10px 0 4px; font-size: 12px; text-transform: uppercase; letter-spacing: 0.04em; color: var(--muted, #7a8494); }
.dw3-pick { display: flex; flex-wrap: wrap; gap: 6px; margin: 4px 0; }
.dw3-part { border: 1px solid var(--line, #d9dde3); border-radius: 6px; padding: 6px 8px; margin-bottom: 6px; }
.dw3-part.picked { border-color: #f0b545; box-shadow: 0 0 0 1px #f0b545; }
.dw3-row { display: grid; grid-template-columns: 64px minmax(0, 1fr); gap: 4px 6px; align-items: center; margin: 2px 0; }
.dw3-row input, .dw3-row select { width: 100%; font-size: 12px; padding: 2px 4px; }
.dw3-dims { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 4px; }
.dw3-dims input { width: 100%; font-size: 12px; padding: 2px 4px; }
.dw3-flag { color: #b5462f; margin: 2px 0; }
.dw3-changed { color: #0b5394; font-weight: 600; }
.dw3-section { margin: 6px 0; background: #fff; border: 1px solid #ccd; border-radius: 4px; }
.dw3-section svg { width: 100%; height: auto; display: block; }
.dw3-head { display: flex; gap: 6px; align-items: center; justify-content: space-between; }
"#;

#[derive(Clone, PartialEq)]
enum Status {
    Loading,
    Running,
    Failed(String),
}

impl Source {
    fn of(view: DraftView) -> Self {
        match view {
            DraftView::Model => Source::Drawn,
            DraftView::Set(id) => Source::Takeoff(id),
            DraftView::Design(id) => Source::Design(id),
            DraftView::Drawing(id) => Source::Drawing(id),
            DraftView::AssemblyIn3d(id) => Source::Assembly(id),
            _ => Source::Building,
        }
    }
}

/// Keys the window already knows, offered as view commands.
const VIEW_KEYS: [(&str, &str); 6] = [
    ("f", "Fit all (F)"),
    ("t", "Top (T)"),
    ("g", "Grid (G)"),
    ("o", "Ortho (O)"),
    ("u", "Units (U)"),
    ("l", "Second camera (L)"),
];
/// These only where pieces are pulled.
const EYE_KEYS: [(&str, &str); 2] = [("b", "Best angle (B)"), ("v", "Keep view (V)")];

/// What the window shows.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Source {
    Building,
    Assembly(NodeRef),
    Design(NodeRef),
    /// A drawing made by pulling (ADR 0128).
    Drawing(NodeRef),
    /// What a scanned drawing set built, as nested nodes.
    Takeoff(NodeRef),
    /// The model drawn from library prototypes on levels (ADR 0086, 0088).
    Drawn,
}

const TOOLS: [(&str, &str, &str); 8] = [
    ("look", "Look", "Esc"),
    ("block", "Block", "B"),
    ("rod", "Rod", "R"),
    ("sketch", "Sketch", "S"),
    ("hole", "Hole", "H"),
    ("place", "Place", "P"),
    ("relate", "Relate", "A"),
    ("member", "Member", "W"),
];

/// The tools of a drawing made by pulling (ADR 0128).
const PULLS: [(&str, &str); 3] = [
    ("pull", "Pull (Esc)"),
    ("point", "Point (P)"),
    ("profile", "Profile (S)"),
];

pub(crate) fn design_spec(id: NodeRef) -> DocSpec<DesignDto> {
    DocSpec::new(
        move |api| async move {
            let d = client::get_design(&api, id).await?;
            Ok(Stored {
                revision: d.revision as u64,
                doc: d,
            })
        },
        move |api, d: DesignDto, rev| async move {
            let body = SaveDesign {
                revision: rev as u32,
                design: d.design,
            };
            let d = client::save_design(&api, id, &body).await?;
            Ok(Stored {
                revision: d.revision as u64,
                doc: d,
            })
        },
    )
}

pub(crate) fn drawing_spec(id: NodeRef) -> DocSpec<DrawingDto> {
    fn stored(d: DrawingDto) -> Stored<DrawingDto> {
        Stored { revision: d.revision as u64, doc: d }
    }
    DocSpec::new(
        move |api| async move { Ok(stored(client::get_drawing(&api, id).await?)) },
        move |api, d: DrawingDto, rev| async move {
            let body = SaveDrawing {
                revision: rev as u32,
                name: d.name,
                drawing: d.drawing,
            };
            Ok(stored(client::save_drawing(&api, id, &body).await?))
        },
    )
}

/// The scene of a design, as the window reads it.
fn design_scene(d: &Design) -> String {
    serde_json::to_string(&d.scene(&d.solve())).unwrap_or_default()
}

fn win_js(call: &str) -> String {
    format!("window.sesWgpu && window.sesWgpu['{CANVAS}'] && window.sesWgpu['{CANVAS}'].{call};")
}

/// By thing: a name for what is placed, and where.
type PlacedByChecks = Vec<(String, String, Vec<f64>)>;

/// What the scene draws only because a shear wall check says so.
fn placed_by_checks(d: &DrawnDto) -> PlacedByChecks {
    let holds = d.hardware.iter().map(|h| (h.connection.clone(), String::new(), h.uplift.places.iter().flat_map(|p| [p.along_in, f64::from(u8::from(p.ends))]).collect()));
    let corners = d
        .things
        .iter()
        .filter_map(|t| Some((t.id.clone(), t.corners.as_ref()?)))
        .map(|(id, c)| (id, c.product.clone(), c.openings.iter().flat_map(|o| [o.x_in, o.z_in, [o.start_in, o.end_in]].concat()).collect()));
    holds.chain(corners).collect()
}

#[component]
pub fn DraftWindow(project: ReadSignal<String>, view: ReadSignal<DraftView>) -> Element {
    let api = use_api();
    let api_base = api.base_url();
    let draw_api_root = api.clone();
    let store = use_doc_store();
    let mut status = use_signal(|| Status::Loading);
    let mut started = use_signal(|| false);
    // What is shown comes from the path (the project tree picks it); the
    // signal follows the path on each render (AGENTS.md rule 15).
    let mut source = use_signal(|| Source::of(view()));
    if *source.peek() != Source::of(view()) {
        source.set(Source::of(view()));
    }
    let mut tool = use_signal(|| "look".to_string());
    let mut shape = use_signal(|| "W12x26".to_string());
    let mut profile = use_signal(|| "W10x22".to_string());
    let mut said = use_signal(String::new);
    let mut picked = use_signal(String::new);
    let mut device = use_signal(|| None::<String>);
    let mut speed = use_signal(|| 1.0f64);
    let mut turn = use_signal(|| 1.0f64);
    let mut new_name = use_signal(String::new);
    let mut sent = use_signal(|| None::<Source>);
    let mut nodes_on = use_signal(|| false);
    let mut ctx = use_signal(|| None::<Context>);
    let action = use_action();
    let assemblies = use_get::<Vec<AssemblySummary>>(move || client::assemblies(project()));
    let mut designs = use_get::<Vec<DesignSummary>>(move || client::designs(project()));
    let drawings = use_get::<Vec<DrawingSummary>>(move || client::drawings(project()));
    let scene = use_get::<serde_json::Value>(move || match source() {
        Source::Building | Source::Design(_) | Source::Drawing(_) | Source::Drawn => client::building_scene(project()),
        Source::Assembly(id) => client::assembly_scene(id),
        Source::Takeoff(id) => client::scan_scene(id),
    });
    // The project's model: its systems as a scene, and the one drawing
    // pulled in among them (ADR 0130). Asked for only while it is open, so
    // neither is ever another view's.
    let mut model_scene = ses_ui::use_get_when::<serde_json::Value>(move || {
        (source() == Source::Drawn).then(|| client::drawn_scene(project()))
    });
    let model_api = api.clone();
    let model_drawing = use_resource(move || {
        let api = model_api.clone();
        let pid = (source() == Source::Drawn).then(|| project().parse::<NodeRef>().ok()).flatten();
        async move {
            match pid {
                Some(pid) => client::model_drawing(&api, pid).await.map(|d| Some(d.id)),
                None => Ok(None),
            }
        }
    });
    let model_text = use_memo(move || match &*model_scene.read() {
        Some(Ok(Some(v))) => Some(v.to_string()),
        // Nothing drawn yet.
        Some(Err(e)) if e.status == 404 => serde_json::to_string(&ses_view::Scene::default()).ok(),
        _ => None,
    });
    let mut shelf = use_signal(|| Shelf::Profiles);
    // A holdown's uplift is its shear wall check's (ADR 0143), so once the
    // model has a check, a save anywhere (that sheet) asks for it again.
    let mut follows = use_signal(|| false);
    let feed = store.clone();
    let mut drawn = use_get::<DrawnDto>(move || {
        if follows() {
            let _ = feed.changes();
        }
        client::drawn(project())
    });
    use_effect(move || {
        let now = matches!(&*drawn.read(), Some(Ok(d)) if d.follows_checks);
        if now != *follows.peek() {
            follows.set(now);
        }
    });
    // The checks also say where the holdowns (ADR 0162) and the corner
    // straps (ADR 0165) go, so when that changes the scene is drawn again.
    let held = use_memo(move || match &*drawn.read() {
        Some(Ok(d)) => Some(placed_by_checks(d)),
        _ => None,
    });
    let mut shown = use_signal(|| None::<PlacedByChecks>);
    use_effect(move || {
        let now = held();
        if now.is_some() && now != *shown.peek() {
            if shown.peek().is_some() {
                model_scene.restart();
            }
            shown.set(now);
        }
    });
    // The drawing sets hung in the model (ADR 0103): plans under the
    // levels they were proposed on, elevations hinged on the plan edge
    // they look at. Their lines are the window's underlay.
    let mut underlay = use_get::<Vec<suite_draft::dto::SheetDto>>(move || client::drawn_sheets(project()));
    let mut protos = use_get::<Vec<ProtoDto>>(move || client::project_protos(project()));
    let mut drawing = use_signal(|| None::<String>);
    let mut active_level = use_signal(|| None::<String>);
    let mut takeoffs = use_get::<Vec<suite_draft::scan::ScanSummary>>(move || client::scans(project()));
    // Whether the open thing is this project's: `None` while its list
    // loads. A path naming another project's thing shows nothing of it.
    let belongs = move |src: Source| -> Option<bool> {
        fn has<T>(r: &Option<Result<Vec<T>, ses_ports::client::ApiError>>, f: impl Fn(&T) -> bool) -> Option<bool> {
            match r {
                Some(Ok(l)) => Some(l.iter().any(f)),
                Some(Err(_)) => Some(false),
                None => None,
            }
        }
        match src {
            Source::Assembly(id) => has(&assemblies.read(), |a| a.id == id),
            Source::Takeoff(id) => has(&takeoffs.read(), |t| t.id == id),
            Source::Design(id) => has(&designs.read(), |d| d.id == id),
            Source::Drawing(id) => has(&drawings.read(), |d| d.id == id),
            Source::Building | Source::Drawn => Some(true),
        }
    };
    let design_id = match source() {
        Source::Design(id) if belongs(Source::Design(id)) == Some(true) => Some(id),
        _ => None,
    };
    let doc = use_doc(design_id.map(suite_draft::keys::design), move || {
        design_spec(design_id.expect("a design is open"))
    });
    let drawing_id = match source() {
        Source::Drawing(id) if belongs(Source::Drawing(id)) == Some(true) => Some(id),
        Source::Drawn => match &*model_drawing.read() {
            Some(Ok(id)) => *id,
            _ => None,
        },
        _ => None,
    };
    let pulled = use_doc(drawing_id.map(suite_draft::keys::drawing), move || {
        drawing_spec(drawing_id.expect("a drawing is open"))
    });
    let running = status() == Status::Running;

    // The building or an assembly: hand each scene to the window once it
    // is running.
    use_effect(move || {
        let running = status() == Status::Running;
        let src = source();
        if matches!(src, Source::Design(_) | Source::Drawing(_) | Source::Drawn) {
            return;
        }
        if belongs(src) != Some(true) {
            return;
        }
        if running && matches!(&*scene.read(), Some(Err(_))) {
            // Nothing to show for this view: clear what was drawn before.
            let empty = serde_json::to_string(&ses_view::Scene::default()).unwrap_or_default();
            let lit = serde_json::to_string(&empty).unwrap_or_else(|_| "\"{}\"".into());
            document::eval(&win_js(&format!("set_scene({lit})")));
            sent.set(None);
        }
        if let (true, Some(Ok(v))) = (running, &*scene.read()) {
            let text = serde_json::to_string(v).unwrap_or_default();
            let lit = serde_json::to_string(&text).unwrap_or_else(|_| "\"{}\"".into());
            document::eval(&win_js(&format!("set_scene({lit})")));
            if matches!(src, Source::Takeoff(_)) && *sent.peek() != Some(src) {
                // A drawing set reads as its nesting: storeys hold walls,
                // walls their openings.
                document::eval(&win_js("set_nodes_view(true)"));
                nodes_on.set(true);
            }
            sent.set(Some(src));
        }
    });

    // The drawn model's handles: the window draws the picked thing's and
    // lets them be dragged (ADR 0095).
    use_effect(move || {
        let running = status() == Status::Running;
        let on = source() == Source::Drawn;
        let handles: Vec<ses_view::Handle> = match (&*drawn.read(), on) {
            (Some(Ok(d)), true) => d
                .things
                .iter()
                .flat_map(|t| {
                    t.handles.iter().map(|h| ses_view::Handle {
                        key: t.id.clone(),
                        name: h.name.clone(),
                        at_in: h.at_in,
                        along: h.along,
                    })
                })
                .collect(),
            _ => Vec::new(),
        };
        if running {
            let text = serde_json::to_string(&handles).unwrap_or_else(|_| "[]".into());
            let lit = serde_json::to_string(&text).unwrap_or_default();
            document::eval(&win_js(&format!("set_handles({lit})")));
        }
    });

    use_effect(move || {
        let running = status() == Status::Running;
        let on = source() == Source::Drawn;
        let lines: Vec<[f64; 6]> = match (&*underlay.read(), on) {
            (Some(Ok(v)), true) => v.iter().flat_map(|s| s.lines.iter().copied()).collect(),
            _ => Vec::new(),
        };
        if running {
            let text = serde_json::to_string(&lines).unwrap_or_else(|_| "[]".into());
            let lit = serde_json::to_string(&text).unwrap_or_default();
            document::eval(&win_js(&format!("set_underlay({lit})")));
        }
    });

    // A design: draw it whenever the document changes; the camera stays
    // put while it is the same design.
    let design_json: Option<(NodeRef, String)> = doc
        .and_then(|d| d.get())
        .map(|d| (d.id, design_scene(&d.design)));
    let push = (design_json, running);
    use_effect(use_reactive!(|push| {
        let (Some((id, json)), true) = push else {
            return;
        };
        let lit = serde_json::to_string(&json).unwrap_or_else(|_| "\"{}\"".into());
        let same = *sent.peek() == Some(Source::Design(id));
        let call = if same { "update_scene" } else { "set_scene" };
        document::eval(&win_js(&format!("{call}({lit})")));
        sent.set(Some(Source::Design(id)));
    }));

    // A drawing: the window keeps its own copy to pull on, and this hands it
    // the saved one when it opens and when someone else changes it.
    let pulled_json: Option<(NodeRef, String)> = pulled
        .and_then(|d| d.get())
        .map(|d| (d.id, serde_json::to_string(&d.drawing).unwrap_or_default()));
    let pull = (pulled_json.filter(|_| source() != Source::Drawn), running);
    use_effect(use_reactive!(|pull| {
        let (Some((id, json)), true) = pull else {
            return;
        };
        let lit = serde_json::to_string(&json).unwrap_or_else(|_| "\"{}\"".into());
        let fresh = *sent.peek() != Some(Source::Drawing(id));
        document::eval(&win_js(&format!("set_drawing({lit}, {fresh})")));
        if fresh {
            let p = serde_json::to_string(&*profile.peek()).unwrap_or_default();
            document::eval(&win_js(&format!("set_profile({p})")));
            tool.set("pull".to_string());
            said.set(String::new());
        }
        sent.set(Some(Source::Drawing(id)));
    }));

    // The model: the drawing first, then the systems round it. Both keep the
    // camera while it is the same model. Someone who may only look, at a
    // model nothing was pulled in, gets an empty drawing.
    let no_drawing = matches!(&*model_drawing.read(), Some(Err(_)));
    let model = (
        source() == Source::Drawn && running,
        pulled
            .and_then(|d| d.get())
            .map(|d| serde_json::to_string(&d.drawing).unwrap_or_default())
            .or_else(|| no_drawing.then(|| "{}".to_string())),
        model_text(),
    );
    let mut shown_model = use_signal(|| (String::new(), String::new()));
    use_effect(use_reactive!(|model| {
        let (true, Some(json), Some(scene)) = model else { return };
        let fresh = *sent.peek() != Some(Source::Drawn);
        let was = shown_model.peek().clone();
        if fresh || was.0 != json {
            let lit = serde_json::to_string(&json).unwrap_or_else(|_| "\"{}\"".into());
            document::eval(&win_js(&format!("set_drawing({lit}, {fresh})")));
        }
        if fresh || was.1 != scene {
            let lit = serde_json::to_string(&scene).unwrap_or_else(|_| "\"{}\"".into());
            document::eval(&win_js(&format!("set_model({lit}, {fresh})")));
            if let Some(l) = active_level.peek().clone() {
                let lit = serde_json::to_string(&l).unwrap_or_default();
                document::eval(&win_js(&format!("hook({lit})")));
            }
        }
        if fresh {
            let p = serde_json::to_string(&*profile.peek()).unwrap_or_default();
            document::eval(&win_js(&format!("set_profile({p})")));
            tool.set("pull".to_string());
            said.set(String::new());
        }
        shown_model.set((json, scene));
        sent.set(Some(Source::Drawn));
    }));

    // Ctrl+Z in the window takes back pulls and system edits in one order.
    let steps = (
        match &*drawn.read() {
            Some(Ok(d)) if source() == Source::Drawn => Some((d.undo, d.redo)),
            _ => None,
        },
        sent() == Some(Source::Drawn),
    );
    use_effect(use_reactive!(|steps| {
        if let (Some((undo, redo)), true) = steps {
            document::eval(&win_js(&format!("set_host_steps({undo}, {redo})")));
        }
    }));

    // The 3D mouse: pass its readings to the window while it runs.
    use_future(move || async move {
        let mut last_buttons = 0u32;
        loop {
            ses_ui::sleep(Duration::from_millis(16)).await;
            let r = ses_ui::devices::six_dof();
            let name = r.as_ref().map(|r| r.device.clone());
            if *device.peek() != name {
                device.set(name);
            }
            let Some(r) = r else { continue };
            if *status.peek() != Status::Running {
                continue;
            }
            let moving =
                r.t.iter()
                    .chain(&r.r)
                    .any(|v| v.abs() > ses_view::sixdof::DEAD);
            if moving {
                let [tx, ty, tz] = r.t;
                let [rx, ry, rz] = r.r;
                let (sp, tu) = (*speed.peek(), *turn.peek());
                document::eval(&win_js(&format!(
                    "six_dof({tx}, {ty}, {tz}, {rx}, {ry}, {rz}, {sp}, {tu})"
                )));
            }
            // Left button: everything in view; right button: look down.
            let pressed = r.buttons & !last_buttons;
            if pressed & 1 != 0 {
                document::eval(&win_js("key('f')"));
            }
            if pressed & 2 != 0 {
                document::eval(&win_js("key('t')"));
            }
            last_buttons = r.buttons;
        }
    });

    let notes: Vec<String> = match (source(), &*scene.read()) {
        (Source::Design(_) | Source::Drawing(_), _) => Vec::new(),
        (Source::Drawn, _) => match &*model_scene.read() {
            Some(Ok(Some(v))) => v["notes"]
                .as_array()
                .map(|a| a.iter().filter_map(|n| n.as_str().map(String::from)).collect())
                .unwrap_or_default(),
            Some(Err(e)) if e.status != 404 => vec![e.to_string()],
            Some(_) => Vec::new(),
            None => vec!["Loading…".into()],
        },
        (_, Some(Ok(v))) => v["notes"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|n| n.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
        (_, Some(Err(e))) => vec![e.to_string()],
        (_, None) => vec!["Loading…".into()],
    };

    use_drop(|| {
        document::eval(&format!(
            "if (window.sesWgpu && window.sesWgpu['{CANVAS}']) {{ window.sesWgpu['{CANVAS}'].destroy(); delete window.sesWgpu['{CANVAS}']; }}"
        ));
    });

    // A drawing made outside the model goes into it; the drawing itself stays.
    let into_api = api.clone();
    let into_store = store.clone();
    let into_model = move |_: ()| {
        let Ok(pid) = project.peek().parse::<NodeRef>() else {
            return;
        };
        let Some(from) = pulled.and_then(|d| d.peek()).map(|d| d.drawing) else {
            return;
        };
        let (api, store) = (into_api.clone(), into_store.clone());
        action.run(async move {
            let id = client::model_drawing(&api, pid).await?.id;
            let d = store.open(&suite_draft::keys::drawing(id), move || drawing_spec(id));
            for _ in 0..100 {
                if d.peek().is_some() {
                    break;
                }
                ses_ui::sleep(Duration::from_millis(50)).await;
            }
            if !d.peek().is_some_and(|d| d.can_edit) {
                return Err(ses_ui::ApiError { status: 0, message: "The model did not open for changes, so nothing was put in it. Try again".into() });
            }
            d.edit(|d| d.drawing.append(&from));
            d.flush();
            navigator().push(view_path(&project.peek(), DraftView::Model));
            Ok(())
        });
    };

    let start_design = move |_: ()| {
        let name = new_name.peek().trim().to_string();
        let Ok(pid) = project.peek().parse::<NodeRef>() else {
            return;
        };
        let api = api.clone();
        action.run(async move {
            let d = client::create_design(
                &api,
                pid,
                &NewDesign {
                    name,
                    metric: false,
                },
            )
            .await?;
            new_name.set(String::new());
            designs.restart();
            // The new design is opened from its path, like any other.
            navigator().push(view_path(&project.peek(), DraftView::Design(d.id)));
            Ok(())
        });
    };

    let is_design = matches!(source(), Source::Design(_));
    let in_model = source() == Source::Drawn;
    let is_loose = matches!(source(), Source::Drawing(_));
    let is_drawing = is_loose || in_model;
    // A pull tool is out, or one of the systems is in hand.
    let pulling = PULLS.iter().any(|(n, _)| *n == tool());
    let used: Vec<String> = pulled
        .and_then(|d| d.get())
        .map(|d| {
            let mut l: Vec<String> = d
                .drawing
                .pieces
                .iter()
                .filter(|p| matches!(p.shape, ses_draw::Shape::Named(_)))
                .map(|p| p.name())
                .collect();
            l.sort();
            l.dedup();
            l
        })
        .unwrap_or_default();

    let focus = move |key: String| {
        let lit = serde_json::to_string(&key).unwrap_or_default();
        document::eval(&win_js(&format!("focus({lit})")));
    };

    rsx! {
        style { {WINDOW_CSS} }
        style { {CARD_CSS} }
        Ribbon {
            if !is_drawing {
            RibbonGroup { label: "New",
                ses_ui::EngineerInput { compact: true, placeholder: "Name", text: format!("{}", new_name), style: "width: 150px; font-size: 12px;", on_text: move |__t: String| new_name.set(__t.clone()) }
                RibbonButton { label: "+ New design".to_string(), disabled: action.busy(), onclick: start_design }
            }
            }
            if is_drawing {
                RibbonGroup { label: "Draw",
                    for (name, label) in PULLS {
                        RibbonButton {
                            key: "{name}",
                            label: label.to_string(),
                            active: tool() == name,
                            disabled: !running,
                            onclick: move |_| {
                                document::eval(&win_js(&format!("set_draw_tool('{name}')")));
                                tool.set(name.to_string());
                            },
                        }
                    }
                    if is_loose {
                        RibbonButton { label: "Put in the model".to_string(), disabled: action.busy() || pulled.is_none(), onclick: into_model }
                    }
                    if let Some(d) = pulled {
                        ses_ui::SaveStatus {
                            state: d.status(),
                            revision: d.revision(),
                            on_save: move |_| d.flush(),
                            on_keep_mine: move |_| d.keep_mine(),
                            on_take_theirs: move |_| d.take_theirs(),
                        }
                    }
                }
            }
            if is_design {
            RibbonGroup { label: "Tools",
                for (name, label, key) in TOOLS {
                    RibbonButton {
                        key: "{name}",
                        label: format!("{label} ({key})"),
                        active: tool() == name,
                        disabled: !running || !(is_design || name == "look"),
                        onclick: move |_| {
                            document::eval(&win_js(&format!("set_tool('{name}')")));
                            tool.set(name.to_string());
                        },
                    }
                }
                if tool() == "member" {
                    {
                        let known = ses_shapes::find(&shape()).is_some();
                        let hints = ses_shapes::suggest(&shape(), 40);
                        rsx! {
                            ses_ui::EngineerInput { compact: true, class: "dw3-shape", list: ("dw3-shapes").to_string(), text: format!("{}", shape), title: if known { "W, HP, S, M, C, MC, L, HSS, Pipe (AISC) or lumber (2x10, 6x6)" } else { "Not a shape SES knows" }, style: if known { "" } else { "border-color: #e0605a;" }, on_text: move |__t: String| {
                                    let v = __t.clone();
                                    let lit = serde_json::to_string(&v).unwrap_or_default();
                                    document::eval(&win_js(&format!("set_shape({lit})")));
                                    shape.set(v);
                                } }
                            datalist { id: "dw3-shapes",
                                for h in hints { option { value: "{h}" } }
                            }
                        }
                    }
                }
            }
            }
            RibbonGroup { label: "View",
                RibbonButton {
                    label: "Nodes (N)".to_string(),
                    active: nodes_on(),
                    disabled: !running,
                    onclick: move |_| {
                        let on = !nodes_on();
                        document::eval(&win_js(&format!("set_nodes_view({on})")));
                        nodes_on.set(on);
                    },
                }
                for (k, label) in VIEW_KEYS.into_iter().chain(EYE_KEYS.into_iter().filter(|_| is_drawing)) {
                    RibbonButton {
                        key: "{k}",
                        label: label.to_string(),
                        disabled: !running,
                        onclick: move |_| { document::eval(&win_js(&format!("key('{k}')"))); },
                    }
                }
            }
            if let Some(name) = device() {
                RibbonGroup { label: "3D mouse",
                    span { class: "dw3-dev",
                        "🕹 {name} · speed"
                        input {
                            r#type: "range", min: "0.25", max: "4", step: "0.25",
                            value: "{speed}",
                            oninput: move |e| speed.set(e.value().parse().unwrap_or(1.0)),
                        }
                        "turn"
                        input {
                            r#type: "range", min: "0.25", max: "4", step: "0.25",
                            value: "{turn}",
                            oninput: move |e| turn.set(e.value().parse().unwrap_or(1.0)),
                        }
                    }
                }
            }
        }
        div { class: "dw3-src",
            if belongs(source()) == Some(false) {
                span { class: "dw3-note", "That is not in this project. Pick something in the project tree." }
            }
            for n in notes {
                span { class: "dw3-note", "{n}" }
            }
            {action.error()}
        }
        div { class: "dw3-wrap",
            div { class: "dw3",
                canvas {
                    id: CANVAS,
                    onmounted: move |_| {
                        if *started.peek() {
                            return;
                        }
                        started.set(true);
                        let base = api_base.clone();
                        let store = store.clone();
                        let draw_api = draw_api_root.clone();
                        spawn(async move {
                            let mut ev = document::eval(&start_js(&base));
                            match ev.recv::<String>().await {
                                Ok(m) if m == "ok" => status.set(Status::Running),
                                Ok(m) => {
                                    status.set(Status::Failed(m));
                                    return;
                                }
                                Err(e) => {
                                    status.set(Status::Failed(e.to_string()));
                                    return;
                                }
                            }
                            // Then every proposal and every click, until the
                            // window goes away.
                            while let Ok(m) = ev.recv::<String>().await {
                                if let Some(json) = m.strip_prefix("ctx:") {
                                    ctx.set(serde_json::from_str::<Context>(json).ok().filter(|c| !c.chain.is_empty()));
                                } else if let Some(on) = m.strip_prefix("nodes:") {
                                    nodes_on.set(on == "true");
                                } else if let Some(key) = m.strip_prefix("pick:") {
                                    // Something of the model was picked: show what it is.
                                    // Not while placing doors: the next is on the shelf that is open.
                                    if *tool.peek() != "opening" && *source.peek() == Source::Drawn && !key.is_empty() && !key.starts_with("piece-") && *picked.peek() != key {
                                        shelf.set(Shelf::Model);
                                    }
                                    picked.set(key.to_string());
                                } else if let Some(json) = m.strip_prefix("drawing:") {
                                    let id = match *source.peek() {
                                        Source::Drawing(id) => id,
                                        Source::Drawn => match &*model_drawing.peek() {
                                            Some(Ok(Some(id))) => *id,
                                            _ => {
                                                said.set("You can look at this model but not change it, so this is not saved".into());
                                                continue;
                                            }
                                        },
                                        _ => continue,
                                    };
                                    let Ok(new) = serde_json::from_str::<ses_draw::Drawing>(json) else { continue };
                                    let d = store.open(&suite_draft::keys::drawing(id), move || drawing_spec(id));
                                    if d.peek().is_some_and(|d| !d.can_edit) {
                                        said.set("You can look at this drawing but not change it, so this is not saved".into());
                                        continue;
                                    }
                                    d.edit(|d| d.drawing = new);
                                } else if let Some(t) = m.strip_prefix("tool:") {
                                    tool.set(t.to_string());
                                } else if *source.peek() == Source::Drawn {
                                    let rev = match &*drawn.peek() {
                                        Some(Ok(d)) => d.revision,
                                        _ => 0,
                                    };
                                    let Ok(pid) = project.peek().parse::<NodeRef>() else { continue };
                                    // A handle let go, or Ctrl+Z over the window (ADR 0094, 0095).
                                    if let Some(edit) = drawn_edit(&m, rev) {
                                        let done = match edit {
                                            DrawnEdit::Handle(thing, body) => client::drag_handle(&draw_api, pid, &thing, &body).await.map(|_| format!("Moved: {}", body.handle)),
                                            DrawnEdit::Undo(false) => client::undo(&draw_api, pid).await.map(|_| "Undone".to_string()),
                                            DrawnEdit::Undo(true) => client::redo(&draw_api, pid).await.map(|_| "Redone".to_string()),
                                        };
                                        match done {
                                            Ok(t) => said.set(t),
                                            Err(e) => said.set(e.message),
                                        }
                                        drawn.restart();
                                        model_scene.restart();
                                        underlay.restart();
                                        continue;
                                    }
                                    match draw_request(&m, drawing.peek().clone(), rev) {
                                        Ok(body) => {
                                            let Ok(pid) = project.peek().parse::<NodeRef>() else { continue };
                                            match client::draw(&draw_api, pid, &body).await {
                                                Ok(d) => {
                                                    let n = d.things.len();
                                                    said.set(if n == 1 { "Drawn: 1 thing in the model".into() } else { format!("Drawn: {n} things in the model") });
                                                    drawn.restart();
                                                    model_scene.restart();
                                                }
                                                Err(e) => said.set(e.message),
                                            }
                                        }
                                        Err(e) => said.set(e),
                                    }
                                } else {
                                    said.set(apply_made(&m, *source.peek(), &store));
                                }
                            }
                        });
                    },
                }
                div { id: LABELS, class: "dw3-labels" }
                div { id: CHIP, class: "dw3-chip" }
                if let Some(c) = ctx() {
                    NodeCard {
                        key: "{c.x}-{c.y}-{c.chain[0].key}",
                        ctx: c.clone(),
                        project: project(),
                        on_focus: move |k: String| focus(k),
                        on_close: move |_| ctx.set(None),
                    }
                }
                div { id: STATUS, class: "dw3-status" }
                if !said().is_empty() {
                    div { class: "dw3-said", "{said}" }
                }
                if is_drawing {
                div { class: "dw3-keys",
                    "Pull a point into a line, a line into a face, a face into a solid · type a length, Enter · drag a shape's side to move it"
                    br {}
                    if in_model {
                        "What lights up is kept (Shift: just put it there) · Tab: the next answer · point at a piece to line up with it · type 6 or 6, 1'-6 to place from the edges"
                    } else {
                        "back on the first point closes an outline"
                    }
                    br {}
                    "Delete · Ctrl+Z · middle-drag orbit · right-drag pan · wheel zoom · F fit"
                    br {}
                    "B best angle on the picked joint, again for the next · V keep this view · L second camera: closer, see through, best angle"
                }
                } else {
                div { class: "dw3-keys",
                    "middle-drag orbit · shift+middle or right-drag pan · wheel zoom"
                    br {}
                    "tools: click a face (or the grid), type sizes like 4'-6 or 300mm, Enter"
                    br {}
                    "G grid · Z zero follows/pinned · U units · O ortho · T top · L second camera: closer, see through, square on · F home"
                    br {}
                    "Tab picks the element, assembly, system a part is in · C copies what is picked · Place moves it"
                    br {}
                    "Relate (A): click a face, then a face of another part · M flush / up to / centred · type an offset first"
                    br {}
                    "N nodes view (see-through boundaries, names, relationship wires) · right-click a node for its relationships"
                    br {}
                    "Member (W): pick a shape, click the start and the end (or type a length) · V: a standing column, click and type its height"
                    br {}
                    "Model: Draw here on a level, Draw a wall or floor · click corners (runs stay square), type lengths · click the last corner again or Enter to finish"
                }
                }
                match status() {
                    Status::Loading => rsx! { div { class: "dw3-msg", "Starting the GPU…" } },
                    Status::Running => rsx! {},
                    Status::Failed(m) => rsx! {
                        div { class: "dw3-msg",
                            "The drafting window needs WebGPU, and this window could not start it: {m}"
                        }
                    },
                }
            }
            if let Some(doc) = doc {
                DesignPanel { doc, picked: picked() }
            }
            if is_drawing {
                Library {
                    project: project(),
                    ready: running,
                    in_model,
                    profile: (tool() == "profile").then(|| profile()),
                    used,
                    pulled: pulled.and_then(|d| d.get()).map(|d| d.drawing),
                    system: (in_model && !pulling).then(|| drawing()).flatten(),
                    drawn: match &*drawn.read() { Some(Ok(d)) => Some(d.clone()), _ => None },
                    protos: match &*protos.read() { Some(Ok(p)) => p.clone(), _ => Vec::new() },
                    show: shelf,
                    on_profile: move |name: String| {
                        let lit = serde_json::to_string(&name).unwrap_or_default();
                        document::eval(&win_js(&format!("set_profile({lit})")));
                        document::eval(&win_js("set_draw_tool('profile')"));
                        tool.set("profile".to_string());
                        said.set(String::new());
                        profile.set(name);
                    },
                    on_system: move |t: Taken| {
                        if let Some(mut o) = t.opening {
                            // It goes in the walls that are drawn.
                            if let Some(Ok(d)) = &*drawn.peek() {
                                o.walls = d.things.iter().filter(|t| t.kind.split('/').next() == Some("wall")).map(|t| t.id.clone()).collect();
                            }
                            let lit = serde_json::to_string(&serde_json::to_string(&o).unwrap_or_default()).unwrap_or_default();
                            document::eval(&win_js(&format!("set_opening({lit})")));
                        }
                        document::eval(&win_js(&format!("set_tool('{}')", t.tool)));
                        // `line` and `point` are the path tool's modes.
                        tool.set(match t.tool { "line" | "point" => "path", own => own }.to_string());
                        said.set(format!("{}: {}. Esc ends.", t.label, t.hint));
                        drawing.set(Some(t.proto));
                    },
                    on_edit: move |e: ses_draw::Edit| {
                        let Ok(json) = serde_json::to_string(&e) else { return };
                        let lit = serde_json::to_string(&json).unwrap_or_default();
                        let mut ask = document::eval(&format!(
                            "const w = window.sesWgpu && window.sesWgpu['{CANVAS}']; let done = ''; try {{ done = w ? w.edit_drawing({lit}) : ''; }} catch (e) {{ done = String(e && e.message || e); }} dioxus.send(done);"
                        ));
                        spawn(async move {
                            if let Ok(done) = ask.recv::<String>().await {
                                said.set(done);
                            }
                        });
                    },
                    on_view: move |ask: ViewAsk| {
                        let call = match ask {
                            ViewAsk::Look(id) => format!("look_at_view({id})"),
                            ViewAsk::Keep(id) => format!("keep_view({})", id.unwrap_or(0)),
                        };
                        let mut ask = document::eval(&format!(
                            "const w = window.sesWgpu && window.sesWgpu['{CANVAS}']; let done = ''; try {{ done = (w && w.{call}) || ''; }} catch (e) {{ done = String(e && e.message || e); }} dioxus.send(done);"
                        ));
                        spawn(async move {
                            if let Ok(done) = ask.recv::<String>().await {
                                said.set(done);
                            }
                        });
                    },
                    on_focus: focus,
                    on_changed: move |_| {
                        drawn.restart();
                        protos.restart();
                        model_scene.restart();
                        underlay.restart();
                        takeoffs.restart();
                    },
                    DrawnPanel {
                        project: project(),
                        drawn: match &*drawn.read() { Some(Ok(d)) => Some(d.clone()), _ => None },
                        active: active_level(),
                        on_level: move |id: String| {
                            let lit = serde_json::to_string(&id).unwrap_or_default();
                            document::eval(&win_js(&format!("hook({lit})")));
                            active_level.set(Some(id));
                        },
                        on_changed: move |_| {
                            drawn.restart();
                            protos.restart();
                            model_scene.restart();
                            underlay.restart();
                            takeoffs.restart();
                        },
                        picked: picked(),
                        sheets: match &*underlay.read() { Some(Ok(v)) => v.clone(), _ => Vec::new() },
                        on_look: move |sh: suite_draft::dto::SheetDto| {
                            let [c, u, v, z] = [sh.corner_in, sh.u, sh.v, [sh.size_in[0], sh.size_in[1], 0.0]];
                            document::eval(&win_js(&format!(
                                "look_square({},{},{},{},{},{},{},{},{},{},{})",
                                c[0], c[1], c[2], u[0], u[1], u[2], v[0], v[1], v[2], z[0], z[1]
                            )));
                            active_level.set(None);
                        },
                        sets: match &*takeoffs.read() {
                            Some(Ok(v)) => v.iter().map(|s| (s.id, s.name.clone())).collect(),
                            _ => Vec::new(),
                        },
                    }
                }
            }
        }
    }
}

/// What the window asked of the drawn model besides drawing.
enum DrawnEdit {
    /// A thing's handle let go somewhere (ADR 0095).
    Handle(String, suite_draft::dto::DragRequest),
    /// Ctrl+Z (false) or Ctrl+Y (true) over the window (ADR 0094).
    Undo(bool),
}

fn drawn_edit(json: &str, revision: u64) -> Option<DrawnEdit> {
    match serde_json::from_str::<ses_view::Made>(json).ok()? {
        ses_view::Made::Handle { key, name, to_in } => Some(DrawnEdit::Handle(
            key,
            suite_draft::dto::DragRequest { revision, handle: name, to_in },
        )),
        ses_view::Made::Undo { redo } => Some(DrawnEdit::Undo(redo)),
        _ => None,
    }
}

/// A path or outline the window drew, as a request to draw with the
/// prototype picked in the model panel.
fn draw_request(json: &str, proto: Option<String>, revision: u64) -> Result<DrawRequest, String> {
    let made = serde_json::from_str::<Made>(json).map_err(|_| String::new())?;
    let (on, plane, pts, outline) = match made {
        Made::Path { on, plane, pts } => (on, plane, pts, false),
        Made::Outline { on, plane, pts } => (on, plane, pts, true),
        _ => return Err("Take a wall, floor or roof from Assemblies on the right, then draw it".into()),
    };
    let proto = proto.ok_or("Take a wall, floor or roof from Assemblies on the right first")?;
    // On the face it was started on, or free on the work plane (ADR 0099).
    // A pulled piece is not one of the model's things: what is drawn on it
    // is placed there, free.
    let on = on.filter(|k| !k.starts_with("piece-")).unwrap_or_default();
    Ok(DrawRequest {
        revision,
        proto,
        on,
        outline,
        points: pts.iter().map(|p| [p[0].to_in_f64(), p[1].to_in_f64()]).collect(),
        plane: Some(plane),
    })
}

/// A proposal from the window's tools, into the open design. Answers what
/// happened, for the line over the status bar.
fn apply_made(json: &str, source: Source, store: &DocStore) -> String {
    let Ok(made) = serde_json::from_str::<Made>(json) else {
        return String::new();
    };
    let Source::Design(id) = source else {
        return "Start or open a design (above) to draw parts".into();
    };
    let d = store.open(&suite_draft::keys::design(id), move || design_spec(id));
    if d.peek().is_none() {
        return "The design is still loading".into();
    }
    let mut answer = String::new();
    d.edit(|dto| {
        answer = match dto.design.apply(&made) {
            Ok(s) => s,
            Err(e) => e,
        };
    });
    answer
}

/// Import the package from the server and start it on the canvas. Answers
/// "ok" or the reason it could not start; after "ok", sends each proposal a
/// tool makes (JSON), "pick:<key>" after each click and "tool:<name>" when
/// a key changes the tool.
fn start_js(base: &str) -> String {
    let base = base.trim_end_matches('/');
    format!(
        r#"
let w;
try {{
  if (!window.isSecureContext) throw new Error("this page (" + location.origin + ") is not a secure context, so the webview hides WebGPU");
  if (!navigator.gpu) throw new Error("this webview has no WebGPU");
  const m = await import("{base}/assets/wgpu/ses_wgpu_web.js");
  await m.default();
  window.sesWgpu = window.sesWgpu || {{}};
  w = await m.start("{CANVAS}", "{CHIP}", "{STATUS}", "imperial");
  window.sesWgpu["{CANVAS}"] = w;
}} catch (e) {{
  dioxus.send(String(e && e.message || e));
}}
if (w) {{
  w.on_made(function (json) {{ dioxus.send(json); }});
  w.on_context(function (json) {{ dioxus.send("ctx:" + json); }});
  w.on_drawing(function (json) {{ dioxus.send("drawing:" + json); }});
  w.set_labels("{LABELS}");
  let nodes = w.nodes_view();
  const c = document.getElementById("{CANVAS}");
  const out = function () {{ return w.draw_tool() || w.tool(); }};
  let tool = out();
  const watch = function () {{
    setTimeout(function () {{
      if (!window.sesWgpu || window.sesWgpu["{CANVAS}"] !== w) return;
      dioxus.send("pick:" + w.picked());
      const t = out();
      if (t !== tool) {{ tool = t; dioxus.send("tool:" + t); }}
      const nv = w.nodes_view();
      if (nv !== nodes) {{ nodes = nv; dioxus.send("nodes:" + nv); }}
    }}, 0);
  }};
  c.addEventListener("pointerup", watch);
  window.addEventListener("keydown", watch);
  dioxus.send("ok");
  await new Promise(function () {{}});
}}
"#
    )
}
