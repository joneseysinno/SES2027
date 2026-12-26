//! Picking a symbol, and its values once it is on the sheet (ADR 0217).

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_ui::{Button, NumberEntry, TextEntry};
use suite_library::markup::{MarkDto, MarkEdit, ScaleView, Shape, scale_at};
use suite_library::symbol::{self, FLIP, Keep, Kept, Placed, Second, Sketch, Symbol, Symbols, Value};

use super::maker::Draft;
use super::{TYPED, Tool};

/// The symbols to draw with. Each remembers what was last typed into it.
#[component]
pub(super) fn Palette(tool: Signal<Tool>, kept: Vec<Kept>, refused: Option<String>, on_pick: EventHandler<()>, on_make: EventHandler<Draft>) -> Element {
    let groups = [
        ("Yours", Keep::Mine),
        ("This project's", Keep::Project),
        ("The office's", Keep::Office),
    ];
    let retired: Vec<Kept> = kept.iter().filter(|k| k.retired && k.can_change).cloned().collect();
    let pick = move |s: &Symbol| {
        let id = s.id.clone();
        rsx! {
            Button { key: "{s.id}", small: true, primary: tool() == Tool::Symbol(s.id.clone()),
                onclick: move |_| { on_pick.call(()); tool.set(Tool::Symbol(id.clone())); }, "{s.name}" }
        }
    };
    let now = if let Tool::Symbol(id) = tool() { Some(id) } else { None };
    let mine = now.as_ref().and_then(|id| kept.iter().find(|k| k.symbol.id == *id)).cloned();
    let symbol = mine.as_ref().map(|k| k.symbol.clone()).or_else(|| now.as_ref().and_then(|id| symbol::all().find(|s| s.id == *id).cloned()));
    rsx! {
        h4 { "Symbols" }
        div { class: "sh-box sh-symbols", for s in symbol::all() { {pick(s)} } }
        for (name, keep) in groups {
            if kept.iter().any(|k| k.keep == keep && !k.retired) {
                h4 { key: "{name}", "{name}" }
                div { class: "sh-box sh-symbols", for k in kept.iter().filter(|k| k.keep == keep && !k.retired) { {pick(&k.symbol)} } }
            }
        }
        if let Some(s) = symbol {
            if let Some(why) = refused {
                p { class: "bad-text sh-hint", "{why}" }
            } else {
                p { class: "muted sh-hint", {how(&s.second)} }
            }
            div { class: "sh-box sh-symbols",
                if let Some(k) = mine.filter(|k| k.can_change) {
                    Button { small: true, onclick: move |_| if let Some(d) = Draft::change(&k) { on_make.call(d); }, "Change this symbol" }
                }
                Button { small: true, onclick: move |_| on_make.call(Draft::new(s.clone(), format!("{} copy", s.name), None)), "Make a copy" }
            }
        } else if tool() == Tool::Gather {
            p { class: if refused.is_some() { "bad-text sh-hint" } else { "muted sh-hint" }, {refused.clone().unwrap_or("Drag a box round the marks to make a symbol from. They stay on the sheet.".into())} }
        }
        div { class: "sh-box sh-symbols",
            Button { small: true, onclick: move |_| on_make.call(Draft::empty()), "New symbol" }
            Button { small: true, primary: tool() == Tool::Gather, onclick: move |_| { on_pick.call(()); tool.set(Tool::Gather); }, "Make one from marks" }
        }
        if !retired.is_empty() {
            details { class: "sh-gone",
                summary { "No longer offered ({retired.len()})" }
                for k in retired {
                    Button { key: "{k.symbol.id}", small: true, onclick: { let k = k.clone(); move |_| if let Some(d) = Draft::change(&k) { on_make.call(d); } }, "{k.symbol.name}" }
                }
            }
        }
    }
}

fn how(second: &Second) -> &'static str {
    match second {
        Second::Points => "Drag from what it is about to where the words go. Or click to place it with no arrow.",
        Second::Stretches(_) => "Drag to where it ends. Or click to place it.",
        Second::Turns => "Click to place it. Or drag the way it should run.",
    }
}

/// The marks wholly inside a box.
pub(super) fn inside<'a>(marks: &'a [MarkDto], a: [f64; 2], b: [f64; 2]) -> impl Iterator<Item = &'a Shape> {
    let on = move |p: &[f64; 2]| (0..2).all(|i| p[i] >= a[i].min(b[i]) && p[i] <= a[i].max(b[i]));
    marks.iter().filter(move |m| !m.removed && m.shape.points.iter().all(on)).map(|m| &m.shape)
}

/// A symbol to place from a drag or a click, or why it cannot go there.
pub(super) fn place(from: &Placed, known: &Symbols, mut points: Vec<[f64; 2]>, views: &[ScaleView]) -> Result<(Placed, Vec<[f64; 2]>), String> {
    let symbol = from.symbol(known).ok_or("There is no such symbol")?;
    let mut placed = from.clone();
    if let ([a, b], Second::Points) = (points.as_slice(), &symbol.second) {
        points = vec![*b, *a];
    }
    let at = *points.first().ok_or("Nowhere to place it")?;
    let sketch = placed.sketch(known, scale_at(views, at)).map_err(|why| {
        if symbol.is_real_size() && scale_at(views, at).is_none() {
            format!("{} is drawn at real size, so this part of the sheet needs a scale first. Set one on the right.", symbol.name)
        } else {
            why
        }
    })?;
    if let (Some(tip), [a, b]) = (sketch.tip, points.as_slice())
        && let Some((key, value)) = placed.stretched(known, (b[0] - a[0]).hypot(b[1] - a[1]) / tip)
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
pub(super) fn moved(shape: &Shape, known: &Symbols, views: &[ScaleView], points: Vec<[f64; 2]>) -> MarkEdit {
    let mut values = BTreeMap::new();
    if let Some(p) = &shape.symbol
        && let Ok(Sketch { tip: Some(tip), .. }) = p.sketch(known, scale_at(views, shape.points[0]))
        && let [a, b] = points.as_slice()
    {
        values.extend(p.stretched(known, (b[0] - a[0]).hypot(b[1] - a[1]) / tip));
    }
    MarkEdit { points: Some(points), values, ..Default::default() }
}

/// The boxes for a symbol's values.
#[component]
pub(super) fn Values(placed: Placed, known: Symbols, problem: Option<String>, on_edit: EventHandler<MarkEdit>) -> Element {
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
    let Some(symbol) = placed.symbol(&known) else { return rsx! { p { "This symbol cannot be found." } } };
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
            if let Some(newer) = known.newest(&placed.id).filter(|n| n.version > placed.version) {
                Button { small: true, onclick: { let version = newer.version; move |_| on_edit.call(MarkEdit { version: Some(version), ..Default::default() }) }, "Use the newer version" }
            }
            if symbol.flips {
                Button { small: true, onclick: move |_| on_edit.call(MarkEdit { values: [(FLIP.to_string(), if over { "0" } else { "1" }.to_string())].into(), ..Default::default() }), "Turn it over" }
            }
        }
    }
}
