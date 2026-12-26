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
    use_doc_store, use_get, use_principal,
};
use ses_view::make::Made;
use suite_draft::beside::{self, Way};
use suite_draft::client;
use suite_draft::design::Design;
use suite_draft::dto::{
    AssemblySummary, DesignDto, DesignSummary, DrawRequest, DrawingDto, DrawingSummary, DrawnDto, HouseDto, DrawnThingDto,
    ProtoDto, SaveDesign, SaveDrawing,
};

use crate::cad::{self, EditBar, Editing};
use crate::built::{self, BringIn, BuiltPanel, ToolBar};
use crate::commands::{CMDS, Held, Side, Tab, Tree, Typed, as_it_stands, at_hand, cmd, letter};
use crate::design_panel::DesignPanel;
use crate::docks::{AllCommands, Checks, CommandDock, DOCKS_CSS, Dock, Finder, Icon, InsideList, LoadPath, Rails, TreeList, Wheel};
use crate::drawn_panel::{DrawnPanel, PDF_INPUT, Part};
use crate::library::{Library, Shelf, Taken, ViewAsk};
use crate::alike::{self, AlikePanel};
use crate::several::{self, Dragged, SeveralBar, SeveralPanel};
use crate::follow::{FollowBar, FollowList, Gather, GatherBar, Walking, after};
use crate::nest::{Nest, groups, meant, thing_of};
use crate::systems_panel::{NamedPanel, SystemsPanel, saved, subject, within};
use crate::node_card::{CARD_CSS, Context, NodeCard};
use crate::view::{DraftView, view_path};

/// Wide enough for a dock on each side at once.
const WIDE_PX: u32 = 1200;

const CANVAS: &str = "ses-wgpu-canvas";
const LABELS: &str = "ses-wgpu-labels";
const CHIP: &str = "ses-wgpu-chip";
/// Things this near in height stand on one level, in.
const SAME_LEVEL_IN: f64 = 48.0;
const STATUS: &str = "ses-wgpu-status";

