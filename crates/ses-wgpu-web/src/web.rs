//! DOM wiring: canvas, pointer and keys, resize, one frame per change.

use std::cell::RefCell;
use std::rc::Rc;

use ses_draw::{Blank, Choice, Drawing, Session};
use ses_units::System;
use ses_view::{Button, Camera, Controls, Mods, SixDof};
use ses_wgpu::{FrameGpu, FrameInputs, GlassGpu, LineGpu, ScenePack, Theme, Window};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, HtmlElement, KeyboardEvent, PointerEvent, WheelEvent};

struct State {
    controls: Controls,
    window: Window,
    canvas: HtmlCanvasElement,
    chip: Option<HtmlElement>,
    status: Option<HtmlElement>,
    theme: Theme,
    /// Drawing by pulling (ses-draw, ADR 0128), while a drawing is open.
    session: Option<Session>,
    /// The last thing pressed on the page was a change to the drawing made
    /// from beside the window: Ctrl+Z is for it wherever the mouse is.
    edited: bool,
    /// Called with the whole drawing (JSON) after each finished change.
    on_drawing: Option<js_sys::Function>,
    /// The phrase of the picked piece's sentence whose other answers are
    /// listed (ADR 0140).
    open: Option<Blank>,
    shown_status: String,
    /// The phrase pointed at rocks the model, since when (ms).
    rocking: Option<(Blank, f64)>,
    pack: Option<ScenePack>,
    /// Called with each proposal (JSON) a tool makes.
    on_made: Option<js_sys::Function>,
    /// Called with each right click (JSON: where, and the node's chain).
    on_context: Option<js_sys::Function>,
    /// Where the nodes view prints its names (an absolutely placed layer
    /// over the canvas), if the host gave one.
    labels: Option<HtmlElement>,
    shown_labels: String,
    /// When the last 3D mouse reading came (ms).
    last_six: Option<f64>,
    /// When the last frame on the way to another view was drawn (ms).
    last_fly: Option<f64>,
    dpr: f64,
    queued: bool,
    alive: bool,
}

impl State {
    /// Give an input to the open drawing, or to the window's own controls.
    fn input(
        &mut self,
        drawing: impl FnOnce(&mut Session, &mut Controls) -> bool,
        own: impl FnOnce(&mut Controls) -> bool,
    ) -> bool {
        match &mut self.session {
            Some(s) => {
                let redraw = drawing(s, &mut self.controls);
                self.repack();
                redraw
            }
            None => own(&mut self.controls),
        }
    }

    /// A frame further on the way to another view. True while there is more.
    fn travel(&mut self) -> bool {
        if !self.controls.flying() {
            self.last_fly = None;
            return false;
        }
        let now = js_sys::Date::now();
        // The first frame has no time behind it, and a slow one is no jump.
        let dt = self.last_fly.map_or(0.0, |t| ((now - t) / 1000.0).clamp(0.0, 0.05));
        self.last_fly = Some(now);
        let more = self.controls.fly_on(dt);
        if !more {
            self.last_fly = None;
        }
        more
    }

    /// Give the GPU what `camera` sees: the nodes `drawn`, the boundaries
    /// `shown`, and the tools' lines.
    fn stage(&mut self, camera: &Camera, drawn: &[usize], shown: &[usize]) {
        let c = &self.controls;
        let mut insts = Vec::new();
        let mut hulls = Vec::new();
        let mut lines: Vec<LineGpu> = Vec::new();
        if let (Some(pack), Some(scene)) = (&self.pack, &c.scene) {
            let marked = c.marked();
            insts = pack.instances(scene, camera, drawn, &marked);
            // The nodes view: glass around every node above what is drawn,
            // and its dots, threads and wires.
            if !shown.is_empty() {
                hulls = pack.hull_instances(scene, camera, shown, c.picked);
            }
            // Generic elements as see-through boxes (ADR 0110), in any view.
            hulls.extend(pack.glass_instances(scene, camera, drawn, &marked));
        }
        if let (Some(scene), false) = (&c.scene, shown.is_empty()) {
            for seg in scene.node_lines(shown, c.picked) {
                let px = if seg.a == seg.b {
                    9.0
                } else if seg.color == ses_view::nodes::THREAD {
                    1.0
                } else {
                    2.5
                };
                lines.push(LineGpu::wide(&seg, camera, px));
            }
        }
        lines.extend(c.underlay.iter().map(|l| LineGpu::of(l, camera)));
        lines.extend(c.overlay().iter().map(|l| LineGpu::of(l, camera)));
        lines.extend(c.handle_overlay().iter().map(|l| LineGpu::wide(l, camera, 2.0)));
        if let Some(d) = &self.session {
            lines.extend(d.overlay(c).iter().map(|(l, px)| LineGpu::wide(l, camera, *px)));
        }
        let r = &mut self.window.renderer;
        r.set_instances(&insts);
        r.set_hulls(&hulls);
        r.set_lines(&lines);
    }

    /// Draw the second camera's picture, if it is out (ADR 0145).
    fn second_camera(&mut self, shown: &[usize]) {
        let Some(v) = self.controls.glass_view() else {
            self.window.renderer.no_glass();
            return;
        };
        let c = &self.controls;
        let frame = FrameGpu::new(&FrameInputs {
            camera: &v.camera,
            grid: &c.grid,
            pivot: v.pivot,
            cursor: None,
            dpr: self.dpr,
            reach: c.grid_reach(),
            theme: self.theme,
        });
        let at = GlassGpu {
            at: [v.at.0, v.at.1, v.radius, 0.0].map(|x| (x * self.dpr) as f32),
            rim: self.theme.glass,
        };
        self.stage(&v.camera, &v.drawn, shown);
        self.window.renderer.render_glass(&at, &frame, self.theme.background);
    }

