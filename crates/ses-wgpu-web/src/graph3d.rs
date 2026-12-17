//! The 3D graph editor's window in a browser or webview (ADR 0113).
//!
//! ```js
//! const g = await m.start_graph3d("canvas-id", "labels-id");
//! g.set_model(modelJson, true);   // POST /api/graph/projects/{id}/model
//! g.on_said(json => ...);         // where you stand, its steps, the trail
//! g.go(3); g.step(0); g.key("u"); // the side panel drives it too
//! g.find("fb");                   // JSON list of matches
//! g.destroy();
//! ```
//!
//! The maths is `ses_view::graph3d::Editor`; drawing is
//! `ses_wgpu::graph3d::pack` into the drafting renderer's graph pass. This
//! file only wires the DOM to them and runs frames while the camera flies.

use std::cell::RefCell;
use std::rc::Rc;

use ses_graph3d::GraphModel;
use ses_units::{Length, System};
use ses_view::graph3d::{Ask, Editor, Light};
use ses_view::{Button, Grid, LVec3, Mods, WorkPlane};
use ses_wgpu::{FrameGpu, FrameInputs, Theme, Window};
use serde_json::json;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, HtmlElement, KeyboardEvent, PointerEvent, WheelEvent};

struct State {
    editor: Editor,
    window: Window,
    grid: Grid,
    canvas: HtmlCanvasElement,
    labels: Option<HtmlElement>,
    spans: Vec<HtmlElement>,
    on_said: Option<js_sys::Function>,
    on_ask: Option<js_sys::Function>,
    theme: Theme,
    dpr: f64,
    last: Option<f64>,
    queued: bool,
    alive: bool,
}

type Shared = Rc<RefCell<State>>;
type Listener = (
    web_sys::EventTarget,
    &'static str,
    Closure<dyn FnMut(web_sys::Event)>,
);

