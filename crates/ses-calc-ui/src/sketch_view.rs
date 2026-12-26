//! Shows a method's `Sketch` in a pod. `ses-figure` lays it out for the
//! width the pod has and this paints the result, so text is always a size
//! that reads. The scale holds still while an input is edited.
//!
//! Point at the picture to read it: what an item is, or V, M and deflection
//! along a beam. An item that shows an input lights up with its field, and a
//! click goes to the field. "Open" gives the picture the whole window, where
//! the wheel zooms and a drag moves it.

use std::cell::Cell;
use std::rc::Rc;

use dioxus::html::geometry::WheelDelta;
use dioxus::prelude::*;
use ses_calc::fbd::num;
use ses_calc::sketch::{Probe, Sketch};
use ses_figure::{Drawing, Page, Shape, baseline, layout, same_input, strokes_path, style};

/// White like the printed page in either theme: the drawing's own colors are
/// chosen for it.
const CSS: &str = r#"
.sk { position: relative; border: 1px solid var(--line, #ddd); border-radius: 6px; padding: 4px; background: #fff; color: #1b1f24; color-scheme: light; min-width: 0; }
.sk-fit { position: relative; width: 100%; overflow: hidden; }
.sk-sheet { position: relative; margin: 0 auto; }
.sk svg { display: block; font-family: "Segoe UI", Arial, sans-serif; }
.sk-touch { position: absolute; inset: 0; }
.sk-touch.pick { cursor: pointer; }
.sk-touch.read { cursor: crosshair; }
.sk-say { min-height: 17px; font-size: 11.5px; line-height: 17px; color: #444; text-align: center; font-variant-numeric: tabular-nums; }
.sk-open { position: absolute; right: 0; bottom: 0; z-index: 1; border: 1px solid #ccc; background: #fff; color: #444; border-radius: 4px; font-size: 11px; line-height: 1; padding: 2px 6px; cursor: pointer; opacity: .75; }
.sk:hover .sk-open, .sk-open:focus-visible { opacity: 1; }
.sk .warn, .sk-large .warn { margin: 2px 0 0; font-size: 11.5px; color: #555; text-align: center; }
.sk-over { position: fixed; inset: 0; z-index: 900; background: rgba(20,24,30,.55); padding: 24px; display: flex; }
.sk-large { flex: 1; min-width: 0; display: flex; flex-direction: column; background: #fff; color: #1b1f24; color-scheme: light; border-radius: 8px; padding: 10px; outline: none; }
.sk-bar { display: flex; gap: 6px; align-items: center; font-size: 12px; color: #444; }
.sk-bar .grow { flex: 1; }
.sk-bar button { border: 1px solid #ccc; background: #fff; color: #1b1f24; border-radius: 4px; padding: 4px 9px; cursor: pointer; }
.sk-room { position: relative; flex: 1; min-height: 0; overflow: hidden; cursor: grab; }
.sk-room .sk-sheet { position: absolute; margin: 0; }
"#;

/// The accent for the item whose field is in hand.
const HOT: &str = "#d9480f";

/// Width a picture is laid out for until the pod says how wide it is.
const FIRST_WIDTH: f64 = 520.0;

#[component]
pub fn SketchView(
    sketch: Sketch,
    /// The input path being hovered or focused in the form.
    #[props(default)]
    highlight: Option<String>,
    /// An item that shows an input was clicked. Leave it off for a picture
    /// that only shows results.
    #[props(default)]
    on_pick: Option<EventHandler<String>>,
    /// The pointer came onto an item that shows an input, or left it.
    #[props(default)]
    on_point: Option<EventHandler<Option<String>>>,
) -> Element {
    let mut width = use_signal(|| FIRST_WIDTH);
    let mut large = use_signal(|| false);
    // The last scale, and the width it was for: a plain cell, because
    // keeping it must not draw the picture again.
    let held = use_hook(|| Rc::new(Cell::new((0.0_f64, 0.0_f64))));

    let w = width();
    let (for_width, scale) = held.get();
    let page = Page { hold: (for_width == w).then_some(scale), ..Page::screen(w) };
    let Some(d) = layout(&sketch, &page) else {
        // Nothing to draw, but the reason is worth saying.
        return rsx! {
            style { {CSS} }
            if !sketch.warnings.is_empty() {
                div { class: "sk", {notes(&sketch)} }
            }
        };
    };
    held.set((w, d.scale));

    rsx! {
        style { {CSS} }
        div { class: "sk",
            div {
                class: "sk-fit",
                onresize: move |e| {
                    if let Ok(size) = e.get_content_box_size() {
                        // Whole steps, so a scrollbar coming and going does not flicker.
                        let next = (size.width / 4.0).floor() * 4.0;
                        if next > 40.0 && (next - *width.peek()).abs() >= 4.0 {
                            width.set(next);
                        }
                    }
                },
                Sheet { drawing: d, probe: sketch.probe.clone(), highlight: highlight.clone(), on_pick, on_point }
                button {
                    class: "sk-open",
                    r#type: "button",
                    title: "Open this picture in the whole window",
                    onclick: move |_| large.set(true),
                    "Open"
                }
            }
            {notes(&sketch)}
        }
        if large() {
            Large { sketch, highlight, on_pick, on_point, on_close: move |_| large.set(false) }
        }
    }
}

fn notes(sketch: &Sketch) -> Element {
    rsx! {
        for w in sketch.warnings.iter() {
            p { class: "warn", "{w}" }
        }
    }
}

/// What the picture says at `p`: the reading along a beam, or the item there.
fn say(d: &Drawing, probe: Option<&Probe>, p: [f64; 2]) -> Option<String> {
    let item = d.hit(p).and_then(|m| m.tip.clone());
    let read = probe.and_then(|r| {
        let m = d.model(p);
        let x = if r.up { m[1] } else { m[0] };
        let (first, last) = (*r.at.first()?, *r.at.last()?);
        let spare = 8.0 / d.scale;
        if x < first - spare || x > last + spare {
            return None;
        }
        let (dist, vals) = r.read(x)?;
        let mut s = format!("{} = {} {}", r.name, num(dist), r.unit);
        for (name, v, unit) in vals {
            s.push_str(&format!("  ·  {name} = {} {unit}", num(v)));
        }
        Some(s)
    });
    item.or(read)
}

/// The painted drawing with the pointer's layer over it.
#[component]
fn Sheet(
    drawing: Drawing,
    probe: Option<Probe>,
    highlight: Option<String>,
    on_pick: Option<EventHandler<String>>,
    on_point: Option<EventHandler<Option<String>>>,
    /// The reading goes under the picture; the large window has its own line.
    #[props(default)]
    on_say: Option<EventHandler<Option<String>>>,
) -> Element {
    let mut at = use_signal(|| None::<[f64; 2]>);
    let mut on = use_signal(|| None::<String>);
    let d = Rc::new(drawing);
    let here = at();
    let under = here.and_then(|p| d.hit(p)).and_then(|m| m.input.clone());
    let said = here.and_then(|p| say(&d, probe.as_ref(), p));
    let lit = |input: &Option<String>| {
        input.as_deref().is_some_and(|i| under.as_deref().is_some_and(|u| u == i) || highlight.as_deref().is_some_and(|h| same_input(h, i)))
    };
    let class = if under.is_some() && on_pick.is_some() {
        "sk-touch pick"
    } else if probe.is_some() {
        "sk-touch read"
    } else {
        "sk-touch"
    };
    // The line that follows the pointer along the readings.
    let cursor = here.zip(probe.as_ref()).and_then(|(p, r)| {
        let k = if r.up { 1 } else { 0 };
        let ends = [d.place([*r.at.first()?; 2])[k], d.place([*r.at.last()?; 2])[k]];
        let v = p[k].clamp(ends[0].min(ends[1]), ends[0].max(ends[1]));
        Some(if r.up { ([0.0, v], [d.width, v]) } else { ([v, 0.0], [v, d.height]) })
    });
    let has_say = probe.is_some() || d.marks.iter().any(|m| m.tip.is_some());
    let (move_d, click_d) = (d.clone(), d.clone());

    rsx! {
        div { class: "sk-sheet", style: "width:{d.width:.1}px;height:{d.height:.1}px",
            svg {
                xmlns: "http://www.w3.org/2000/svg",
                role: "img",
                width: "{d.width:.1}",
                height: "{d.height:.1}",
                view_box: "0 0 {d.width:.1} {d.height:.1}",
                for (k , m) in d.marks.iter().enumerate() {
                    {mark(k, m, lit(&m.input))}
                }
                if let Some((a, b)) = cursor {
                    line { x1: "{a[0]:.1}", y1: "{a[1]:.1}", x2: "{b[0]:.1}", y2: "{b[1]:.1}", stroke: HOT, stroke_width: "1" }
                }
            }
            div {
                class,
                onmousemove: move |e| {
                    let p = e.element_coordinates();
                    let p = [p.x, p.y];
                    at.set(Some(p));
                    let next = move_d.hit(p).and_then(|m| m.input.clone());
                    if next != *on.peek() {
                        on.set(next.clone());
                        if let Some(f) = on_point {
                            f.call(next);
                        }
                    }
                    if let Some(f) = on_say {
                        f.call(say(&move_d, probe.as_ref(), p));
                    }
                },
                onmouseleave: move |_| {
                    at.set(None);
                    if on.peek().is_some() {
                        on.set(None);
                        if let Some(f) = on_point {
                            f.call(None);
                        }
                    }
                    if let Some(f) = on_say {
                        f.call(None);
                    }
                },
                onclick: move |e| {
                    let p = e.element_coordinates();
                    if let (Some(path), Some(f)) = (click_d.hit([p.x, p.y]).and_then(|m| m.input.clone()), on_pick) {
                        f.call(path);
                    }
                },
            }
        }
        // Always the same height, so reading the picture never moves the page.
        if has_say && on_say.is_none() {
            div { class: "sk-say", {said.unwrap_or_default()} }
        }
    }
}

fn mark(k: usize, m: &ses_figure::Mark, hot: bool) -> Element {
    let stroke = if hot && m.stroke.is_some() { HOT } else { m.stroke.unwrap_or("none") };
    let fill = m.fill.unwrap_or("none");
    let width = if hot { m.width + 0.8 } else { m.width };
    let dash = m.dash.map(|[a, b]| format!("{a} {b}")).unwrap_or_else(|| "none".into());
    match &m.shape {
        Shape::Polygon(p) => {
            let points: Vec<String> = p.iter().map(|p| format!("{:.1},{:.1}", p[0], p[1])).collect();
            rsx! { polygon { key: "{k}", points: points.join(" "), fill, stroke, stroke_width: "{width:.1}", stroke_dasharray: dash, opacity: "{m.opacity}" } }
        }
        Shape::Line(a, b) => rsx! {
            line { key: "{k}", x1: "{a[0]:.1}", y1: "{a[1]:.1}", x2: "{b[0]:.1}", y2: "{b[1]:.1}", stroke, stroke_width: "{width:.1}", stroke_linecap: "round", stroke_dasharray: dash, opacity: "{m.opacity}" }
        },
        Shape::Strokes(all) => rsx! {
            path { key: "{k}", d: strokes_path(all), fill: "none", stroke, stroke_width: "{m.width:.1}", stroke_linecap: "round" }
        },
        Shape::Text(t) => {
            let turn = if t.angle != 0.0 { format!("rotate({:.1} {:.1} {:.1})", t.angle, t.at[0], t.at[1]) } else { String::new() };
            let fill = if hot { HOT } else { fill };
            let n = t.lines.len();
            rsx! {
                text {
                    key: "{k}",
                    font_size: "{t.size}",
                    font_weight: if hot { "700" } else { "400" },
                    text_anchor: "middle",
                    fill,
                    stroke: style::HALO,
                    stroke_width: "3",
                    stroke_linejoin: "round",
                    paint_order: "stroke",
                    transform: turn,
                    for (j , line) in t.lines.iter().enumerate() {
                        tspan { key: "{j}", x: "{t.at[0]:.1}", y: "{baseline(t.at[1], t.size, n, j):.1}", "{line}" }
                    }
                }
            }
        }
    }
}

/// The picture in the whole window. Zooming lays it out again larger, so the
/// words stay the same size and more of them find room beside their items.
#[component]
fn Large(
    sketch: Sketch,
    highlight: Option<String>,
    on_pick: Option<EventHandler<String>>,
    on_point: Option<EventHandler<Option<String>>>,
    on_close: EventHandler<()>,
) -> Element {
    let mut room = use_signal(|| [1000.0_f64, 640.0_f64]);
    let mut zoom = use_signal(|| 1.0_f64);
    // Where the middle of the view is in the picture, as shares of it.
    let mut mid = use_signal(|| [0.5_f64, 0.5_f64]);
    let mut drag = use_signal(|| None::<[f64; 2]>);
    let mut said = use_signal(|| None::<String>);

    let [w, h] = room();
    let z = zoom();
    let page = Page { width: w * z, height: h * z, hold: None, to_scale: false };
    let Some(d) = layout(&sketch, &page) else { return rsx! {} };
    let (dw, dh) = (d.width, d.height);
    // A picture smaller than the room sits in its middle.
    let place = |k: usize, size: f64, have: f64| if size <= have { (have - size) / 2.0 } else { (have / 2.0 - mid()[k] * size).clamp(have - size, 0.0) };
    let (left, top) = (place(0, dw, w), place(1, dh, h));
    let mut by = move |f: f64| zoom.set((zoom() * f).clamp(1.0, 8.0));

    rsx! {
        div { class: "sk-over", onclick: move |_| on_close.call(()),
            div {
                class: "sk-large",
                role: "dialog",
                aria_label: "Picture",
                tabindex: "-1",
                onmounted: move |e| async move {
                    let _ = e.data().set_focus(true).await;
                },
                onkeydown: move |e| match e.key() {
                    Key::Escape => on_close.call(()),
                    Key::Character(c) if c == "+" || c == "=" => by(1.25),
                    Key::Character(c) if c == "-" => by(0.8),
                    _ => {}
                },
                onclick: move |e| e.stop_propagation(),
                div { class: "sk-bar",
                    span { class: "grow", {said().unwrap_or_else(|| "Wheel to zoom, drag to move, Esc to close.".into())} }
                    button { r#type: "button", title: "Smaller", onclick: move |_| by(0.8), "−" }
                    span { "{(z * 100.0).round()}%" }
                    button { r#type: "button", title: "Larger", onclick: move |_| by(1.25), "+" }
                    button {
                        r#type: "button",
                        onclick: move |_| {
                            zoom.set(1.0);
                            mid.set([0.5, 0.5]);
                        },
                        "Fit"
                    }
                    button { r#type: "button", onclick: move |_| on_close.call(()), "Close" }
                }
                div {
                    class: "sk-room",
                    onresize: move |e| {
                        if let Ok(s) = e.get_content_box_size() {
                            let next = [s.width.floor(), s.height.floor()];
                            if next[0] > 80.0 && next[1] > 80.0 && next != *room.peek() {
                                room.set(next);
                            }
                        }
                    },
                    onwheel: move |e| {
                        e.prevent_default();
                        let dy = match e.delta() {
                            WheelDelta::Pixels(v) => v.y,
                            WheelDelta::Lines(v) => v.y * 30.0,
                            WheelDelta::Pages(v) => v.y * 300.0,
                        };
                        by((-dy * 0.0015).exp().clamp(0.7, 1.4));
                    },
                    onmousedown: move |e| {
                        let p = e.client_coordinates();
                        drag.set(Some([p.x, p.y]));
                    },
                    onmouseup: move |_| drag.set(None),
                    onmouseleave: move |_| drag.set(None),
                    onmousemove: move |e| {
                        if let Some(from) = drag() {
                            let p = e.client_coordinates();
                            let m = *mid.peek();
                            // Stop at the edges, so a drag back moves at once.
                            let go = |k: usize, by: f64, size: f64, have: f64| {
                                let half = (have / 2.0 / size).min(0.5);
                                (m[k] - by / size).clamp(half, 1.0 - half)
                            };
                            mid.set([go(0, p.x - from[0], dw, w), go(1, p.y - from[1], dh, h)]);
                            drag.set(Some([p.x, p.y]));
                        }
                    },
                    div { style: "position:absolute;left:{left:.1}px;top:{top:.1}px",
                        Sheet {
                            drawing: d,
                            probe: sketch.probe.clone(),
                            highlight,
                            on_pick: on_pick.map(|f| EventHandler::new(move |p: String| {
                                on_close.call(());
                                f.call(p);
                            })),
                            on_point,
                            on_say: move |s| said.set(s),
                        }
                    }
                }
                {notes(&sketch)}
            }
        }
    }
}
