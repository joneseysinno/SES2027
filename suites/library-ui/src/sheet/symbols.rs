//! Picking a symbol, and its values once it is on the sheet (ADR 0206).

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_ui::{Button, NumberEntry, TextEntry};
use suite_library::markup::{MarkEdit, ScaleView, Shape, scale_at};
use suite_library::symbol::{self, FLIP, Placed, Second, Sketch, Value};

use super::{TYPED, Tool};

/// The symbols to draw with. Each remembers what was last typed into it.
#[component]
pub(super) fn Palette(tool: Signal<Tool>, refused: Option<String>, on_pick: EventHandler<()>) -> Element {
    rsx! {
        h4 { "Symbols" }
        div { class: "sh-box sh-symbols",
            for s in symbol::all() {
                Button { key: "{s.id}", small: true, primary: tool() == Tool::Symbol(&s.id),
                    onclick: move |_| { on_pick.call(()); tool.set(Tool::Symbol(&s.id)); }, "{s.name}" }
            }
        }
        if let Tool::Symbol(id) = tool() {
            if let Some(why) = refused {
                p { class: "bad-text sh-hint", "{why}" }
            } else {
                p { class: "muted sh-hint", {how(id)} }
            }
        }
    }
}

fn how(id: &str) -> &'static str {
    match symbol::all().find(|s| s.id == id).map(|s| &s.second) {
        Some(Second::Points) => "Drag from what it is about to where the words go. Or click to place it with no arrow.",
        Some(Second::Stretches(_)) => "Drag from the high end to where it runs out. Or click to place it.",
        _ => "Click to place it. Or drag the way it should run.",
    }
}

/// A symbol to place from a drag or a click, or why it cannot go there.
pub(super) fn place(from: &Placed, mut points: Vec<[f64; 2]>, views: &[ScaleView]) -> Result<(Placed, Vec<[f64; 2]>), String> {
    let symbol = from.symbol().ok_or("There is no such symbol")?;
    let mut placed = from.clone();
    if let ([a, b], Second::Points) = (points.as_slice(), &symbol.second) {
        points = vec![*b, *a];
    }
    let at = *points.first().ok_or("Nowhere to place it")?;
    let sketch = placed.sketch(scale_at(views, at)).map_err(|why| {
        if symbol.is_real_size() && scale_at(views, at).is_none() {
            format!("{} is drawn at real size, so this part of the sheet needs a scale first. Set one on the right.", symbol.name)
        } else {
            why
        }
    })?;
    if let (Some(tip), [a, b]) = (sketch.tip, points.as_slice())
        && let Some((key, value)) = placed.stretched((b[0] - a[0]).hypot(b[1] - a[1]) / tip)
    {
        placed.values.insert(key, value);
    }
    Ok((placed, points))
}

/// A symbol's points as shown: its handle where it reaches at this scale.
pub(super) fn shown(shape: &Shape, sketch: &Sketch) -> Vec<[f64; 2]> {
    let a = shape.points[0];
    let Some(tip) = sketch.tip else { return shape.points.clone() };
    let b = shape.points.get(1).copied().unwrap_or([a[0] + 1.0, a[1]]);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let long = dx.hypot(dy);
    let (x, y) = if long > 0.0 { (dx / long, dy / long) } else { (1.0, 0.0) };
    vec![a, [a[0] + x * tip, a[1] + y * tip]]
}

/// What a move does to a symbol: a pulled handle changes its value.
pub(super) fn moved(shape: &Shape, views: &[ScaleView], points: Vec<[f64; 2]>) -> MarkEdit {
    let mut values = BTreeMap::new();
    if let Some(p) = &shape.symbol
        && let Ok(Sketch { tip: Some(tip), .. }) = p.sketch(scale_at(views, shape.points[0]))
        && let [a, b] = points.as_slice()
    {
        values.extend(p.stretched((b[0] - a[0]).hypot(b[1] - a[1]) / tip));
    }
    MarkEdit { points: Some(points), values, ..Default::default() }
}

/// The boxes for a symbol's values.
#[component]
pub(super) fn Values(placed: Placed, problem: Option<String>, on_edit: EventHandler<MarkEdit>) -> Element {
    let mut typed = use_signal(BTreeMap::<String, String>::new);
    let mut keys = use_signal(|| 0u32);
    let hand_over = use_callback(move |()| {
        let values = typed.take();
        if !values.is_empty() {
            on_edit.call(MarkEdit { values, ..Default::default() });
        }
    });
    use_drop(move || hand_over.call(()));
    let mut set = move |key: String, value: String| {
        typed.write().insert(key, value);
        keys += 1;
        let now = *keys.peek();
        spawn(async move {
            ses_ui::sleep(TYPED).await;
            if *keys.peek() == now {
                hand_over.call(());
            }
        });
    };
    let Some(symbol) = placed.symbol() else { return rsx! { p { "This version of SES does not have this symbol." } } };
    let now = |v: &Value| typed.read().get(&v.key).or(placed.values.get(&v.key)).unwrap_or(&v.start).clone();
    let over = placed.values.get(FLIP).is_some_and(|f| f == "1");
    rsx! {
        if let Some(why) = problem {
            p { class: "bad-text", "{why}" }
        }
        div {
            for v in &symbol.values {
                div { key: "{v.key}", class: "sh-value", span { class: "muted", "{v.label}" } if let Some(n) = &v.number {
                    NumberEntry { compact: true, value: now(v).parse::<f64>().ok(), unit: n.unit.clone(),
                        on_value: { let (key, min, max) = (v.key.clone(), n.min, n.max); move |x: Option<f64>| if let Some(x) = x && (min..=max).contains(&x) { set(key.clone(), x.to_string()) } } }
                } else {
                    TextEntry { compact: true, text: now(v), on_text: { let key = v.key.clone(); move |t: String| set(key.clone(), t) }, on_commit: move |_| hand_over.call(()) }
                } }
            }
            if symbol.flips {
                Button { small: true, onclick: move |_| on_edit.call(MarkEdit { values: [(FLIP.to_string(), if over { "0" } else { "1" }.to_string())].into(), ..Default::default() }), "Turn it over" }
            }
        }
    }
}