/// A running 3D graph editor. Call `destroy` when its canvas goes away.
#[wasm_bindgen]
pub struct Graph3dView {
    state: Shared,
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

fn css_size(c: &HtmlCanvasElement) -> (f64, f64) {
    (c.client_width().max(1) as f64, c.client_height().max(1) as f64)
}

fn dpr() -> f64 {
    web_sys::window()
        .map(|w| w.device_pixel_ratio())
        .unwrap_or(1.0)
        .max(1.0)
}

/// Start the 3D graph editor on `canvas_id`; names go into `labels_id` (a
/// box laid over the canvas; may be empty).
#[wasm_bindgen]
pub async fn start_graph3d(canvas_id: String, labels_id: String) -> Result<Graph3dView, JsValue> {
    let canvas: HtmlCanvasElement =
        element(&canvas_id).ok_or_else(|| err(format!("no canvas #{canvas_id}")))?;
    let css = css_size(&canvas);
    let ratio = dpr();
    canvas.set_width((css.0 * ratio) as u32);
    canvas.set_height((css.1 * ratio) as u32);
    let instance = ses_wgpu::instance();
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        .map_err(|e| err(format!("WebGPU is not available here ({e})")))?;
    let (adapter, device, gpu_queue) = ses_wgpu::open(&instance, Some(&surface))
        .await
        .map_err(err)?;
    let mut window = Window::new(surface, &adapter, device, gpu_queue, (canvas.width(), canvas.height()))
        .map_err(err)?;
    window.renderer.grid_on = false;
    let grid = Grid::new(
        WorkPlane::new(LVec3::ZERO, glam::DVec3::X, glam::DVec3::Y, None),
        System::Imperial,
    );
    let state = Rc::new(RefCell::new(State {
        editor: Editor::new(css),
        window,
        grid,
        canvas: canvas.clone(),
        labels: (!labels_id.is_empty()).then(|| element(&labels_id)).flatten(),
        spans: Vec::new(),
        on_said: None,
        on_ask: None,
        theme: Theme::DARK,
        dpr: ratio,
        last: None,
        queued: false,
        alive: true,
    }));
    let mut view = Graph3dView {
        state: state.clone(),
        listeners: Vec::new(),
        observer: None,
        _on_resize: None,
    };
    view.listen(&canvas)?;
    view.observe(&canvas)?;
    queue(&state);
    Ok(view)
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

fn button(b: i16) -> Button {
    match b {
        1 => Button::Middle,
        2 => Button::Right,
        _ => Button::Left,
    }
}

fn typing(e: &KeyboardEvent) -> bool {
    e.target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .is_some_and(|el| {
            let tag = el.tag_name().to_ascii_lowercase();
            tag == "input" || tag == "textarea" || tag == "select"
        })
}

impl Graph3dView {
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
            e.prevent_default();
            {
                let st = s.borrow();
                let _ = st.canvas.set_pointer_capture(e.pointer_id());
                let _ = st.canvas.focus();
            }
            s.borrow_mut().editor.pointer_down(pos(&e), button(e.button()), mods(&e));
        })?;
        let s = self.state.clone();
        self.on(t, "pointermove", move |e| {
            let e: PointerEvent = e.unchecked_into();
            if s.borrow_mut().editor.pointer_move(pos(&e)) {
                queue(&s);
            }
        })?;
        let s = self.state.clone();
        self.on(t, "pointerup", move |e| {
            let e: PointerEvent = e.unchecked_into();
            if s.borrow_mut().editor.pointer_up(pos(&e)) {
                queue(&s);
            }
            send_said(&s);
        })?;
        let s = self.state.clone();
        self.on(t, "wheel", move |e| {
            let e: WheelEvent = e.unchecked_into();
            e.prevent_default();
            let scale = match e.delta_mode() {
                1 => 33.0,
                2 => 800.0,
                _ => 1.0,
            };
            if s.borrow_mut().editor.wheel(pos(&e), e.delta_y() * scale) {
                queue(&s);
            }
        })?;
        self.on(t, "contextmenu", |e| e.prevent_default())?;
        let s = self.state.clone();
        self.on(t, "keydown", move |e| {
            let e: KeyboardEvent = e.unchecked_into();
            if typing(&e) || e.alt_key() {
                return;
            }
            let ctrl = e.ctrl_key() || e.meta_key();
            let k = e.key().to_lowercase();
            let key = match (ctrl, k.as_str()) {
                (true, "z") if e.shift_key() => "redo".to_string(),
                (true, "z") => "undo".to_string(),
                (true, "y") => "redo".to_string(),
                (true, _) => return,
                _ if e.shift_key() && e.key() == "Backspace" => "ArrowRight".to_string(),
                _ => e.key(),
            };
            if s.borrow_mut().editor.key(&key) {
                e.prevent_default();
                queue(&s);
            }
            send_said(&s);
        })?;
        Ok(())
    }

    fn observe(&mut self, canvas: &HtmlCanvasElement) -> Result<(), JsValue> {
        let s = self.state.clone();
        let cb = Closure::<dyn FnMut(js_sys::Array)>::new(move |_: js_sys::Array| resize(&s));
        let ro = web_sys::ResizeObserver::new(cb.as_ref().unchecked_ref())?;
        ro.observe(canvas);
        self.observer = Some(ro);
        self._on_resize = Some(cb);
        Ok(())
    }

    fn after(&self) {
        queue(&self.state);
        send_said(&self.state);
    }

}

#[wasm_bindgen]
impl Graph3dView {
    /// A model from `/api/graph/projects/{id}/model`. `fit` looks at all
    /// of it; otherwise the camera, where you stand and the trail stay.
    pub fn set_model(&self, json: &str, fit: bool) -> Result<(), JsValue> {
        let m: GraphModel = serde_json::from_str(json).map_err(|e| err(format!("model did not read: {e}")))?;
        self.state.borrow_mut().editor.set_model(m, fit);
        self.after();
        Ok(())
    }

    /// `f(json)` hears where you stand, its steps, the trail and the
    /// light, whenever they change.
    pub fn on_said(&self, f: js_sys::Function) {
        self.state.borrow_mut().on_said = Some(f);
        send_said_now(&self.state);
    }

    /// `f(json)` hears what the editor asks for: `{"link":{from,to}}`,
    /// `{"unlink":{edge,kind,word,ends}}`, `{"undo":true}`, `{"redo":true}`.
    /// The host asks the owning suite; the next model shows the result.
    pub fn on_ask(&self, f: js_sys::Function) {
        self.state.borrow_mut().on_ask = Some(f);
    }

    /// Ask for model link `link` to be taken away.
    pub fn unlink(&self, link: u32) {
        self.state.borrow_mut().editor.unlink(link);
        self.after();
    }

    /// Stand on node `i` (a model index).
    pub fn go(&self, i: u32) {
        self.state.borrow_mut().editor.go(i);
        self.after();
    }

    /// Stand on the node with this key. False when there is none.
    pub fn go_key(&self, key: &str) -> bool {
        let i = self.state.borrow().editor.model.index(key);
        if let Some(i) = i {
            self.go(i);
        }
        i.is_some()
    }

