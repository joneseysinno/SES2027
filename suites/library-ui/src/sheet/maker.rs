//! Making a symbol (ADR 0220): draw it, name what changes, and see it at two
//! scales. Saved only when asked, because each save is a version that placed
//! symbols name.

use std::sync::atomic::{AtomicU64, Ordering};

use dioxus::prelude::*;
use serde::Deserialize;
use ses_ports::{NodeRef, spaces};
use ses_ui::{Banner, Button, CheckEntry, Choice, ChoiceEntry, NumberEntry, PersonName, TextEntry, Tone, show, stamp, use_api, use_get};
use suite_library::client;
use suite_library::symbol::make::{follow, follows, key_for, nudge, rename};
use suite_library::symbol::{Keep, Kept, Number, Part, SaveSymbol, Second, Symbol, SymbolVersion, Value};

use suite_library::scale::label;

const JS: &str = include_str!("../../assets/maker.js");
const BOARD: &str = "ses-maker";
const PLAN: f64 = 4.0;
const DETAIL: f64 = 4.0 / 3.0;
/// Steps that Undo goes back.
const STEPS: usize = 100;

pub(super) const CSS: &str = r#"
.sh-make { position: absolute; inset: 0; z-index: 20; display: grid; grid-template-columns: 390px minmax(0, 1fr); grid-template-rows: minmax(0, 1fr); overflow: hidden; gap: 8px; background: var(--bg, #eef1f6); }
.sh-make-form { overflow-y: auto; border: 1px solid var(--line); border-radius: 6px; background: var(--card); font-size: 12px; }
.sh-make-form h4 { margin: 0; padding: 8px 8px 4px; font-size: 12px; }
.sh-make-right { display: grid; grid-template-rows: auto minmax(0, 1fr) 150px; gap: 6px; min-height: 0; }
.sh-board { position: relative; overflow: hidden; border: 1px solid var(--line); border-radius: 6px; background: #fff; outline: none; touch-action: none; user-select: none; }
.sh-board [data-part], .sh-board .sh-grip { cursor: move; }
.sh-board.drawing, .sh-board.drawing * { cursor: crosshair !important; }
.sh-prints { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
.sh-print { position: relative; border: 1px solid var(--line); border-radius: 6px; background: #fff; overflow: hidden; }
.sh-print > span { position: absolute; left: 6px; top: 4px; font-size: 11px; color: #475569; }
.sh-print > div { position: absolute; inset: 18px 0 0; }
.sh-card { border: 1px solid var(--line); border-radius: 6px; padding: 6px; display: flex; flex-direction: column; gap: 5px; }
.sh-card.on { border-color: var(--accent); background: var(--info-tint); }
.sh-set { display: grid; grid-template-columns: 118px minmax(0, 1fr); gap: 5px 8px; align-items: center; }
.sh-set > span { color: var(--muted); }
.sh-range { display: grid; grid-template-columns: 1fr auto 1fr auto 1fr; gap: 6px; align-items: center; }
.sh-make-right > div > .sh-tools { margin-bottom: 4px; }
.sh-say { margin: 0; font-size: 12px; min-height: 32px; }
.sh-card-head { display: flex; align-items: center; gap: 6px; }
.sh-card-head .grow { flex: 1; }
.sh-card-head button.name { border: 0; background: none; font: inherit; font-weight: 600; cursor: pointer; padding: 0; }
.sh-places { display: grid; grid-template-columns: 18px 1fr 1fr; gap: 4px; align-items: center; }
"#;

/// A symbol being made or changed.
#[derive(Clone, PartialEq)]
pub(super) struct Draft {
    pub node: NodeRef,
    pub symbol: Symbol,
    pub keep: Keep,
    pub retired: bool,
    /// Feet to an inch of paper on the board.
    pub ft_per_in: f64,
}

impl Draft {
    /// Something new, drawn as `symbol` is.
    pub fn new(symbol: Symbol, name: String, ft_per_in: Option<f64>) -> Self {
        let node = NodeRef::new(spaces::SHEET_SYMBOL.id, rand::random());
        Self { node, symbol: Symbol { id: node.to_string(), version: 0, name, ..symbol }, keep: Keep::Mine, retired: false, ft_per_in: ft_per_in.unwrap_or(PLAN) }
    }

    pub fn empty() -> Self {
        Self::new(Symbol { id: String::new(), version: 0, name: String::new(), second: Second::Turns, flips: false, values: vec![], parts: vec![] }, String::new(), None)
    }

    pub fn change(kept: &Kept) -> Option<Self> {
        Some(Self { node: kept.symbol.id.parse().ok()?, symbol: kept.symbol.clone(), keep: kept.keep, retired: kept.retired, ft_per_in: PLAN })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum With {
    Select,
    Line,
    Arrow,
    Box,
    Circle,
    Words,
}

impl With {
    const ALL: [(Self, &str, &str); 6] =
        [(Self::Select, "select", "Select"), (Self::Line, "line", "Line"), (Self::Arrow, "arrow", "Arrow"), (Self::Box, "box", "Box"), (Self::Circle, "circle", "Circle"), (Self::Words, "words", "Words")];

    fn id(self) -> &'static str {
        Self::ALL.iter().find(|a| a.0 == self).map_or("select", |a| a.1)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Save {
    /// As the next version of what was opened.
    This,
    /// After what someone else saved meanwhile.
    Over,
    New,
}

/// What `maker.js` tells us.
#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Heard {
    Ready,
    Pick { part: Option<usize> },
    Drag { part: usize, point: Option<usize>, by: [f64; 2] },
    Drop,
    New { tool: String, from: [f64; 2], to: [f64; 2] },
    Remove,
}

fn js(call: &str) {
    document::eval(&format!("window.sesMaker && {call}"));
}

/// The part's name in the list.
fn title(p: &Part) -> String {
    match p {
        Part::Line { arrow: true, .. } => "Arrow".into(),
        Part::Line { closed: true, .. } => "Shape".into(),
        Part::Line { .. } => "Line".into(),
        Part::Circle { .. } => "Circle".into(),
        Part::Words { rows, .. } => format!("Words: {}", rows.join(" / ")),
    }
}

/// Move one point of a part, or all of it. What a formula decides stays.
fn shift(symbol: &mut Symbol, part: usize, point: Option<usize>, by: [f64; 2], ft: f64) {
    let Some(p) = symbol.parts.get_mut(part) else { return };
    let real = p.is_real() == Some(true);
    let go = |place: &mut [String; 2]| {
        for (f, by) in place.iter_mut().zip(by) {
            if by != 0.0 && let Some(to) = nudge(f, by, ft, real) {
                *f = to;
            }
        }
    };
    match p {
        Part::Line { points, .. } => points.iter_mut().enumerate().filter(|(i, _)| point.is_none_or(|p| p == *i)).for_each(|(_, p)| go(p)),
        // Its second point is on its edge.
        Part::Circle { r, .. } if point == Some(1) => {
            if let Some(to) = nudge(r, by[0], ft, real) {
                *r = to;
            }
        }
        Part::Circle { at, .. } | Part::Words { at, .. } => go(at),
    }
}

/// The points of a part that a drag can move.
fn grips(symbol: &Symbol, part: Option<usize>, ft_per_in: f64) -> Vec<serde_json::Value> {
    use suite_library::symbol::Ink;
    let Some((i, p)) = part.and_then(|i| Some((i, symbol.parts.get(i)?))) else { return vec![] };
    let Ok(sketch) = symbol.sketch(&symbol.fresh(), Some(ft_per_in)) else { return vec![] };
    let free = |place: &[String; 2]| place.iter().any(|f| nudge(f, 0.0, 1.0, false).is_some());
    let grip = |n: usize, at: [f64; 2]| serde_json::json!({ "point": n, "at": at });
    match (p, sketch.parts.get(i)) {
        // A traced line has too many points to take hold of one.
        (Part::Line { points, .. }, Some(Ink::Line { points: at, .. })) if points.len() <= 24 => points.iter().zip(at).enumerate().filter(|(_, (f, _))| free(f)).map(|(n, (_, at))| grip(n, *at)).collect(),
        (Part::Circle { r, .. }, Some(Ink::Circle { at, r: long })) if nudge(r, 0.0, 1.0, false).is_some() => vec![grip(1, [at[0] + long, at[1]])],
        _ => vec![],
    }
}

#[component]
pub(super) fn Maker(start: Draft, project: String, ink: String, on_done: EventHandler<Option<Kept>>) -> Element {
    let api = use_api();
    let mut draft = use_signal(|| start.clone());
    let mut past = use_signal(Vec::<Symbol>::new);
    // Where the drag began: each move is measured from there.
    let mut held = use_signal(|| None::<Symbol>);
    let mut tool = use_signal(|| With::Select);
    let mut picked = use_signal(|| None::<usize>);
    let mut real = use_signal(|| true);
    let mut ready = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);
    // Someone else saved it meanwhile.
    let mut raced = use_signal(|| false);
    let mut typing = use_signal(|| 0i64);

    let mut keep_past = move |was: Symbol| {
        let mut p = past.write();
        p.push(was);
        if p.len() > STEPS {
            p.remove(0);
        }
    };
    // Typing one word is one step back.
    let change = use_callback(move |to: Symbol| {
        let was = draft.peek().symbol.clone();
        if was == to {
            return;
        }
        let now = ses_ports::now_ms();
        if now - *typing.peek() > 800 {
            keep_past(was);
        }
        typing.set(now);
        problem.set(None);
        draft.write().symbol = to;
    });
    let remove = use_callback(move |i: usize| {
        let mut s = draft.peek().symbol.clone();
        if i < s.parts.len() {
            s.parts.remove(i);
            picked.set(None);
            typing.set(0);
            change.call(s);
        }
    });

    let hear = use_callback(move |heard: Heard| match heard {
        Heard::Ready => ready.set(true),
        Heard::Pick { part } => picked.set(part),
        Heard::Drag { part, point, by } => {
            let from = held.peek().clone().unwrap_or_else(|| draft.peek().symbol.clone());
            let mut s = from.clone();
            let ft = 72.0 / draft.peek().ft_per_in;
            if held.peek().is_none() {
                keep_past(from.clone());
                held.set(Some(from));
            }
            shift(&mut s, part, point, by, ft);
            problem.set(None);
            draft.write().symbol = s;
        }
        Heard::Drop => held.set(None),
        Heard::Remove => {
            if let Some(i) = *picked.peek() {
                remove.call(i);
            }
        }
        Heard::New { tool: with, from: a, to: b } => {
            let mut s = draft.peek().symbol.clone();
            let place = |x: f64, y: f64| [x.to_string(), y.to_string()];
            let line = |points, closed, arrow| Part::Line { points, closed, arrow };
            let mut part = match with.as_str() {
                "line" | "arrow" => line(vec![place(a[0], a[1]), place(b[0], b[1])], false, with == "arrow"),
                "box" if a[0] != b[0] && a[1] != b[1] => line(vec![place(a[0], a[1]), place(b[0], a[1]), place(b[0], b[1]), place(a[0], b[1])], true, false),
                "circle" => Part::Circle { at: place(a[0], a[1]), r: (a[0] - b[0]).hypot(a[1] - b[1]).to_string() },
                "words" => Part::Words { at: place(a[0], a[1]), rows: vec![s.values.first().map_or("Words".into(), |v| format!("{{{}}}", v.key))], size: 12.0, boxed: false },
                _ => return,
            };
            let ft = 72.0 / draft.peek().ft_per_in;
            // Written tidily either way.
            part.rebase(true, ft);
            if !*real.peek() {
                part.rebase(false, ft);
            }
            s.parts.push(part);
            picked.set(Some(s.parts.len() - 1));
            tool.set(With::Select);
            typing.set(0);
            change.call(s);
        }
    });

    use_effect(move || {
        let mut ev = document::eval(&format!("{JS}\nwindow.sesMaker.open('{BOARD}', (m) => dioxus.send(m));\nawait new Promise(() => {{}});"));
        spawn(async move {
            while let Ok(heard) = ev.recv::<Heard>().await {
                hear.call(heard);
            }
        });
    });

    let d = draft();
    let symbol = d.symbol.clone();
    // As it starts, on a sheet of this scale.
    let as_mark = {
        let (symbol, ink) = (symbol.clone(), ink.clone());
        move |ft_per_in: f64| {
            let sketch = symbol.sketch(&symbol.fresh(), Some(ft_per_in));
            let tip = sketch.as_ref().ok().and_then(|s| s.tip);
            let points = if symbol.second == Second::Points { vec![[0.0, 0.0], [70.0, 45.0]] } else { vec![[0.0, 0.0]] };
            let (sketch, why) = match sketch {
                Ok(s) => (Some(s), None),
                Err(why) => (None, Some(why)),
            };
            (serde_json::json!({ "kind": "symbol", "points": points, "color": ink, "width": 1.5, "sketch": sketch, "problem": why }), tip)
        }
    };
    let ft = 72.0 / d.ft_per_in;
    let (mark, tip) = as_mark(d.ft_per_in);
    let on_paper = picked().and_then(|i| symbol.parts.get(i)).map_or(!real(), |p| p.is_real() != Some(true));
    let state = serde_json::json!({
        "mark": mark, "tip": tip, "ft": ft, "snap": if on_paper { 1.0 } else { ft / 12.0 },
        "tool": tool().id(), "part": picked(), "grips": grips(&symbol, picked(), d.ft_per_in),
    });
    let prints = [as_mark(PLAN).0, as_mark(DETAIL).0];
    let on = ready();
    use_effect(use_reactive!(|on, state| {
        static TURN: AtomicU64 = AtomicU64::new(1);
        if on {
            js(&format!("window.sesMaker.show({}, {state})", TURN.fetch_add(1, Ordering::Relaxed)));
        }
    }));
    use_effect(use_reactive!(|on, prints| {
        if on {
            js(&format!("window.sesMaker.prints('{BOARD}', {})", serde_json::json!(prints)));
        }
    }));

    let wrong = symbol.check().err();
    let saves_to = project.clone();
    let save = use_callback(move |how: Save| {
        if how == Save::New {
            let mut d = draft.write();
            d.node = NodeRef::new(spaces::SHEET_SYMBOL.id, rand::random());
            d.symbol.version = 0;
        }
        let d = draft.peek().clone();
        let (api, project) = (api.clone(), saves_to.clone());
        busy.set(true);
        spawn(async move {
            let saved = async {
                let mut version = d.symbol.version;
                if how == Save::Over {
                    let all: Vec<SymbolVersion> = api.get(&client::symbol_history(&project, d.node)).await?;
                    version = all.last().map_or(version, |v| v.symbol.version);
                }
                let body = SaveSymbol { symbol: d.symbol, keep: d.keep, retired: d.retired };
                api.put::<_, Kept>(&client::save_symbol(&project, d.node, version), &body).await
            };
            match saved.await {
                Ok(kept) => on_done.call(Some(kept)),
                Err(e) if e.status == 409 => raced.set(true),
                Err(e) => problem.set(Some(e.to_string())),
            }
            busy.set(false);
        });
    });

    let numbers: Vec<Value> = symbol.values.iter().filter(|v| v.number.is_some()).cloned().collect();
    let edit = move |f: Box<dyn FnOnce(&mut Symbol)>| {
        let mut s = draft.peek().symbol.clone();
        f(&mut s);
        change.call(s);
    };
    let second = match &symbol.second {
        Second::Turns => "turns".to_string(),
        Second::Points => "points".to_string(),
        Second::Stretches(k) => format!("= {k}"),
    };
    let mut seconds = vec![Choice::new("turns", "Turns it"), Choice::new("points", "Points an arrow at something")];
    seconds.extend(numbers.iter().map(|v| Choice::new(format!("= {}", v.key), format!("Changes {}", v.label))));

    rsx! {
        div { class: "sh-make",
            div { class: "sh-make-form",
                div { class: "sh-box",
                    TextEntry { label: "Name", text: symbol.name.clone(), placeholder: "Such as Pad footing", on_text: move |t: String| edit(Box::new(move |s| s.name = t)) }
                    ChoiceEntry { label: "Who can use it", choice: keep_id(d.keep),
                        choices: vec![Choice::new("mine", "Only me"), Choice::new("project", "Everyone on this project"), Choice::new("office", "The whole office")],
                        on_choice: move |c: String| { problem.set(None); draft.write().keep = match c.as_str() { "project" => Keep::Project, "office" => Keep::Office, _ => Keep::Mine }; } }
                }
                h4 { "What changes from one to the next" }
                div { class: "sh-box",
                    if symbol.values.is_empty() {
                        p { class: "muted", "Add a value for each thing you want to type when you place it: a mark, a size, a load. It can appear in the words, and a number can set a length." }
                    }
                    for (i, v) in symbol.values.iter().cloned().enumerate() {
                        ValueCard { key: "{i}", value: v, on_change: move |to: Value| edit(Box::new(move |s| {
                                let Some(old) = s.values.get(i).cloned() else { return };
                                if old.key != to.key { rename(s, &old.key, &to.key); }
                                // Words cannot set a length: let go of those it set.
                                if old.number.is_some() && to.number.is_none() { let_go(s, &to.key, ft); }
                                s.values[i] = to;
                            })),
                            on_remove: move |()| edit(Box::new(move |s| { let_go(s, &s.values[i].key.clone(), ft); s.values.remove(i); })) }
                    }
                    div {
                        Button { small: true, onclick: move |_| edit(Box::new(|s| { let key = key_for("Mark", &s.values); s.values.push(Value { key, label: "Mark".into(), start: "A1".into(), counts: true, number: None }); })), "Add words" }
                        " "
                        Button { small: true, onclick: move |_| edit(Box::new(|s| { let key = key_for("Size", &s.values); s.values.push(Value { key, label: "Size".into(), start: "4".into(), counts: false, number: Some(Number { unit: "ft".into(), min: 0.5, max: 200.0, step: 0.5 }) }); })), "Add a number" }
                    }
                }
                h4 { "Parts" }
                div { class: "sh-box",
                    if symbol.parts.is_empty() {
                        p { class: "muted", "Pick Line, Arrow, Box, Circle or Words above the board, then drag on it." }
                    }
                    for (i, p) in symbol.parts.iter().cloned().enumerate() {
                        div { key: "{i}", class: if picked() == Some(i) { "sh-card on" } else { "sh-card" },
                            div { class: "sh-card-head",
                                button { r#type: "button", class: "name", onclick: move |_| { tool.set(With::Select); picked.set(if picked() == Some(i) { None } else { Some(i) }); }, {title(&p)} }
                                span { class: "grow" }
                                span { class: "muted", {match (follows(&symbol, i, 0).or_else(|| follows(&symbol, i, 1)), p.is_real()) {
                                    (Some(v), _) => format!("follows {}", v.label),
                                    (_, Some(true)) => "real size".into(),
                                    (_, Some(false)) => "paper size".into(),
                                    _ => "by formula".into(),
                                }} }
                                Button { small: true, onclick: move |_| remove.call(i), "Remove" }
                            }
                            if picked() == Some(i) {
                                PartForm { symbol: symbol.clone(), part: i, numbers: numbers.clone(), ft, on_change: move |s| change.call(s), on_problem: move |w| problem.set(Some(w)) }
                            }
                        }
                    }
                }
                h4 { "Once it is on a sheet" }
                div { class: "sh-box",
                    ChoiceEntry { label: "Dragging its handle", choice: second, choices: seconds,
                        on_choice: move |c: String| edit(Box::new(move |s| s.second = match c.strip_prefix("= ") { Some(k) => Second::Stretches(k.into()), None if c == "points" => Second::Points, None => Second::Turns })) }
                    CheckEntry { label: "Can be turned over", checked: symbol.flips, on_check: move |on| edit(Box::new(move |s| s.flips = on)) }
                    if d.symbol.version > 0 {
                        CheckEntry { label: "Stop offering it", checked: d.retired, on_check: move |on| draft.write().retired = on }
                        p { class: "muted", "Those already on sheets stay as they are, whatever you change here. Each offers the newer version." }
                    }
                }
                if d.symbol.version > 0 {
                    Past { project: project.clone(), node: d.node, on_take: move |s: Symbol| { typing.set(0); picked.set(None); edit(Box::new(move |now| *now = Symbol { id: now.id.clone(), version: now.version, ..s })); } }
                }
            }
            div { class: "sh-make-right",
                div {
                    div { class: "sh-tools",
                        for (with, _, name) in With::ALL {
                            Button { key: "{name}", small: true, primary: tool() == with, onclick: move |_| { tool.set(with); if with != With::Select { picked.set(None); } }, "{name}" }
                        }
                        span { class: "gap" }
                        span { class: "muted", "Draw at" }
                        Button { small: true, primary: real(), onclick: move |_| real.set(true), "Real size" }
                        Button { small: true, primary: !real(), onclick: move |_| real.set(false), "Paper size" }
                        span { class: "gap" }
                        Button { small: true, disabled: past.read().is_empty(), onclick: move |_| { let back = past.write().pop(); if let Some(s) = back { picked.set(None); typing.set(0); draft.write().symbol = s; } }, "Undo" }
                        Button { small: true, onclick: move |_| js("window.sesMaker.fit()"), "Fit" }
                        span { class: "grow" }
                        Button { small: true, onclick: move |_| on_done.call(None), "Close without saving" }
                        Button { small: true, primary: true, busy: busy(), disabled: wrong.is_some(), onclick: move |_| { raced.set(false); save.call(Save::This) }, "Save symbol" }
                    }
                    p { class: "muted sh-say",
                        if let Some(why) = &wrong { "To save it: {why}." }
                        else if real() { "Real size is so many feet of building, and grows with the plan's scale. One square is a foot, drawn at {label(d.ft_per_in)}." }
                        else { "Paper size is the same on every sheet, whatever its scale. The cross is where it is placed." }
                    }
                    if let Some(why) = problem() {
                        Banner { tone: Tone::Bad, message: why }
                    }
                    if raced() {
                        Banner { tone: Tone::Warn, message: "Someone else saved this symbol while you were changing it. Yours is not saved yet. Save it as the newest version and theirs stays in the history, or save it as another symbol." }
                        div { class: "sh-tools",
                            Button { small: true, primary: true, busy: busy(), onclick: move |_| save.call(Save::Over), "Save mine as the newest" }
                            Button { small: true, busy: busy(), onclick: move |_| save.call(Save::New), "Save as another symbol" }
                        }
                    }
                }
                div { id: BOARD, class: if tool() == With::Select { "sh-board" } else { "sh-board drawing" }, tabindex: 0 }
                div { class: "sh-prints",
                    for (i, s) in [PLAN, DETAIL].into_iter().enumerate() {
                        div { key: "{i}", class: "sh-print", span { "On a sheet at {label(s)}" } div { id: "{BOARD}-{i}" } }
                    }
                }
            }
        }
    }
}

fn keep_id(k: Keep) -> String {
    match k {
        Keep::Mine => "mine",
        Keep::Project => "project",
        Keep::Office => "office",
    }
    .into()
}

/// Before a value goes: what it set keeps the length it has now.
fn let_go(s: &mut Symbol, key: &str, ft: f64) {
    for i in 0..s.parts.len() {
        for across in 0..2 {
            if follows(s, i, across).is_some_and(|v| v.key == key) {
                let _ = follow(s, i, across, None, ft);
            }
        }
    }
    if matches!(&s.second, Second::Stretches(k) if k == key) {
        s.second = Second::Turns;
    }
}

#[component]
fn ValueCard(value: Value, on_change: EventHandler<Value>, on_remove: EventHandler<()>) -> Element {
    let set = move |f: Box<dyn FnOnce(&mut Value)>, mut v: Value| {
        f(&mut v);
        on_change.call(v);
    };
    let v = value.clone();
    let with = move || v.clone();
    rsx! {
        div { class: "sh-card",
            div { class: "sh-set",
                span { "Called" }
                TextEntry { compact: true, text: value.label.clone(), on_text: { let v = with.clone(); move |t: String| set(Box::new(move |v| v.label = t), v()) } }
                span { "Starts as" }
                TextEntry { compact: true, text: value.start.clone(), on_text: { let v = with.clone(); move |t: String| set(Box::new(move |v| v.start = t), v()) } }
                if let Some(n) = &value.number {
                    span { "Unit" }
                    ChoiceEntry { compact: true, choice: if n.unit == "ft" || n.unit == "in" { n.unit.clone() } else { "other".to_string() },
                        choices: vec![Choice::new("ft", "Feet"), Choice::new("in", "Inches"), Choice::new("other", "Not a length")],
                        on_choice: { let v = with.clone(); move |c: String| set(Box::new(move |v| if let Some(n) = &mut v.number { n.unit = if c == "other" { String::new() } else { c }; }), v()) } }
                    if n.unit != "ft" && n.unit != "in" {
                        span { "Shown after it" }
                        TextEntry { compact: true, text: n.unit.clone(), placeholder: "psf", on_text: { let v = with.clone(); move |t: String| set(Box::new(move |v| if let Some(n) = &mut v.number { n.unit = t; }), v()) } }
                    }
                    span { "From, to, step" }
                    div { class: "sh-range",
                        NumberEntry { compact: true, value: Some(n.min), on_value: { let v = with.clone(); move |x: Option<f64>| if let Some(x) = x { set(Box::new(move |v| if let Some(n) = &mut v.number { n.min = x; }), v()) } } }
                        span { "to" }
                        NumberEntry { compact: true, value: Some(n.max), on_value: { let v = with.clone(); move |x: Option<f64>| if let Some(x) = x { set(Box::new(move |v| if let Some(n) = &mut v.number { n.max = x; }), v()) } } }
                        span { "by" }
                        NumberEntry { compact: true, value: Some(n.step), on_value: { let v = with.clone(); move |x: Option<f64>| if let Some(x) = x { set(Box::new(move |v| if let Some(n) = &mut v.number { n.step = x; }), v()) } } }
                    }
                } else {
                    span { "The next one" }
                    div { class: "sh-tools", style: "margin: 0",
                        Button { small: true, primary: value.counts, onclick: { let v = with.clone(); move |_| set(Box::new(|v| v.counts = true), v()) }, "Counts up" }
                        Button { small: true, primary: !value.counts, onclick: { let v = with.clone(); move |_| set(Box::new(|v| v.counts = false), v()) }, "Says the same" }
                    }
                }
            }
            div { class: "sh-card-head",
                span { class: "muted", "In words, write " code { "{{{value.key}}}" } }
                span { class: "grow" }
                Button { small: true, onclick: move |_| on_remove.call(()), "Remove" }
            }
        }
    }
}

#[component]
fn PartForm(symbol: Symbol, part: usize, numbers: Vec<Value>, ft: f64, on_change: EventHandler<Symbol>, on_problem: EventHandler<String>) -> Element {
    let mut formulas = use_signal(|| false);
    let Some(p) = symbol.parts.get(part).cloned() else { return rsx! {} };
    let edit = {
        let symbol = symbol.clone();
        move |f: Box<dyn FnOnce(&mut Part)>| {
            let mut s = symbol.clone();
            f(&mut s.parts[part]);
            on_change.call(s);
        }
    };
    let is_real = p.is_real();
    let words = matches!(p, Part::Words { .. });
    let ways: &[(usize, &str)] = match &p {
        Part::Circle { .. } => &[(0, "Width set by")],
        Part::Words { .. } => &[(0, "Sideways, follows"), (1, "Up, down, follows")],
        Part::Line { .. } => &[(0, "Width set by"), (1, "Height set by")],
    };
    let mut choices = vec![Choice::new("", if words { "Where it is put" } else { "The way it is drawn" })];
    choices.extend(numbers.iter().map(|v| Choice::new(v.key.clone(), v.label.clone())));
    rsx! {
        if let Part::Words { rows, size, boxed, .. } = &p {
            TextEntry { label: "Words", text: rows.join("\n"), multiline: true, on_text: { let edit = edit.clone(); move |t: String| edit(Box::new(move |p| if let Part::Words { rows, .. } = p { *rows = t.lines().map(str::to_string).collect(); })) } }
            if !symbol.values.is_empty() {
                div { class: "sh-tools", style: "margin: 0",
                    for v in symbol.values.iter().cloned() {
                        Button { key: "{v.key}", small: true, onclick: { let edit = edit.clone(); move |_| { let k = v.key.clone(); edit(Box::new(move |p| if let Part::Words { rows, .. } = p { match rows.last_mut() { Some(r) => r.push_str(&format!("{{{k}}}")), None => rows.push(format!("{{{k}}}")) } })) } }, "Add {v.label}" }
                    }
                }
            }
            div { class: "sh-set",
                span { "Letters, points" }
                NumberEntry { compact: true, value: Some(*size), on_value: { let edit = edit.clone(); move |x: Option<f64>| if let Some(x) = x { edit(Box::new(move |p| if let Part::Words { size, .. } = p { *size = x; })) } } }
                span { "Round them" }
                div { class: "sh-tools", style: "margin: 0",
                    Button { small: true, primary: *boxed, onclick: { let edit = edit.clone(); move |_| edit(Box::new(|p| if let Part::Words { boxed, .. } = p { *boxed = true; })) }, "A box" }
                    Button { small: true, primary: !*boxed, onclick: { let edit = edit.clone(); move |_| edit(Box::new(|p| if let Part::Words { boxed, .. } = p { *boxed = false; })) }, "Nothing" }
                }
            }
        }
        if let Part::Line { closed, arrow, .. } = &p {
            div { class: "sh-tools", style: "margin: 0",
                Button { small: true, primary: *closed, onclick: { let (edit, on) = (edit.clone(), !*closed); move |_| edit(Box::new(move |p| if let Part::Line { closed, .. } = p { *closed = on; })) }, "Closed" }
                Button { small: true, primary: *arrow, onclick: { let (edit, on) = (edit.clone(), !*arrow); move |_| edit(Box::new(move |p| if let Part::Line { arrow, .. } = p { *arrow = on; })) }, "Arrow at the end" }
            }
        }
        if let Some(real) = is_real {
            div { class: "sh-tools", style: "margin: 0",
                span { class: "muted", if words { "Its place" } else { "Its size" } }
                Button { small: true, primary: real, onclick: { let edit = edit.clone(); move |_| edit(Box::new(move |p| p.rebase(true, ft))) }, "Real size" }
                Button { small: true, primary: !real, onclick: { let edit = edit.clone(); move |_| edit(Box::new(move |p| p.rebase(false, ft))) }, "Paper size" }
            }
        }
        if !numbers.is_empty() {
            div { class: "sh-set",
                for (across, label) in ways.iter().copied() {
                    span { "{label}" }
                    ChoiceEntry { compact: true, choice: follows(&symbol, part, across).map(|v| v.key.clone()).unwrap_or_default(), choices: choices.clone(),
                        on_choice: { let symbol = symbol.clone(); move |k: String| {
                            let mut s = symbol.clone();
                            match follow(&mut s, part, across, Some(k.as_str()).filter(|k| !k.is_empty()), ft) { Ok(()) => on_change.call(s), Err(why) => on_problem.call(why) }
                        } } }
                }
            }
        }
        Button { small: true, onclick: move |_| formulas.toggle(), if formulas() { "Hide formulas" } else { "Formulas" } }
        if formulas() {
            p { class: "muted", "Each place is so many points of paper from the cross, right and down. 72 points are an inch, and " code { "ft" } " is a foot of building at the sheet's scale. Use the values by name." }
            div { class: "sh-places",
                for (n, f) in p.formulas().take(48).cloned().enumerate() {
                    if n % 2 == 0 { span { class: "muted", "{n / 2 + 1}" } }
                    TextEntry { text: f, compact: true, live: false,
                        on_text: { let edit = edit.clone(); move |t: String| edit(Box::new(move |p| if let Some(f) = p.formulas_mut().nth(n) { *f = t; })) } }
                }
            }
        }
    }
}

/// The versions before this one, to start again from.
#[component]
fn Past(project: String, node: NodeRef, on_take: EventHandler<Symbol>) -> Element {
    let versions = use_get::<Vec<SymbolVersion>>(move || client::symbol_history(&project, node));
    rsx! {
        h4 { "History" }
        div { class: "sh-box",
            {show(versions, |all| rsx! {
                for (i, v) in all.iter().cloned().enumerate().rev() {
                    div { key: "{v.symbol.version}", class: "sh-was",
                        p { "Version {v.symbol.version}: {v.symbol.name}" }
                        p { class: "muted", "Saved by " PersonName { id: v.by } " · {stamp(v.at_ms)}" }
                        if i + 1 < all.len() {
                            Button { small: true, onclick: move |_| on_take.call(v.symbol.clone()), "Go back to this" }
                        }
                    }
                }
            })}
        }
    }
}