    /// Send the scene to the GPU if the drawing changed it.
    fn repack(&mut self) {
        if !self.session.as_mut().is_some_and(Session::take_redraw) {
            return;
        }
        if let Some(scene) = &self.controls.scene {
            let pack = ScenePack::new(scene);
            self.window.renderer.set_scene(&pack);
            self.pack = Some(pack);
        }
    }
}

type Shared = Rc<RefCell<State>>;
/// Where, which event, and the callback to remove again.
type Listener = (
    web_sys::EventTarget,
    &'static str,
    Closure<dyn FnMut(web_sys::Event)>,
);

/// A running drafting window. Call `destroy` when its canvas goes away.
#[wasm_bindgen]
pub struct DraftWindow {
    state: Shared,
    // Kept alive while the window runs; dropped by `destroy`.
    listeners: Vec<Listener>,
    observer: Option<web_sys::ResizeObserver>,
    _on_resize: Option<Closure<dyn FnMut(js_sys::Array)>>,
}

fn element<T: JsCast>(id: &str) -> Option<T> {
    web_sys::window()?
        .document()?
        .get_element_by_id(id)?
        .dyn_into::<T>()
        .ok()
}

fn err(e: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}

/// Start the window on the canvas `canvas_id`. `chip_id` and `status_id`
/// name elements for the cursor chip and the status line (either may be
/// empty). `units` is "imperial" or "metric".
#[wasm_bindgen]
pub async fn start(
    canvas_id: String,
    chip_id: String,
    status_id: String,
    units: String,
) -> Result<DraftWindow, JsValue> {
    let canvas: HtmlCanvasElement =
        element(&canvas_id).ok_or_else(|| err(format!("no canvas #{canvas_id}")))?;
    let win = web_sys::window().ok_or_else(|| err("no window"))?;
    let dpr = win.device_pixel_ratio().max(1.0);
    let css = (
        canvas.client_width().max(1) as f64,
        canvas.client_height().max(1) as f64,
    );
    canvas.set_width((css.0 * dpr) as u32);
    canvas.set_height((css.1 * dpr) as u32);

    let instance = ses_wgpu::instance();
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        .map_err(|e| err(format!("WebGPU is not available here ({e})")))?;
    let (adapter, device, queue) = ses_wgpu::open(&instance, Some(&surface))
        .await
        .map_err(err)?;
    let window = Window::new(
        surface,
        &adapter,
        device,
        queue,
        (canvas.width(), canvas.height()),
    )
    .map_err(err)?;

    let system = if units.eq_ignore_ascii_case("metric") {
        System::Metric
    } else {
        System::Imperial
    };
    let state = Rc::new(RefCell::new(State {
        controls: Controls::new(css, system),
        window,
        canvas: canvas.clone(),
        chip: (!chip_id.is_empty()).then(|| element(&chip_id)).flatten(),
        status: (!status_id.is_empty())
            .then(|| element(&status_id))
            .flatten(),
        theme: Theme::DARK,
        session: None,
        edited: false,
        on_drawing: None,
        open: None,
        shown_status: String::new(),
        rocking: None,
        pack: None,
        on_made: None,
        on_context: None,
        labels: None,
        shown_labels: String::new(),
        last_six: None,
        last_fly: None,
        dpr,
        queued: false,
        alive: true,
    }));

    let mut handle = DraftWindow {
        state: state.clone(),
        listeners: Vec::new(),
        observer: None,
        _on_resize: None,
    };
    handle.listen(&canvas)?;
    handle.observe(&canvas)?;
    handle.listen_to_sentence()?;
    state.borrow_mut().controls.still = less_motion();
    draw(&state);
    Ok(handle)
}

/// Whether the person asked their computer for less motion.
fn less_motion() -> bool {
    web_sys::window()
        .and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok().flatten())
        .is_some_and(|m| m.matches())
}

/// The key went to a text field, not to the drawing.
fn typing(e: &KeyboardEvent) -> bool {
    e.target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .is_some_and(|el| {
            let tag = el.tag_name().to_ascii_lowercase();
            tag == "input"
                || tag == "textarea"
                || tag == "select"
                || el.get_attribute("contenteditable").is_some()
        })
}

fn pos(e: &web_sys::MouseEvent) -> (f64, f64) {
    (e.offset_x() as f64, e.offset_y() as f64)
}

fn mods(e: &web_sys::MouseEvent) -> Mods {
    Mods {
        shift: e.shift_key(),
        ctrl: e.ctrl_key() || e.meta_key(),
        alt: e.alt_key(),
    }
}

fn button(b: i16) -> Option<Button> {
    match b {
        0 => Some(Button::Left),
        1 => Some(Button::Middle),
        2 => Some(Button::Right),
        _ => None,
    }
}

impl DraftWindow {
    fn on(
        &mut self,
        target: &web_sys::EventTarget,
        name: &'static str,
        f: impl FnMut(web_sys::Event) + 'static,
    ) -> Result<(), JsValue> {
        let c = Closure::<dyn FnMut(web_sys::Event)>::new(f);
        target.add_event_listener_with_callback(name, c.as_ref().unchecked_ref())?;
        self.listeners.push((target.clone(), name, c));
        Ok(())
    }