    /// Step along the `n`th listed link.
    pub fn step(&self, n: usize) -> bool {
        let done = self.state.borrow_mut().editor.step(n);
        self.after();
        done
    }

    /// Press a key from outside the canvas (toolbar buttons).
    pub fn key(&self, key: &str) -> bool {
        let used = self.state.borrow_mut().editor.key(key);
        self.after();
        used
    }

    /// Matches for `q`, best first: `[{"i":..,"title":..,"subtitle":..}]`.
    pub fn find(&self, q: &str) -> String {
        let st = self.state.borrow();
        let m = &st.editor.model;
        let list: Vec<_> = st
            .editor
            .find(q)
            .into_iter()
            .take(20)
            .map(|i| {
                let n = &m.nodes[i as usize];
                json!({"i": i, "title": n.title, "subtitle": n.subtitle})
            })
            .collect();
        serde_json::Value::Array(list).to_string()
    }

    /// Where dragged nodes sit, as JSON `{key: [x, y, z]}` (mm), to keep
    /// in a saved view.
    pub fn pins(&self) -> String {
        serde_json::to_string(self.state.borrow().editor.pins()).unwrap_or_default()
    }

    pub fn set_pins(&self, json: &str) {
        if let Ok(p) = serde_json::from_str(json) {
            self.state.borrow_mut().editor.set_pins(p);
            queue(&self.state);
        }
    }

    /// The look a saved view keeps: `{pins, folded, eye, target}` (mm).
    pub fn look(&self) -> String {
        let st = self.state.borrow();
        let e = &st.editor;
        let (eye, target) = e.eye_target();
        json!({ "pins": e.pins(), "folded": e.folded(), "eye": eye, "target": target }).to_string()
    }

    /// Put back a look from `look()`; the camera flies there.
    pub fn set_look(&self, json: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return };
        let pins = serde_json::from_value(v["pins"].clone()).unwrap_or_default();
        let folded = serde_json::from_value(v["folded"].clone()).unwrap_or_default();
        let three = |k: &str| serde_json::from_value::<[f64; 3]>(v[k].clone()).ok();
        let (Some(eye), Some(target)) = (three("eye"), three("target")) else { return };
        self.state.borrow_mut().editor.set_look(pins, folded, eye, target);
        queue(&self.state);
    }

    /// The flat cut for paper: what is shown now, seen from above, as SVG.
    pub fn flat_svg(&self, title: &str) -> String {
        let st = self.state.borrow();
        ses_graph3d::print::flat_svg(&st.editor.model, &st.editor.layout, title)
    }

    pub fn destroy(&mut self) {
        self.state.borrow_mut().alive = false;
        if let Some(ro) = self.observer.take() {
            ro.disconnect();
        }
        for (target, name, c) in self.listeners.drain(..) {
            let _ = target.remove_event_listener_with_callback(name, c.as_ref().unchecked_ref());
        }
        for span in &self.state.borrow().spans {
            span.remove();
        }
    }
}

/// What the side panel shows.
fn said(e: &Editor) -> String {
    let m = &e.model;
    let card = |i: u32| {
        let n = &m.nodes[i as usize];
        json!({
            "i": i,
            "key": n.key,
            "title": n.title,
            "subtitle": n.subtitle,
            "suite": n.suite,
            "badge": n.badge.as_ref().map(|b| json!({"text": b.text, "tone": b.tone})),
            "facts": n.facts,
            "open": n.open,
            "within": n.parent.map(|p| m.nodes[p as usize].title.clone()),
        })
    };
    let steps: Vec<_> = e
        .steps()
        .iter()
        .enumerate()
        .map(|(k, s)| {
            json!({
                "n": k,
                "to": s.to,
                "title": m.nodes[s.to as usize].title,
                "word": s.word,
                "link": s.link,
                "out": s.out,
                "hub": s.hub,
            })
        })
        .collect();
    let trail: Vec<_> = e
        .trail
        .stops
        .iter()
        .map(|&i| json!({"i": i, "title": m.nodes[i as usize].title}))
        .collect();
    let light = match e.light {
        Light::Near => "near",
        Light::Up => "up",
        Light::Down => "down",
        Light::Path => "path",
    };
    json!({
        "here": e.here.map(card),
        "second": e.second.map(card),
        "steps": steps,
        "trail": trail,
        "at": e.trail.at,
        "light": light,
        "path": e.path.as_ref().map(|p| p.0.len()),
        "nodes": m.nodes.len(),
        "links": m.links.len(),
        "pinned": !e.pins().is_empty(),
        "link_tool": e.link_tool,
        "link_from": e.link_from.map(|i| m.nodes[i as usize].title.clone()),
    })
    .to_string()
}

