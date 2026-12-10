//! The node editor window in a browser or webview (ADR 0038, G4).
//!
//! ```js
//! const g = await m.start_graph("canvas-id", "labels-id");
//! g.set_scene(sceneJson, true);      // a SceneReply's `scene`, or a scene
//! g.on_said(json => ...);            // {"say":"picked",...} / {"say":"toggle",...}
//! g.key("s");                         // toolbar buttons press keys
//! g.destroy();
//! ```
//!
//! Shapes go to the GPU; text goes into `labels-id`, a box laid over the
//! canvas, one absolutely placed span per label (reused frame to frame).

use std::cell::RefCell;
use std::rc::Rc;

use ses_graphview::controls::Controls;
use ses_graphview::draw::{Anchor, Cut, palette};
use ses_graphview::{GraphScene, SceneReply};
use ses_wgpu::GraphWindow;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, HtmlElement, KeyboardEvent, PointerEvent, WheelEvent};

struct State {
    controls: Controls,
    window: GraphWindow,
    canvas: HtmlCanvasElement,
    labels: Option<HtmlElement>,
    spans: Vec<HtmlElement>,
    on_said: Option<js_sys::Function>,
    queued: bool,
    alive: bool,
}

type Shared = Rc<RefCell<State>>;
type Listener = (
    web_sys::EventTarget,
    &'static str,
    Closure<dyn FnMut(web_sys::Event)>,
);