    fn listen(&mut self, canvas: &HtmlCanvasElement) -> Result<(), JsValue> {
        canvas.set_tab_index(0);
        let t: &web_sys::EventTarget = canvas.as_ref();

        let s = self.state.clone();
        self.on(t, "pointerdown", move |e| {
            let e: PointerEvent = e.unchecked_into();
            let Some(b) = button(e.button()) else { return };
            e.prevent_default();
            let st = s.borrow();
            let _ = st.canvas.set_pointer_capture(e.pointer_id());
            let _ = st.canvas.focus();
            drop(st);
            let (px, m) = (pos(&e), mods(&e));
            let redraw = s.borrow_mut().input(
                |d, c| d.pointer_down(c, px, b, m),
                |c| c.pointer_down(px, b, m),
            );
            if redraw {
                queue(&s);
            }
        })?;
        let s = self.state.clone();
        self.on(t, "pointermove", move |e| {
            let e: PointerEvent = e.unchecked_into();
            let px = pos(&e);
            let redraw = s
                .borrow_mut()
                .input(|d, c| d.pointer_move(c, px), |c| c.pointer_move(px));
            if redraw {
                queue(&s);
            }
        })?;
        let s = self.state.clone();
        self.on(t, "pointerup", move |e| {
            let e: PointerEvent = e.unchecked_into();
            let px = pos(&e);
            let redraw = s
                .borrow_mut()
                .input(|d, c| d.pointer_up(c, px), |c| c.pointer_up(px));
            if redraw {
                queue(&s);
            }
            send_drawing(&s);
            send_made(&s);
            send_context(&s);
        })?;
        let s = self.state.clone();
        self.on(t, "pointerleave", move |_| {
            if s.borrow_mut().controls.pointer_leave() {
                queue(&s);
            }
        })?;
        let s = self.state.clone();
        self.on(t, "wheel", move |e| {
            let e: WheelEvent = e.unchecked_into();
            e.prevent_default();
            // Lines (Firefox) and pages are scaled to pixels.
            let scale = match e.delta_mode() {
                1 => 33.0,
                2 => 800.0,
                _ => 1.0,
            };
            let px = pos(&e);
            if s.borrow_mut().controls.wheel(px, e.delta_y() * scale) {
                queue(&s);
            }
        })?;
        self.on(t, "contextmenu", |e| e.prevent_default())?;
        // Keys work while the pointer is over the window (no click needed
        // first) or while the canvas has focus, never while typing in a
        // field elsewhere on the page.
        let s = self.state.clone();
        let win: web_sys::EventTarget = web_sys::window().ok_or_else(|| err("no window"))?.into();
        let pressed = self.state.clone();
        self.on(&win, "pointerdown", move |_| pressed.borrow_mut().edited = false)?;
        self.on(&win, "keydown", move |e| {
            let e: KeyboardEvent = e.unchecked_into();
            let (over, edited) = {
                let st = s.borrow();
                (st.controls.cursor.is_some(), st.edited)
            };
            // Ctrl+Z / Ctrl+Y over the window: the host's undo (ADR 0094).
            if (e.ctrl_key() || e.meta_key()) && !e.alt_key() && !typing(&e) && (over || edited) {
                let k = e.key().to_lowercase();
                let redo = k == "y" || (k == "z" && e.shift_key());
                if k == "z" || k == "y" {
                    e.prevent_default();
                    if undo(&s, redo) {
                        return;
                    }
                    s.borrow_mut().controls.ask_undo(redo);
                    send_made(&s);
                }
                return;
            }
            if e.ctrl_key() || e.meta_key() || e.alt_key() || typing(&e) {
                return;
            }
            let ours = {
                let st = s.borrow();
                let focused = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.active_element())
                    .is_some_and(|a| a == **st.canvas);
                st.controls.cursor.is_some() || focused
            };
            if ours && press(&s, &e.key()) {
                e.prevent_default();
            }
        })?;
        Ok(())
    }

    /// The picked piece's sentence: click a phrase to list its other
    /// answers, click one to have it, point at a phrase to see what it does.
    fn listen_to_sentence(&mut self) -> Result<(), JsValue> {
        let Some(el) = self.state.borrow().status.clone() else { return Ok(()) };
        let t: web_sys::EventTarget = el.into();
        let s = self.state.clone();
        self.on(&t, "click", move |e| {
            let Some(blank) = said_on(&e, "data-blank").and_then(|b| Blank::from_name(&b)) else { return };
            let choice = said_on(&e, "data-choice").and_then(|c| Choice::from_name(&c));
            stop_rocking(&s);
            {
                let mut st = s.borrow_mut();
                let st = &mut *st;
                match choice {
                    Some(choice) => {
                        st.open = None;
                        st.edited = true;
                        if let Some(d) = &mut st.session {
                            d.choose(&mut st.controls, blank, choice);
                        }
                        st.repack();
                    }
                    None => st.open = (st.open != Some(blank)).then_some(blank),
                }
            }
            // A number typed next is for the drawing.
            let canvas = s.borrow().canvas.clone();
            let _ = canvas.focus();
            queue(&s);
            send_drawing(&s);
        })?;
        let s = self.state.clone();
        self.on(&t, "pointerover", move |e| {
            let over = said_on(&e, "data-blank").and_then(|b| Blank::from_name(&b));
            let was = s.borrow().rocking.map(|r| r.0);
            if over == was {
                return;
            }
            stop_rocking(&s);
            // Someone who asked for less motion gets none.
            if let Some(blank) = over.filter(|_| !less_motion()) {
                s.borrow_mut().rocking = Some((blank, js_sys::Date::now()));
                rock(&s);
            }
        })?;
        let s = self.state.clone();
        self.on(&t, "pointerleave", move |_| stop_rocking(&s))
    }

    fn observe(&mut self, canvas: &HtmlCanvasElement) -> Result<(), JsValue> {
        let s = self.state.clone();
        let cb = Closure::<dyn FnMut(js_sys::Array)>::new(move |_entries: js_sys::Array| {
            resize(&s);
        });
        let ro = web_sys::ResizeObserver::new(cb.as_ref().unchecked_ref())?;
        ro.observe(canvas);
        self.observer = Some(ro);
        self._on_resize = Some(cb);
        Ok(())
    }
}

