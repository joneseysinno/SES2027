//! One filed PDF, marked up by everyone at once (ADR 0199).
//!
//! `sheet.js` draws the sheet and follows the pointer; this decides what a
//! stroke becomes. Every finished mark goes into the [`outbox`](crate::outbox)
//! at once. Other people's arrive by the change feed, as every document does.

mod forward;
mod history;
mod in_pdf;
mod live;
mod maker;
mod review;
mod scale;
mod symbols;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use ses_ports::{NodeRef, spaces};
use ses_ui::{
    Banner, Button, Doc, DocSpec, EmptyState, Page, PersonName, SaveState, Stored, TextEntry, Tone, person_name, project_path, show, stamp,
    use_api, use_directory, use_doc, use_doc_store, use_get, use_principal,
};
use suite_library::client;
use suite_library::dto::{ProjectFile, SheetsDto};
use suite_library::keys;
use suite_library::live::Seat;
use suite_library::markup::*;
use suite_library::scale::{label, length};
use suite_library::symbol::{Kept, Placed, Sketch, Symbols, make};

use crate::outbox::{Outbox, Sheet, Standing, use_outbox};
use forward::ForwardBar;
use history::{History, Removed};
use in_pdf::{InPdfBar, SaveMarked};
use live::{OthersBar, use_together};
use maker::{Draft, Maker};
use review::{Begun, Filter, Filters, Row, Talk, drawn_by};
use symbols::{Palette, Values};
use scale::{Calibrate, ScalePanel, scales_doc};

const JS: &str = include_str!("../assets/sheet.js");
const HOST: &str = "ses-sheet";
/// A note is sent this long after the last key.
const TYPED: Duration = Duration::from_millis(900);