pub(crate) const WINDOW_CSS: &str = r#"
.dw3-wrap { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 10px; }
.dw3 { position: relative; height: calc(var(--view-h, 100vh) - 250px); min-height: 420px; border-radius: 8px; overflow: hidden; background: var(--board); }
.dw3 canvas { width: 100%; height: 100%; display: block; outline: none; cursor: crosshair; }
.dw3-chip { position: absolute; display: none; pointer-events: none; white-space: pre; font: 12px/1.45 ui-monospace, SFMono-Regular, Menlo, monospace; color: #eef2f8; background: rgba(10, 12, 16, 0.82); border: 1px solid rgba(255, 255, 255, 0.12); border-radius: 6px; padding: 4px 8px; }
.dw3-status { position: absolute; left: 10px; bottom: 8px; font-size: 12px; color: var(--muted); pointer-events: none; }
.dw3-keys { position: absolute; right: 10px; top: 8px; font-size: 11px; line-height: 1.5; color: var(--muted); text-align: right; pointer-events: none; }
.dw3-src { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin-bottom: 8px; font-size: 12px; }
.dw3-tools { position: absolute; left: 10px; top: 8px; display: flex; gap: 4px; flex-wrap: wrap; }
.dw3-tools button { font-size: 12px; padding: 3px 9px; border-radius: 5px; border: 1px solid var(--raise-line); background: var(--dock); color: var(--text); cursor: pointer; }
.dw3-tools button.on { background: var(--hot); color: var(--on-hot); border-color: var(--hot); }
.dw3-shape { font-size: 12px; width: 120px; padding: 3px 6px; border-radius: 5px; border: 1px solid var(--raise-line); background: var(--field); color: var(--text); }
.dw3-tools button kbd { opacity: 0.6; font-size: 10px; margin-left: 4px; }
.dw3-note { color: var(--muted, #7a8494); font-size: 12px; }
.dw3-said { position: absolute; left: 10px; bottom: 28px; font-size: 12px; color: var(--hot-text); pointer-events: none; }
.dw3-msg { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; padding: 24px; color: var(--text); font-size: 14px; text-align: center; }
.dw3-dev { display: flex; gap: 6px; align-items: center; font-size: 12px; color: var(--muted, #7a8494); }
.dw3-side { width: 340px; max-height: calc(var(--view-h, 100vh) - 250px); overflow: auto; font-size: 12px; }
.dw3-undo { display: flex; gap: 6px; margin-bottom: 6px; }
.dw3-side:focus { outline: none; }
.dw3-side h4 { margin: 10px 0 4px; font-size: 12px; text-transform: uppercase; letter-spacing: 0.04em; color: var(--muted, #7a8494); }
.dw3-pick { display: flex; flex-wrap: wrap; gap: 6px; margin: 4px 0; }
.dw3-part { border: 1px solid var(--line, #d9dde3); border-radius: 6px; padding: 6px 8px; margin-bottom: 6px; }
.dw3-part.picked { border-color: var(--hot); box-shadow: 0 0 0 1px var(--hot); }
.dw3-row { display: grid; grid-template-columns: 64px minmax(0, 1fr); gap: 4px 6px; align-items: center; margin: 2px 0; }
.dw3-row input, .dw3-row select { width: 100%; font-size: 12px; padding: 2px 4px; }
.dw3-dims { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 4px; }
.dw3-dims input { width: 100%; font-size: 12px; padding: 2px 4px; }
.dw3-flag { color: var(--bad); margin: 2px 0; }
.dw3-changed { color: var(--info-text); font-weight: 600; }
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
            DraftView::Model | DraftView::Check(_) => Source::Drawn,
            DraftView::Set(id) => Source::Takeoff(id),
            DraftView::Design(id) => Source::Design(id),
            DraftView::Drawing(id) => Source::Drawing(id),
            DraftView::AssemblyIn3d(id) => Source::Assembly(id),
            // The screens that are not this window never open it.
            DraftView::Read | DraftView::Assemblies | DraftView::Assembly(_) => Source::Drawn,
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
    Assembly(NodeRef),
    Design(NodeRef),
    /// A drawing made by pulling (ADR 0128).
    Drawing(NodeRef),
    /// What a scanned drawing set built, as nested nodes.
    Takeoff(NodeRef),
    /// The model drawn from library prototypes on levels (ADR 0086, 0088).
    Drawn,
}

/// The commands that draw a member or an assembly: generic ones, and roofs
/// with a pitch.
const BUILDS: [(&str, &str); 7] = [
    ("WA", "generic/wall"),
    ("FL", "generic/floor"),
    ("RF", "roof/gable-trusses"),
    ("AT", "roof/gable-attic-trusses"),
    ("BM", "generic/beam"),
    ("CL", "generic/column"),
    ("FT", "generic/footing"),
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
    // The part tool to take once the assembly it was asked for is open.
    let mut then_tool = use_signal(|| None::<&'static str>);
    // What to pick once the model shows it, and whether to go to it.
    let mut go_to = use_signal(|| None::<(String, bool)>);
    let mut fit_to = use_signal(|| None::<String>);
    let mut bringing = use_signal(|| false);
    let mut sent = use_signal(|| None::<Source>);
    let mut nodes_on = use_signal(|| false);
    let mut ctx = use_signal(|| None::<Context>);
    let action = use_action();
    let assemblies = use_get::<Vec<AssemblySummary>>(move || client::assemblies(project()));
    let mut designs = use_get::<Vec<DesignSummary>>(move || client::designs(project()));
    let mut drawings = use_get::<Vec<DrawingSummary>>(move || client::drawings(project()));
    let mut house = use_get::<Option<HouseDto>>(move || client::typed_building(project()));
    // The scenes shown as they are; the others are made here or below.
    let scene = ses_ui::use_get_when::<serde_json::Value>(move || match source() {
        Source::Design(_) | Source::Drawing(_) | Source::Drawn => None,
        Source::Assembly(id) => Some(client::assembly_scene(id)),
        Source::Takeoff(id) => Some(client::scan_scene(id)),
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
    // The model's docks (ADR 0187). `tree` is the list open on the left,
    // `work` the one whose commands are out: closing a list to see more
    // keeps them.
    let mut tree = use_signal(|| None::<Tree>);
    let mut work = use_signal(|| None::<Tree>);
    let mut side = use_signal(|| None::<Side>);
    let mut wide = use_signal(|| true);
    let mut menu = use_signal(|| false);
    let mut all = use_signal(|| false);
    let mut finding = use_signal(|| false);
    // The structural sheets are open over the model.
    let mut structural = use_signal(|| false);
    // Where the wheel is, and whether something was under the click.
    let mut wheel = use_signal(|| None::<Context>);
    // Gone inside this thing, and what is shown while the rest is hidden.
    let mut inside = use_signal(|| None::<String>);
    let mut only = use_signal(Vec::<String>::new);
    // A system being followed, or a new one or an assembly being gathered.
    let mut walking = use_signal(|| None::<Walking>);
    let mut gather = use_signal(|| None::<Gather>);
    // Several picked at once (ADR 0205): two or more, or none. `picked` is
    // then the last of them. `adding`: each click adds one, without a key.
    let mut several = use_signal(Vec::<String>::new);
    let mut adding = use_signal(|| false);
    let making = use_action();
    // An edit that waits for a click or a number.
    let mut editing = use_signal(|| None::<Editing>);
    let changing = use_action();
    let mut first = use_signal(|| None::<char>);
    let mut last_run = use_signal(|| None::<&'static str>);
    let mut read_notes = use_signal(Vec::<String>::new);
    let reader = use_action();
    let engineer = use_principal().can_run_analysis();
    let nest = use_memo(move || match &*model_scene.read() {
        Some(Ok(Some(v))) => serde_json::from_value::<ses_view::Scene>(v.clone()).map(|s| Nest::of(&s)).unwrap_or_default(),
        _ => Nest::default(),
    });
    let ids = use_memo(move || match &*drawn.read() {
        Some(Ok(d)) => d.things.iter().map(|t| t.id.clone()).collect::<std::collections::BTreeSet<_>>(),
        _ => Default::default(),
    });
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
            Source::Drawn => Some(true),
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
    // A set being checked on its sheets (ADR 0190). Its own bars stand in
    // for the window's, and the model is out of the way unless asked for.
    let checking = match view() {
        DraftView::Check(id) => Some(id),
        _ => None,
    };
    let mut stand = use_signal(|| None::<Option<String>>);
    let mut checked_last = use_signal(|| None::<NodeRef>);
    if *checked_last.peek() != checking {
        checked_last.set(checking);
        stand.set(None);
        several.set(Vec::new());
        adding.set(false);
        wheel.set(None);
        all.set(false);
        finding.set(false);
        if checking.is_some() {
            said.set(String::new());
            walking.set(None);
            gather.set(None);
            editing.set(None);
        }
    }

    // An assembly or a set: hand each scene to the window once it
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
        if let (true, Some(Ok(Some(v)))) = (running, &*scene.read()) {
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
        // Several are not dragged by one's handles.
        let on = source() == Source::Drawn && several.read().is_empty();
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
        // The sheet being checked is drawn over the window, not under it.
        let on = on && !matches!(view(), DraftView::Check(_));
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
        if !same {
            let t = then_tool.take().unwrap_or("look");
            document::eval(&win_js(&format!("set_tool('{t}')")));
            tool.set(t.to_string());
            picked.set(String::new());
            said.set(String::new());
        }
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

    // Only what is asked for is drawn: a set picked out, or the thing gone
    // into. Leaving the model shows everything again.
    let so_far = walking().filter(|w| w.alone).map(|w| w.so_far()).unwrap_or_default();
    let keep: (Vec<String>, bool) = (
        match (source() == Source::Drawn, only().is_empty(), inside()) {
            // No key is "-": nothing shows but the sheet.
            _ if checking.is_some() => match (stand(), &*drawn.read()) {
                (Some(level), Some(Ok(d))) => match standing_on(d, level.as_deref()) {
                    v if v.is_empty() => vec!["-".into()],
                    v => v,
                },
                _ => vec!["-".into()],
            },
            (true, _, _) if !so_far.is_empty() => so_far,
            (true, false, _) => only(),
            (true, true, Some(i)) => vec![i],
            _ => Vec::new(),
        },
        running,
    );
    use_effect(use_reactive!(|keep| {
        if keep.1 {
            let lit = serde_json::to_string(&serde_json::to_string(&keep.0).unwrap_or_default()).unwrap_or_default();
            document::eval(&win_js(&format!("show_only({lit})")));
        }
    }));

    // One step of a system, what is gathered, or all of a picked assembly is
    // lit like the picked piece.
    let lights: (Vec<String>, bool) = (
        match (source() == Source::Drawn, walking(), gather(), &*drawn.read()) {
            (true, Some(w), None, _) => w.lit(),
            (true, _, Some(g), Some(Ok(d))) => g.things.iter().flat_map(|(id, _)| if d.assemblies.iter().any(|a| a.id == *id) { within(d, id) } else { vec![id.clone()] }).collect(),
            (true, _, _, Some(Ok(d))) if !several.read().is_empty() => several::opened(d, &several.read()),
            (true, _, _, Some(Ok(d))) if d.assemblies.iter().any(|a| a.id == picked()) => within(d, &picked()),
            _ => Vec::new(),
        },
        running,
    );
    use_effect(use_reactive!(|lights| {
        if lights.1 {
            let lit = serde_json::to_string(&serde_json::to_string(&lights.0).unwrap_or_default()).unwrap_or_default();
            document::eval(&win_js(&format!("light({lit})")));
        }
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
        (_, Some(Ok(Some(v)))) => v["notes"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|n| n.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
        (_, Some(Err(e))) => vec![e.to_string()],
        (_, None | Some(Ok(None))) => vec!["Loading…".into()],
    };

    use_drop(|| {
        document::eval(&format!(
            "if (window.sesWgpu && window.sesWgpu['{CANVAS}']) {{ window.sesWgpu['{CANVAS}'].destroy(); delete window.sesWgpu['{CANVAS}']; }}"
        ));
    });

    // What was drawn outside the model comes into it (ADR 0196).
    let into_api = api.clone();
    let into_model = use_callback(move |id: NodeRef| {
        let Ok(pid) = project.peek().parse::<NodeRef>() else { return };
        let api = into_api.clone();
        action.run(async move {
            saved(pulled).await?;
            saved(doc).await?;
            let revision = client::drawn_model(&api, pid).await?.revision;
            let d = client::bring(&api, pid, &suite_draft::dto::Bring { revision, id }).await?;
            go_to.set(Some((built::came(&d, id, ""), true)));
            designs.restart();
            drawings.restart();
            drawn.restart();
            navigator().push(view_path(&project.peek(), DraftView::Model));
            Ok(())
        });
    });

    let is_design = matches!(source(), Source::Design(_));
    let in_model = source() == Source::Drawn;
    let is_loose = matches!(source(), Source::Drawing(_));
    let is_drawing = is_loose || in_model;
    // Both have the docks; the rest are looked at under the old ribbon.
    let docked = in_model || is_design;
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


    let refresh = use_callback(move |_: ()| {
        drawn.restart();
        protos.restart();
        model_scene.restart();
        underlay.restart();
        takeoffs.restart();
        // Undo may have taken the typed building back out.
        house.restart();
    });
    // Into an assembly built part by part, to change its parts.
    let open_built = use_callback(move |(id, t): (NodeRef, Option<&'static str>)| {
        then_tool.set(t);
        inside.set(None);
        only.set(Vec::new());
        walking.set(None);
        gather.set(None);
        editing.set(None);
        several.set(Vec::new());
        adding.set(false);
        side.set((*wide.peek()).then_some(Side::What));
        navigator().push(view_path(&project.peek(), DraftView::Design(id)));
    });
    let start_api = api.clone();
    let start_built = use_callback(move |(t, revision): (&'static str, u64)| {
        let Ok(pid) = project.peek().parse::<NodeRef>() else { return };
        let api = start_api.clone();
        action.run(async move {
            let had: Vec<String> = match &*drawn.peek() {
                Some(Ok(d)) => d.things.iter().map(|t| t.id.clone()).collect(),
                _ => Vec::new(),
            };
            let d = client::new_built(&api, pid, &suite_draft::dto::NewBuilt { revision, name: String::new() }).await?;
            let new = d.things.iter().find(|t| !had.contains(&t.id)).and_then(|t| t.built);
            designs.restart();
            drawn.restart();
            if let Some(b) = new {
                open_built.call((b.id, Some(t)));
            }
            Ok(())
        });
    });
    // Back out to the model. One with nothing in it was only a try.
    let leave_api = api.clone();
    let leave_built = use_callback(move |_: ()| {
        let (Some(id), Ok(pid)) = (design_id, project.peek().parse::<NodeRef>()) else {
            navigator().push(view_path(&project.peek(), DraftView::Model));
            return;
        };
        let api = leave_api.clone();
        action.run(async move {
            saved(doc).await?;
            let d = client::drawn_model(&api, pid).await?;
            let at = d.things.iter().find(|t| t.built.is_some_and(|b| b.id == id));
            match at {
                Some(t) if t.built.is_some_and(|b| b.parts == 0) => {
                    // Take back its start, when that was the last step, so no
                    // undo brings back something that cannot be seen.
                    let gone = |d: &DrawnDto| d.things.iter().all(|x| x.id != t.id);
                    let back = client::undo(&api, pid).await;
                    if !back.as_ref().is_ok_and(gone) {
                        let revision = if back.is_ok() { client::redo(&api, pid).await?.revision } else { d.revision };
                        client::delete_thing(&api, pid, &t.id, revision).await?;
                    }
                }
                Some(t) => go_to.set(Some((t.id.clone(), false))),
                None => {}
            }
            designs.restart();
            picked.set(String::new());
            refresh.call(());
            navigator().push(view_path(&project.peek(), DraftView::Model));
            Ok(())
        });
    });
    // Read PDFs or pictures straight into the model (ADR 0103): the first
    // makes a set, the rest are read into it, then it is proposed and opens
    // to be checked on its sheets (ADR 0190). A picture waits for a person
    // to box the building and say how wide it is (ADR 0178).
    let mut pictures = use_signal(Vec::<crate::scan::overlay::Picked>::new);
    let mut into = use_signal(|| None::<NodeRef>);
    let read_one = move |api: ses_ui::ApiClient, pid: NodeRef, (fname, bytes): crate::scan::overlay::Picked, about: suite_draft::scan::PictureAbout| async move {
        let had = *into.peek();
        match had {
            None => {
                let set = fname.rsplit_once('.').map_or(fname.as_str(), |(stem, _)| stem).to_string();
                into.set(Some(client::create_scan_from(&api, pid, &set, &fname, bytes.to_vec(), about).await?.summary.id));
            }
            Some(i) => {
                client::add_pdf(&api, i, None, &fname, bytes.to_vec(), about).await?;
            }
        }
        Ok::<(), ses_ui::ApiError>(())
    };
    let hang = move |api: ses_ui::ApiClient, pid: NodeRef| async move {
        let Some(scan) = *into.peek() else { return Ok(()) };
        let d = client::drawn_model(&api, pid).await?;
        let d = client::propose_scan(&api, pid, &suite_draft::dto::ProposeRequest { revision: d.revision, scan }).await?;
        read_notes.set(d.notes);
        refresh.call(());
        navigator().push(view_path(&project.peek(), DraftView::Check(scan)));
        Ok::<(), ses_ui::ApiError>(())
    };
    let read_api = api.clone();
    let read_files = use_callback(move |files: Vec<dioxus::html::FileData>| {
        if files.is_empty() {
            return;
        }
        let Ok(pid) = project.peek().parse::<NodeRef>() else { return };
        let api = read_api.clone();
        reader.run(async move {
            let (pdfs, waiting) = crate::scan::overlay::sorted(files).await?;
            into.set(None);
            let last = waiting.is_empty();
            pictures.set(waiting);
            for f in pdfs {
                read_one(api.clone(), pid, f, Default::default()).await?;
            }
            if last { hang(api, pid).await } else { Ok(()) }
        });
    });
    let picture_api = api.clone();
    let read_picture = use_callback(move |about: suite_draft::scan::PictureAbout| {
        let Some(p) = pictures.peek().first().cloned() else { return };
        let Ok(pid) = project.peek().parse::<NodeRef>() else { return };
        let api = picture_api.clone();
        reader.run(async move {
            read_one(api.clone(), pid, p, about).await?;
            pictures.with_mut(|w| { w.remove(0); });
            if pictures.peek().is_empty() { hang(api, pid).await } else { Ok(()) }
        });
    });
    let to_model = move |_: ()| { navigator().push(view_path(&project.peek(), DraftView::Model)); };
    // Something is taken off the shelf to draw with.
    let take = use_callback(move |t: Taken| {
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
    });
    let pull_with = use_callback(move |name: &'static str| {
        document::eval(&win_js(&format!("set_draw_tool('{name}')")));
        tool.set(name.to_string());
        said.set(String::new());
    });
    let no_node = use_callback(move |key: String| !key.is_empty() && !key.starts_with("piece-") && nest.peek().label(&key).is_none());
    // While something is gathered, what is clicked goes in it.
    let gathered = use_callback(move |key: String| {
        let Some(mut g) = gather.peek().clone() else { return };
        let Some(id) = thing_of(&nest.peek(), &ids.peek(), &key).or(Some(key)).filter(|k| !k.is_empty()) else { return };
        let one = match &*drawn.peek() {
            Some(Ok(d)) => subject(d, &id).map(|s| s.name),
            _ => None,
        };
        // A shape pulled since the model was read is only in its drawing.
        let one = one.or_else(|| pulled.and_then(|d| d.peek())?.drawing.pieces.iter().find(|p| ses_draw::drawing::key(p.id) == id).map(|p| p.name()));
        match one {
            Some(name) if g.things.iter().all(|t| t.0 != id) => {
                g.things.push((id, name));
                gather.set(Some(g));
            }
            Some(_) => {}
            None => said.set("That goes with what it is part of. Pick the member or assembly itself".into()),
        }
    });
    let edit_api = api.clone();
    let do_edit = use_callback(move |edit: suite_draft::dto::Edit| {
        let (Some(e), Ok(pid)) = (editing.peek().clone(), project.peek().parse::<NodeRef>()) else { return };
        if changing.busy() {
            return;
        }
        let api = edit_api.clone();
        changing.run(async move {
            saved(pulled).await?;
            let revision = match &*drawn.peek() { Some(Ok(d)) => d.revision, _ => 0 };
            let d = client::edit_drawn(&api, pid, &suite_draft::dto::EditRequest { revision, things: e.ids, edit }).await?;
            said.set(d.notes.iter().take(2).map(|n| n.trim_end_matches('.')).collect::<Vec<_>>().join(". "));
            editing.set(None);
            refresh.call(());
            Ok(())
        });
    });
    // While an edit waits for a click, what is clicked is for it, and what
    // is being edited stays picked.
    let for_edit = use_callback(move |key: String| -> bool {
        let Some(e) = editing.peek().clone().filter(Editing::by_click) else { return false };
        // The window says so too when one is picked again below.
        if e.ids.contains(&key) {
            return true;
        }
        // Clicks for the mirror line, or one more while it is being done,
        // pick nothing.
        let idle = *tool.peek() != "path" && !changing.busy();
        let to = thing_of(&nest.peek(), &ids.peek(), &key).or_else(|| match &*drawn.peek() {
            Some(Ok(d)) => d.assemblies.iter().find(|a| a.id == key).map(|a| a.id.clone()),
            _ => None,
        });
        if !idle {
        } else if let Some(edit) = to.filter(|to| !e.ids.contains(to)).and_then(|to| e.clicked(to)) {
            do_edit.call(edit);
        } else if !key.is_empty() {
            said.set("Click another wall, beam or thing that is drawn".into());
        }
        let last = e.ids.last().cloned().unwrap_or_default();
        let there = if no_node.call(last.clone()) { String::new() } else { last };
        let lit = serde_json::to_string(&there).unwrap_or_default();
        document::eval(&win_js(&format!("pick({lit})")));
        true
    });
    // The one that is picked, or the last of several.
    let pick_one = use_callback(move |key: String| {
        // An assembly has no node of its own in the picture: nothing there is
        // picked, and what is in it is lit.
        let there = if no_node.call(key.clone()) { String::new() } else { key.clone() };
        let lit = serde_json::to_string(&there).unwrap_or_default();
        document::eval(&win_js(&format!("pick({lit})")));
        gathered.call(key.clone());
        picked.set(key);
    });
    // Much was drawn at once: show all of it once the window has it.
    use_effect(move || {
        let Some(key) = fit_to() else { return };
        if sent() == Some(Source::Drawn) && shown_model.read().1.contains(&key) {
            fit_to.set(None);
            document::eval(&win_js("key('f')"));
        }
    });
    let pick = use_callback(move |key: String| {
        if for_edit.call(key.clone()) {
            return;
        }
        several.set(Vec::new());
        pick_one.call(key);
    });
    // These are picked, the last of them last. One is an ordinary pick, and
    // while something is gathered they all go in it.
    let pick_all = use_callback(move |keys: Vec<String>| {
        if gather.peek().is_some() {
            several.set(Vec::new());
            for k in keys {
                gathered.call(k);
            }
            return;
        }
        // An edit is of what was picked when it was asked for (ADR 0212): one
        // more may be what it waits for, and other picks end it.
        if keys.len() > 1 {
            editing.set(None);
        } else if keys.first().is_some_and(|k| for_edit.call(k.clone())) {
            return;
        }
        let last = keys.last().cloned().unwrap_or_default();
        several.set(if keys.len() > 1 { keys } else { Vec::new() });
        pick_one.call(last);
    });
    // The same from a list or a panel: what was said of the last pick is over.
    let pick_these = use_callback(move |keys: Vec<String>| {
        said.set(String::new());
        pick_all.call(keys);
    });
    // What is picked now, one or several, as whole things.
    let picks_now = use_callback(move |_: ()| -> Vec<String> {
        let l = several.peek().clone();
        if !l.is_empty() {
            return l;
        }
        let one = picked.peek().clone();
        thing_of(&nest.peek(), &ids.peek(), &one).or(Some(one).filter(|k| no_node.call(k.clone()) || k.starts_with("piece-"))).into_iter().collect()
    });
    // A click that adds: what was clicked goes in, or out when it was in.
    let add = use_callback(move |key: String| {
        let id = thing_of(&nest.peek(), &ids.peek(), &key).or_else(|| key.starts_with("piece-").then_some(key));
        match id {
            Some(id) => pick_all.call(several::toggled(picks_now.call(()), &id)),
            // Nothing there: what was picked stays, also in the picture.
            None => {
                let was = picked.peek().clone();
                pick_one.call(was);
            }
        }
    });
    // A box was dragged: ask the picture where things are, and pick those.
    let boxed = use_callback(move |json: String| {
        let Some(b) = Dragged::read(&json) else { return };
        let Some(Ok(d)) = drawn.peek().clone() else { return };
        let d = with_pulled(&d, pulled.and_then(|p| p.peek()).as_ref());
        let scene = match &*model_scene.peek() {
            Some(Ok(Some(v))) => serde_json::from_value::<ses_view::Scene>(v.clone()).unwrap_or_default(),
            _ => Default::default(),
        };
        let shapes = pulled.and_then(|p| p.peek()).map(|p| p.drawing.scene()).unwrap_or_default();
        // Only what shows can be meant.
        let only = several::opened(&d, &only.peek());
        let within = inside.peek().clone();
        let (keys, at): (Vec<String>, Vec<Vec<f64>>) = several::boxable(&d, *work.peek())
            .into_iter()
            .filter(|k| only.is_empty() || only.contains(k))
            .filter(|k| within.as_ref().is_none_or(|w| nest.peek().is_in(k, w)))
            .filter_map(|k| several::corners(if k.starts_with("piece-") { &shapes } else { &scene }, &k).map(|c| (k, c)))
            .unzip();
        let at = serde_json::to_string(&at).unwrap_or_default();
        let mut ask = document::eval(&format!(
            "const w = window.sesWgpu && window.sesWgpu['{CANVAS}']; dioxus.send(w ? {at}.map(function (p) {{ return Array.from(w.to_screen(new Float64Array(p))); }}) : []);"
        ));
        spawn(async move {
            let Ok(px) = ask.recv::<Vec<Vec<f64>>>().await else { return };
            let took: Vec<String> = keys.into_iter().zip(px).filter(|(_, p)| b.takes(p)).map(|(k, _)| k).collect();
            if took.is_empty() {
                said.set(if b.touching { "Nothing there".into() } else { "Nothing is all inside that box. Drag it to the left to take what it touches".into() });
                return;
            }
            said.set(String::new());
            pick_all.call(several::joined(picks_now.call(()), took));
        });
    });
    // What was taken out of the model is not picked any more.
    use_effect(move || {
        let Some(Ok(d)) = &*drawn.read() else { return };
        let was = several.peek().clone();
        let now = several::still(&with_pulled(d, pulled.and_then(|p| p.peek()).as_ref()), &was);
        if now.len() < was.len() {
            pick_all.call(now);
        }
    });
    // What was asked for is there now: pick it.
    use_effect(move || {
        let Some((key, go)) = go_to() else { return };
        // The window has it, not only the page.
        let there = sent() == Some(Source::Drawn) && (shown_model.read().1.contains(&key) || matches!(&*drawn.read(), Some(Ok(d)) if d.assemblies.iter().any(|a| a.id == key)));
        if there {
            go_to.set(None);
            pick.call(key.clone());
            if go {
                focus(key);
            }
        }
    });
    // Read a system's steps and go to the first.
    let walk_api = api.clone();
    let walk_to = use_callback(move |system: ses_ports::SystemFunction| {
        let Ok(pid) = project.peek().parse::<NodeRef>() else { return };
        let api = walk_api.clone();
        action.run(async move {
            saved(pulled).await?;
            let path = client::follow_system(&api, pid, &system).await?;
            let alone = walking.peek().as_ref().is_some_and(|w| w.alone);
            pick.call(String::new());
            gather.set(None);
            editing.set(None);
            walking.set(Some(Walking { system, path, at: 0, alone }));
            Ok(())
        });
    });
    let step = use_callback(move |by: isize| {
        let Some(mut w) = walking.peek().clone() else { return };
        let to = w.at.saturating_add_signed(by);
        if by > 0 && to >= w.path.steps.len() {
            let next = match &*drawn.peek() {
                Some(Ok(d)) => after(&d.systems, &w.system).map(|s| s.id.clone()),
                _ => None,
            };
            if let Some(s) = next {
                walk_to.call(s);
            }
            return;
        }
        w.at = to;
        walking.set(Some(w));
    });
    let open_tree = use_callback(move |t: Option<Tree>| {
        if t.is_some() {
            work.set(t);
            if !*wide.peek() {
                side.set(None);
            }
        }
        tree.set(t);
    });
    let open_side = use_callback(move |s: Option<Side>| {
        if s.is_some() && !*wide.peek() {
            tree.set(None);
        }
        side.set(s);
    });
    let toggle_tree = use_callback(move |t: Tree| {
        let open = *tree.peek() == Some(t);
        open_tree.call((!open).then_some(t));
    });
    let toggle_side = use_callback(move |s: Side| {
        let open = *side.peek() == Some(s);
        open_side.call((!open).then_some(s));
    });
    let go_in = use_callback(move |key: String| {
        let Some(id) = thing_of(&nest.peek(), &ids.peek(), &key) else { return };
        let own = match &*drawn.peek() {
            Some(Ok(d)) => d.things.iter().find(|t| t.id == id).and_then(|t| t.built).filter(|b| !b.measured),
            _ => None,
        };
        if let Some(b) = own {
            open_built.call((b.id, None));
            return;
        }
        only.set(Vec::new());
        inside.set(Some(id.clone()));
        pick.call(id.clone());
        focus(id);
    });

    // The picked thing of the model: itself, or what it is part of.
    let things = match &*drawn.read() {
        Some(Ok(d)) if in_model => d.things.clone(),
        _ => Vec::new(),
    };
    let model_now = match &*drawn.read() {
        Some(Ok(d)) if in_model => with_pulled(d, pulled.and_then(|p| p.get()).as_ref()),
        _ => DrawnDto::default(),
    };
    let many = if in_model { several() } else { Vec::new() };
    let one = many.is_empty();
    let chosen = subject(&model_now, &picked()).filter(|_| one);
    let whole = thing_of(&nest.read(), &ids.read(), &picked()).filter(|_| one).and_then(|id| things.iter().find(|t| t.id == id).cloned());
    let held = match &whole {
        _ if !one => Held::Many,
        _ if picked().is_empty() => Held::Nothing,
        Some(t) if t.proposed.as_deref() == Some("unchecked") => Held::Proposed,
        Some(_) => Held::Thing,
        None if picked().starts_with("piece-") => Held::Pulled,
        None if chosen.is_some() => Held::Group,
        None => Held::Nothing,
    };
    let sheet_of = |t: &suite_draft::dto::DrawnThingDto| {
        let own = t.verified.as_ref().and_then(|v| v.sheets.first()).map(|s| s.sheet);
        own.or_else(|| t.check.as_ref().and_then(|c| c.sheet))
    };
    let showing_part = !only().is_empty() || inside().is_some() || walking().is_some_and(|w| w.alone);
    // What joins a system: the whole wall when a stud of it is picked.
    let joins = whole.as_ref().and_then(|t| subject(&model_now, &t.id)).or(chosen.clone());
    // Of several: those that can be in a system, all in them, and whether
    // each command that goes for one goes for all of them.
    let many_join: Vec<_> = many.iter().filter_map(|k| subject(&model_now, k)).collect();
    let many_open: Vec<String> = several::opened(&model_now, &many);
    let many_things: Vec<_> = things.iter().filter(|t| many_open.contains(&t.id)).cloned().collect();
    let many_all = |f: &dyn Fn(&suite_draft::dto::DrawnThingDto) -> bool| !many_things.is_empty() && many_things.iter().filter(|t| t.can_join).all(f);
    // The CAD edits go for all that is picked (ADR 0212).
    let shapes_in = many.iter().any(|k| k.starts_with("piece-"));
    let many_edit = !shapes_in && many_things.iter().any(|t| t.can_join);
    let many_runs = many_edit && many_all(&|t| t.built.is_none());
    let many_verified = many_all(&|t| t.verified.is_some());
    // One that is built part by part takes the part tools.
    let parts_of = whole.as_ref().and_then(|t| t.built).filter(|b| !b.measured);
    // Inside one, what is picked is a part.
    let open_now = doc.and_then(|d| d.get());
    let part = (is_design && !picked().is_empty()).then(|| picked());
    let part_name = part.as_ref().and_then(|p| built::called(open_now.as_ref()?, p));
    let not_in_model = design_id.filter(|id| matches!(&*designs.read(), Some(Ok(l)) if l.iter().any(|d| d.id == *id && !d.in_model)));
    let next_like = whole.as_ref().and_then(|t| next_like(&things, t));
    // Commands that would do nothing now.
    let off: Vec<&'static str> = if is_design {
        let can = open_now.as_ref().is_some_and(|d| d.can_edit) && running;
        let some = open_now.as_ref().is_some_and(|d| !d.design.parts.is_empty());
        CMDS.iter()
            .map(|c| c.code)
            .filter(|c| match *c {
                c if !built::works(c) => true,
                "DE" => !can || part_name.is_none(),
                "UD" | "RD" => !can || not_in_model.is_some(),
                "RE" | "PL" => !can || open_now.as_ref().is_none_or(|d| d.design.parts.len() < 2),
                "HO" => !can || !some,
                c if built::tool(c).is_some() => !can,
                "GO" => false,
                _ => !running,
            })
            .collect()
    } else {
        let t = whole.as_ref();
        let unchecked = held == Held::Proposed;
        [
            ("VE", t.is_some_and(|t| t.can_join) || many_things.iter().any(|t| t.can_join)),
            ("NX", next_like.is_some()),
            ("TB", t.is_some_and(|t| t.verified.is_some()) || many_things.iter().any(|t| t.verified.is_some())),
            ("OC", t.and_then(sheet_of).is_some()),
            ("CS", t.is_some_and(|t| t.verified.as_ref().is_some_and(|v| !v.sheets.is_empty()))),
            ("CT", t.is_some() || !one),
            ("SA", t.is_some() || !one || held == Held::Pulled),
            ("BE", (joins.is_some() || !many_join.is_empty()) && model_now.systems.iter().any(|s| s.id == ses_ports::SystemFunction::bearing())),
            ("LA", (joins.is_some() || !many_join.is_empty()) && model_now.systems.iter().any(|s| s.id == ses_ports::SystemFunction::lateral())),
            ("FO", !model_now.systems.is_empty()),
            ("DE", held != Held::Nothing),
            ("MI", joins.is_some() && held != Held::Pulled || many_edit),
            ("AR", (t.is_some() || joins.is_some()) && held != Held::Pulled || !shapes_in && !many_things.is_empty()),
            ("OF", joins.is_some() && held != Held::Pulled || many_edit),
            ("AL", joins.is_some() && held != Held::Pulled || many_edit),
            ("TR", t.is_some_and(|t| t.can_join && t.built.is_none()) || many_runs),
            ("EX", t.is_some_and(|t| t.can_join && t.built.is_none()) || many_runs),
            ("YE", unchecked || many_things.iter().any(|t| t.proposed.as_deref() == Some("unchecked"))),
            ("NO", unchecked || many_things.iter().any(|t| t.proposed.as_deref() == Some("unchecked"))),
            ("HI", held != Held::Nothing || !only().is_empty()),
            ("GI", t.is_some()),
            ("GO", showing_part),
            ("PR", !things.is_empty()),
            ("HO", parts_of.is_some_and(|b| b.parts > 0)),
            ("RE", parts_of.is_some_and(|b| b.parts > 1)),
            ("PL", parts_of.is_some_and(|b| b.parts > 1)),
        ]
        .into_iter()
        .filter(|(_, can)| !can || !running)
        .map(|(c, _)| c)
        .collect()
    };
    let lit: Vec<&'static str> = {
        let mut l: Vec<&'static str> = built::code_of(&tool()).into_iter().collect();
        if tool() == "path" || tool() == "outline" {
            if let Some(c) = drawing().and_then(|p| BUILDS.iter().find(|b| b.1 == p).map(|b| b.0)) {
                l.push(c);
            }
        }
        l.extend([("PT", tool() == "point"), ("PF", tool() == "profile"), ("ND", nodes_on()), ("HI", !only().is_empty())].into_iter().filter(|c| c.1).map(|c| c.0));
        l.extend([("FO", walking().is_some()), ("MA", gather().is_some_and(|g| g.like.is_none())), ("NS", gather().is_some_and(|g| g.like.is_some()))].into_iter().filter(|c| c.1).map(|c| c.0));
        l.extend(editing().map(|e| e.code));
        if adding() {
            l.push("SE");
        }
        if !many_join.is_empty() {
            let all_in = |f: ses_ports::SystemFunction| many_join.iter().all(|j| j.systems.contains(&f));
            l.extend([("BE", ses_ports::SystemFunction::bearing()), ("LA", ses_ports::SystemFunction::lateral())].into_iter().filter(|(_, f)| all_in(f.clone())).map(|c| c.0));
        }
        if let Some(t) = &joins {
            use ses_ports::SystemFunction;
            l.extend([("BE", SystemFunction::bearing()), ("LA", SystemFunction::lateral())].into_iter().filter(|(_, f)| t.systems.contains(f)).map(|c| c.0));
        }
        l
    };

    // One place every command goes through, however it was asked for.
    let run_api = api.clone();
    let run_thing = whole.clone();
    let run_joins = joins.clone();
    let run_systems = model_now.systems.clone();
    let run_group = match (held, &*drawn.read()) {
        (Held::Group, Some(Ok(d))) => within(d, &picked()),
        (Held::Many, _) => many_open.clone(),
        _ => Vec::new(),
    };
    let verified = whole.as_ref().is_some_and(|t| t.verified.is_some()) || many_verified;
    let run_many = many.clone();
    let run_many_join = many_join.clone();
    let run_many_things = many_things.clone();
    let run_model = model_now.clone();
    let many_name = several::called(&model_now, &many);
    let run_many_name = many_name.clone();
    let run_next = next_like.clone();
    let run_things = things.clone();
    let run_off = off.clone();
    let revision = match &*drawn.read() { Some(Ok(d)) => d.revision, _ => 0 };
    let run = use_callback(move |code: &'static str| {
        wheel.set(None);
        all.set(false);
        finding.set(false);
        bringing.set(false);
        first.set(None);
        let Some(c) = cmd(code) else { return };
        if run_off.contains(&code) {
            said.set(match (code, held) {
                ("HO" | "RE" | "PL", _) if is_design => format!("{} needs parts to work on. Draw them first", c.name),
                ("DE", _) if is_design => "Delete: pick a part first".into(),
                ("UD" | "RD", _) if is_design => "Undo works once it is in the model".into(),
                _ if is_design && !built::works(code) => format!("{} works in the model. Go back to it first (GO)", c.name),
                _ if is_design => "You can look at this but not change it".into(),
                ("HO" | "RE" | "PL", _) => format!("{} works on the parts of an assembly built with Block, Rod, Sketch or Member. Pick one first", c.name),
                ("YE" | "NO", _) => format!("{} is for something proposed from a PDF", c.name),
                ("OC" | "CS", Held::Thing | Held::Proposed) => format!("{} needs a calc sheet. Verify it first", c.name),
                (code, Held::Many) if cad::is_edit(code) && shapes_in => format!("{} does not work on shapes you pulled. Take them out of what is picked", c.name),
                ("NX", Held::Thing | Held::Proposed) => "Every one like it is verified".into(),
                ("GO", _) => "All of the model is shown".into(),
                (_, Held::Nothing) => format!("{}: pick something first", c.name),
                _ => format!("{} does not go with what is picked", c.name),
            });
            return;
        }
        last_run.set(Some(code));
        said.set(String::new());
        // Looking around does not end an edit that waits for a click.
        if c.tab != Tab::View {
            editing.set(None);
        }
        let Ok(pid) = project.peek().parse::<NodeRef>() else { return };
        let api = run_api.clone();
        let id = run_thing.as_ref().map(|t| t.id.clone()).unwrap_or_default();
        let key = |k: &str| { document::eval(&win_js(&format!("key('{k}')"))); };
        if let Some((_, proto)) = BUILDS.iter().find(|b| b.0 == code) {
            if let Some(t) = crate::library::built(proto) {
                take.call(t);
            }
            return;
        }
        if let Some(t) = built::tool(code) {
            if is_design {
                document::eval(&win_js(&format!("set_tool('{t}')")));
                tool.set(t.to_string());
            } else if let Some(b) = parts_of {
                open_built.call((b.id, Some(t)));
            } else if built::starts(code) {
                start_built.call((t, revision));
            }
            return;
        }
        if let (true, Some(d)) = (is_design, doc) {
            match code {
                "GO" => return leave_built.call(()),
                "DE" => {
                    let key = picked.peek().clone();
                    d.edit(|dto| built::take_out(&mut dto.design, &key));
                    picked.set(String::new());
                    return;
                }
                "UD" | "RD" => {
                    let Some(id) = design_id else { return };
                    action.run(async move {
                        saved(doc).await?;
                        let m = if code == "RD" { client::redo(&api, pid).await? } else { client::undo(&api, pid).await? };
                        if m.things.iter().any(|t| t.built.is_some_and(|b| b.id == id)) {
                            d.reload();
                        } else {
                            // That step was its first: it is not there now.
                            designs.restart();
                            refresh.call(());
                            navigator().push(view_path(&project.peek(), DraftView::Model));
                        }
                        Ok(())
                    });
                    return;
                }
                _ => {}
            }
        }
        match code {
            c if cad::is_edit(c) => {
                let one = run_thing.as_ref().map(|t| (t.id.clone(), t.name.clone())).or(run_joins.as_ref().map(|s| (s.id.clone(), s.name.clone())));
                let Some((ids, name)) = (if held == Held::Many { Some((run_many.clone(), run_many_name.clone())) } else { one.map(|(id, name)| (vec![id], name)) }) else { return };
                walking.set(None);
                gather.set(None);
                changing.clear();
                editing.set(Some(Editing::new(code, ids, name)));
            }
            "BR" => bringing.set(true),
            "DR" | "WN" => {
                shelf.set(Shelf::Assemblies);
                if *work.peek() == Some(Tree::Members) || *work.peek() == Some(Tree::Sheets) {
                    work.set(Some(Tree::Assemblies));
                }
                open_side.call(Some(Side::Add));
                said.set("Pick a door or window on the right, then point at a wall".into());
            }
            "DT" => {
                shelf.set(Shelf::Details);
                if *work.peek() == Some(Tree::Sheets) {
                    work.set(None);
                }
                open_side.call(Some(Side::Add));
            }
            "PU" => pull_with.call("pull"),
            "PT" => pull_with.call("point"),
            "PF" => {
                pull_with.call("profile");
                shelf.set(Shelf::Profiles);
                if matches!(*work.peek(), Some(Tree::Systems | Tree::Assemblies | Tree::Sheets)) {
                    work.set(Some(Tree::Members));
                }
                open_side.call(Some(Side::Add));
                said.set("Pick a shape on the right, then click where it stands".into());
            }
            "UD" | "RD" => {
                let redo = code == "RD";
                let mut ask = document::eval(&format!(
                    "const w = window.sesWgpu && window.sesWgpu['{CANVAS}']; dioxus.send(String(!!(w && w.undo_drawing({redo}))));"
                ));
                action.run(async move {
                    // The drawing's own step, or else the model's.
                    if ask.recv::<String>().await.is_ok_and(|a| a == "true") {
                        return Ok(());
                    }
                    if redo { client::redo(&api, pid).await? } else { client::undo(&api, pid).await? };
                    refresh.call(());
                    Ok(())
                });
            }
            "SE" => {
                let on = !*adding.peek();
                adding.set(on);
                if on {
                    key("Escape");
                }
            }
            "SA" => {
                // Again takes in more: the type in any size, then the kind.
                match alike::wider(&run_model, &picks_now.call(())) {
                    Some((now, name)) => {
                        let next = alike::wider(&run_model, &now).map(|n| format!(". Again takes {}", n.1)).unwrap_or_default();
                        said.set(format!("Picked {name}{next}"));
                        pick_all.call(now);
                    }
                    None => said.set("There is no other one like it".into()),
                }
            }
            "CT" | "CS" => open_side.call(Some(Side::What)),
            "DE" => {
                if held == Held::Pulled {
                    key("Delete");
                    pick.call(String::new());
                } else if matches!(held, Held::Group | Held::Many) {
                    let many = held == Held::Many;
                    let gone: Vec<String> = if many { run_many.iter().filter(|k| !k.starts_with("piece-")).cloned().collect() } else { vec![picked.peek().clone()] };
                    let name = if many { run_many_name.clone() } else { run_joins.as_ref().map(|t| format!("{} and all that was in it", t.name)).unwrap_or_default() };
                    // Its pulled shapes go in their own drawing, first, so
                    // that an undo finds the assembly they were in.
                    let shapes: Vec<&String> = run_group.iter().filter(|k| k.starts_with("piece-")).collect();
                    let lit = serde_json::to_string(&shapes).unwrap_or_default();
                    let n = shapes.len();
                    let mut ask = document::eval(&format!(
                        "const w = window.sesWgpu && window.sesWgpu['{CANVAS}']; if (w) for (const k of {lit}) if (w.pick(k)) w.key('Delete'); setTimeout(function () {{ dioxus.send('ok'); }}, 60);"
                    ));
                    action.run(async move {
                        if n > 0 {
                            let _ = ask.recv::<String>().await;
                            saved(pulled).await?;
                        }
                        if !gone.is_empty() {
                            client::delete_drawn(&api, pid, &suite_draft::dto::DeleteDrawn { revision, things: gone }).await?;
                        }
                        said.set(if n == 0 { format!("Deleted {name}. Undo puts {} back", if many { "them" } else { "it" }) } else { format!("Deleted {name}. Each shape you pulled is an undo of its own") });
                        pick.call(String::new());
                        refresh.call(());
                        Ok(())
                    });
                } else if parts_of.is_some() && id != *picked.peek() {
                    let name = run_thing.as_ref().map(|t| t.name.clone()).unwrap_or_default();
                    said.set(format!("This is part of {name}. Go inside (GI) to change its parts, or pick {name} to delete all of it"));
                } else if id != *picked.peek() {
                    let name = run_thing.as_ref().map(|t| t.name.clone()).unwrap_or_default();
                    said.set(format!("This is part of {name}, whose type lays it out. Change the type, or pick {name} to delete all of it"));
                } else {
                    let name = run_thing.as_ref().map(|t| t.name.clone()).unwrap_or_default();
                    action.run(async move {
                        client::delete_thing(&api, pid, &id, revision).await?;
                        if inside.peek().as_ref() == Some(&id) {
                            inside.set(None);
                        }
                        only.set(Vec::new());
                        said.set(format!("Deleted {name}. Undo puts it back"));
                        pick.call(String::new());
                        refresh.call(());
                        Ok(())
                    });
                }
            }
            "VE" | "TB" if !engineer => said.set("An engineer verifies it".into()),
            "VE" | "TB" | "YE" | "NO" if held == Held::Many => {
                use suite_draft::dto::{EditSeveral, SeveralChange};
                let unchecked = |t: &suite_draft::dto::DrawnThingDto| t.proposed.as_deref() == Some("unchecked");
                let (change, of): (_, Vec<String>) = match code {
                    // A door is verified with its wall, a detail not at all.
                    "VE" => (SeveralChange::Verify(true), run_many_things.iter().filter(|t| t.can_join).map(|t| t.id.clone()).collect()),
                    "TB" => (SeveralChange::Verify(false), run_many_things.iter().filter(|t| t.verified.is_some()).map(|t| t.id.clone()).collect()),
                    _ => (SeveralChange::Right(code == "YE"), run_many_things.iter().filter(|t| unchecked(t)).map(|t| t.id.clone()).collect()),
                };
                let n = of.len();
                action.run(async move {
                    let d = client::edit_several(&api, pid, &EditSeveral { revision, things: of, change }).await?;
                    let done = match code {
                        "VE" => format!("Verified {n}"),
                        "TB" => format!("{n} not verified any more. Their sheets stay"),
                        "YE" => format!("Kept {n}"),
                        _ => format!("Took out {n}. Undo puts them back"),
                    };
                    let rest = d.notes.len().saturating_sub(1);
                    // The one said for taking one back is said above for all.
                    said.set(match d.notes.first().filter(|_| code != "TB") {
                        Some(note) if rest > 0 => format!("{done}. {note} And {rest} more like that"),
                        Some(note) => format!("{done}. {note}"),
                        None => done,
                    });
                    refresh.call(());
                    Ok(())
                });
            }
            "VE" | "TB" => {
                let on = code == "VE";
                action.run(async move {
                    let d = client::verify_thing(&api, pid, &id, &suite_draft::dto::VerifyRequest { revision, on }).await?;
                    let sized = d.things.iter().find(|t| t.id == id).and_then(|t| t.verified.as_ref()?.sheets.first().map(crate::verify_panel::says));
                    said.set(match (on, sized) {
                        (false, _) => "Not verified any more. Its sheets stay".into(),
                        (_, Some(s)) => format!("Verified. {s}"),
                        _ => d.notes.first().cloned().unwrap_or_else(|| "Verified".into()),
                    });
                    refresh.call(());
                    Ok(())
                });
            }
            "NX" => {
                let Some(id) = run_next.clone() else { return };
                // What was left on show may hide it.
                if !only.peek().is_empty() || inside.peek().is_some() {
                    only.set(Vec::new());
                    inside.set(None);
                }
                pick.call(id.clone());
                // The camera stays unless it is out of the picture.
                let at = things_at(&run_things, &id);
                let mut ask = on_screen(&at);
                spawn(async move {
                    let seen = ask.recv::<Vec<[f64; 3]>>().await.is_ok_and(|p| p.iter().any(|p| p[2] > 0.0));
                    if !seen {
                        focus(id);
                    }
                });
            }
            "OC" => {
                if let Some(sheet) = run_thing.as_ref().and_then(sheet_of) {
                    navigator().push(format!("/projects/{}/engineering/runs/{sheet}", project.peek()));
                }
            }
            "BE" | "LA" => {
                let function = if code == "BE" { ses_ports::SystemFunction::bearing() } else { ses_ports::SystemFunction::lateral() };
                let of = if held == Held::Many { run_many_join.clone() } else { run_joins.clone().into_iter().collect() };
                if of.is_empty() { return }
                // Out only when every one is in.
                let on = !of.iter().all(|t| t.systems.contains(&function));
                let things: Vec<String> = of.into_iter().map(|t| t.id).collect();
                action.run(async move {
                    saved(pulled).await?;
                    let d = client::set_system(&api, pid, &suite_draft::dto::SetSystemRequest { revision, things, function, on }).await?;
                    let word = c.name.to_lowercase();
                    said.set(d.notes.first().cloned().unwrap_or_else(|| if on { format!("In the {word} system") } else { format!("Out of the {word} system") }));
                    refresh.call(());
                    Ok(())
                });
            }
            "RP" => {
                open_tree.call(Some(Tree::Sheets));
                if *wide.peek() {
                    open_side.call(Some(Side::Add));
                }
                document::eval(&format!("document.getElementById('{PDF_INPUT}')?.click();"));
            }
            "CK" => {
                // The set the picked thing was read from is not kept with it,
                // so this is the one with something left to check.
                let id = match &*takeoffs.peek() { Some(Ok(l)) => crate::tree::to_check(l), _ => None };
                match id {
                    Some(id) => { navigator().push(view_path(&project.peek(), DraftView::Check(id))); }
                    None => said.set("There is no PDF to check yet. Read one first (RP)".into()),
                }
            }
            "SS" => {
                let any = matches!(&*takeoffs.peek(), Some(Ok(l)) if !l.is_empty());
                if any { structural.set(true) } else { said.set("The structural sheets start from a PDF set. Read one first (RP)".into()) }
            }
            "YE" | "NO" => {
                let right = code == "YE";
                action.run(async move {
                    client::check_proposed(&api, pid, &id, &suite_draft::dto::CheckProposedRequest { revision, right }).await?;
                    if !right {
                        pick.call(String::new());
                    }
                    refresh.call(());
                    Ok(())
                });
            }
            "PR" => action.run(async move {
                let bytes = client::sheet_pdf(&api, pid).await?;
                let saved = ses_ui::files::save_and_open("SES Sheets", "S1.pdf", &bytes).map_err(|message| ses_ui::ApiError { status: 400, message })?;
                said.set(format!("Saved {}", saved.display()));
                Ok(())
            }),
            "FO" => {
                if walking.peek().is_some() {
                    walking.set(None);
                } else if let Some(s) = run_systems.first() {
                    walk_to.call(s.id.clone());
                }
            }
            "MA" | "NS" => {
                // One family of alike pieces gives the system its name, and
                // it goes on taking in more of them.
                let family = (code == "NS" && held == Held::Many).then(|| alike::one_family(&run_model, &run_many)).flatten();
                let g = Gather { like: (code == "NS").then(|| run_systems.first().map(|s| s.id.clone())).flatten(), alike: family.is_some(), name: family.unwrap_or_default(), ..Gather::default() };
                walking.set(None);
                gather.set(Some(g));
                // What is picked is the first of it.
                if held == Held::Many {
                    several.set(Vec::new());
                    adding.set(false);
                    for t in &run_many_join {
                        gathered.call(t.id.clone());
                    }
                } else if let Some(t) = &run_joins {
                    gathered.call(t.id.clone());
                }
            }
            "HI" => {
                let now = match (only.peek().is_empty(), run_group.is_empty()) {
                    (true, true) => vec![picked.peek().clone()],
                    (true, false) => run_group.clone(),
                    _ => Vec::new(),
                };
                only.set(now);
            }
            "GI" => {
                go_in.call(id);
                if *wide.peek() && tree.peek().is_none() {
                    open_tree.call(Some(Tree::Assemblies));
                }
            }
            "GO" => {
                let walk = walking.peek().clone();
                if let Some(w) = walk {
                    walking.set(Some(Walking { alone: false, ..w }));
                }
                only.set(Vec::new());
                inside.set(None);
                key("f");
            }
            "ND" => {
                let on = !*nodes_on.peek();
                document::eval(&win_js(&format!("set_nodes_view({on})")));
                nodes_on.set(on);
            }
            "LL" => open_side.call(Some(Side::Looks)),
            // What the window does itself, by its own keys.
            "ZF" => key("f"),
            "VT" => key("t"),
            "VO" => key("o"),
            "GD" => key("g"),
            "UN" => key("u"),
            "SC" => key("l"),
            "BA" => key("b"),
            "KV" => key("v"),
            _ => {}
        }
    });
    let make_api = api.clone();
    let make = use_callback(move |_: ()| {
        let Some(g) = gather.peek().clone() else { return };
        let Ok(pid) = project.peek().parse::<NodeRef>() else { return };
        let api = make_api.clone();
        making.run(async move {
            saved(pulled).await?;
            let things: Vec<String> = g.things.into_iter().map(|t| t.0).collect();
            let d = match g.like {
                Some(like) => client::new_system(&api, pid, &suite_draft::dto::NewSystem { revision, name: g.name.clone(), like, takes_alike: g.alike && !things.is_empty(), things }).await?,
                None => client::new_assembly(&api, pid, &suite_draft::dto::NewDrawnAssembly { revision, name: g.name.clone(), things }).await?,
            };
            said.set([format!("Made {}", g.name.trim())].into_iter().chain(d.notes.iter().take(1).cloned()).collect::<Vec<_>>().join(". "));
            gather.set(None);
            let made = d.assemblies.iter().find(|a| a.name == g.name.trim()).map(|a| a.id.clone());
            pick.call(made.unwrap_or_default());
            refresh.call(());
            Ok(())
        });
    });
    // A shape that was saved since the model was read: ask what it is in. An
    // undo may have brought it back into a system.
    let saved_at = pulled.filter(|_| in_model).map(|d| d.revision()).unwrap_or_default();
    use_effect(use_reactive!(|saved_at| {
        let _ = saved_at;
        let Some(p) = pulled.and_then(|d| d.peek()) else { return };
        let unknown = match &*drawn.peek() {
            Some(Ok(d)) => p.drawing.pieces.iter().any(|x| x.thing().is_none() && d.pieces.iter().all(|o| o.id != ses_draw::drawing::key(x.id))),
            _ => false,
        };
        if unknown {
            drawn.restart();
        }
    }));
    // The model changed while it is followed: read the steps again.
    let follow_api = api.clone();
    use_effect(use_reactive!(|revision| {
        let _ = revision;
        let (Some(w), Ok(pid)) = (walking.peek().clone(), project.peek().parse::<NodeRef>()) else { return };
        let api = follow_api.clone();
        spawn(async move {
            let Ok(path) = client::follow_system(&api, pid, &w.system).await else { return };
            // Unless it moved on meanwhile.
            let now = walking.peek().clone().filter(|n| n.system == w.system);
            if let Some(n) = now {
                walking.set(Some(n.again(path)));
            }
        });
    }));

    // A named system goes; a shipped one is only emptied. What was in it
    // stays in the model either way.
    let drop_api = api.clone();
    let drop_system = use_callback(move |id: ses_ports::SystemFunction| {
        let Ok(pid) = project.peek().parse::<NodeRef>() else { return };
        let Some(Ok(d)) = drawn.peek().clone() else { return };
        let Some(s) = d.systems.iter().find(|s| s.id == id).cloned() else { return };
        let api = drop_api.clone();
        action.run(async move {
            if s.named() {
                client::change_named(&api, pid, id.id(), &suite_draft::dto::ChangeNamed { revision: d.revision, name: None }).await?;
                said.set(format!("Deleted the system {}. What was in it stays in the model", s.name));
            } else {
                let mut things: Vec<String> = d.things.iter().filter(|t| t.systems.contains(&id)).map(|t| t.id.clone()).collect();
                things.extend(d.pieces.iter().filter(|p| p.systems.contains(&id)).map(|p| p.id.clone()));
                client::set_system(&api, pid, &suite_draft::dto::SetSystemRequest { revision: d.revision, things, function: id.clone(), on: false }).await?;
                said.set(format!("Nothing is in {} now. Undo puts it back", s.name));
            }
            if walking.peek().as_ref().is_some_and(|w| w.system == id) {
                walking.set(None);
            }
            refresh.call(());
            Ok(())
        });
    });
    // Keys and touches the page heard over the window.
    let asked = use_callback(move |ask: String| match ask.as_str() {
        "find" => {
            wheel.set(None);
            all.set(false);
            finding.toggle();
        }
        "shut" => {
            wheel.set(None);
            all.set(false);
            finding.set(false);
            bringing.set(false);
            structural.set(false);
        }
        "again" => {
            let waits = editing.peek().clone().filter(|e| !e.by_click());
            if let Some(e) = waits {
                match e.typed() {
                    Ok(edit) => do_edit.call(edit),
                    Err(why) => said.set(why),
                }
                return;
            }
            let last = *last_run.peek();
            if let Some(c) = last {
                run.call(c);
            }
        }
        "inside" => {
            let key = picked.peek().clone();
            if inside.peek().is_none() && !key.is_empty() {
                go_in.call(key);
            }
        }
        "delete" => run.call("DE"),
        way if way.starts_with("Arrow") => {
            let (Some(way), Some(Ok(d))) = (Way::key(way), drawn.peek().clone()) else { return };
            if gather.peek().is_some() || !matches!(*source.peek(), Source::Drawn) {
                return;
            }
            let Some(now) = thing_of(&nest.peek(), &ids.peek(), &picked.peek()).and_then(|id| d.things.iter().find(|t| t.id == id).cloned()) else { return };
            // The picked one, then those like it that show.
            let like: Vec<(String, usize)> = {
                let part = only.peek();
                std::iter::once(&now)
                    .chain(d.things.iter().filter(|t| t.id != now.id && kin(t) == kin(&now) && (part.is_empty() || part.contains(&t.id))))
                    .map(|t| (t.id.clone(), t.handles.len()))
                    .collect()
            };
            let at: Vec<[f64; 3]> = like.iter().flat_map(|(id, _)| things_at(&d.things, id)).collect();
            let mut ask = on_screen(&at);
            spawn(async move {
                let Ok(px) = ask.recv::<Vec<[f64; 3]>>().await else { return };
                let mut px = px.into_iter();
                let mut boxes: Vec<(usize, [f64; 4])> = Vec::new();
                for (i, (_, n)) in like.iter().enumerate() {
                    // Up the screen is up, and what is out of the picture is not beside.
                    let own: Vec<[f64; 3]> = px.by_ref().take(*n).filter(|p| i == 0 || p[2] > 0.0).collect();
                    if let Some(b) = around(own.iter().map(|p| [p[0], -p[1]])) {
                        boxes.push((i, b));
                    }
                }
                let Some((0, from)) = boxes.first().copied() else { return };
                if let Some(i) = beside::toward(&from, way, boxes.into_iter().skip(1)) {
                    pick.call(like[i].0.clone());
                }
            });
        }
        "back" => step.call(-1),
        "next" => step.call(1),
        // The last bar opened is the first to go.
        "leave" if gather.peek().is_none() && walking.peek().is_none() && editing.peek().is_none() => {
            adding.set(false);
            pick.call(String::new());
        }
        "leave" => {
            walking.set(None);
            gather.set(None);
            editing.set(None);
        }
        "every" => {
            let all = match &*drawn.peek() {
                Some(Ok(d)) => several::boxable(&with_pulled(d, pulled.and_then(|p| p.peek()).as_ref()), *work.peek()),
                _ => Vec::new(),
            };
            pick_all.call(all);
        }
        "wide" => wide.set(true),
        "narrow" => {
            wide.set(false);
            if tree.peek().is_some() {
                side.set(None);
            }
        }
        dock => {
            let Some(n) = dock.strip_prefix("dock").and_then(|n| n.parse::<usize>().ok()) else { return };
            if matches!(*source.peek(), Source::Design(_)) {
                if n == 5 {
                    toggle_side.call(Side::What);
                }
                return;
            }
            if let Some(t) = n.checked_sub(1).and_then(|i| Tree::ALL.get(i)).copied() {
                toggle_tree.call(t);
            } else if let Some(s) = n.checked_sub(5).and_then(|i| Side::ALL.get(i)).copied() {
                toggle_side.call(s);
            }
        }
    });

    let ask_window = move |call: String| {
        let mut ask = document::eval(&format!(
            "const w = window.sesWgpu && window.sesWgpu['{CANVAS}']; let done = ''; try {{ done = (w && w.{call}) || ''; }} catch (e) {{ done = String(e && e.message || e); }} dioxus.send(done);"
        ));
        spawn(async move {
            if let Ok(done) = ask.recv::<String>().await {
                said.set(done);
            }
        });
    };
    let library = |shelves: Vec<Shelf>| rsx! {
        Library {
            project: project(),
            ready: running,
            in_model,
            shelves,
            profile: (tool() == "profile").then(|| profile()),
            used: used.clone(),
            pulled: pulled.and_then(|d| d.get()).map(|d| d.drawing),
            system: (in_model && !pulling).then(|| drawing()).flatten(),
            drawn: match &*drawn.read() { Some(Ok(d)) => Some(d.clone()), _ => None },
            protos: match &*protos.read() { Some(Ok(p)) => p.clone(), _ => Vec::new() },
            show: shelf,
            on_profile: move |name: String| {
                let lit = serde_json::to_string(&name).unwrap_or_default();
                document::eval(&win_js(&format!("set_profile({lit})")));
                pull_with.call("profile");
                profile.set(name);
            },
            on_system: move |t: Taken| take.call(t),
            on_edit: move |e: ses_draw::Edit| {
                let Ok(json) = serde_json::to_string(&e) else { return };
                let lit = serde_json::to_string(&json).unwrap_or_default();
                ask_window(format!("edit_drawing({lit})"));
            },
            on_view: move |ask: ViewAsk| ask_window(match ask {
                ViewAsk::Look(id) => format!("look_at_view({id})"),
                ViewAsk::Keep(id) => format!("keep_view({})", id.unwrap_or(0)),
            }),
            on_focus: focus,
            on_changed: refresh,
        }
    };
    let about = |part: Part| rsx! {
        DrawnPanel {
            part,
            project: project(),
            drawn: match &*drawn.read() { Some(Ok(d)) => Some(d.clone()), _ => None },
            active: active_level(),
            on_level: move |id: String| {
                let lit = serde_json::to_string(&id).unwrap_or_default();
                document::eval(&win_js(&format!("hook({lit})")));
                active_level.set(Some(id));
            },
            on_changed: refresh,
            picked: whole.as_ref().map(|t| t.id.clone()).unwrap_or_default(),
            reading: reader.busy(),
            read_notes: read_notes(),
            sheets: match &*underlay.read() { Some(Ok(v)) => v.clone(), _ => Vec::new() },
            on_look: move |sh: suite_draft::dto::SheetDto| {
                let [c, u, v, z] = [sh.corner_in, sh.u, sh.v, [sh.size_in[0], sh.size_in[1], 0.0]];
                document::eval(&win_js(&format!(
                    "look_square({},{},{},{},{},{},{},{},{},{},{})",
                    c[0], c[1], c[2], u[0], u[1], u[2], v[0], v[1], v[2], z[0], z[1]
                )));
                active_level.set(None);
            },
            on_check: move |id: NodeRef| { navigator().push(view_path(&project.peek(), DraftView::Check(id))); },
            sets: match &*takeoffs.read() {
                Some(Ok(v)) => v.iter().map(|s| (s.id, s.name.clone())).collect(),
                _ => Vec::new(),
            },
        }
    };
    // Drawn in this project, and not in its model.
    let outside = match &*designs.read() { Some(Ok(l)) => l.iter().filter(|d| !d.in_model).count(), _ => 0 }
        + match &*drawings.read() { Some(Ok(l)) => l.iter().filter(|d| !d.in_model && d.pieces > 0).count(), _ => 0 }
        + match &*assemblies.read() { Some(Ok(l)) => l.iter().filter(|a| !a.in_model).count(), _ => 0 }
        + usize::from(matches!(&*house.read(), Some(Ok(Some(h))) if !h.in_model));
    let pieces: Vec<(String, String)> = pulled
        .and_then(|d| d.get())
        .map(|d| d.drawing.pieces.iter().map(|p| (ses_draw::drawing::key(p.id), p.name())).collect())
        .unwrap_or_default();
    let picked_name = match held {
        _ if is_design => part_name.clone(),
        Held::Nothing => None,
        Held::Many => Some(many_name.clone()),
        Held::Group => chosen.as_ref().map(|c| c.name.clone()),
        Held::Pulled => pieces.iter().find(|p| p.0 == picked()).map(|p| p.1.clone()),
        _ if whole.as_ref().is_some_and(|t| t.id == picked()) => whole.as_ref().map(|t| t.name.clone()),
        _ => nest.read().label(&picked()).map(String::from),
    };

    rsx! {
        style { {WINDOW_CSS} }
        style { {CARD_CSS} }
        if docked {
            style { {DOCKS_CSS} }
            style { {crate::scan::hung::CSS} }
        }
        if !docked {
        Ribbon {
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
                    if let Some(id) = drawing_id.filter(|_| is_loose) {
                        RibbonButton { label: "Bring into the model".to_string(), disabled: action.busy() || pulled.is_none(), onclick: move |_| into_model.call(id) }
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
        }
        if !docked {
        div { class: "dw3-src",
            if belongs(source()) == Some(false) {
                span { class: "dw3-note", "That is not in this project. Pick something in the project tree." }
            }
            for n in notes.iter() {
                span { class: "dw3-note", "{n}" }
            }
            {action.error()}
        }
        }
        div { class: match (docked, menu()) { (true, true) => "dw3-wrap dw3-full menu", (true, false) => "dw3-wrap dw3-full", _ => "dw3-wrap" },
            div { class: "dw3", "data-several": (in_model && checking.is_none() && !editing().is_some_and(|e| e.by_click())).then(|| if adding() { "on" } else { "held" }),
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
                                    let at = serde_json::from_str::<Context>(json).ok();
                                    if matches!(*source.peek(), Source::Drawn | Source::Design(_)) {
                                        ctx.set(None);
                                        if !matches!(*view.peek(), DraftView::Check(_)) {
                                            wheel.set(at);
                                        }
                                    } else {
                                        ctx.set(at.filter(|c| !c.chain.is_empty()));
                                    }
                                } else if let Some(ask) = m.strip_prefix("ask:") {
                                    asked.call(ask.to_string());
                                } else if let Some(k) = m.strip_prefix("key:") {
                                    let Some(k) = k.chars().next() else { continue };
                                    let was = *first.peek();
                                    match letter(was, k) {
                                        Typed::Run(code) => {
                                            first.set(None);
                                            run.call(code);
                                        }
                                        Typed::Wait(c) => {
                                            first.set(Some(c));
                                            said.set(format!("{c}, and one more letter"));
                                        }
                                        Typed::Nothing => {
                                            first.set(None);
                                            said.set(String::new());
                                        }
                                    }
                                } else if let Some(on) = m.strip_prefix("nodes:") {
                                    nodes_on.set(on == "true");
                                } else if let Some(json) = m.strip_prefix("box:") {
                                    boxed.call(json.to_string());
                                } else if let Some(key) = m.strip_prefix("add:") {
                                    add.call(meant(&nest.peek(), &ids.peek(), *work.peek(), inside.peek().as_deref(), key));
                                } else if let Some(key) = m.strip_prefix("pick:").or_else(|| m.strip_prefix("tap:")) {
                                    // A click by itself lets go of several; the end
                                    // of a turn of the camera does not.
                                    if m.starts_with("tap:") && !several.peek().is_empty() {
                                        several.set(Vec::new());
                                        if key.is_empty() {
                                            pick_one.call(String::new());
                                        }
                                    }
                                    let key = if *source.peek() == Source::Drawn && !key.is_empty() {
                                        let k = meant(&nest.peek(), &ids.peek(), *work.peek(), inside.peek().as_deref(), key);
                                        if k != key {
                                            let lit = serde_json::to_string(&k).unwrap_or_default();
                                            document::eval(&win_js(&format!("pick({lit})")));
                                        }
                                        k
                                    } else {
                                        key.to_string()
                                    };
                                    // The picture has no node for a picked assembly,
                                    // so it says nothing is picked whatever is done.
                                    if for_edit.call(key.clone()) {
                                        continue;
                                    }
                                    // Nor does it know of the others of several.
                                    let kept = !several.peek().is_empty() || key.is_empty() && *source.peek() == Source::Drawn && no_node.call(picked.peek().clone());
                                    if *picked.peek() != key && !kept {
                                        gathered.call(key.clone());
                                        picked.set(key);
                                    }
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
                                    if matches!(t, "pull" | "look") && said.peek().ends_with("Esc ends.") {
                                        said.set(String::new());
                                    }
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
                                        refresh.call(());
                                        continue;
                                    }
                                    let line = editing.peek().as_ref().and_then(|e| e.drew(&m));
                                    if let Some(edit) = line {
                                        document::eval(&win_js("set_tool('look')"));
                                        tool.set("look".into());
                                        do_edit.call(edit);
                                        continue;
                                    }
                                    match draw_request(&m, drawing.peek().clone(), rev) {
                                        Ok(body) => {
                                            let Ok(pid) = project.peek().parse::<NodeRef>() else { continue };
                                            match client::draw(&draw_api, pid, &body).await {
                                                Ok(d) => {
                                                    let n = d.things.len();
                                                    let more: String = d.notes.iter().take(2).map(|n| format!(". {}", n.trim_end_matches('.'))).collect();
                                                    said.set(if n == 1 { format!("Drawn: 1 thing in the model{more}") } else { format!("Drawn: {n} things in the model{more}") });
                                                    drawn.restart();
                                                    model_scene.restart();
                                                }
                                                Err(e) => said.set(e.message),
                                            }
                                        }
                                        Err(e) => said.set(e),
                                    }
                                } else if let (Some(DrawnEdit::Undo(redo)), Source::Design(_)) = (drawn_edit(&m, 0), *source.peek()) {
                                    run.call(if redo { "RD" } else { "UD" });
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
                if docked {
                    div { class: "dk-err", {action.error()} {reader.error()} if gather().is_some() { {making.error()} } if editing().is_some() { {changing.error()} } }
                }
                if in_model {
                    input { id: PDF_INPUT, r#type: "file", accept: crate::scan::overlay::ACCEPT, multiple: true, style: "display:none", onchange: move |e| read_files.call(e.files()) }
                    div { class: "dk-top",
                        button { "aria-label": "Menu", title: "This project's other screens", onclick: move |_| menu.toggle(), Icon { d: "M4 6h16M4 12h16M4 18h16" } }
                        span { class: "name", {match &*model_scene.read() { Some(Ok(Some(v))) => v["name"].as_str().unwrap_or("3D model").to_string(), _ => "3D model".into() }} }
                        if checking.is_none() {
                        button { "aria-label": "Undo", title: "Undo (Ctrl+Z)", onclick: move |_| run.call("UD"), Icon { d: "M9 6L4 11l5 5M4 11h10a5 5 0 0 1 0 10h-3" } }
                        button { "aria-label": "Redo", title: "Redo (Ctrl+Y)", onclick: move |_| run.call("RD"), Icon { d: "M15 6l5 5-5 5M20 11H10a5 5 0 0 0 0 10h3" } }
                        }
                        if showing_part && checking.is_none() {
                            div { class: "crumb",
                                span { {match inside() { Some(i) => format!("Inside {}", nest.read().label(&i).unwrap_or("it")), None => "The rest is hidden".to_string() }} }
                                button { onclick: move |_| run.call("GO"), "Show all" }
                            }
                        }
                        span { class: "gap" }
                        if let Some(d) = pulled.filter(|_| checking.is_none()) {
                            ses_ui::SaveStatus {
                                state: d.status(),
                                revision: d.revision(),
                                on_save: move |_| d.flush(),
                                on_keep_mine: move |_| d.keep_mine(),
                                on_take_theirs: move |_| d.take_theirs(),
                            }
                        }
                        if checking.is_none() {
                            button { "aria-label": "Find a command", title: "Find a command (Ctrl+K)", onclick: move |_| asked.call("find".into()), Icon { d: "M10 4a6.500 6.500 0 1 0 .1 0M15 15l6 6" } }
                        }
                    }
                    if let Some(p) = pictures().first().cloned() {
                        // A photo waits for its box and width (ADR 0178).
                        style { {crate::scan::CSS} }
                        div { class: "ck-flat", "data-pop": "true",
                            crate::scan::overlay::PictureSetup { key: "{p.0}", picture: p, known: into().is_some(), busy: reader.busy(), go: "Read it",
                                on_read: move |about| read_picture.call(about),
                                on_cancel: move |_| pictures.with_mut(|w| { w.remove(0); })
                            }
                        }
                    }
                    if reader.busy() && pictures().is_empty() {
                        div { class: "dk-follow ck-bar", role: "status", div { class: "what", b { "Reading the drawings…" } span { "The sheets open here when they are read" } } }
                    }
                    if let Some(set) = checking {
                        style { {crate::scan::CSS} }
                        style { {crate::learn::CSS} }
                        if belongs(Source::Takeoff(set)) == Some(false) {
                            crate::scan::hung::Waiting { message: "That set is not in this project.", on_done: to_model }
                        } else {
                            crate::scan::ScanReviewScreen { key: "{set}", id: set, project: project().parse().unwrap_or(set),
                                on_changed: move |_| takeoffs.restart(),
                                hung: crate::scan::hung::Hung {
                                    project: project().parse().unwrap_or(set),
                                    canvas: CANVAS,
                                    ready: running && sent() == Some(Source::Drawn) && matches!(&*underlay.read(), Some(Ok(_))),
                                    sheets: match &*underlay.read() { Some(Ok(v)) => v.clone(), _ => Vec::new() },
                                    wide: wide(),
                                    sets: match &*takeoffs.read() { Some(Ok(v)) => v.iter().map(|s| (s.id, s.name.clone())).collect(), _ => Vec::new() },
                                },
                                on_model: move |notes: Vec<String>| {
                                    // What it did not follow is said out loud.
                                    let told: Vec<String> = notes.iter().filter(|n| ["again as corrected", "left as drawn", "older", "checks nothing drawn", "Have an engineer"].iter().any(|w| n.contains(w))).cloned().collect();
                                    said.set(told.join(" "));
                                    read_notes.set(notes);
                                    refresh.call(());
                                },
                                on_stand: move |s| stand.set(s),
                                on_done: to_model,
                            }
                        }
                    }
                    if let Some(pid) = project().parse::<NodeRef>().ok().filter(|_| structural() && checking.is_none()) {
                        style { {crate::scan::CSS} }
                        crate::scan::StructuralSheets {
                            project: pid,
                            sets: match &*takeoffs.read() { Some(Ok(v)) => v.clone(), _ => Vec::new() },
                            can_edit: pulled.and_then(|d| d.get()).is_some_and(|d| d.can_edit),
                            on_changed: move |notes: Vec<String>| { read_notes.set(notes); takeoffs.restart(); refresh.call(()); },
                            on_close: move |_| structural.set(false),
                        }
                    }
                    if checking.is_none() {
                    Rails {
                        tree: tree(), live: work(), side: side(), words: model_now.words.clone(),
                        on_tree: toggle_tree,
                        on_side: toggle_side,
                    }
                    if let Some(t) = tree() {
                        Dock { key: "{t.name()}", left: true,
                            title: match inside() { Some(i) if t != Tree::Sheets => nest.read().label(&i).unwrap_or("Inside").to_string(), _ => t.called(&model_now.words) },
                            on_close: move |_| open_tree.call(None),
                            if t == Tree::Sheets {
                                {about(Part::Sheets)}
                            } else if let Some(i) = inside() {
                                InsideList { key: "{i}", nest: nest(), of: i, picked: picked(), on_pick: pick, on_go: focus }
                            } else {
                                TreeList {
                                    groups: groups(t, &model_now), drawn: model_now.clone(), picked: picked(), only: only(), several: many.clone(), adding: adding(), on_several: pick_these,
                                    on_pick: pick, on_go: focus, on_enter: go_in, on_only: move |k| only.set(k),
                                    on_delete: move |_| run.call("DE"), on_drop: drop_system,
                                }
                            }
                        }
                    }
                    if let Some(s) = side() {
                        Dock { left: false, title: s.name(work()).to_string(), on_close: move |_| open_side.call(None),
                            match (s, work()) {
                                (Side::What, w) => rsx! {
                                    div { class: "dw3-side",
                                        if w == Some(Tree::Systems) {
                                            div { class: "dw3-pick",
                                                for s in model_now.systems.iter().cloned() {
                                                    {
                                                        let on = walking().is_some_and(|w| w.system == s.id);
                                                        rsx! {
                                                            button { key: "f{s.id.id()}", class: if on { "dw-chip on" } else { "dw-chip" }, title: "{s.about}", "aria-pressed": if on { "true" } else { "false" }, disabled: action.busy(),
                                                                onclick: move |_| if on { walking.set(None) } else { walk_to.call(s.id.clone()) }, "Follow {s.name}" }
                                                        }
                                                    }
                                                }
                                            }
                                            if let Some(w) = walking() {
                                                FollowList { walk: w, on_pick: pick, on_go: move |i: usize| if let Some(w) = walking.write().as_mut() { w.at = i; } }
                                            }
                                            if model_now.systems.iter().any(|s| s.named()) {
                                                details {
                                                    summary { "Systems you named" }
                                                    for s in model_now.systems.iter().filter(|s| s.named()).cloned() {
                                                        NamedPanel { key: "{s.id.id()}{s.name}", project: project(), id: s.id.id().to_string(), name: s.name, revision, what: "system", takes: Some(model_now.takes.iter().find(|t| t.system == s.id).map(|t| t.what.clone()).unwrap_or_default()), on_changed: refresh }
                                                    }
                                                }
                                            }
                                        }
                                        if held == Held::Many {
                                            h4 { style: "color: var(--hot-text); font-size: 15px; font-weight: 600", "{many_name}" }
                                            SeveralPanel { project: project(), drawn: model_now.clone(), picks: many.clone(), pulled, on_picks: pick_these, on_run: run,
                                                on_changed: move |notes: Vec<String>| {
                                                    said.set(notes.iter().take(2).cloned().collect::<Vec<_>>().join(" "));
                                                    refresh.call(());
                                                },
                                            }
                                        } else if let Some(n) = &picked_name {
                                            h4 { style: "color: var(--hot-text); font-size: 15px; font-weight: 600", "{n}" }
                                        } else {
                                            p { "Pick something in the model or in a list, and what it is shows here." }
                                        }
                                        if let Some(id) = whole.as_ref().map(|t| t.id.clone()).or(chosen.as_ref().map(|c| c.id.clone())) {
                                            AlikePanel { drawn: model_now.clone(), picks: vec![id], on_picks: pick_these }
                                        }
                                        for (k, v) in nest.read().facts(&picked()).iter().filter(|f| one && (f.0 != "kind" || whole.as_ref().is_none_or(|t| t.built.is_none()))).cloned() {
                                            div { key: "{k}", class: "dw3-row", span { "{k}" } span { "{v}" } }
                                        }
                                        if let Some(t) = whole.clone() {
                                            if t.id != picked() {
                                                button { class: "dk-row", onclick: { let id = t.id.clone(); move |_| pick.call(id.clone()) }, span { "Part of {t.name}" } i { "pick it" } }
                                            }
                                            if w == Some(Tree::Systems) {
                                                LoadPath { thing: t.clone(), on_pick: pick }
                                                if let Some(j) = joins.clone() {
                                                    SystemsPanel { key: "sys-{t.id}", project: project(), drawn: model_now.clone(), picked: j, on_changed: refresh }
                                                }
                                                if t.can_join {
                                                    crate::verify_panel::VerifyPanel { key: "ver-{t.id}", project: project(), thing: t, revision, on_changed: refresh }
                                                }
                                            } else {
                                                if let Some(b) = t.built {
                                                    BuiltPanel { key: "built-{t.id}", project: project(), thing: t.clone(), built: b, revision, on_inside: { let id = t.id.clone(); move |_| go_in.call(id.clone()) }, on_changed: refresh }
                                                }
                                                {about(Part::Thing)}
                                            }
                                        } else if let Some(j) = joins.clone() {
                                            if held == Held::Group {
                                                NamedPanel { key: "{j.id}{j.name}", project: project(), id: j.id.clone(), name: j.name.clone(), revision, what: "assembly", on_changed: refresh }
                                            }
                                            SystemsPanel { project: project(), drawn: model_now.clone(), picked: j, pulled, on_changed: refresh }
                                        }
                                    }
                                },
                                (Side::Add, Some(Tree::Sheets)) => rsx! { div { class: "dw3-side", {about(Part::Sets)} } },
                                (Side::Add, Some(Tree::Systems)) => library(vec![Shelf::Members, Shelf::Assemblies, Shelf::Details]),
                                (Side::Add, Some(Tree::Assemblies)) => rsx! {
                                    if outside > 0 {
                                        button { class: "dk-row", onclick: move |_| run.call("BR"), span { "Bring in what was drawn before" } i { "{outside}" } }
                                    }
                                    {library(vec![Shelf::Assemblies, Shelf::Details])}
                                },
                                (Side::Add, Some(Tree::Members)) => library(vec![Shelf::Profiles, Shelf::Members, Shelf::Details]),
                                (Side::Add, None) => library(vec![Shelf::Assemblies, Shelf::Members, Shelf::Profiles, Shelf::Details]),
                                (Side::Checks, w) => rsx! {
                                    Checks {
                                        things: things.clone(), systems: model_now.systems.clone(), tree: w, notes: notes.clone(), on_pick: pick,
                                        on_open: move |sheet: String| { navigator().push(format!("/projects/{}/engineering/runs/{sheet}", project.peek())); },
                                    }
                                    if w != Some(Tree::Sheets) {
                                        div { class: "dw3-side", {about(Part::Joints)} }
                                    }
                                },
                                (Side::Looks, _) => rsx! {
                                    {library(vec![Shelf::Views])}
                                    div { class: "dw3-side", {about(Part::Levels)} }
                                },
                            }
                        }
                    }
                    if let Some(g) = gather() {
                        GatherBar {
                            systems: model_now.systems.iter().filter(|s| !s.named()).cloned().collect::<Vec<_>>(),
                            assemblies: model_now.words.assembly.clone(), busy: making.busy(), gather: g,
                            on_change: move |g| gather.set(Some(g)),
                            on_make: make,
                            on_close: move |_| gather.set(None),
                        }
                    } else if let Some(e) = editing() {
                        EditBar {
                            busy: changing.busy(), edit: e.clone(),
                            on_change: move |e| editing.set(Some(e)),
                            on_make: move |_| match e.typed() {
                                Ok(edit) => do_edit.call(edit),
                                Err(why) => said.set(why),
                            },
                            on_line: move |_| {
                                document::eval(&win_js("set_tool('line')"));
                                tool.set("path".into());
                                said.set("Click two points for the mirror line. Esc ends.".into());
                            },
                            on_close: move |_| editing.set(None),
                        }
                    } else if let Some(w) = walking() {
                        FollowBar {
                            then: after(&model_now.systems, &w.system).map(|s| s.name.clone()), walk: w,
                            on_step: step,
                            on_alone: move |_| if let Some(w) = walking.write().as_mut() { w.alone = !w.alone; },
                            on_close: move |_| walking.set(None),
                        }
                    } else if !one || adding() {
                        SeveralBar { drawn: model_now.clone(), picks: many.clone(), adding: adding(), editing: side() == Some(Side::What),
                            on_picks: pick_these, on_edit: move |_| open_side.call(Some(Side::What)),
                            on_close: move |_| { adding.set(false); pick.call(String::new()); },
                        }
                    }
                    CommandDock {
                        adding: Some(adding()),
                        who: picked_name.clone().or_else(|| work().map(|t| t.called(&model_now.words))),
                        codes: as_it_stands(at_hand(work(), held), held, verified, next_like.is_some(), showing_part).to_vec(), lit: lit.clone(), off: off.clone(), all: all(), can_delete: held != Held::Nothing,
                        on_run: run, on_all: move |_| all.toggle(),
                        on_drop: move |_| if picked.peek().is_empty() { work.set(tree()) } else { pick.call(String::new()) },
                    }
                    if all() {
                        AllCommands { lit: lit.clone(), off: off.clone(), on_run: run, on_close: move |_| all.set(false) }
                    }
                    if finding() {
                        Finder { off: off.clone(), on_run: run, on_close: move |_| finding.set(false) }
                    }
                    if let Some(at) = wheel() {
                        {
                            let on = !at.chain.is_empty();
                            rsx! {
                                Wheel {
                                    x: at.x, y: at.y,
                                    name: if on { picked_name.clone().or_else(|| at.chain.first().map(|c| c.label.clone())) } else { None },
                                    codes: {
                                        let held = if on { held } else { Held::Nothing };
                                        as_it_stands(at_hand(work(), held), held, verified, next_like.is_some(), showing_part).to_vec()
                                    }, lit: lit.clone(), off: off.clone(),
                                    on_run: run,
                                    on_about: move |_| { ctx.set(wheel()); wheel.set(None); },
                                    on_all: move |_| { wheel.set(None); all.set(true); },
                                    on_close: move |_| wheel.set(None),
                                }
                            }
                        }
                    }
                    }
                    if bringing() {
                        BringIn { project, revision,
                            on_in: move |(key, name): (String, String)| {
                                bringing.set(false);
                                said.set(format!("Brought in {name}. Undo takes it back out"));
                                go_to.set((!key.is_empty()).then_some((key, true)));
                                designs.restart();
                                drawings.restart();
                                refresh.call(());
                            },
                            on_house: move |last: Option<String>| {
                                said.set("Drew the typed building. Undo takes it back out".into());
                                fit_to.set(last);
                                refresh.call(());
                            },
                            on_close: move |_| bringing.set(false),
                        }
                    }
                    if menu() {
                        button { class: "dk-veil", "aria-label": "Close the menu", onclick: move |_| menu.set(false) }
                    }
                }
                if is_design {
                    div { class: "dk-top",
                        button { "aria-label": "Menu", title: "This project's other screens", onclick: move |_| menu.toggle(), Icon { d: "M4 6h16M4 12h16M4 18h16" } }
                        button { "aria-label": "Undo", title: "Undo (Ctrl+Z)", onclick: move |_| run.call("UD"), Icon { d: "M9 6L4 11l5 5M4 11h10a5 5 0 0 1 0 10h-3" } }
                        button { "aria-label": "Redo", title: "Redo (Ctrl+Y)", onclick: move |_| run.call("RD"), Icon { d: "M15 6l5 5-5 5M20 11H10a5 5 0 0 0 0 10h3" } }
                        div { class: "crumb",
                            span { {match (&open_now, not_in_model) { (Some(d), None) => format!("Inside {}", d.design.name), (Some(d), _) => format!("{}, not in the model", d.design.name), _ => "Opening…".to_string() }} }
                            if let Some(id) = not_in_model {
                                button { disabled: action.busy(), onclick: move |_| into_model.call(id), "Bring in" }
                            }
                            button { disabled: action.busy(), title: "Back to the model (GO)", onclick: move |_| leave_built.call(()), "Back" }
                        }
                        span { class: "gap" }
                        if let Some(d) = doc {
                            ses_ui::SaveStatus {
                                state: d.status(),
                                revision: d.revision(),
                                on_save: move |_| d.flush(),
                                on_keep_mine: move |_| d.keep_mine(),
                                on_take_theirs: move |_| d.take_theirs(),
                            }
                        }
                        button { "aria-label": "Find a command", title: "Find a command (Ctrl+K)", onclick: move |_| asked.call("find".into()), Icon { d: "M10 4a6.500 6.500 0 1 0 .1 0M15 15l6 6" } }
                    }
                    if belongs(source()) == Some(false) {
                        div { class: "dw3-msg", "That is not in this project." }
                    }
                    ToolBar { tool: tool(), shape: shape(),
                        on_shape: move |v: String| {
                            let lit = serde_json::to_string(&v).unwrap_or_default();
                            document::eval(&win_js(&format!("set_shape({lit})")));
                            shape.set(v);
                        },
                        on_key: move |k: &'static str| {
                            document::eval(&win_js(&format!("key('{k}')")));
                            if k == "Escape" {
                                document::eval(&win_js("set_tool('look')"));
                                tool.set("look".into());
                            }
                        },
                    }
                    built::Rail { open: side().is_some(), on_toggle: move |_| toggle_side.call(Side::What) }
                    if let (Some(doc), Some(_)) = (doc, side()) {
                        Dock { left: false, title: "Parts and sizes".to_string(), on_close: move |_| open_side.call(None),
                            DesignPanel { doc, picked: picked().split('#').next().unwrap_or_default().to_string() }
                        }
                    }
                    CommandDock {
                        who: part_name.clone(), codes: built::at_hand(part.is_some()).to_vec(), lit: lit.clone(), off: off.clone(), all: all(), can_delete: part.is_some(),
                        on_run: run, on_all: move |_| all.toggle(),
                        on_drop: move |_| pick.call(String::new()),
                    }
                    if all() {
                        AllCommands { lit: lit.clone(), off: off.clone(), on_run: run, on_close: move |_| all.set(false) }
                    }
                    if finding() {
                        Finder { off: off.clone(), on_run: run, on_close: move |_| finding.set(false) }
                    }
                    if let Some(at) = wheel() {
                        Wheel {
                            x: at.x, y: at.y,
                            name: if at.chain.is_empty() { None } else { part_name.clone().or_else(|| at.chain.first().map(|c| c.label.clone())) },
                            codes: built::at_hand(!at.chain.is_empty() && part.is_some()).to_vec(), lit: lit.clone(), off: off.clone(),
                            on_run: run,
                            on_about: move |_| { ctx.set(wheel()); wheel.set(None); },
                            on_all: move |_| { wheel.set(None); all.set(true); },
                            on_close: move |_| wheel.set(None),
                        }
                    }
                    if menu() {
                        button { class: "dk-veil", "aria-label": "Close the menu", onclick: move |_| menu.set(false) }
                    }
                }
                if is_loose {
                div { class: "dw3-keys",
                    "Pull a point into a line, a line into a face, a face into a solid · type a length, Enter · drag a shape's side to move it"
                    br {}
                    "back on the first point closes an outline"
                    br {}
                    "Delete · Ctrl+Z · middle-drag orbit · right-drag pan · wheel zoom · F fit"
                    br {}
                    "B best angle on the picked joint, again for the next · V keep this view · L second camera: closer, see through, best angle"
                }
                }
                if !docked && !is_loose {
                div { class: "dw3-keys",
                    "middle-drag orbit · shift+middle or right-drag pan · wheel zoom"
                    br {}
                    "G grid · Z zero follows/pinned · U units · O ortho · T top · L second camera: closer, see through, square on · F home"
                    br {}
                    "N nodes view (see-through boundaries, names, relationship wires) · right-click a node for its relationships"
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
            if is_loose {
                {library(vec![Shelf::Profiles, Shelf::Details, Shelf::Views])}
            }
        }
    }
}

/// What a thing is like: its kind up to what it is made of.
fn kin(t: &DrawnThingDto) -> &str {
    if t.kind.starts_with("system/") { &t.kind } else { t.kind.split('/').next().unwrap_or_default() }
}

/// The points that say where a thing is, inches.
fn things_at(things: &[DrawnThingDto], id: &str) -> Vec<[f64; 3]> {
    things.iter().find(|t| t.id == id).map(|t| t.handles.iter().map(|h| h.at_in).collect()).unwrap_or_default()
}

fn around(at: impl Iterator<Item = [f64; 2]>) -> Option<[f64; 4]> {
    at.fold(None, |b: Option<[f64; 4]>, p| {
        let [x0, y0, x1, y1] = b.unwrap_or([p[0], p[1], p[0], p[1]]);
        Some([x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1])])
    })
}

/// The nearest thing like `t` that can be verified and is not (ADR 0200):
/// at its own height while there is one.
fn next_like(things: &[DrawnThingDto], t: &DrawnThingDto) -> Option<String> {
    let place = |t: &DrawnThingDto| Some((around(t.handles.iter().map(|h| [h.at_in[0], h.at_in[1]]))?, t.handles.first()?.at_in[2]));
    let (from, z) = place(t)?;
    let left: Vec<(usize, [f64; 4], f64)> = things
        .iter()
        .enumerate()
        .filter(|(_, o)| o.id != t.id && kin(o) == kin(t) && o.can_join && o.verified.is_none())
        .filter_map(|(i, o)| place(o).map(|(b, z)| (i, b, z)))
        .collect();
    let of = |level: bool| beside::nearest(&from, left.iter().filter(|o| ((o.2 - z).abs() < SAME_LEVEL_IN) == level).map(|o| (o.0, o.1)));
    of(true).or_else(|| of(false)).map(|i| things[i].id.clone())
}

/// Where points of the model are in the picture: `x`, `y`, and 1 when it is
/// in sight or 0.
fn on_screen(at: &[[f64; 3]]) -> document::Eval {
    document::eval(&format!(
        r#"const w = window.sesWgpu && window.sesWgpu["{CANVAS}"], c = document.getElementById("{CANVAS}"), at = {at:?};
dioxus.send(at.map(function (p) {{
  const q = w && c ? w.to_screen(new Float64Array(p)) : [];
  if (q.length !== 2) return [0, 0, 0];
  return [q[0], q[1], q[0] > 0 && q[1] > 0 && q[0] < c.clientWidth && q[1] < c.clientHeight ? 1 : 0];
}}));"#
    ))
}

/// The model with the shapes as they are pulled now: the server's say of
/// them (their systems, their assembly) may be a save behind.
fn with_pulled(d: &DrawnDto, pulled: Option<&suite_draft::dto::DrawingDto>) -> DrawnDto {
    let mut d = d.clone();
    let Some(p) = pulled else { return d };
    let was = std::mem::take(&mut d.pieces);
    d.pieces = p
        .drawing
        .pieces
        .iter()
        .filter(|x| x.thing().is_none())
        .map(|x| {
            let id = ses_draw::drawing::key(x.id);
            let old = was.iter().find(|o| o.id == id);
            suite_draft::dto::DrawnPieceDto {
                name: x.name(),
                systems: old.map(|o| o.systems.clone()).unwrap_or_default(),
                part_of: old.and_then(|o| o.part_of.clone()),
                on: old.and_then(|o| o.on.clone()),
                id,
            }
        })
        .collect();
    d
}

/// Everything standing on `level`, on what stands there too; on any level
/// when there is none.
fn standing_on(d: &DrawnDto, level: Option<&str>) -> Vec<String> {
    let mut there: std::collections::BTreeSet<&str> = Default::default();
    loop {
        let more: Vec<&str> = d
            .things
            .iter()
            .filter(|t| !there.contains(t.id.as_str()))
            .filter(|t| level.is_none() || t.on.as_deref().is_some_and(|on| Some(on) == level || there.contains(on)))
            .map(|t| t.id.as_str())
            .collect();
        if more.is_empty() {
            return there.into_iter().map(String::from).collect();
        }
        there.extend(more);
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
        _ => return Err("Take a wall, floor or roof first (WA, FL, RF), then draw it".into()),
    };
    let proto = proto.ok_or("Take a wall, floor or roof first (WA, FL, RF)")?;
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
        return "Go inside an assembly to draw its parts".into();
    };
    let d = store.open(&suite_draft::keys::design(id), move || design_spec(id));
    if d.peek().is_none() {
        return "Its parts are still loading".into();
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

/// The model's keys and touches (ADR 0187). Two letters are a command, so
/// letters do not reach the window's own one-letter keys; the ones right
/// after a digit do, for `300mm`. A finger held still is a right click, and
/// sliding it from there picks from the wheel.
const DOCK_JS: &str = r#"
  let one = null;
  c.addEventListener("pointerdown", function (e) { if (e.isTrusted && e.isPrimary) one = { x: e.clientX, y: e.clientY }; }, true);
  pinches(c, c, w, function () {
    drop();
    unband();
    // What the first finger had begun is given up.
    if (w.draw_tool() && w.draw_tool() !== "pull") w.key("Escape");
    if (one) c.dispatchEvent(new PointerEvent("pointerup", { clientX: one.x, clientY: one.y, pointerId: 0 }));
  });
  const full = function () { return c.closest(".dw3-full"); };
  // Several at once (ADR 0205): with Shift or Ctrl held, or while picking
  // several is on, a click adds what it lands on and a drag draws a box.
  let band = null, tap = null;
  const picks = function () { const at = c.closest("[data-several]"); return at && /^(pull|look|)$/.test(out() || "") ? at.dataset.several : ""; };
  const adds = function (e) { const on = picks(); return on && (e.shiftKey || e.ctrlKey || e.metaKey || on === "on"); };
  const unband = function () { if (band && band.el) band.el.remove(); band = null; };
  c.addEventListener("pointerdown", function (e) {
    if (!e.isTrusted) return;
    tap = null;
    if (e.button !== 0 || !e.isPrimary) return;
    if (!adds(e)) { if (picks()) tap = { x: e.clientX, y: e.clientY }; return; }
    e.preventDefault(); e.stopImmediatePropagation();
    try { c.setPointerCapture(e.pointerId); } catch (_) {}
    c.focus();
    unband();
    band = { id: e.pointerId, x: e.clientX, y: e.clientY, el: null };
  }, true);
  c.addEventListener("pointermove", function (e) {
    if (!band || !e.isTrusted || e.pointerId !== band.id) return;
    e.stopImmediatePropagation();
    const dx = e.clientX - band.x, dy = e.clientY - band.y;
    if (!band.el) {
      if (Math.hypot(dx, dy) < 6) return;
      band.el = c.parentElement.appendChild(document.createElement("div"));
    }
    const r = c.getBoundingClientRect(), s = band.el.style;
    band.el.className = dx < 0 ? "dk-band left" : "dk-band";
    s.left = Math.min(band.x, e.clientX) - r.left + "px"; s.top = Math.min(band.y, e.clientY) - r.top + "px";
    s.width = Math.abs(dx) + "px"; s.height = Math.abs(dy) + "px";
  }, true);
  c.addEventListener("pointerup", function (e) {
    if (!e.isTrusted) return;
    if (tap && Math.hypot(e.clientX - tap.x, e.clientY - tap.y) < 6) how = "tap:";
    tap = null;
    if (!band || e.pointerId !== band.id) return;
    e.stopImmediatePropagation();
    const b = band, r = c.getBoundingClientRect();
    unband();
    if (b.el) return dioxus.send("box:" + JSON.stringify([b.x - r.left, b.y - r.top, e.clientX - r.left, e.clientY - r.top]));
    const o = { button: 0, clientX: b.x, clientY: b.y, bubbles: true, pointerType: "mouse", pointerId: 0 };
    c.dispatchEvent(new PointerEvent("pointerdown", Object.assign({ buttons: 1 }, o)));
    how = "add:";
    c.dispatchEvent(new PointerEvent("pointerup", o));
  }, true);
  c.addEventListener("pointercancel", unband, true);
  let digits = 0;
  const keys = function (e) {
    if (!window.sesWgpu || window.sesWgpu[c.id] !== w) { window.removeEventListener("keydown", keys, true); return; }
    const over = full();
    if (!over || !e.isTrusted) return;
    const take = function (m) { e.preventDefault(); e.stopImmediatePropagation(); if (m) dioxus.send(m); };
    const mod = e.ctrlKey || e.metaKey;
    // A set is being checked: its keys work wherever the pointer is.
    if (over.querySelector("[data-check]")) {
      const t = e.target && e.target.closest ? e.target : document.body;
      if (t.closest("input,textarea,select,[contenteditable]")) return;
      if (mod && /^[zy]$/i.test(e.key)) return take("");
      if (mod || e.altKey || t.closest(".sc-draw") || !/^([adu]|Tab|Escape|Arrow(Left|Right|Up|Down))$/i.test(e.key)) return;
      if (/^Arrow/.test(e.key) && t.closest(".dk-box")) return;
      if (e.key === "Tab" && t.closest("button,a,label,summary")) return;
      const plan = over.querySelector(".sc-draw");
      if (!plan) return;
      take("");
      plan.focus({ preventScroll: true });
      plan.dispatchEvent(new KeyboardEvent("keydown", { key: e.key, code: e.code, shiftKey: e.shiftKey, bubbles: true, cancelable: true }));
      return;
    }
    if (mod && !e.altKey && e.key.toLowerCase() === "k") return take("ask:find");
    if (e.altKey && !mod && /^Digit[1-8]$/.test(e.code)) return take("ask:dock" + e.code[5]);
    if (e.key === "Escape" && over.querySelector("[data-pop]")) return take("ask:shut");
    const at = e.target && e.target.closest ? e.target : document.body;
    if (mod && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "a" && picks() && !at.closest("input,textarea,select,[contenteditable]")) return take("ask:every");
    if (mod || e.altKey || at.closest("input,textarea,select,[contenteditable]")) return;
    if (/^[0-9.'"]$/.test(e.key)) { digits = Date.now(); return; }
    if (/^[a-zA-Z]$/.test(e.key)) {
      if (Date.now() - digits < 4000) { digits = Date.now(); return; }
      return take("key:" + e.key);
    }
    if (e.key === "Delete" && /^(pull|look|)$/.test(out() || "")) return take("ask:delete");
    if (/^Arrow(Left|Right)$/.test(e.key) && over.querySelector("[data-follow]")) return take(e.key === "ArrowLeft" ? "ask:back" : "ask:next");
    if (/^Arrow/.test(e.key) && !at.closest(".dk-box,[data-pop]") && w.picked() && /^(pull|look|)$/.test(out() || "")) return take("ask:" + e.key);
    if (e.key === "Escape") {
      digits = 0;
      if (band) { unband(); return take(""); }
      if (over.querySelector(".dk-follow") && /^(pull|look|)$/.test(out() || "")) return take("ask:leave");
      const used = w.key("Escape");
      take("");
      // Say the tool even if it is the one last said: a button may have set
      // another since.
      tool = null;
      if (used) watch();
      return;
    }
    if (e.key === "Enter" && !at.closest("button,a,summary")) {
      digits = 0;
      const used = w.key("Enter");
      take(used ? "" : "ask:again");
      if (used) watch();
    }
  };
  window.addEventListener("keydown", keys, true);
  c.addEventListener("dblclick", function (e) { if (!adds(e) && full() && w.draw_tool() === "pull") dioxus.send("ask:inside"); });
  let hold = null;
  const drop = function () { if (hold) clearTimeout(hold.t); hold = null; };
  c.addEventListener("pointerdown", function (e) {
    digits = 0;
    if (!e.isTrusted || e.pointerType !== "touch" || !full()) return;
    if (hold) return drop();
    const h = { x: e.clientX, y: e.clientY, open: false };
    h.t = setTimeout(function () {
      h.open = true;
      if (w.draw_tool()) w.key("Escape");
      const o = { button: 2, buttons: 2, clientX: h.x, clientY: h.y, bubbles: true, pointerType: "mouse", pointerId: 1 };
      c.dispatchEvent(new PointerEvent("pointerdown", o));
      c.dispatchEvent(new PointerEvent("pointerup", o));
    }, 450);
    hold = h;
  });
  c.addEventListener("pointermove", function (e) {
    if (hold && !hold.open && Math.hypot(e.clientX - hold.x, e.clientY - hold.y) > 8) drop();
  });
  c.addEventListener("pointercancel", drop);
  c.addEventListener("pointerup", function (e) {
    if (!e.isTrusted || !hold) return;
    const h = hold;
    drop();
    const dx = e.clientX - h.x, dy = e.clientY - h.y;
    if (!h.open || Math.hypot(dx, dy) < 36) return;
    const spoke = (Math.round(Math.atan2(dx, -dy) / (Math.PI / 4)) + 8) % 8;
    const b = full() && full().querySelector('[data-spoke="' + spoke + '"]');
    if (b) b.click();
  });
  let roomy = null;
  new ResizeObserver(function () {
    const now = c.clientWidth >= WIDE;
    if (now !== roomy) { roomy = now; dioxus.send(now ? "ask:wide" : "ask:narrow"); }
  }).observe(c);
"#;

/// Import the package from the server and start it on the canvas. Answers
/// "ok" or the reason it could not start; after "ok", sends each proposal a
/// tool makes (JSON), "pick:<key>" after each click and "tool:<name>" when
/// a key changes the tool.
fn start_js(base: &str) -> String {
    let base = base.trim_end_matches('/');
    let dock_js = format!("{}{}", crate::scan::hung::PINCH_JS, DOCK_JS.replace("WIDE", &WIDE_PX.to_string()));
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
  // Light or dark, now and whenever the person changes it (ADR 0229).
  const look = function () {{
    if (!window.sesWgpu || window.sesWgpu["{CANVAS}"] !== w) {{ window.removeEventListener("ses-look", look); return; }}
    w.set_theme(document.documentElement.dataset.look || "dark");
  }};
  window.addEventListener("ses-look", look);
  look();
  let nodes = w.nodes_view();
  const c = document.getElementById("{CANVAS}");
  const out = function () {{ return w.draw_tool() || w.tool(); }};
  let tool = out();
  // What the next click says it is: "tap:" alone, "add:" to add to several.
  let how = "pick:";
  const watch = function () {{
    const say = how;
    how = "pick:";
    setTimeout(function () {{
      if (!window.sesWgpu || window.sesWgpu["{CANVAS}"] !== w) return;
      dioxus.send(say + w.picked());
      const t = out();
      if (t !== tool) {{ tool = t; dioxus.send("tool:" + t); }}
      const nv = w.nodes_view();
      if (nv !== nodes) {{ nodes = nv; dioxus.send("nodes:" + nv); }}
    }}, 0);
  }};
  c.addEventListener("pointerup", watch);
  // Shift or Ctrl alone picks nothing, and a click may be right behind it.
  window.addEventListener("keydown", function (e) {{ if (!/^(Shift|Control|Meta|Alt)$/.test(e.key)) watch(); }});
{dock_js}
  dioxus.send("ok");
  await new Promise(function () {{}});
}}
"#
    )
}