#[wasm_bindgen]
impl DraftWindow {
    /// "imperial" or "metric".
    pub fn set_units(&self, units: &str) {
        let system = if units.eq_ignore_ascii_case("metric") {
            System::Metric
        } else {
            System::Imperial
        };
        self.state.borrow_mut().controls.set_system(system);
        queue(&self.state);
    }

    /// Draw a scene (JSON as the server's `/scene` routes send it) and
    /// look at all of it.
    pub fn set_scene(&self, json: &str) -> Result<(), JsValue> {
        let scene: ses_view::Scene =
            serde_json::from_str(json).map_err(|e| err(format!("scene did not read: {e}")))?;
        {
            let mut st = self.state.borrow_mut();
            st.session = None;
            let pack = ScenePack::new(&scene);
            st.window.renderer.set_scene(&pack);
            st.pack = Some(pack);
            st.controls.set_scene(scene);
        }
        queue(&self.state);
        Ok(())
    }

    /// The same piece of work, changed (a part was added): draw it
    /// without moving the camera.
    pub fn update_scene(&self, json: &str) -> Result<(), JsValue> {
        let scene: ses_view::Scene =
            serde_json::from_str(json).map_err(|e| err(format!("scene did not read: {e}")))?;
        {
            let mut st = self.state.borrow_mut();
            st.session = None;
            let pack = ScenePack::new(&scene);
            st.window.renderer.set_scene(&pack);
            st.pack = Some(pack);
            st.controls.update_scene(scene);
        }
        queue(&self.state);
        Ok(())
    }

    /// Choose what a left click does: "look", "block", "rod", "sketch",
    /// "hole", "place", "relate" or "member".
    pub fn set_tool(&self, name: &str) -> bool {
        // `line` and `point` are the path tool's Draft modes (ADR 0110).
        {
            let mut st = self.state.borrow_mut();
            if !st.controls.set_tool_named(name) {
                return false;
            }
            // One tool is out at a time.
            if let Some(d) = &mut st.session {
                d.set_tool(ses_draw::Tool::Pull);
            }
        }
        queue(&self.state);
        true
    }

    /// What the opening tool places, and the walls it can go in (ADR 0177):
    /// a [`ses_view::opening::Opening`] as JSON.
    pub fn set_opening(&self, json: &str) -> Result<(), JsValue> {
        let o = serde_json::from_str(json).map_err(|e| err(format!("opening did not read: {e}")))?;
        self.state.borrow_mut().controls.maker.opening = o;
        Ok(())
    }

    /// The Member tool's shape by name (`W12x26`, `2x10`); the host checks
    /// the name when the member is made.
    pub fn set_shape(&self, name: &str) {
        self.state.borrow_mut().controls.maker.shape = name.trim().to_string();
        queue(&self.state);
    }

    /// The tool out now.
    pub fn tool(&self) -> String {
        self.state.borrow().controls.maker.tool.name().to_string()
    }

    /// `f(json)` is called with each proposal a tool makes (a new part, a
    /// hole, a part placed on another); see `ses_view::Made`.
    pub fn on_made(&self, f: js_sys::Function) {
        self.state.borrow_mut().on_made = Some(f);
    }

    /// One reading of a 3D mouse: translation right, up, toward you and
    /// rotation about those, each -1..1. `speed` and `turn` 1 are normal.
    /// The time it covers is measured here (since the last reading, at
    /// most 0.1 s), so a slow host does not slow the camera.
    #[allow(clippy::too_many_arguments)]
    pub fn six_dof(&self, tx: f64, ty: f64, tz: f64, rx: f64, ry: f64, rz: f64, speed: f64, turn: f64) {
        let m = SixDof {
            t: [tx, ty, tz],
            r: [rx, ry, rz],
        };
        let now = js_sys::Date::now();
        let mut st = self.state.borrow_mut();
        let dt = match st.last_six {
            Some(t) if now - t < 150.0 => ((now - t) / 1000.0).max(0.004),
            _ => 1.0 / 60.0,
        };
        st.last_six = Some(now);
        let moved = st.controls.six_dof(m, dt, speed, turn);
        drop(st);
        if moved {
            queue(&self.state);
        }
    }

    /// `f(json)` is called on each right click with
    /// `{"x":..,"y":..,"chain":[{key,label,level,node?,facts?},..]}`: where
    /// (CSS px over the canvas) and the clicked node, then each node it
    /// sits in. `chain` is empty when nothing was under the click.
    pub fn on_context(&self, f: js_sys::Function) {
        self.state.borrow_mut().on_context = Some(f);
    }

    /// Name the element the nodes view prints its names into.
    pub fn set_labels(&self, id: &str) {
        let mut st = self.state.borrow_mut();
        st.labels = element(id);
        st.shown_labels.clear();
        drop(st);
        queue(&self.state);
    }