/// A running node editor window. Call `destroy` when its canvas goes away.
#[wasm_bindgen]
pub struct GraphView {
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

fn css_size(canvas: &HtmlCanvasElement) -> [f64; 2] {
    [
        canvas.client_width().max(1) as f64,
        canvas.client_height().max(1) as f64,
    ]
}

fn dpr() -> f64 {
    web_sys::window()
        .map(|w| w.device_pixel_ratio())
        .unwrap_or(1.0)
        .max(1.0)
}

/// Start the node editor on the canvas `canvas_id`; labels go into
/// `labels_id` (may be empty: no text).
#[wasm_bindgen]
pub async fn start_graph(canvas_id: String, labels_id: String) -> Result<GraphView, JsValue> {
    let canvas: HtmlCanvasElement =
        element(&canvas_id).ok_or_else(|| err(format!("no canvas #{canvas_id}")))?;
    let css = css_size(&canvas);
    let ratio = dpr();
    canvas.set_width((css[0] * ratio) as u32);
    canvas.set_height((css[1] * ratio) as u32);
    let instance = ses_wgpu::instance();
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        .map_err(|e| err(format!("WebGPU is not available here ({e})")))?;
    let (adapter, device, queue) = ses_wgpu::open(&instance, Some(&surface))
        .await
        .map_err(err)?;
    let window = GraphWindow::new(
        surface,
        &adapter,
        device,
        queue,
        (canvas.width(), canvas.height()),
    )
    .map_err(err)?;
    let state = Rc::new(RefCell::new(State {
        controls: Controls::new(css),
        window,
        canvas: canvas.clone(),
        labels: (!labels_id.is_empty())
            .then(|| element(&labels_id))
            .flatten(),
        spans: Vec::new(),
        on_said: None,
        queued: false,
        alive: true,
    }));
    let mut view = GraphView {
        state: state.clone(),
        listeners: Vec::new(),
        observer: None,
        _on_resize: None,
    };
    view.listen(&canvas)?;
    view.observe(&canvas)?;
    draw(&state);
    Ok(view)
}

fn pos(e: &web_sys::MouseEvent) -> [f64; 2] {
    [e.offset_x() as f64, e.offset_y() as f64]
}

fn typing(e: &KeyboardEvent) -> bool {
    e.target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .is_some_and(|el| {
            let tag = el.tag_name().to_ascii_lowercase();
            tag == "input" || tag == "textarea" || tag == "select"
        })
}

impl GraphView {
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
            if s.borrow_mut().controls.pointer_down(pos(&e), e.button()) {
                queue(&s);
            }
        })?;
        let s = self.state.clone();
        self.on(t, "pointermove", move |e| {
            let e: PointerEvent = e.unchecked_into();
            if s.borrow_mut().controls.pointer_move(pos(&e)) {
                queue(&s);
            }
        })?;
        let s = self.state.clone();
        self.on(t, "pointerup", move |e| {
            let e: PointerEvent = e.unchecked_into();
            let now = js_sys::Date::now();
            if s.borrow_mut().controls.pointer_up(pos(&e), now) {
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
            if s.borrow_mut().controls.wheel(pos(&e), e.delta_y() * scale) {
                queue(&s);
            }
        })?;
        self.on(t, "contextmenu", |e| e.prevent_default())?;
        let s = self.state.clone();
        self.on(t, "keydown", move |e| {
            let e: KeyboardEvent = e.unchecked_into();
            if e.ctrl_key() || e.meta_key() || e.alt_key() || typing(&e) {
                return;
            }
            if s.borrow_mut().controls.key(&e.key()) {
                e.prevent_default();
                queue(&s);
            }
        })?;
        Ok(())
    }

    fn observe(&mut self, canvas: &HtmlCanvasElement) -> Result<(), JsValue> {
        let s = self.state.clone();
        let cb = Closure::<dyn FnMut(js_sys::Array)>::new(move |_: js_sys::Array| {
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
impl GraphView {
    /// Draw a scene: a `SceneReply` from `/api/graph/projects/{id}/scene`
    /// or a bare scene. `fit` looks at all of it; otherwise the eye stays.
    pub fn set_scene(&self, json: &str, fit: bool) -> Result<(), JsValue> {
        let scene = match serde_json::from_str::<SceneReply>(json) {
            Ok(reply) => reply.scene,
            Err(_) => serde_json::from_str::<GraphScene>(json)
                .map_err(|e| err(format!("scene did not read: {e}")))?,
        };
        self.state.borrow_mut().controls.set_scene(scene, fit);
        queue(&self.state);
        Ok(())
    }

    /// `f(json)` hears each pick and each request to open or close a card.
    pub fn on_said(&self, f: js_sys::Function) {
        self.state.borrow_mut().on_said = Some(f);
    }

    /// Press a key from outside the canvas (toolbar buttons).
    pub fn key(&self, key: &str) -> bool {
        let used = self.state.borrow_mut().controls.key(key);
        if used {
            queue(&self.state);
        }
        used
    }

    /// "stacked" (tilt 0..1) or "flat" (plane index).
    pub fn set_cut(&self, cut: &str, value: f64) {
        let cut = if cut == "flat" {
            Cut::Flat {
                plane: value.max(0.0) as usize,
            }
        } else {
            Cut::Stacked { tilt: value }
        };
        self.state.borrow_mut().controls.set_cut(cut);
        queue(&self.state);
    }

    /// The cut now, as JSON (`{"cut":"flat","plane":1}` or
    /// `{"cut":"stacked","tilt":1.0}`), for saving a view.
    pub fn cut(&self) -> String {
        serde_json::to_string(&self.state.borrow().controls.eye.cut).unwrap_or_default()
    }

    /// The picked node ("" for none).
    pub fn picked(&self) -> String {
        self.state
            .borrow()
            .controls
            .picked
            .map(|n| n.to_string())
            .unwrap_or_default()
    }

    pub fn destroy(&mut self) {
        self.state.borrow_mut().alive = false;
        if let Some(ro) = self.observer.take() {
            ro.disconnect();
        }
        for (target, name, c) in self.listeners.drain(..) {
            let _ = target.remove_event_listener_with_callback(name, c.as_ref().unchecked_ref());
        }
        let st = self.state.borrow();
        for span in &st.spans {
            span.remove();
        }
    }
}

fn send_said(s: &Shared) {
    let (said, f) = {
        let mut st = s.borrow_mut();
        (st.controls.take_said(), st.on_said.clone())
    };
    let Some(f) = f else { return };
    for m in said {
        if let Ok(json) = serde_json::to_string(&m) {
            let _ = f.call1(&JsValue::NULL, &JsValue::from_str(&json));
        }
    }
}

fn resize(s: &Shared) {
    {
        let mut st = s.borrow_mut();
        let css = css_size(&st.canvas);
        let ratio = dpr();
        let px = ((css[0] * ratio) as u32, (css[1] * ratio) as u32);
        st.canvas.set_width(px.0);
        st.canvas.set_height(px.1);
        st.controls.resize(css);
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

fn rgba(c: [f32; 4]) -> String {
    format!(
        "rgba({},{},{},{:.3})",
        (c[0] * 255.0).round(),
        (c[1] * 255.0).round(),
        (c[2] * 255.0).round(),
        c[3]
    )
}

fn draw(s: &Shared) {
    let mut guard = s.borrow_mut();
    let st = &mut *guard;
    if !st.alive {
        return;
    }
    let drawing = st.controls.drawing().clone();
    st.window.renderer.set(&drawing);
    let eye = st.controls.eye;
    if let Err(e) = st.window.render(&eye, palette::BACKGROUND) {
        web_sys::console::error_1(&e.to_string().into());
    }
    let Some(host) = st.labels.clone() else {
        return;
    };
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    while st.spans.len() < drawing.labels.len() {
        let Ok(el) = doc.create_element("span") else {
            return;
        };
        let Ok(el) = el.dyn_into::<HtmlElement>() else {
            return;
        };
        let style = el.style();
        let _ = style.set_property("position", "absolute");
        let _ = style.set_property("white-space", "nowrap");
        let _ = style.set_property("overflow", "hidden");
        let _ = style.set_property("text-overflow", "ellipsis");
        let _ = style.set_property("pointer-events", "none");
        let _ = style.set_property("line-height", "1");
        let _ = host.append_child(&el);
        st.spans.push(el);
    }
    for (i, span) in st.spans.iter().enumerate() {
        let style = span.style();
        let Some(l) = drawing.labels.get(i) else {
            let _ = style.set_property("display", "none");
            continue;
        };
        span.set_inner_text(&l.text);
        let shift = match l.anchor {
            Anchor::Left => "0%",
            Anchor::Centre => "-50%",
            Anchor::Right => "-100%",
        };
        let _ = style.set_property("display", "block");
        let _ = style.set_property("left", &format!("{:.1}px", l.at[0]));
        let _ = style.set_property("top", &format!("{:.1}px", l.at[1]));
        let _ = style.set_property("transform", &format!("translate({shift}, -50%)"));
        let _ = style.set_property("font-size", &format!("{:.1}px", l.size));
        let _ = style.set_property("font-weight", if l.bold { "600" } else { "400" });
        let _ = style.set_property("color", &rgba(l.color));
        let max = if l.max_w > 0.0 {
            format!("{:.0}px", l.max_w)
        } else {
            "none".into()
        };
        let _ = style.set_property("max-width", &max);
    }
}