fn send_said(s: &Shared) {
    send_asks(s);
    if !s.borrow_mut().editor.take_said() {
        return;
    }
    send_said_now(s);
}

/// Hand what the editor asks for to the host, which asks the suites.
fn send_asks(s: &Shared) {
    let (asks, f, links) = {
        let mut st = s.borrow_mut();
        let asks = st.editor.take_asks();
        let links: Vec<_> = asks
            .iter()
            .map(|a| match a {
                Ask::Link { from, to } => json!({"link": {"from": from, "to": to}}),
                Ask::Unlink { link } => {
                    let k = &st.editor.model.links[*link as usize];
                    json!({"unlink": {
                        "edge": k.key,
                        "kind": k.kind,
                        "word": k.word,
                        "ends": k.ends.iter().map(|e| e.key.clone()).collect::<Vec<_>>(),
                    }})
                }
                Ask::Undo => json!({"undo": true}),
                Ask::Redo => json!({"redo": true}),
            })
            .collect();
        (asks, st.on_ask.clone(), links)
    };
    if asks.is_empty() {
        return;
    }
    let Some(f) = f else { return };
    for j in links {
        let _ = f.call1(&JsValue::NULL, &JsValue::from_str(&j.to_string()));
    }
}

fn send_said_now(s: &Shared) {
    let (json, f) = {
        let st = s.borrow();
        (said(&st.editor), st.on_said.clone())
    };
    if let Some(f) = f {
        let _ = f.call1(&JsValue::NULL, &JsValue::from_str(&json));
    }
}

fn resize(s: &Shared) {
    {
        let mut st = s.borrow_mut();
        let css = css_size(&st.canvas);
        let ratio = dpr();
        let px = ((css.0 * ratio) as u32, (css.1 * ratio) as u32);
        st.dpr = ratio;
        st.canvas.set_width(px.0);
        st.canvas.set_height(px.1);
        st.editor.resize(css);
        st.window.resize(px);
    }
    draw(s);
}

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
        s2.borrow_mut().queued = false;
        draw(&s2);
    });
    if let Some(w) = web_sys::window() {
        let _ = w.request_animation_frame(cb.unchecked_ref());
    }
}

fn escape(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn draw(s: &Shared) {
    let flying = {
        let mut guard = s.borrow_mut();
        let st = &mut *guard;
        if !st.alive {
            return;
        }
        let now = js_sys::Date::now();
        let dt = st.last.map_or(1.0 / 60.0, |t| ((now - t) / 1000.0).clamp(0.001, 0.1));
        let moving = st.editor.tick(dt);
        st.last = moving.then_some(now);
        st.editor.refresh();
        let (nodes, links) = ses_wgpu::graph3d::pack(&st.editor);
        st.window.renderer.set_graph(&nodes, &links);
        st.window.renderer.set_instances(&[]);
        st.window.renderer.set_hulls(&[]);
        st.window.renderer.set_lines(&[]);
        let frame = FrameGpu::new(&FrameInputs {
            camera: &st.editor.camera,
            grid: &st.grid,
            pivot: LVec3::ZERO,
            cursor: None,
            loupe: None,
            dpr: st.dpr,
            reach: Some(Length::feet(10)),
            theme: st.theme,
        });
        if let Err(e) = st.window.render(&frame, st.theme.background) {
            web_sys::console::error_1(&e.to_string().into());
        }
        if let Some(host) = st.labels.clone() {
            let tags = st.editor.tags(60);
            let html: String = tags
                .iter()
                .map(|t| {
                    let class = match (t.here, t.lit, t.bundle) {
                        (true, ..) => "g3-here",
                        (_, true, true) => "g3-count g3-lit",
                        (_, _, true) => "g3-count",
                        (_, true, _) => "g3-lit",
                        _ => "g3-name",
                    };
                    format!(
                        r#"<span class="{class}" style="left:{:.0}px;top:{:.0}px">{}</span>"#,
                        t.at.0,
                        t.at.1 - 18.0,
                        escape(&t.text)
                    )
                })
                .collect();
            host.set_inner_html(&html);
        }
        moving
    };
    if flying {
        queue(s);
    } else {
        // A flight that just ended: tell the panel nothing new, but keep
        // the clock fresh for the next one.
        s.borrow_mut().last = None;
    }
}