    /// The nodes view on or off (key N does the same).
    pub fn set_nodes_view(&self, on: bool) {
        self.state.borrow_mut().controls.nodes_view = on;
        queue(&self.state);
    }

    pub fn nodes_view(&self) -> bool {
        self.state.borrow().controls.nodes_view
    }

    /// Pick a node by its key or by the graph node it stands for, and
    /// bring it into view. False when the scene has no such node.
    pub fn focus(&self, key: &str) -> bool {
        let found = self.state.borrow_mut().controls.focus(key);
        if found {
            queue(&self.state);
        }
        found
    }

    /// Pick a node by its key without moving the camera; "" lets go.
    pub fn pick(&self, key: &str) -> bool {
        let found = {
            let mut st = self.state.borrow_mut();
            let st = &mut *st;
            let found = st.controls.pick_key(key);
            if let (true, Some(s)) = (found, &mut st.session) {
                s.select(key);
            }
            found
        };
        if found {
            queue(&self.state);
        }
        found
    }

    /// Draw only the nodes with these keys (a JSON list) and what is inside
    /// them; an empty list draws everything again.
    pub fn show_only(&self, json: &str) -> Result<(), JsValue> {
        let keys: std::collections::BTreeSet<String> =
            serde_json::from_str(json).map_err(|e| err(format!("keys did not read: {e}")))?;
        self.state.borrow_mut().controls.only = (!keys.is_empty()).then_some(keys);
        queue(&self.state);
        Ok(())
    }

    /// Light up the nodes with these keys (a JSON list), and what is inside
    /// them, in gold. An empty list lights none.
    pub fn light(&self, json: &str) -> Result<(), JsValue> {
        let keys = serde_json::from_str(json).map_err(|e| err(format!("keys did not read: {e}")))?;
        self.state.borrow_mut().controls.lit = keys;
        queue(&self.state);
        Ok(())
    }

    /// Hook the grid onto the top of node `key` (a level) and pick it:
    /// tools then draw on it (ADR 0088).
    pub fn hook(&self, key: &str) -> bool {
        let done = self.state.borrow_mut().controls.hook(key);
        if done {
            queue(&self.state);
        }
        done
    }

    /// Look square at a sheet hung in the model (ADR 0103): the work plane
    /// becomes the sheet's plane. Inches; `u`, `v` its across and up.
    #[allow(clippy::too_many_arguments)]
    pub fn look_square(&self, cx: f64, cy: f64, cz: f64, ux: f64, uy: f64, uz: f64, vx: f64, vy: f64, vz: f64, w: f64, h: f64) -> bool {
        let done = self.state.borrow_mut().controls.look_square([cx, cy, cz], [ux, uy, uz], [vx, vy, vz], [w, h]);
        if done {
            queue(&self.state);
        }
        done
    }

    /// Where points of the scene (`x, y, z, x, y, z, ..`, inches) are on the
    /// canvas: `x, y, ..` px. Empty when one is behind the eye.
    pub fn to_screen(&self, at: &[f64]) -> Vec<f64> {
        let st = self.state.borrow();
        let px: Option<Vec<(f64, f64)>> = at.chunks_exact(3).map(|p| st.controls.to_screen([p[0], p[1], p[2]])).collect();
        px.unwrap_or_default().into_iter().flat_map(|(x, y)| [x, y]).collect()
    }

    /// Two fingers moved: what was at the first point is at the second, and
    /// `apart` times as big.
    pub fn pinch(&self, x0: f64, y0: f64, x1: f64, y1: f64, apart: f64) {
        self.state.borrow_mut().controls.pinch((x0, y0), (x1, y1), apart);
        queue(&self.state);
    }

    /// Turn about the middle of the view, by px of a drag.
    pub fn turn(&self, dx: f64, dy: f64) {
        self.state.borrow_mut().controls.turn(dx, dy);
        queue(&self.state);
    }

    /// The points that can be dragged (ADR 0095): JSON
    /// `[{key, name, at_in: [x, y, z], along?: [x, y, z]}]`, inches in the
    /// scene's frame. A drag ends as a `made: "handle"` for `on_made`.
    pub fn set_handles(&self, json: &str) -> Result<(), JsValue> {
        let handles: Vec<ses_view::Handle> =
            serde_json::from_str(json).map_err(|e| err(format!("handles did not read: {e}")))?;
        self.state.borrow_mut().controls.set_handles(handles);
        queue(&self.state);
        Ok(())
    }

    /// Lines laid under the scene, faint (ADR 0096): JSON
    /// `[[ax, ay, az, bx, by, bz], ..]`, inches in the scene's frame.
    pub fn set_underlay(&self, json: &str) -> Result<(), JsValue> {
        let lines: Vec<[f64; 6]> =
            serde_json::from_str(json).map_err(|e| err(format!("underlay did not read: {e}")))?;
        self.state.borrow_mut().controls.set_underlay(&lines);
        queue(&self.state);
        Ok(())
    }

    /// The key of the node last clicked, or "".
    pub fn picked(&self) -> String {
        let st = self.state.borrow();
        let c = &st.controls;
        c.picked
            .and_then(|i| c.scene.as_ref()?.nodes.get(i))
            .map(|n| n.key.clone())
            .unwrap_or_default()
    }

    /// "dark" or "light".
    pub fn set_theme(&self, theme: &str) {
        self.state.borrow_mut().theme = if theme == "light" {
            Theme::LIGHT
        } else {
            Theme::DARK
        };
        queue(&self.state);
    }