const CSS: &str = r#"
.sh-stage { position: relative; }
.sh-grid { display: grid; grid-template-columns: 116px minmax(0, 1fr) 270px; gap: 8px; height: calc(var(--view-h, 100vh) - 170px); min-height: 420px; }
.sh-list, .sh-side { overflow-y: auto; border: 1px solid var(--line); border-radius: 6px; background: var(--card); font-size: 12px; }
.sh-page { display: flex; justify-content: space-between; width: 100%; padding: 6px 8px; border: 0; border-bottom: 1px solid var(--line-soft); background: none; font: inherit; cursor: pointer; text-align: left; }
.sh-page:hover, .sh-row:hover { background: var(--row-hover); }
.sh-page.on, .sh-row.on { background: var(--info-tint); font-weight: 600; }
.sh-page .n { background: var(--info-bg); color: var(--info-text); border-radius: 8px; padding: 0 6px; }
.sh-view { position: relative; overflow: hidden; border: 1px solid var(--line); border-radius: 6px; background: #8a93a3; outline: none; touch-action: none; user-select: none; cursor: crosshair; }
.sh-view[data-tool=select] { cursor: grab; }
.sh-view.panning { cursor: grabbing !important; }
.sh-view[data-tool=select] .sh-mark { cursor: pointer; }
.sh-world { position: absolute; left: 0; top: 0; transform-origin: 0 0; background: #fff; overflow: hidden; }
.sh-world img { position: absolute; max-width: none; pointer-events: none; }
.sh-over { position: absolute; inset: 0; width: 100%; height: 100%; }
.sh-picked { fill: none; stroke: #2f6fed; pointer-events: none; }
.sh-new { fill: #f59e0b; fill-opacity: .18; stroke: #f59e0b; pointer-events: none; }
.sh-who { fill: #b45309; font-family: Arial, sans-serif; font-weight: 600; }
.sh-grip { fill: #fff; stroke: #2f6fed; cursor: move; }
.sh-in-pdf { display: flex; gap: 12px; align-items: center; justify-content: space-between; padding: 8px 10px; margin-bottom: 6px; border: 1px solid var(--line); border-radius: 6px; background: var(--info-tint); font-size: 13px; }
.sh-in-pdf span { flex: 1; }
.sh-in-pdf button { flex: none; white-space: nowrap; }
.sh-tools { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; margin-bottom: 6px; }
.page-dock .sh-tools { margin: 0; padding: 6px 8px; background: var(--dock); border: 1px solid var(--edge); border-radius: 14px; box-shadow: 0 2px 10px rgba(0, 0, 0, .16); }
.sh-tools .gap { width: 10px; }
.sh-tools .grow { flex: 1; }
.sh-dot { width: 20px; height: 20px; border-radius: 50%; border: 2px solid #fff; box-shadow: 0 0 0 1px var(--input-line); cursor: pointer; padding: 0; }
.sh-dot.on { box-shadow: 0 0 0 2px var(--accent); }
.sh-side h4 { margin: 0; padding: 8px 8px 4px; font-size: 12px; }
.sh-box { padding: 4px 8px 10px; border-bottom: 1px solid var(--line); display: flex; flex-direction: column; gap: 6px; }
.sh-box p { margin: 0; }
.sh-row { display: grid; grid-template-columns: 12px minmax(0, 1fr); gap: 6px; width: 100%; padding: 5px 8px; border: 0; border-bottom: 1px solid var(--line-soft); background: none; font: inherit; text-align: left; cursor: pointer; }
.sh-row i { width: 10px; height: 10px; border-radius: 50%; margin-top: 3px; }
.sh-row .t { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sh-row .w { color: var(--muted); font-size: 11px; font-weight: 400; }
.sh-page { align-items: center; gap: 3px; }
.sh-page .grow, .sh-here .grow { flex: 1; }
.sh-page i, .sh-who-chip i { width: 8px; height: 8px; border-radius: 50%; }
.sh-here { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; min-height: 26px; margin-bottom: 4px; font-size: 12px; }
.sh-who-chip { display: inline-flex; align-items: center; gap: 5px; padding: 2px 8px; border: 1px solid var(--line); border-radius: 12px; background: var(--card); font: inherit; cursor: pointer; }
.sh-who-chip.on { border-color: var(--accent); background: var(--info-tint); }
.sh-away { opacity: .15; }
.sh-out { opacity: .15; }
.sh-live, .sh-live * { pointer-events: none !important; }
.sh-symbols { flex-direction: row; flex-wrap: wrap; }
.sh-hint { padding: 4px 8px 8px; margin: 0; }
.sh-value { display: grid; grid-template-columns: 1fr 120px; align-items: center; gap: 6px; margin-bottom: 4px; }
.bad-text { color: var(--bad, #b91c1c); }
.sh-was { padding: 6px 0 6px 8px; border-left: 2px solid var(--line); overflow-wrap: anywhere; }
.sh-was p { margin: 0 0 2px; }
.sh-gone { padding: 8px; }
.sh-gone summary { cursor: pointer; font-weight: 600; margin-bottom: 6px; }
@media (max-width: 900px) { .sh-grid { grid-template-columns: 70px minmax(0, 1fr) 200px; } }
"#;

const COLORS: [(&str, &str); 5] = [("#d32f2f", "Red"), ("#1565c0", "Blue"), ("#2e7d32", "Green"), ("#e65100", "Orange"), ("#212121", "Black")];

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Tool {
    Select,
    Draw(MarkKind),
    /// Placing a symbol, by its id.
    Symbol(String),
    /// A box round marks, to make a symbol from.
    Gather,
    /// A box round one view of the sheet, to give it a scale.
    Area,
    /// A line of known length, to find the scale from.
    Line,
}

impl Tool {
    const DRAWING: [MarkKind; 6] = [MarkKind::Pen, MarkKind::Cloud, MarkKind::Arrow, MarkKind::Text, MarkKind::Highlight, MarkKind::Dimension];

    fn id(&self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Gather => "gather",
            Self::Area => "area",
            Self::Line => "line",
            Self::Symbol(_) | Self::Draw(MarkKind::Symbol) => "symbol",
            Self::Draw(MarkKind::Pen) => "pen",
            Self::Draw(MarkKind::Highlight) => "highlight",
            Self::Draw(MarkKind::Cloud) => "cloud",
            Self::Draw(MarkKind::Arrow) => "arrow",
            Self::Draw(MarkKind::Text) => "text",
            Self::Draw(MarkKind::Dimension) => "dimension",
        }
    }
}

/// What `sheet.js` tells us.
#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Heard {
    Ready,
    Need { page: u32, level: u32, x: u32, y: u32, bare: bool },
    Draw { page: u32, tool: String, points: Vec<[f64; 2]>, width: f64 },
    Move { page: u32, id: NodeRef, points: Vec<[f64; 2]> },
    Pick { id: Option<NodeRef> },
    Measure { points: Vec<[f64; 2]> },
    Key { key: String },
    Live { now: Seat },
    /// They moved the sheet themselves.
    Steer,
}

/// A mark as `sheet.js` draws it.
#[derive(Clone, PartialEq, Serialize)]
struct Drawn {
    id: String,
    #[serde(flatten)]
    shape: Shape,
    title: String,
    /// A dimension's length, or what a symbol says.
    label: String,
    /// A symbol, worked out at the scale where it stands.
    sketch: Option<Sketch>,
    problem: Option<String>,
    by: String,
    /// This person may change it.
    can: bool,
    /// The last change was someone else's: who, and which one.
    news: Option<String>,
    rev: i64,
    /// The filter leaves it out.
    away: bool,
}

fn js(call: &str, args: &[serde_json::Value]) {
    static TURN: AtomicU64 = AtomicU64::new(1);
    let turn = TURN.fetch_add(1, Ordering::Relaxed);
    let args: Vec<String> = args.iter().map(ToString::to_string).collect();
    document::eval(&format!("window.sesSheet && window.sesSheet.take('{call}', {turn}, [{}]);", args.join(",")));
}

/// The sheet screen of a filed PDF, at a page.
pub(crate) fn path(project: &str, filing: NodeRef, page: u32) -> String {
    project_path(project, &format!("files/{filing}?page={page}"))
}

/// Read-only: marks are changed one at a time, through the outbox.
fn marks_doc(sheet: Sheet) -> DocSpec<PageMarks> {
    DocSpec::new(
        move |api| async move {
            let m: PageMarks = api.get(&client::marks(sheet.filing, Some(sheet.edition), sheet.page)).await?;
            Ok(Stored { revision: m.revision, doc: m })
        },
        |_, doc: PageMarks, revision| async move { Ok(Stored { doc, revision }) },
    )
}

#[component]
pub fn SheetPage(id: ReadSignal<String>, filing: ReadSignal<String>, page: ReadSignal<u32>) -> Element {
    let file = use_get::<ProjectFile>(move || client::filing(filing()));
    show(file, |file| rsx! { SheetSet { key: "{file.edition.id} {page}", project: id(), file: file.clone(), first: page() } })
}

#[component]
fn SheetSet(project: String, file: ProjectFile, first: u32) -> Element {
    let edition = file.edition.id;
    let sheets = use_get::<SheetsDto>(move || client::sheets(edition));
    show(sheets, |sheets| {
        if sheets.pages.is_empty() {
            return rsx! { EmptyState { message: "This PDF has no pages.".to_string() } };
        }
        rsx! { Viewer { project: project.clone(), file: file.clone(), sheets: sheets.clone(), first } }
    })
}

/// What this person did here, to take back and do again.
#[derive(Clone, Copy)]
struct Hand {
    outbox: Outbox,
    filing: NodeRef,
    edition: NodeRef,
    undo: Signal<Vec<(u32, Change)>>,
    redo: Signal<Vec<(u32, Change)>>,
}

impl Hand {
    fn send(&self, page: u32, change: Change) {
        self.outbox.send(Sheet { filing: self.filing, edition: self.edition, page }, change);
    }

    fn make(&mut self, page: u32, change: Change, before: &[MarkDto]) {
        if let Some(back) = undo_of(&change, before) {
            self.undo.write().push((page, back));
        }
        self.redo.write().clear();
        self.send(page, change);
    }

    /// Take the last change back (or make it again). Answers the page it
    /// was on, for the screen to go to. `marks` reads a page as it stands.
    fn step(&mut self, back: bool, marks: impl Fn(u32) -> Vec<MarkDto>) -> Option<u32> {
        let (mut from, mut to) = if back { (self.undo, self.redo) } else { (self.redo, self.undo) };
        let (page, change) = from.write().pop()?;
        if let Some(other) = undo_of(&change, &marks(page)) {
            to.write().push((page, other));
        }
        self.send(page, change);
        Some(page)
    }
}

#[component]
fn Viewer(project: String, file: ProjectFile, sheets: SheetsDto, first: u32) -> Element {
    let filing = file.filing;
    // The sheet stays at this edition also when the project takes another.
    let edition = file.edition.id;
    let sheet = move |page: u32| Sheet { filing, edition, page };
    let api = use_api();
    let me = use_principal();
    let directory = use_directory();
    let store = use_doc_store();
    let outbox = use_outbox();
    let mut page = use_signal(|| first.clamp(1, sheets.pages.len() as u32));
    let mut tool = use_signal(|| Tool::Select);
    let mut color = use_signal(|| COLORS[0].0.to_string());
    let mut picked = use_signal(|| None::<NodeRef>);
    let mut ready = use_signal(|| false);
    // A line drawn to find a scale from, waiting for its length.
    let mut measured = use_signal(|| None::<[[f64; 2]; 2]>);
    let (undo, redo) = (use_signal(Vec::new), use_signal(Vec::new));
    let mut together = use_together(filing, edition, page, ready);
    // What was last typed into each symbol, for the next one placed.
    let mut last = use_signal(std::collections::BTreeMap::<String, Placed>::new);
    let mut refused = use_signal(|| None::<String>);
    let mut hand = Hand { outbox, filing, edition, undo, redo };

    let counts = use_get::<Vec<(u32, usize)>>({
        let store = store.clone();
        move || {
            let _ = store.changes();
            client::mark_counts(filing, edition)
        }
    });

    // Fetched again when anyone saves one.
    let made = use_get::<Vec<Kept>>({
        let (store, project) = (store.clone(), project.clone());
        move || {
            let _ = store.changes();
            client::symbols(&project)
        }
    });
    let kept: Vec<Kept> = made.read().as_ref().and_then(|r| r.as_ref().ok()).cloned().unwrap_or_default();
    // Every mark of the set, and who is on the team.
    let set = use_get::<Review>({
        let store = store.clone();
        move || {
            let _ = store.changes();
            client::review(filing, edition)
        }
    });
    let set: Review = set.read().as_ref().and_then(|r| r.as_ref().ok()).cloned().unwrap_or_default();
    let filter = use_signal(Filter::default);
    let begun: Begun = use_signal(Default::default);
    // A mark on another sheet to go to, once that sheet has its marks.
    let mut go = use_signal(|| None::<NodeRef>);
    // The symbol being made, over the sheet.
    let mut making = use_signal(|| None::<Draft>);

    let n = page();
    let Some(marks) = use_doc(Some(keys::marks(filing, edition, n)), move || marks_doc(sheet(n))) else { return rsx! {} };
    let Some(scales) = use_doc(Some(keys::scales(filing, edition, n)), move || scales_doc(filing, edition, n)) else { return rsx! {} };
    let stored = marks.get();
    let loaded = stored.is_some();
    // How this page's symbols are drawn, and those there are to place.
    let known = Symbols(stored.iter().flat_map(|m| &m.symbols).chain(kept.iter().map(|k| &k.symbol)).cloned().collect());
    let can_work = stored.as_ref().is_some_and(|m| m.can_work);
    let revision = stored.as_ref().map_or(0, |m| m.revision);
    let brought = stored.as_ref().is_some_and(PageMarks::brought);
    let all = outbox.over(sheet(n), stored.as_ref().map_or(&[][..], |m| &m.marks), revision);
    let (removed, shown): (Vec<MarkDto>, Vec<MarkDto>) = all.into_iter().partition(|m| m.removed);
    let views = scales.get().unwrap_or_default().views;
    use_effect(use_reactive!(|n, revision| outbox.settle(sheet(n), revision)));

    let drawn: Vec<Drawn> = shown
        .iter()
        .map(|m| {
            let mut shape = m.shape.clone();
            let mut label = if shape.kind == MarkKind::Dimension { length(&views, &shape.points) } else { String::new() };
            let worked = shape.symbol.as_ref().map(|p| p.sketch(&known, scale_at(&views, shape.points[0])));
            let (sketch, problem) = match worked {
                Some(Ok(s)) => (Some(s), None),
                Some(Err(why)) => (None, Some(why)),
                None => (None, None),
            };
            if let Some(s) = &sketch {
                shape.points = symbols::shown(&shape, s);
                label = s.says();
            }
            Drawn {
            id: m.id.to_string(),
            title: shape.title(&known).to_string(),
            label,
            sketch,
            problem,
            shape,
            away: !filter.read().picks(m, &drawn_by(m, &directory)),
            by: drawn_by(m, &directory),
            can: can_work,
            news: (m.changed_by != me.person).then(|| person_name(&directory, &m.changed_by)),
            rev: if m.changed_by == me.person { 0 } else { m.changed_ms },
            }
        })
        .collect();

    // A page's marks as this person sees them, for undo.
    let page_marks = {
        let store = store.clone();
        move |n: u32| {
            let doc: Doc<PageMarks> = store.open(&keys::marks(filing, edition, n), || marks_doc(sheet(n)));
            let m = doc.peek();
            outbox.over(sheet(n), m.as_ref().map_or(&[][..], |m| &m.marks), m.as_ref().map_or(0, |m| m.revision))
        }
    };

    let act = use_callback({
        let page_marks = page_marks.clone();
        move |what: Act| match what {
            Act::Change(n, change) => hand.make(n, change, &page_marks(n)),
            Act::Step(back) => {
                if let Some(n) = hand.step(back, &page_marks) {
                    page.set(n);
                }
            }
            Act::Remove => {
                let n = *page.peek();
                let Some(id) = *picked.peek() else { return };
                if can_work && page_marks(n).iter().any(|m| m.id == id && !m.removed) {
                    hand.make(n, Change { mark: id, what: What::Remove }, &page_marks(n));
                    picked.set(None);
                }
            }
        }
    });

    let at_hand = known.clone();
    let hear = use_callback(move |heard: Heard| match heard {
        Heard::Ready => ready.set(true),
        Heard::Need { page, level, x, y, bare } => {
            let api = api.clone();
            spawn(async move {
                let png = api.get_bytes(&client::tile(edition, page, level, x, y, bare)).await;
                let data = png.ok().map(|b| base64::engine::general_purpose::STANDARD.encode(b));
                js("tile", &[page.into(), level.into(), x.into(), y.into(), bare.into(), data.into()]);
            });
        }
        Heard::Draw { page: on, tool: with, points, width } => {
            let now = tool.peek().clone();
            if now.id() != with || !can_work {
                return;
            }
            match (now, points.as_slice()) {
                (Tool::Draw(kind), _) => {
                    let color = if kind == MarkKind::Highlight { "#fdd835".to_string() } else { color.peek().clone() };
                    let mark = NodeRef::new(spaces::SHEET_MARK.id, rand::random());
                    act.call(Act::Change(on, Change { mark, what: What::Add(Shape { color, width, ..Shape::new(kind, points) }) }));
                    if kind == MarkKind::Text {
                        picked.set(Some(mark));
                        tool.set(Tool::Select);
                        // The note's box is drawn a moment from now.
                        document::eval("let n = 0; const go = () => { const b = document.querySelector('.sh-note textarea'); if (b) b.focus(); else if (n++ < 40) setTimeout(go, 50); }; go();");
                    }
                }
                (Tool::Symbol(id), _) => {
                    let Some(s) = at_hand.newest(&id) else { return };
                    let next = last.peek().get(&id).map_or_else(|| s.fresh(), |p| p.next(s));
                    match symbols::place(&next, &at_hand, points, &scales.peek().unwrap_or_default().views) {
                        Ok((placed, points)) => {
                            last.write().insert(id, placed.clone());
                            refused.set(None);
                            let mark = NodeRef::new(spaces::SHEET_MARK.id, rand::random());
                            let shape = Shape { color: color.peek().clone(), width, symbol: Some(placed), ..Shape::new(MarkKind::Symbol, points) };
                            act.call(Act::Change(on, Change { mark, what: What::Add(shape) }));
                            picked.set(Some(mark));
                            // Ready to type its first value over.
                            document::eval("let n = 0; const go = () => { const b = document.querySelector('.sh-value input'); if (b) { b.focus(); b.select(); } else if (n++ < 40) setTimeout(go, 50); }; setTimeout(go, 60);");
                        }
                        Err(why) => refused.set(Some(why)),
                    }
                }
                (Tool::Gather, [a, b]) => {
                    let all = page_marks(on);
                    let shapes: Vec<Shape> = symbols::inside(&all, *a, *b).cloned().collect();
                    let views = scales.peek().unwrap_or_default().views;
                    let ft_per_in = scale_at(&views, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
                    match make::from_marks(&shapes, &at_hand, ft_per_in, |p| length(&views, p)) {
                        Ok(s) => making.set(Some(Draft::new(s, String::new(), ft_per_in))),
                        Err(why) => refused.set(Some(why)),
                    }
                }
                (Tool::Area, [a, b]) => {
                    let rect = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
                    if rect[2] > rect[0] && rect[3] > rect[1] {
                        scales.edit(|s| {
                            let like = s.views.last().map_or(4.0, |v| v.ft_per_in);
                            s.views.push(ScaleView { name: format!("View {}", s.views.len() + 1), rect, ft_per_in: like });
                        });
                    }
                }
                (Tool::Line, [a, b]) => measured.set(Some([*a, *b])),
                _ => {}
            }
        }
        Heard::Move { page: on, id, points } => {
            let shape = (on == *page.peek()).then(|| page_marks(on).into_iter().find(|m| m.id == id)).flatten().map(|m| m.shape);
            let edit = match shape {
                Some(s) if s.symbol.is_some() => symbols::moved(&s, &at_hand, &scales.peek().unwrap_or_default().views, points),
                _ => MarkEdit { points: Some(points), ..Default::default() },
            };
            act.call(Act::Change(on, Change { mark: id, what: What::Edit(edit) }));
        }
        Heard::Live { now } => together.say(now),
        Heard::Steer => together.stop_following(),
        Heard::Pick { id } => picked.set(id),
        Heard::Measure { points } => js("says", &[length(&scales.peek().unwrap_or_default().views, &points).into()]),
        Heard::Key { key } => match key.as_str() {
            "undo" => act.call(Act::Step(true)),
            "redo" => act.call(Act::Step(false)),
            "remove" => act.call(Act::Remove),
            _ => {
                tool.set(Tool::Select);
                picked.set(None);
            }
        },
    });

    use_effect(move || {
        let mut ev = document::eval(&format!("{JS}\nwindow.sesSheet.open('{HOST}', (m) => dioxus.send(m));\nawait new Promise(() => {{}});"));
        spawn(async move {
            while let Ok(heard) = ev.recv::<Heard>().await {
                hear.call(heard);
            }
        });
    });

    // Each effect sends one thing the drawing needs, once it is listening.
    let on = ready();
    let size = sheets.pages.get(n as usize - 1).copied().unwrap_or([1.0, 1.0]);
    let (tile, dpi) = (sheets.tile, sheets.dpi.clone());
    use_effect(use_reactive!(|on, n| {
        if on {
            js("page", &[serde_json::json!({ "page": n, "w": size[0], "h": size[1], "tile": tile, "dpi": dpi })]);
        }
    }));
    // Until its marks are here, a page is taken to be like the last one.
    use_effect(use_reactive!(|on, n, brought, loaded| {
        if on && loaded {
            js("bare", &[n.into(), brought.into()]);
        }
    }));
    use_effect(use_reactive!(|on, n, drawn, loaded| {
        if on {
            js("marks", &[n.into(), serde_json::to_value(&drawn).unwrap_or_default(), loaded.into()]);
        }
    }));
    use_effect(use_reactive!(|views| {
        let _ = views;
        refused.set(None);
    }));
    let named: Vec<_> = views.iter().map(|v| serde_json::json!({ "rect": v.rect, "says": format!("{}  {}", v.name, label(v.ft_per_in)) })).collect();
    use_effect(use_reactive!(|on, n, named| {
        let _ = n;
        if on {
            js("views", &[named.into()]);
        }
    }));
    let follow = (together.following)().map(|(person, seat)| format!("{person}:{seat}"));
    use_effect(use_reactive!(|on, follow| {
        if on {
            js("follow", &[follow.into()]);
        }
    }));
    let (with, ink) = (tool(), color());
    let shown_with = with.clone();
    use_effect(use_reactive!(|on, with, ink| {
        if on {
            js("tool", &[with.id().into(), ink.into()]);
        }
    }));
    let chosen = picked().map(|id| id.to_string());
    use_effect(use_reactive!(|on, n, chosen| {
        let _ = n;
        if on {
            js("pick", &[chosen.into()]);
        }
    }));

    let there = go().is_some_and(|id| shown.iter().any(|m| m.id == id));
    use_effect(use_reactive!(|on, n, there| {
        let _ = n;
        let id = *go.peek();
        if on && there && let Some(id) = id {
            js("show", &[id.to_string().into()]);
            // The list is far below what it opens.
            document::eval("setTimeout(() => { const h = document.querySelector('.sh-side .sh-open'); if (h) h.scrollIntoView({ block: 'start' }); }, 60);");
            go.set(None);
        }
    }));

    // This sheet as it is now, with what is still on its way; the others as
    // the server has them.
    let here = shown.iter().zip(&drawn).map(|(m, d)| ReviewRow { page: n, mark: m.clone(), says: in_words(&d.title, &d.label, &d.shape.text) });
    let mut rows: Vec<ReviewRow> = set.rows.iter().filter(|r| r.page != n).cloned().chain(here).collect();
    let mut drawers: Vec<String> = rows.iter().map(|r| drawn_by(&r.mark, &directory)).collect();
    drawers.sort();
    drawers.dedup();
    let whole = filter.read().whole;
    rows.retain(|r| whole || r.page == n);
    let of = rows.len();
    rows.retain(|r| filter.read().picks(&r.mark, &drawn_by(&r.mark, &directory)));
    // Sheet by sheet, the newest mark first.
    rows.sort_by_key(|r| (r.page, std::cmp::Reverse((r.mark.made_ms, r.mark.id))));
    let many = if rows.len() == of { of.to_string() } else { format!("{} of {of}", rows.len()) };

    let open = picked().and_then(|id| shown.iter().find(|m| m.id == id).cloned());
    let counted = move |p: u32| match &*counts.read() {
        Some(Ok(c)) => c.iter().find(|(q, _)| *q == p).map_or(0, |(_, n)| *n),
        _ => 0,
    };
    let mut turn_to = move |p: u32| {
        together.stop_following();
        picked.set(None);
        measured.set(None);
        page.set(p);
    };

    rsx! {
        style { {CSS} {maker::CSS} {review::CSS} }
        Page { title: format!("{}, {}", file.doc.title, file.edition.label()), status: rsx! { SavedChip {} SaveMarked { filing, edition, filename: file.edition.filename.clone() } },
            commands: rsx! {
                div { class: "commands sh-tools", style: if making.read().is_some() { "visibility: hidden" },
                    Button { small: true, primary: shown_with == Tool::Select, onclick: move |_| tool.set(Tool::Select), "Select" }
                    if can_work {
                        for kind in Tool::DRAWING {
                            Button { key: "{kind:?}", small: true, primary: shown_with == Tool::Draw(kind),
                                onclick: move |_| { picked.set(None); tool.set(Tool::Draw(kind)); }, {kind.label()} }
                        }
                        span { class: "gap" }
                        for (hex, name) in COLORS {
                            button { key: "{hex}", r#type: "button", class: if color() == hex { "sh-dot on" } else { "sh-dot" }, style: "background:{hex}", title: name, "aria-label": name,
                                onclick: move |_| color.set(hex.to_string()) }
                        }
                        span { class: "gap" }
                        Button { small: true, disabled: undo.read().is_empty(), onclick: move |_| act.call(Act::Step(true)), "Undo" }
                        Button { small: true, disabled: redo.read().is_empty(), onclick: move |_| act.call(Act::Step(false)), "Redo" }
                    }
                    span { class: "gap" }
                    Button { small: true, onclick: move |_| js("zoom", &[(1.0 / 1.4).into()]), "−" }
                    Button { small: true, onclick: move |_| js("fit", &[]), "Fit" }
                    Button { small: true, onclick: move |_| js("zoom", &[1.4.into()]), "+" }
                }
            },
            if let SaveState::Failed(message) = marks.status() {
                Banner { tone: Tone::Bad, message }
            }
            InPdfBar { filing, edition, can_work, on_page: move |p| turn_to(p) }
            ForwardBar { filing, edition, pages: sheets.pages.len() as u32, fresh: set.rows.is_empty(), can_work, filter, on_page: move |p| turn_to(p) }
            OthersBar { together }
            div { class: "sh-stage",
            div { class: "sh-grid",
                div { class: "sh-list",
                    for p in 1..=sheets.pages.len() as u32 {
                        button { key: "{p}", r#type: "button", class: if p == n { "sh-page on" } else { "sh-page" }, onclick: move |_| turn_to(p),
                            span { "Sheet {p}" }
                            span { class: "grow" }
                            for o in together.others.read().iter().filter(|o| o.page == p) {
                                i { key: "{o.person}:{o.seat}", style: "background:{live::color_of(&o.person)}", title: person_name(&directory, &o.person) }
                            }
                            if counted(p) > 0 { span { class: "n", title: "Marks on this sheet", "{counted(p)}" } }
                        }
                    }
                }
                div { id: HOST, class: "sh-view", tabindex: 0 }
                div { class: "sh-side",
                    if can_work {
                        Palette { tool, kept: kept.clone(), refused: refused(), on_make: move |d| making.set(Some(d)), on_pick: move |()| { picked.set(None); refused.set(None); } }
                    }
                    if let Some(m) = open {
                        MarkPanel { key: "{m.id}", mark: m.clone(), known: known.clone(), problem: drawn.iter().find(|d| d.id == m.id.to_string()).and_then(|d| d.problem.clone()), filing, page: n, can_change: can_work, team: set.team.clone(), begun,
                            on_talk: move |what: What| act.call(Act::Change(n, Change { mark: m.id, what })),
                            on_edit: { let known = known.clone(); move |e: MarkEdit| {
                                // The next one starts from what this one says.
                                if let Some(p) = &m.shape.symbol && let Some(s) = p.symbol(&known) {
                                    let mut now = p.clone();
                                    now.values.extend(e.values.clone());
                                    last.write().insert(s.id.clone(), now);
                                }
                                act.call(Act::Change(n, Change { mark: m.id, what: What::Edit(e) }));
                            } },
                            on_remove: move |_| act.call(Act::Remove) }
                    }
                    if let Some(line) = measured() {
                        Calibrate { doc: scales, line, size, on_done: move |_| { measured.set(None); tool.set(Tool::Select); } }
                    }
                    ScalePanel { key: "scale-{n}", doc: scales, filing, edition, page: n, size, can_work, tool }
                    h4 { if whole { "Marks on the set ({many})" } else { "Marks on this sheet ({many})" } }
                    Filters { filter, team: set.team.clone(), by: drawers }
                    if shown.is_empty() && !whole {
                        p { class: "muted", style: "padding: 0 8px", if can_work { "Pick a tool below and draw. Each mark saves by itself." } else { "Nobody has marked this sheet." } }
                    }
                    for row in rows {
                        Row { key: "{row.mark.id}", by: drawn_by(&row.mark, &directory), on: picked() == Some(row.mark.id), whole, row: row.clone(),
                            onclick: move |()| {
                                tool.set(Tool::Select);
                                if row.page != n {
                                    turn_to(row.page);
                                }
                                picked.set(Some(row.mark.id));
                                go.set(Some(row.mark.id));
                            } }
                    }
                    Removed { marks: removed, known: known.clone(), can_work,
                        on_restore: move |mark| act.call(Act::Change(n, Change { mark, what: What::Restore })) }
                }
            }
            if let Some(start) = making() {
                Maker { key: "{start.node}", start, project: project.clone(), ink: color(),
                    on_done: move |saved: Option<Kept>| {
                        making.set(None);
                        // Ready to place what was just saved.
                        if let Some(k) = saved && !k.retired {
                            last.write().remove(&k.symbol.id);
                            tool.set(Tool::Symbol(k.symbol.id));
                        } else {
                            tool.set(Tool::Select);
                        }
                    } }
            }
            }
        }
    }
}

enum Act {
    Change(u32, Change),
    /// Undo (`true`) or redo.
    Step(bool),
    Remove,
}

/// Where every mark stands, in words.
#[component]
fn SavedChip() -> Element {
    let outbox = use_outbox();
    let marks = |n: usize| if n == 1 { "1 change".to_string() } else { format!("{n} changes") };
    rsx! {
        match outbox.standing() {
            Standing::Saved => rsx! { span { class: "save-status ok", "All marks saved" } },
            Standing::Sending(_) => rsx! { span { class: "save-status muted", "Saving…" } },
            Standing::Offline(n) if outbox.unkept().is_none() => rsx! { span { class: "save-status warn", "Offline: {marks(n)} kept on this computer, will send" } },
            Standing::Offline(n) => rsx! { span { class: "save-status bad", "Offline: {marks(n)} not sent. Keep SES open." } },
            Standing::Refused(n, why) => rsx! {
                span { class: "save-status bad", title: "{why}", "{marks(n)} not saved: {why}" }
                Button { small: true, onclick: move |_| outbox.try_again(), "Try again" }
                Button { small: true, danger: true, onclick: move |_| outbox.drop_refused(), "Discard" }
            },
        }
        if let Some(why) = outbox.unkept() {
            span { class: "save-status warn", "Could not keep a copy on this computer: {why}" }
        }
    }
}

#[component]
fn MarkPanel(mark: MarkDto, known: Symbols, problem: Option<String>, filing: NodeRef, page: u32, can_change: bool, team: Vec<NodeRef>, begun: Begun, on_edit: EventHandler<MarkEdit>, on_talk: EventHandler<What>, on_remove: EventHandler<()>) -> Element {
    let mut typed = use_signal(|| None::<String>);
    let mut keys = use_signal(|| 0u32);
    // Hand over what was typed: after a pause, on leaving the box, and when
    // another mark is picked.
    let hand_over = use_callback(move |()| {
        if let Some(text) = typed.take() {
            on_edit.call(MarkEdit { text: Some(text), ..Default::default() });
        }
    });
    use_drop(move || hand_over.call(()));
    let says = typed().unwrap_or_else(|| mark.shape.text.clone());
    rsx! {
        h4 { class: "sh-open", "{mark.shape.title(&known)}" }
        div { class: "sh-box",
            if let Some(came) = &mark.came {
                p { class: "muted", "Drawn by {in_pdf::drew(came)} · {stamp(mark.made_ms)}. Brought in from the PDF by " PersonName { id: mark.author } "." }
            } else {
                p { class: "muted", "Drawn by " PersonName { id: mark.author } " · {stamp(mark.made_ms)}" }
            }
            if let Some(from) = &mark.carried { p { class: "muted", "Carried forward from {from}." } }
            if mark.fit != Fit::Fits {
                div { class: "sh-fit",
                    p { {mark.fit.says()} if can_change { " Move it if it belongs elsewhere." } }
                    if can_change {
                        Button { small: true, onclick: move |_| on_edit.call(MarkEdit { fit: Some(Fit::Fits), ..Default::default() }), "It still fits" }
                    }
                }
            }
            if can_change {
                if let Some(placed) = mark.shape.symbol.clone() {
                    Values { placed, known: known.clone(), problem, on_edit }
                } else {
                div { class: "sh-note",
                    TextEntry { text: says, placeholder: "Write a note", multiline: true,
                        on_text: move |t: String| {
                            typed.set(Some(t));
                            keys += 1;
                            let now = *keys.peek();
                            spawn(async move {
                                ses_ui::sleep(TYPED).await;
                                if *keys.peek() == now {
                                    hand_over.call(());
                                }
                            });
                        },
                        on_commit: move |_| hand_over.call(()) }
                }
                }
                div { class: "sh-tools",
                    for (hex, name) in COLORS {
                        button { key: "{hex}", r#type: "button", class: if mark.shape.color == hex { "sh-dot on" } else { "sh-dot" }, style: "background:{hex}", title: name, "aria-label": name,
                            onclick: move |_| on_edit.call(MarkEdit { color: Some(hex.to_string()), ..Default::default() }) }
                    }
                    span { class: "grow" }
                    Button { small: true, danger: true, onclick: move |_| on_remove.call(()), "Remove" }
                }
            } else if !mark.shape.text.is_empty() {
                p { "{mark.shape.text}" }
            }
            Talk { mark: mark.clone(), team, can_change, begun, on_change: on_talk }
            History { mark: mark.clone(), known, filing, page, can_change, on_edit }
        }
    }
}