    /// Press a key from outside the canvas (toolbar buttons).
    pub fn key(&self, key: &str) -> bool {
        press(&self.state, key)
    }

    /// Open a drawing (ses-draw's `Drawing` as JSON) to draw in by pulling.
    /// `fresh` looks at all of it; otherwise the camera, and anything being
    /// pulled, stay. The next `set_scene` closes it.
    pub fn set_drawing(&self, json: &str, fresh: bool) -> Result<(), JsValue> {
        let d: Drawing =
            serde_json::from_str(json).map_err(|e| err(format!("drawing did not read: {e}")))?;
        {
            let mut st = self.state.borrow_mut();
            let st = &mut *st;
            let fresh = fresh || st.session.is_none();
            if fresh {
                // No tool of what was open before. (Its handles and underlay
                // are the host's to take away: they may be this one's already.)
                st.controls.set_tool_named("look");
                st.session = Some(Session::new());
            }
            if let Some(s) = &mut st.session {
                s.load(&mut st.controls, d, fresh);
            }
            st.repack();
        }
        queue(&self.state);
        Ok(())
    }

    /// Show the project's model (a `/scene` answer) round the open drawing:
    /// it can be picked, drawn on, and drawn in with the system tools.
    /// `fit` looks at all of it.
    pub fn set_model(&self, json: &str, fit: bool) -> Result<(), JsValue> {
        let scene: ses_view::Scene =
            serde_json::from_str(json).map_err(|e| err(format!("scene did not read: {e}")))?;
        {
            let mut st = self.state.borrow_mut();
            let st = &mut *st;
            if let Some(d) = &mut st.session {
                d.set_model(&mut st.controls, scene, fit);
            }
            st.repack();
        }
        queue(&self.state);
        Ok(())
    }

    /// Join faces or change a detail in the open drawing (a
    /// `ses_draw::Edit` as JSON). Answers what was done, or throws why not.
    pub fn edit_drawing(&self, json: &str) -> Result<String, JsValue> {
        let e: ses_draw::Edit =
            serde_json::from_str(json).map_err(|e| err(format!("edit did not read: {e}")))?;
        let done = {
            let mut st = self.state.borrow_mut();
            let st = &mut *st;
            st.edited = true;
            let done = match &mut st.session {
                Some(d) => d.edit(&mut st.controls, e).map_err(err)?,
                None => return Err(err("No drawing is open")),
            };
            st.repack();
            done
        };
        queue(&self.state);
        send_drawing(&self.state);
        Ok(done)
    }

    /// Look through kept view `id` of the open drawing (ADR 0145), or at its
    /// next place. Answers which, or throws why not.
    pub fn look_at_view(&self, id: u32) -> Result<String, JsValue> {
        let said = {
            let mut st = self.state.borrow_mut();
            let st = &mut *st;
            match &mut st.session {
                Some(d) => d.look_through(&mut st.controls, id).map_err(err)?,
                None => return Err(err("No drawing is open")),
            }
        };
        queue(&self.state);
        Ok(said)
    }

    /// Keep what the window shows as a view: a new one for 0, or view `id`
    /// changed to it.
    pub fn keep_view(&self, id: u32) {
        {
            let mut st = self.state.borrow_mut();
            let st = &mut *st;
            st.edited = true;
            if let Some(d) = &mut st.session {
                d.keep_view(&mut st.controls, (id > 0).then_some(id));
            }
            st.repack();
        }
        queue(&self.state);
        send_drawing(&self.state);
    }

    /// How many edits the host can undo and redo in the model, so Ctrl+Z
    /// takes them back in order with the drawing's own.
    pub fn set_host_steps(&self, undo: u32, redo: u32) {
        if let Some(d) = &mut self.state.borrow_mut().session {
            d.set_host_steps(undo as usize, redo as usize);
        }
    }

    /// `f(json)` is called with the whole drawing after each finished
    /// change: a pull let go, a length typed, a piece taken out, an undo.
    pub fn on_drawing(&self, f: js_sys::Function) {
        self.state.borrow_mut().on_drawing = Some(f);
    }

    /// The open drawing's tool: "pull", "point" or "profile".
    pub fn set_draw_tool(&self, name: &str) -> bool {
        let Some(t) = ses_draw::Tool::from_name(name) else {
            return false;
        };
        {
            let mut st = self.state.borrow_mut();
            let st = &mut *st;
            if let Some(s) = &mut st.session {
                st.controls.set_tool_named("look");
                s.set_tool(t);
            }
        }
        queue(&self.state);
        true
    }

    /// The open drawing's tool now, "" when none is open or one of the
    /// window's own tools is out.
    pub fn draw_tool(&self) -> String {
        let st = self.state.borrow();
        if st.controls.maker.tool != ses_view::make::Tool::Look {
            return String::new();
        }
        st.session.as_ref().map(|s| s.tool().name()).unwrap_or_default().to_string()
    }

    /// The Profile tool's library shape (`W10x22`). False when the library
    /// has none by that name.
    pub fn set_profile(&self, name: &str) -> bool {
        let known = match &mut self.state.borrow_mut().session {
            Some(s) => s.set_profile(name),
            None => false,
        };
        queue(&self.state);
        known
    }

    /// Undo (or redo) in the open drawing. False when the step is the
    /// host's to take.
    pub fn undo_drawing(&self, redo: bool) -> bool {
        undo(&self.state, redo)
    }

    /// Stop listening and drawing. The canvas can then be removed.
    pub fn destroy(&mut self) {
        self.state.borrow_mut().alive = false;
        if let Some(ro) = self.observer.take() {
            ro.disconnect();
        }
        for (target, name, c) in self.listeners.drain(..) {
            let _ = target.remove_event_listener_with_callback(name, c.as_ref().unchecked_ref());
        }
    }
}

/// What the element clicked, or one it is in, says under `name`.
fn said_on(e: &web_sys::Event, name: &str) -> Option<String> {
    let el = e.target()?.dyn_into::<web_sys::Element>().ok()?;
    el.closest(&format!("[{name}]")).ok()??.get_attribute(name)
}

/// One swing a second and a half, a frame at a time, while a phrase is
/// pointed at.
fn rock(s: &Shared) {
    {
        let mut st = s.borrow_mut();
        let st = &mut *st;
        let (Some((blank, since)), true) = (st.rocking, st.alive) else { return };
        let swing = ((js_sys::Date::now() - since) / 1500.0 * std::f64::consts::TAU).sin();
        let moved = st.session.as_mut().is_some_and(|d| d.rock(&mut st.controls, blank, Some(swing)));
        st.repack();
        if !moved {
            st.rocking = None;
        }
    }
    draw(s);
    let next = s.clone();
    let cb = Closure::once_into_js(move || rock(&next));
    if s.borrow().rocking.is_some()
        && let Some(w) = web_sys::window()
    {
        let _ = w.request_animation_frame(cb.unchecked_ref());
    }
}

fn stop_rocking(s: &Shared) {
    {
        let mut st = s.borrow_mut();
        let st = &mut *st;
        let Some((blank, _)) = st.rocking.take() else { return };
        if let Some(d) = &mut st.session {
            d.rock(&mut st.controls, blank, None);
        }
        st.repack();
    }
    queue(s);
}

/// The picked piece's sentence as HTML, with the list of the open phrase.
fn sentence(d: &Session, c: &Controls, open: Option<Blank>) -> Option<String> {
    const PART: &str = "pointer-events:auto;cursor:pointer;font:inherit;color:#eef2f8;background:none;border:0;border-bottom:1px dotted #9aa3b2;padding:0";
    const LIST: &str = "position:absolute;left:0;bottom:calc(100% + 6px);display:flex;flex-direction:column;min-width:110px;background:#0a0c10f0;border:1px solid #ffffff30;border-radius:6px;padding:4px;z-index:5";
    const ITEM: &str = "pointer-events:auto;cursor:pointer;font:inherit;text-align:left;white-space:nowrap;color:#eef2f8;background:none;border:0;padding:4px 8px";
    let part = |p: &ses_draw::Phrase| {
        let text = escape(&p.text);
        let Some(b) = p.blank else { return text };
        let pin = if p.pinned { "\u{1F4CC} " } else { "" };
        let list = if open == Some(b) {
            let items: String = d
                .choices(b)
                .iter()
                .map(|x| format!(r#"<button style="{ITEM}" data-choice="{}">{}</button>"#, x.name(), x.label()))
                .collect();
            format!(r#"<span style="{LIST}">{items}</span>"#)
        } else {
            String::new()
        };
        format!(
            r#"<span style="position:relative" data-blank="{}">{list}<button style="{PART}">{pin}{text}</button></span>"#,
            b.name()
        )
    };
    Some(d.sentence(c)?.iter().map(part).collect::<Vec<_>>().join(" \u{00B7} "))
}

/// A key over the window. True when it was used.
fn press(s: &Shared, key: &str) -> bool {
    let used = s.borrow_mut().input(|d, c| d.key(c, key), |c| c.key(key));
    if used {
        queue(s);
        send_made(s);
        send_drawing(s);
    }
    used
}

/// Undo or redo in the open drawing; false when none is open.
fn undo(s: &Shared, redo: bool) -> bool {
    let open = {
        let mut st = s.borrow_mut();
        let st = &mut *st;
        let host = st.session.as_mut().is_some_and(|d| d.undo(&mut st.controls, redo));
        st.repack();
        st.session.is_some() && !host
    };
    if open {
        queue(s);
        send_drawing(s);
    }
    open
}

/// Hand the host the open drawing, if it changed since last time.
fn send_drawing(s: &Shared) {
    let (drawing, f) = {
        let mut st = s.borrow_mut();
        let d = st.session.as_mut().and_then(Session::take_changed);
        (d, st.on_drawing.clone())
    };
    if let (Some(d), Some(f)) = (drawing, f)
        && let Ok(json) = serde_json::to_string(&d)
    {
        let _ = f.call1(&JsValue::NULL, &JsValue::from_str(&json));
    }
}

/// Hand the host what the tools made since last time.
fn send_made(s: &Shared) {
    let (made, f) = {
        let mut st = s.borrow_mut();
        (st.controls.take_made(), st.on_made.clone())
    };
    let Some(f) = f else { return };
    for m in made {
        if let Ok(json) = serde_json::to_string(&m) {
            let _ = f.call1(&JsValue::NULL, &JsValue::from_str(&json));
        }
    }
}

/// Hand the host the last right click, if there was one.
fn send_context(s: &Shared) {
    let (ctx, f) = {
        let mut st = s.borrow_mut();
        (st.controls.take_context(), st.on_context.clone())
    };
    let (Some((node, (x, y))), Some(f)) = (ctx, f) else {
        return;
    };
    let chain = {
        let st = s.borrow();
        match (node, &st.controls.scene) {
            (Some(i), Some(scene)) => scene.chain(i),
            _ => Vec::new(),
        }
    };
    let json = serde_json::json!({ "x": x, "y": y, "chain": chain });
    let _ = f.call1(&JsValue::NULL, &JsValue::from_str(&json.to_string()));
}

/// How far the spot being drawn at is from the edges of its face.
fn ties(d: &Session, c: &Controls) -> String {
    d.tags(c)
        .iter()
        .map(|t| {
            let kind = match t.kind {
                ses_draw::TagKind::Near => "near",
                ses_draw::TagKind::Far => "far",
                ses_draw::TagKind::Caught => "caught",
            };
            format!(
                r#"<span class="tie {kind}" style="left:{:.0}px;top:{:.0}px">{}</span>"#,
                t.at.0,
                t.at.1,
                escape(&t.text)
            )
        })
        .collect()
}

fn escape(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn resize(s: &Shared) {
    {
        let mut st = s.borrow_mut();
        let dpr = web_sys::window()
            .map(|w| w.device_pixel_ratio())
            .unwrap_or(1.0)
            .max(1.0);
        let css = (
            st.canvas.client_width().max(1) as f64,
            st.canvas.client_height().max(1) as f64,
        );
        let px = ((css.0 * dpr) as u32, (css.1 * dpr) as u32);
        st.dpr = dpr;
        st.canvas.set_width(px.0);
        st.canvas.set_height(px.1);
        st.controls.resize(css);
        st.window.resize(px);
    }
    draw(s);
}

/// Ask for one frame at the next animation frame (several changes in one
/// frame draw once).
fn queue(s: &Shared) {
    {
        let mut st = s.borrow_mut();
        if st.queued || !st.alive {
            return;
        }
        st.queued = true;
    }
    let s2 = s.clone();
    let cb = Closure::once_into_js(move || {
        let more = {
            let mut st = s2.borrow_mut();
            st.queued = false;
            st.travel()
        };
        draw(&s2);
        if more {
            queue(&s2);
        }
    });
    if let Some(w) = web_sys::window() {
        let _ = w.request_animation_frame(cb.unchecked_ref());
    }
}

fn draw(s: &Shared) {
    let mut st = s.borrow_mut();
    if !st.alive {
        return;
    }
    let st = &mut *st;
    if let Some(d) = &mut st.session {
        d.second_eye(&mut st.controls);
    }
    let shown = st.controls.boundaries();
    st.second_camera(&shown);
    let (camera, drawn) = (st.controls.camera, st.controls.drawn_solid());
    st.stage(&camera, &drawn, &shown);
    let labels: Option<String> = st.labels.as_ref().map(|_| {
        let c = &st.controls;
        let ties = st.session.as_ref().map(|d| ties(d, c)).unwrap_or_default();
        let names: String = match &c.scene {
            Some(scene) if !shown.is_empty() => scene
                .node_labels(&c.camera, &shown, 60)
                .iter()
                .map(|l| {
                    format!(
                        r#"<span class="lv-{:?}" style="left:{:.0}px;top:{:.0}px">{}</span>"#,
                        l.level,
                        l.at.0 + 8.0,
                        l.at.1 - 8.0,
                        escape(&l.text)
                    )
                })
                .collect(),
            _ => String::new(),
        };
        ties + &names
    });
    if let (Some(el), Some(html)) = (&st.labels, labels) {
        // Left alone while it says the same, so a tag that just caught
        // plays its little pop once.
        if html != st.shown_labels {
            el.set_inner_html(&html);
            st.shown_labels = html;
        }
    }
    let c = &st.controls;
    let frame = FrameGpu::new(&FrameInputs {
        camera: &c.camera,
        grid: &c.grid,
        pivot: c.pivot(),
        cursor: c.cursor,
        dpr: st.dpr,
        reach: c.grid_reach(),
        theme: st.theme,
    });
    let drawing = st.session.as_ref();
    let own = || c.handle_said().or_else(|| c.tool_chip());
    // With one of the window's own tools out, or a handle in hand, it speaks.
    let hosted = c.maker.tool != ses_view::make::Tool::Look || c.handle_said().is_some();
    let chip = match drawing.filter(|_| !hosted).map_or_else(own, |d| d.chip(c)) {
        Some(t) => Some((t, c.cursor)),
        // A drawing has no grid to read a place from: a place there is
        // what it sits on.
        None if drawing.is_some() => None,
        None => c.readout().map(|r| (crate::chip_text(&r), c.cursor)),
    };
    // Beside the cursor, or beside the circle's rim when it is out.
    let gap = c.glass_view().map_or(18.0, |v| v.radius * 0.72 + 8.0);
    let status = match drawing.filter(|_| !hosted) {
        Some(d) => sentence(d, c, st.open).unwrap_or_else(|| escape(&d.status(c))),
        None => escape(&drawing.map_or_else(|| c.status(), |d| d.status(c))),
    };
    let bg = st.theme.background;
    if let Err(e) = st.window.render(&frame, bg) {
        web_sys::console::error_1(&e.to_string().into());
    }
    if let Some(el) = &st.chip {
        match chip {
            Some((text, Some((x, y)))) => {
                el.set_inner_text(&text);
                let style = el.style();
                let _ = style.set_property("display", "block");
                let _ = style.set_property("left", &format!("{}px", x + gap));
                let _ = style.set_property("top", &format!("{}px", y + gap));
            }
            _ => {
                let _ = el.style().set_property("display", "none");
            }
        }
    }
    if let Some(el) = &st.status {
        // Left alone while it says the same, so a phrase can be clicked.
        if status != st.shown_status {
            el.set_inner_html(&status);
            st.shown_status = status;
        }
    }
}
