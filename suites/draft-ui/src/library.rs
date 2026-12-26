//! The library beside the 3D window (ADR 0130): everything that can be
//! drawn with, seen before it is picked. Profiles show their true shape and
//! browse by size without typing; members (a beam, a column, a footing) and
//! assemblies (a wall, a floor, a roof) are the generic ones and the
//! office's and project's own (ADR 0136); details say where in
//! the model they fit and join all of those places at once.

use dioxus::prelude::*;
use crate::detail_art::{ART, ART_CSS, art};
use ses_draw::{Detail, Drawing, Edit, Holds, View};
use ses_ports::NodeRef;
use ses_shapes::{Family, Outline, Section};
use ses_view::opening::Opening;
use ses_ui::{use_action, use_api};
use suite_draft::client;
use suite_draft::dto::{ConnectRequest, DrawnDto, HardwareDto, JunctionDto, ProtoDto, ProtoEditRequest};
use crate::hardware_panel::{HardwarePicker, lb, table_of};

pub(crate) const LIBRARY_CSS: &str = r#"
.lib-tabs { display: flex; gap: 2px; margin-bottom: 8px; border-bottom: 1px solid var(--line, #d9dde3); position: sticky; top: 0; background: var(--panel, #fff); z-index: 1; }
.lib-tabs button { flex: 1; border: none; background: none; padding: 6px 4px; font-size: 12px; cursor: pointer; color: var(--muted, #5a6672); border-bottom: 2px solid transparent; }
.lib-tabs button.on { color: inherit; font-weight: 600; border-bottom-color: var(--hot); }
.lib-fams { display: flex; flex-wrap: wrap; gap: 4px; margin: 6px 0; }
.lib-fams .dw-chip { padding: 2px 8px; }
.lib-grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 6px; margin-bottom: 8px; }
.lib-card { border: 1px solid var(--line, #d9dde3); border-radius: 6px; background: var(--panel, #fff); padding: 6px 4px; cursor: pointer; text-align: center; font-size: 11px; line-height: 1.3; color: inherit; min-width: 0; overflow-wrap: anywhere; }
.lib-card:hover { border-color: var(--hot); }
.lib-card:disabled { opacity: 0.5; cursor: default; }
.lib-card.on { border-color: var(--hot); box-shadow: 0 0 0 1px var(--hot); }
.lib-card svg { display: block; width: 100%; height: 52px; margin-bottom: 4px; }
.lib-card .steel { fill: #6f86a3; }
.lib-card .wood { fill: #c69a63; }
.lib-card .line { fill: none; stroke: #4a5f7a; stroke-width: 1.5; stroke-linejoin: round; }
.lib-card .side { fill: #b9c7d8; stroke: #4a5f7a; stroke-width: 1.5; stroke-linejoin: round; }
.lib-card .top { fill: #e6ecf3; stroke: #4a5f7a; stroke-width: 1.5; stroke-linejoin: round; }
.lib-card small { display: block; color: var(--muted, #7a8494); font-size: 10px; }
.lib-detail { display: flex; gap: 8px; align-items: center; }
.lib-detail > div { flex: 1; min-width: 0; }
.lib-wrong { color: var(--bad); font-size: 12px; }
.lib-fit { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; margin-top: 4px; }
"#;

/// The panel's tabs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shelf {
    Profiles,
    /// One piece: a beam, a column, a footing.
    Members,
    /// Pieces that act together: a wall, a floor, a roof.
    Assemblies,
    Details,
    /// Kept cameras.
    Views,
}

const SHELVES: [(Shelf, &str); 5] = [
    (Shelf::Profiles, "Profiles"),
    (Shelf::Members, "Members"),
    (Shelf::Assemblies, "Assemblies"),
    (Shelf::Details, "Details"),
    (Shelf::Views, "Views"),
];

/// Which sections are on a shelf.
type Shelved = fn(&Section) -> bool;

/// Families as an engineer asks for them.
const FAMILIES: [(&str, Shelved); 12] = [
    ("W", |s| s.family == Family::W),
    ("HSS square", |s| tube(s) == Some(true)),
    ("HSS rectangular", |s| tube(s) == Some(false)),
    ("HSS round", |s| s.family == Family::HssRound),
    ("L", |s| s.family == Family::L),
    ("C", |s| s.family == Family::C),
    ("MC", |s| s.family == Family::MC),
    ("Pipe", |s| s.family == Family::Pipe),
    ("HP", |s| s.family == Family::HP),
    ("S", |s| s.family == Family::S),
    ("M", |s| s.family == Family::M),
    ("Lumber", |s| s.family == Family::Lumber),
];

/// Whether a flat-sided HSS is square; None for anything else.
fn tube(s: &Section) -> Option<bool> {
    match s.outline {
        Outline::Tube { ht, b, .. } if s.family == Family::Hss => Some(ht == b),
        _ => None,
    }
}

/// The generic members and assemblies (ADR 0110): each a see-through box at the office's
/// default size, drawn by its own gesture: prototype, label, the window's
/// tool, and the hint shown while drawing.
pub(crate) const GENERIC: [(&str, &str, &str, &str); 6] = [
    ("generic/wall", "Wall", "path", "Click the corners along the wall; click the last again or Enter to finish"),
    ("generic/beam", "Beam", "line", "Click where the beam starts and where it ends: on wall tops, column tops, anywhere"),
    ("generic/column", "Column", "point", "Click where the column stands; it reaches up to what is above it"),
    ("generic/floor", "Floor", "outline", "Click the floor's corners; back to the first closes it"),
    ("generic/roof", "Roof", "outline", "A flat roof: click its corners; back to the first closes it"),
    ("generic/footing", "Footing", "path", "Click along the footing; click the last again or Enter to finish"),
];

/// The sloped roofs with a command of their own (ADR 0189).
const SLOPED: [(&str, &str); 2] = [("roof/gable-trusses", "Gable roof, trusses"), ("roof/gable-attic-trusses", "Gable roof, attic trusses")];

const SLOPED_HINT: &str = "Click the corners of the walls it sits on, at their tops; back to the first closes it. Its ridge runs the longer way";

/// A member or assembly taken off the shelf, and how it is drawn.
#[derive(Clone, PartialEq, Debug)]
pub struct Taken {
    pub proto: String,
    pub label: String,
    /// The window's tool.
    pub tool: &'static str,
    pub hint: &'static str,
    /// What the opening tool places, for a door or window. The window adds
    /// the walls.
    pub opening: Option<Opening>,
}

/// The one a command draws, as taken off its shelf: a generic one or a
/// sloped roof.
pub(crate) fn built(id: &str) -> Option<Taken> {
    if let Some((id, label)) = SLOPED.into_iter().find(|s| s.0 == id) {
        return Some(Taken { proto: id.into(), label: label.into(), tool: "outline", hint: SLOPED_HINT, opening: None });
    }
    let (id, label, tool, hint) = GENERIC.into_iter().find(|g| g.0 == id)?;
    Some(Taken { proto: id.into(), label: label.into(), tool, hint, opening: None })
}

/// The pictures after [`GENERIC`]'s: a door, a window, a plain opening.
const DOOR: usize = GENERIC.len();

/// The pictures of roofs with a pitch, after the openings': attic trusses,
/// hip, gable rafters, gable trusses, shed.
const ATTIC: usize = DOOR + 3;

/// A door, window or plain opening as the window places it (ADR 0177);
/// None when its sizes are not plain lengths.
fn opening(p: &ProtoDto) -> Option<Opening> {
    let text = |n: &str| p.values.iter().find(|v| v.name == n).map(|v| v.text.as_str());
    let inches = |n: &str| ses_units::parse(text(n)?, ses_units::System::Imperial).ok().map(|l| l.to_in_f64());
    let count = |n: &str| text(n).and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(1.0);
    Some(Opening {
        name: p.name.clone(),
        width_in: inches("width")?,
        height_in: inches("height")?,
        sill_in: inches("sill")?,
        pack_in: 1.5 * (count("kings") + count("trimmers")),
        walls: Vec::new(),
    })
}

/// Which picture and group a prototype has, by its kind: a generic one's, or
/// an opening's after them.
fn generic_of(kind: &str) -> usize {
    match kind {
        "filler/door" => return DOOR,
        "filler/window" => return DOOR + 1,
        "void/opening" => return DOOR + 2,
        _ => {}
    }
    GENERIC
        .iter()
        .position(|(id, ..)| kind.contains(id.trim_start_matches("generic/")))
        .unwrap_or(0)
}

/// Which picture a prototype has: its group's, or its shape's when it is a
/// roof with a pitch.
fn picture_of(p: &ProtoDto) -> usize {
    let has = |n: &str| p.values.iter().any(|v| v.name == n);
    match generic_of(&p.kind) {
        g if g >= DOOR || !has("pitch") => g,
        _ if has("room_width") => ATTIC,
        _ if has("hip") => ATTIC + 1,
        _ if has("ridge") => ATTIC + 2,
        _ if has("top_chord") => ATTIC + 3,
        _ => ATTIC + 4,
    }
}

/// Which shelf a generic one is on: one piece is a member, pieces that act
/// together are an assembly.
fn shelf_of(generic: usize) -> Shelf {
    match GENERIC[generic].0 {
        "generic/beam" | "generic/column" | "generic/footing" => Shelf::Members,
        _ => Shelf::Assemblies,
    }
}

/// The tool a prototype is drawn with; None when it is not drawn by hand.
fn taken(p: &ProtoDto) -> Option<Taken> {
    if p.draw_by == "opening" {
        let hint = "Point at a wall and click; or type how far from its nearer end, then Enter";
        return Some(Taken { proto: p.id.clone(), label: p.name.clone(), tool: "opening", hint, opening: Some(opening(p)?) });
    }
    let g = GENERIC[generic_of(&p.kind)];
    let tool = match p.draw_by.as_str() {
        "point" => "point",
        "polygon" => "outline",
        // A beam runs from one place to another, once.
        "path" if g.2 == "line" => "line",
        "path" => "path",
        _ => return None,
    };
    Some(Taken {
        proto: p.id.clone(),
        label: p.name.clone(),
        tool,
        hint: if p.values.iter().any(|v| v.name == "pitch") { SLOPED_HINT } else if tool == g.2 { g.3 } else { "Click its corners; Enter finishes" },
        opening: None,
    })
}

/// Every section of a family, grouped by series, in list order.
fn shelved(on: Shelved) -> Vec<(String, Vec<Section>)> {
    let mut out: Vec<(String, Vec<Section>)> = Vec::new();
    let lumber = ses_shapes::lumber_names().into_iter().filter_map(|n| ses_shapes::find(&n));
    for s in ses_shapes::steel().iter().cloned().chain(lumber) {
        if !on(&s) {
            continue;
        }
        let series = s.series().to_string();
        match out.iter_mut().find(|(n, _)| *n == series) {
            Some((_, l)) => l.push(s),
            None => out.push((series, vec![s])),
        }
    }
    out
}

/// Sections for what was typed: `10x22` finds `W10x22` too.
fn search(typed: &str) -> Vec<Section> {
    let typed = typed.trim();
    let mut names = ses_shapes::suggest(typed, 60);
    if typed.starts_with(|c: char| c.is_ascii_digit()) {
        for f in ["W", "HSS", "L", "C", "MC", "HP", "S", "M", "Pipe"] {
            names.extend(ses_shapes::suggest(&format!("{f}{typed}"), 12));
        }
    }
    names.iter().filter_map(|n| ses_shapes::find(n)).collect()
}

/// The section's true outline as SVG shapes, `across` inches filling the
/// picture, so sizes beside each other compare.
fn picture(o: &Outline, across: f64) -> String {
    let (w, d) = o.size();
    let (x0, y0) = ((across - w) / 2.0, (across - d) / 2.0);
    let ring = |pts: &[[f64; 2]]| {
        let p: Vec<String> = pts
            .iter()
            .map(|p| format!("{:.3} {:.3}", x0 + p[0], y0 + d - p[1]))
            .collect();
        format!("M{}Z", p.join("L"))
    };
    let path = match (o.corners(), *o) {
        (Some((out, hole)), _) => ring(&out) + &hole.map(|h| ring(&h)).unwrap_or_default(),
        (None, Outline::Round { od, t }) => {
            let circle = |r: f64| {
                let (c, l) = (across / 2.0, across / 2.0 - r);
                format!("M{l:.3} {c:.3}a{r:.3} {r:.3} 0 1 0 {0:.3} 0a{r:.3} {r:.3} 0 1 0 -{0:.3} 0Z", 2.0 * r)
            };
            circle(od / 2.0) + &circle(od / 2.0 - t)
        }
        _ => String::new(),
    };
    format!(r#"<path fill-rule="evenodd" d="{path}"/>"#)
}

fn biggest(l: &[Section]) -> f64 {
    l.iter()
        .map(|s| s.outline.size())
        .map(|(w, d)| w.max(d))
        .fold(1.0, f64::max)
        * 1.04
}

/// A small picture of a generic member or assembly.
fn pictogram(i: usize) -> &'static str {
    match i {
        0 => r#"<path class="side" d="M8 22L50 38V54L8 38Z"/><path class="top" d="M8 22L14 19L56 35L50 38Z"/><path class="side" d="M50 38L56 35V51L50 54Z"/>"#,
        1 => r#"<path class="top" d="M6 34L50 16L58 19L14 37Z"/><path class="side" d="M14 37L58 19V27L14 45Z"/><path class="side" d="M6 34L14 37V45L6 42Z"/>"#,
        2 => r#"<path class="top" d="M26 12L32 9L38 12L32 15Z"/><path class="side" d="M26 12L32 15V55L26 52Z"/><path class="side" d="M32 15L38 12V52L32 55Z"/>"#,
        3 => r#"<path class="top" d="M4 32L32 20L60 32L32 44Z"/><path class="side" d="M4 32L32 44V49L4 37Z"/><path class="side" d="M32 44L60 32V37L32 49Z"/>"#,
        4 => r#"<path class="top" d="M4 40L24 20L60 28L40 48Z"/><path class="side" d="M4 40L40 48V52L4 44Z"/><path class="side" d="M40 48L60 28V32L40 52Z"/>"#,
        6 => r#"<path class="side" d="M12 58V6H52V58H46V12H18V58Z"/><path class="top" d="M18 12H46V58H18Z"/><path class="line" d="M41 35V39M23 17H41V31H23ZM23 38H36V53H23Z"/>"#,
        7 => r#"<path class="side" d="M8 10H56V54H8ZM14 16V48H50V16Z" fill-rule="evenodd"/><path class="line" d="M32 16V48M14 32H50M19 27L26 20M37 27L44 20"/>"#,
        8 => r#"<path class="side" d="M4 6H60V58H46V16H18V58H4Z"/><path class="line" d="M18 58H46"/>"#,
        9 => r#"<path class="side" d="M2 50L32 12L62 50V54H2Z"/><path class="top" d="M20 49V33L25 27H39L44 33V49Z"/><path class="line" d="M32 12V27M20 49L11 40M44 49L53 40"/>"#,
        10 => r#"<path class="side" d="M4 46L24 20L38 52Z"/><path class="top" d="M24 20L46 16L62 38L38 52Z"/>"#,
        11 => r#"<path class="side" d="M4 46L18 18L34 54Z"/><path class="top" d="M18 18L46 10L62 44L34 54Z"/><path class="line" d="M25 16L41 52M32 14L48 49M39 12L55 46"/>"#,
        12 => r#"<path class="side" d="M2 48L32 18L62 48V52H2Z"/><path class="line" d="M2 48H62M17 33L22 48L32 18L42 48L47 33"/>"#,
        13 => r#"<path class="side" d="M6 52V44L42 26V52Z"/><path class="top" d="M4 42L42 23L60 30L22 49Z"/>"#,
        _ => r#"<path class="side" d="M4 34L44 50V58L4 42Z"/><path class="top" d="M4 34L18 28L58 44L44 50Z"/><path class="side" d="M44 50L58 44V52L44 58Z"/><path class="line" d="M11 31V20L51 36V47"/>"#,
    }
}

#[component]
fn ProfileCard(section: Section, across: f64, on: bool, disabled: bool, on_pick: EventHandler<String>) -> Element {
    let name = section.name.clone();
    let tone = if section.family == Family::Lumber { "wood" } else { "steel" };
    let (w, d) = section.outline.size();
    let about = match section.props.weight {
        Some(plf) => format!("{plf} lb/ft"),
        None => format!("{w} × {d}"),
    };
    rsx! {
        button { class: if on { "lib-card on" } else { "lib-card" }, disabled,
            title: "{section.name}: {w:.2} in wide, {d:.2} in deep, area {section.props.area:.2} in². Click in the window to stand it, pull to lay it",
            onclick: move |_| on_pick.call(name.clone()),
            svg { view_box: "0 0 {across} {across}", class: "{tone}", dangerous_inner_html: picture(&section.outline, across) }
            "{section.name}"
            small { "{about}" }
        }
    }
}

/// Profiles by family and size, each drawn as it is.
#[component]
fn Profiles(picked: Option<String>, used: Vec<String>, disabled: bool, on_pick: EventHandler<String>) -> Element {
    let mut typed = use_signal(String::new);
    let mut family = use_signal(|| 0usize);
    let mut series = use_signal(|| None::<String>);
    let shelf = use_memo(move || shelved(FAMILIES[family()].1));
    let found = use_memo(move || if typed().trim().is_empty() { Vec::new() } else { search(&typed()) });
    let is = move |s: &Section| picked.as_deref() == Some(s.name.as_str());
    let used: Vec<Section> = used.iter().filter_map(|n| ses_shapes::find(n)).collect();
    rsx! {
        ses_ui::EngineerInput { compact: true, placeholder: "Find one: W10x22, 10x22, HSS6", text: typed(), on_text: move |t: String| typed.set(t) }
        if !typed.read().trim().is_empty() {
            if found.read().is_empty() {
                p { class: "dw3-note", "No profile is called that." }
            }
            div { class: "lib-grid", style: "margin-top: 8px",
                for s in found.read().iter() {
                    ProfileCard { key: "{s.name}", section: s.clone(), across: biggest(std::slice::from_ref(s)), on: is(s), disabled, on_pick }
                }
            }
        } else {
            if !used.is_empty() {
                h4 { "In this drawing" }
                div { class: "lib-grid",
                    for s in used.iter() {
                        ProfileCard { key: "{s.name}", section: s.clone(), across: biggest(&used), on: is(s), disabled, on_pick }
                    }
                }
            }
            div { class: "lib-fams",
                for (i, (name, _)) in FAMILIES.iter().enumerate() {
                    button { key: "{name}", class: if family() == i { "dw-chip on" } else { "dw-chip" },
                        onclick: move |_| { series.set(None); family.set(i); }, "{name}" }
                }
            }
            div { class: "lib-fams",
                for (name, _) in shelf.read().iter() {
                    {
                        let on = series.read().as_deref() == Some(name);
                        let n = name.clone();
                        rsx! {
                            button { key: "{name}", class: if on { "dw-chip on" } else { "dw-chip" },
                                onclick: move |_| series.set(if on { None } else { Some(n.clone()) }), "{name}" }
                        }
                    }
                }
            }
            for (name, l) in shelf.read().iter().filter(|(n, _)| series.read().as_ref().is_none_or(|s| s == n)) {
                h4 { key: "{name}", "{name}" }
                div { class: "lib-grid",
                    for s in l.iter() {
                        ProfileCard { key: "{s.name}", section: s.clone(), across: biggest(l), on: is(s), disabled, on_pick }
                    }
                }
            }
        }
    }
}

#[component]
fn LibraryCard(take: Taken, picture: usize, note: String, on: bool, disabled: bool, on_take: EventHandler<Taken>) -> Element {
    let t = take.clone();
    rsx! {
        button { class: if on { "lib-card on" } else { "lib-card" }, disabled, title: "{take.hint}",
            onclick: move |_| on_take.call(t.clone()),
            svg { view_box: "0 0 64 64", dangerous_inner_html: pictogram(picture) }
            "{take.label}"
            small { "{note}" }
        }
    }
}

/// Where `detail` fits and nothing joins yet.
fn open_places<'a>(d: &'a DrawnDto, detail: &'a str) -> impl Iterator<Item = &'a JunctionDto> {
    d.junctions
        .iter()
        .filter(move |j| j.connected.is_none() && j.details.iter().any(|o| o.proto == detail))
}

/// Details, and the places in the model each could join.
#[component]
fn Details(project: String, drawn: Option<DrawnDto>, protos: Vec<ProtoDto>, on_changed: EventHandler<()>, on_focus: EventHandler<String>) -> Element {
    let api = use_api();
    let action = use_action();
    let drawn = drawn.unwrap_or_default();
    let mut rows: Vec<(ProtoDto, usize, usize)> = protos
        .into_iter()
        .filter(|p| p.connection)
        .map(|p| {
            let open = open_places(&drawn, &p.id).count();
            let joined = drawn
                .junctions
                .iter()
                .filter(|j| j.connected.as_ref().and_then(|c| c.proto.as_deref()) == Some(p.id.as_str()))
                .count();
            (p, open, joined)
        })
        .collect();
    // What can be used now comes first.
    rows.sort_by_key(|(p, open, joined)| (*open == 0, *joined == 0, p.name.clone()));
    rsx! {
        p { class: "dw3-note", "A detail joins two faces that meet: a floor on a wall's top, a beam on a wall. The model is searched for places each one fits." }
        {action.error()}
        for (p, open, joined) in rows {
            div { key: "{p.id}", class: "dw3-part lib-detail",
                Picture { ids: [Some(p.id.clone()), p.came_from.clone(), p.from.clone()].into_iter().flatten().collect::<Vec<_>>() }
                div {
                    div { class: "dw3-head", strong { "{p.name}" } span { class: "dw3-note", if p.checked { "checked" } else { "unchecked" } } }
                    div { class: "lib-fit",
                        if open > 0 {
                            button { class: "dw-chip", disabled: action.busy(),
                                title: "Join every place it fits that is not joined yet. Each one can be undone.",
                                onclick: {
                                    let (api, project, detail) = (api.clone(), project.clone(), p.id.clone());
                                    move |_| {
                                        let Ok(pid) = project.parse::<NodeRef>() else { return };
                                        let (api, detail) = (api.clone(), detail.clone());
                                        action.run(async move {
                                            let done = join_all(&api, pid, &detail).await;
                                            // Some may be joined even when one was refused.
                                            on_changed.call(());
                                            done
                                        });
                                    }
                                },
                                if open == 1 { "Join the 1 place it fits" } else { "Join all {open} places it fits" }
                            }
                        } else if joined == 0 {
                            span { class: "dw3-note", "Fits nowhere in the model yet" }
                        }
                        if joined > 0 { span { class: "dw3-note", "Joins {joined} now" } }
                    }
                }
            }
            if p.values.iter().any(|v| ses_hardware::Table::of_param(&v.name).is_some()) {
                Connector { key: "{p.id}-table", project: project.clone(), places: drawn.hardware.iter().filter(|h| h.proto == p.id).cloned().collect::<Vec<_>>(), detail: p, on_changed, on_focus }
            }
        }
    }
}

/// The holdown or strap a detail uses: its maker's table, opened on the
/// detail so a pick changes every place it joins, and what is wrong where.
#[component]
fn Connector(project: String, detail: ProtoDto, places: Vec<HardwareDto>, on_changed: EventHandler<()>, on_focus: EventHandler<String>) -> Element {
    let api = use_api();
    let action = use_action();
    let mut open = use_signal(|| false);
    let values: Vec<(String, String)> = detail.values.iter().map(|v| (v.name.clone(), v.text.clone())).collect();
    let Some(table) = table_of(&values) else { return rsx! {} };
    let product = values.iter().find(|(n, _)| n == table.param()).map(|(_, t)| t.clone()).unwrap_or_default();
    let own = places.iter().filter(|p| p.own).count();
    // The worst of the places it joins: the widest floor, the thinnest wall.
    let shared = || places.iter().filter(|p| !p.own);
    let clear = shared().filter_map(|p| p.clear_in).reduce(f64::max);
    let depth = shared().map(|p| p.depth_in).reduce(f64::min);
    // The most any of them is asked to hold, by the walls' checks.
    let checked = shared().filter_map(|p| p.uplift.checked_lb).reduce(f64::max);
    let least = shared().filter_map(|p| p.holds_lb).reduce(f64::min);
    let set = {
        let (id, have) = (detail.id.clone(), values.clone());
        move |(name, text): (String, String)| {
            use ses_system::bigraph::Edit;
            let Ok(pid) = project.parse::<NodeRef>() else { return };
            let edit = if have.iter().any(|(n, _)| *n == name) { Edit::SetValue { name, text } } else { Edit::AddValue { name, text } };
            let (api, body) = (api.clone(), ProtoEditRequest { proto: id.clone(), edit });
            action.run(async move {
                client::edit_proto(&api, pid, &body).await?;
                on_changed.call(());
                Ok(())
            });
        }
    };
    rsx! {
        div { class: "dw3-part lib-connector",
            div { class: "lib-fit",
                strong { "{product}" }
                if let Some(l) = least { span { class: "dw3-note", "holds {lb(l)}" } }
                button { class: if open() { "dw-chip on" } else { "dw-chip" }, onclick: move |_| open.toggle(),
                    if open() { "Close the table" } else { "Pick from the table" } }
            }
            {action.error()}
            if open() {
                p { class: "dw3-note", "A pick here changes the detail everywhere it is used in this project." }
                HardwarePicker { table, values, clear, depth, checked, disabled: action.busy(), on_set: set }
            }
            if own > 0 {
                p { class: "dw3-note", if own == 1 { "1 place has a product of its own" } else { "{own} places have a product of their own" } }
            }
            for h in places.iter().filter(|h| h.uplift.typed_lb.is_none() && h.uplift.checked_lb.is_none()) {
                {
                    let key = h.connection.clone();
                    let why = h.uplift.from.iter().find(|f| f.lb.is_none()).map(|f| format!("{}: {}", f.name.to_lowercase(), f.says.join(", "))).unwrap_or_default();
                    rsx! {
                        div { key: "{key}-uplift", class: "lib-fit",
                            span { class: "dw3-note", "No uplift for {h.on}: {why}" }
                            button { class: "dw-chip", onclick: move |_| on_focus.call(key.clone()), "Show" }
                        }
                    }
                }
            }
            for h in places.iter().filter(|h| !h.wrong.is_empty()) {
                {
                    let key = h.connection.clone();
                    rsx! {
                        div { key: "{key}", class: "lib-fit",
                            span { class: "lib-wrong", "{h.on}: {h.wrong.join(\". \")}" }
                            button { class: "dw-chip", onclick: move |_| on_focus.call(key.clone()), "Show" }
                        }
                    }
                }
            }
        }
    }
}

/// What a detail looks like.
#[component]
fn Picture(ids: Vec<String>) -> Element {
    rsx! { svg { class: "lib-art", view_box: ART, dangerous_inner_html: art(ids.iter().map(String::as_str)) } }
}

fn size(l: ses_units::Length) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial).format(l)
}

/// One detail for pulled pieces: where it is and could be, and its sizes.
#[component]
fn PulledDetail(detail: Detail, pulled: Drawing, disabled: bool, on_edit: EventHandler<Edit>, on_focus: EventHandler<String>) -> Element {
    let mut thick = use_signal(|| size(detail.thick));
    let mut bolt = use_signal(|| size(detail.bolt));
    let mut said = use_signal(|| None::<String>);
    let sizes = (detail.id, detail.thick, detail.bolt);
    use_effect(use_reactive!(|sizes| {
        thick.set(size(sizes.1));
        bolt.set(size(sizes.2));
    }));
    let id = detail.id;
    let open = pulled.places(&detail).len();
    let joints = pulled.joints();
    // Every place on this detail or on one it replaces.
    let mine: Vec<_> = joints.into_iter().filter(|j| pulled.latest(j.detail) == id).collect();
    let joined = mine.len();
    let old = mine.iter().filter(|j| j.old).count();
    let own = mine.iter().filter(|j| j.own).count();
    let typed = move || {
        let read = |t: String| ses_units::parse(t.trim(), ses_units::System::Imperial).map_err(|e| format!("\"{t}\": {e}"));
        Ok::<_, String>((read(thick())?, read(bolt())?))
    };
    let differs = typed().map_or(true, |t| t != (detail.thick, detail.bolt));
    let change = move |_| match typed() {
        Ok((thick, bolt)) => {
            let new = Detail { thick, bolt, ..detail.clone() };
            match new.check() {
                Ok(()) => {
                    said.set(None);
                    on_edit.call(Edit::Change(new));
                }
                Err(e) => said.set(Some(e)),
            }
        }
        Err(e) => said.set(Some(e)),
    };
    rsx! {
        div { class: "dw3-part",
            div { class: "dw3-head", strong { "Cap plate" } span { class: "dw3-note", "sizes not checked" } }
            div { class: "lib-detail",
                Picture { ids: vec!["cap-plate".to_string()] }
                p { class: "dw3-note", "A steel column's end to the bottom of an I-beam. The plate and bolts size themselves from the two shapes." }
            }
            div { class: "lib-fit",
                if open > 0 {
                    button { class: "dw-chip", disabled,
                        title: "Put it everywhere a beam meets a column's end. One Ctrl+Z takes them all back.",
                        onclick: move |_| on_edit.call(Edit::Join(id)),
                        if open == 1 { "Join the 1 place it fits" } else { "Join all {open} places it fits" }
                    }
                } else if joined == 0 {
                    span { class: "dw3-note", "Fits nowhere yet. Lay an I-beam on a steel column's end." }
                }
                if joined > 0 { span { class: "dw3-note", "Joins {joined} now" } }
            }
            div { class: "dw3-row",
                span { "Plate" }
                ses_ui::EngineerInput { compact: true, text: thick(), on_text: move |t: String| thick.set(t) }
            }
            div { class: "dw3-row",
                span { "Bolt" }
                ses_ui::EngineerInput { compact: true, text: bolt(), on_text: move |t: String| bolt.set(t) }
            }
            if differs {
                button { class: "dw-chip", disabled, onclick: change, "Change the detail" }
            }
            if let Some(s) = said() { p { class: "dw3-note", "{s}" } }
            if old > 0 {
                div { class: "lib-fit",
                    span { class: "dw3-note", if old == 1 { "1 place still has the old sizes" } else { "{old} places still have the old sizes" } }
                    button { class: "dw-chip", disabled, onclick: move |_| on_edit.call(Edit::Renew(id)), "Update them" }
                }
            }
            if own > 0 {
                p { class: "dw3-note", if own == 1 { "1 place has a plate thickness of its own" } else { "{own} places have a plate thickness of their own" } }
            }
            for j in mine.iter().filter(|j| j.wrong.is_some()) {
                {
                    let key = ses_draw::drawing::key(j.piece);
                    rsx! {
                        div { key: "{key}", class: "lib-fit",
                            span { class: "lib-wrong", "{j.wrong.clone().unwrap_or_default()}" }
                            button { class: "dw-chip", onclick: move |_| on_focus.call(key.clone()), "Show" }
                        }
                    }
                }
            }
        }
    }
}

/// What the Views tab asks of the window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ViewAsk {
    /// Look through this one, or at its next place.
    Look(u32),
    /// Keep what the window shows: a new view, or in place of this one.
    Keep(Option<u32>),
}

/// What a kept view goes along with, in words.
fn held_to(d: &Drawing, v: &View) -> String {
    match v.to {
        Holds::Ground => "Stays where it is".into(),
        Holds::Face(on) => {
            let name = d.get(on.piece).map(|p| p.name()).unwrap_or_default();
            format!("Goes along with this {name}")
        }
        Holds::Detail(id) => {
            let name = d.detail(id).map(|d| d.name.clone()).unwrap_or_default();
            match d.spots(v).len() {
                1 => format!("Every {name}: 1 place"),
                n => format!("Every {name}: {n} places"),
            }
        }
    }
}

/// One kept view (ADR 0145).
#[component]
fn KeptView(view: View, pulled: Drawing, disabled: bool, on_edit: EventHandler<Edit>, on_view: EventHandler<ViewAsk>) -> Element {
    let id = view.id;
    let mut name = use_signal(|| view.name.clone());
    let was = view.name.clone();
    use_effect(use_reactive!(|was| name.set(was)));
    let held = held_to(&pulled, &view);
    let detail = match view.to {
        Holds::Face(on) => pulled.get(on.piece).and_then(|p| p.detail()).and_then(|d| pulled.detail(d)).map(|d| d.name.clone()),
        _ => None,
    };
    let renamed = name().trim() != view.name && !name().trim().is_empty();
    rsx! {
        div { class: "dw3-part",
            div { class: "dw3-row", style: "display: flex",
                input { value: "{name}", disabled, maxlength: 80, "aria-label": "Name of the view", oninput: move |e| name.set(e.value()) }
                if renamed {
                    button { class: "dw-chip", disabled, onclick: move |_| on_edit.call(Edit::NameView(id, name())), "Rename" }
                }
            }
            span { class: "dw3-note", "{held}" }
            div { class: "lib-fit",
                button { class: "dw-chip", disabled, title: "Again for the next place", onclick: move |_| on_view.call(ViewAsk::Look(id)), "Look" }
                button { class: "dw-chip", disabled, title: "Change this view to what the window shows", onclick: move |_| on_view.call(ViewAsk::Keep(Some(id))), "Set to this" }
                if let Some(d) = detail {
                    button { class: "dw-chip", disabled, title: "The detail carries this view wherever it is used, and B goes to it", onclick: move |_| on_edit.call(Edit::ViewEverywhere(id)), "Use at every {d}" }
                }
                button { class: "dw-chip", disabled, onclick: move |_| on_edit.call(Edit::DropView(id)), "Take out" }
            }
        }
    }
}

/// Kept views: cameras that go along with what they look at (ADR 0145).
#[component]
fn Views(pulled: Drawing, disabled: bool, on_edit: EventHandler<Edit>, on_view: EventHandler<ViewAsk>) -> Element {
    let mut fitted = pulled;
    fitted.fit();
    rsx! {
        button { class: "dw-chip", disabled, onclick: move |_| on_view.call(ViewAsk::Keep(None)), "Keep this view" }
        p { class: "dw3-note", "A view is held to what is in the middle of the picture. When that moves, the view goes along." }
        for v in fitted.views.clone() {
            KeptView { key: "{v.id}", view: v, pulled: fitted.clone(), disabled, on_edit, on_view }
        }
    }
}

/// Details that join the faces of pulled pieces (ADR 0134).
#[component]
fn PulledDetails(pulled: Drawing, disabled: bool, on_edit: EventHandler<Edit>, on_focus: EventHandler<String>) -> Element {
    let mut fitted = pulled;
    fitted.fit();
    rsx! {
        h4 { "Shapes you pulled" }
        for d in fitted.offered() {
            PulledDetail { key: "{d.name}{d.was.unwrap_or(d.id)}", detail: d, pulled: fitted.clone(), disabled, on_edit, on_focus }
        }
    }
}

/// Join every open place `detail` fits, one after another: joining one can
/// change the others, so each is read from the model as it then is.
async fn join_all(api: &ses_ui::ApiClient, project: NodeRef, detail: &str) -> Result<(), ses_ui::ApiError> {
    let mut d = client::drawn_model(api, project).await?;
    let most = open_places(&d, detail).count();
    for _ in 0..most {
        let Some(j) = open_places(&d, detail).next().cloned() else { break };
        let body = ConnectRequest {
            revision: d.revision,
            detail: detail.to_string(),
            a: j.a,
            a_port: j.a_port,
            b: j.b,
            b_port: j.b_port,
        };
        d = client::connect(api, project, &body).await?;
    }
    Ok(())
}

/// The shelves, and the one open.
#[component]
pub fn Library(
    project: String,
    /// Whether the window can take something now.
    ready: bool,
    /// The window shows the project's model (else a loose drawing).
    in_model: bool,
    /// The profile in hand, when that is what is out.
    profile: Option<String>,
    /// Profiles the drawing already has.
    used: Vec<String>,
    /// The drawing pulled in the window.
    pulled: Option<Drawing>,
    /// The member or assembly in hand, when that is what is out.
    system: Option<String>,
    drawn: Option<DrawnDto>,
    protos: Vec<ProtoDto>,
    on_profile: EventHandler<String>,
    on_system: EventHandler<Taken>,
    /// Join pulled pieces, or change how they are joined.
    on_edit: EventHandler<Edit>,
    /// Look through a kept view, or keep one.
    on_view: EventHandler<ViewAsk>,
    /// Look at a piece.
    on_focus: EventHandler<String>,
    on_changed: EventHandler<()>,
    /// The shelf open.
    show: Signal<Shelf>,
    /// Which shelves there are here, in order.
    shelves: Vec<Shelf>,
) -> Element {
    let mut show = show;
    let open = if shelves.contains(&show()) { show() } else { shelves.first().copied().unwrap_or(Shelf::Profiles) };
    let own: Vec<(usize, Taken, String, usize)> = protos
        .iter()
        .filter(|p| !p.connection && !p.id.starts_with("generic/"))
        .filter_map(|p| {
            let note = if p.own { "this project" } else { "office" };
            Some((generic_of(&p.kind), taken(p)?, note.to_string(), picture_of(p)))
        })
        .collect();
    rsx! {
        style { {LIBRARY_CSS} }
        style { {ART_CSS} }
        style { {crate::hardware_panel::HARDWARE_CSS} }
        div { class: "dw3-side",
            if shelves.len() > 1 {
                div { class: "lib-tabs",
                    for (s, label) in SHELVES.into_iter().filter(|(s, _)| shelves.contains(s)) {
                        button { key: "{label}", class: if open == s { "on" } else { "" }, onclick: move |_| show.set(s), "{label}" }
                    }
                }
            }
            match open {
                Shelf::Profiles => rsx! {
                    Profiles { picked: profile.clone(), used: used.clone(), disabled: !ready, on_pick: on_profile }
                },
                shelf @ (Shelf::Members | Shelf::Assemblies) => rsx! {
                    h4 { "Generic" }
                    p { class: "dw3-note", "A see-through box at the office's usual size. Say what it is made of later." }
                    div { class: "lib-grid",
                        for (i, (id, label, tool, hint)) in GENERIC.into_iter().enumerate().filter(|(i, _)| shelf_of(*i) == shelf) {
                            LibraryCard { key: "{id}", picture: i, note: if id == "generic/roof" { "flat" } else { "" }, on: system.as_deref() == Some(id), disabled: !ready, on_take: on_system,
                                take: Taken { proto: id.to_string(), label: label.to_string(), tool, hint, opening: None } }
                        }
                    }
                    for (i, (_, label, ..)) in GENERIC.into_iter().enumerate().filter(|(i, _)| shelf_of(*i) == shelf) {
                        if own.iter().any(|o| o.0 == i) {
                            h4 { key: "{label}", "{label}s" }
                            div { class: "lib-grid",
                                for (_, t, note, picture) in own.iter().filter(|o| o.0 == i) {
                                    LibraryCard { key: "{t.proto}", picture: *picture, note: note.clone(), on: system.as_deref() == Some(t.proto.as_str()), disabled: !ready, on_take: on_system, take: t.clone() }
                                }
                            }
                        }
                    }
                    if shelf == Shelf::Assemblies && own.iter().any(|o| o.0 >= DOOR) {
                        h4 { "Doors and windows" }
                        p { class: "dw3-note", "They go in a wall you have drawn. Its framing fits around them." }
                        div { class: "lib-grid",
                            for (i, t, note, _) in own.iter().filter(|o| o.0 >= DOOR) {
                                LibraryCard { key: "{t.proto}", picture: *i, note: note.clone(), on: system.as_deref() == Some(t.proto.as_str()), disabled: !ready, on_take: on_system, take: t.clone() }
                            }
                        }
                    }
                    details {
                        summary { "Make and change them" }
                        crate::library_panel::LibraryPanel { project: project.clone(), protos: protos.clone(), on_changed }
                    }
                },
                Shelf::Details => rsx! {
                    if let Some(p) = pulled.clone() {
                        PulledDetails { pulled: p, disabled: !ready, on_edit, on_focus }
                    }
                    if in_model {
                        h4 { "Members and assemblies" }
                        Details { project: project.clone(), drawn: drawn.clone(), protos: protos.clone(), on_changed, on_focus }
                    }
                },
                Shelf::Views => rsx! {
                    Views { pulled: pulled.clone().unwrap_or_default(), disabled: !ready, on_edit, on_view }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_profile_is_on_a_shelf_once() {
        let on: Vec<String> = FAMILIES
            .iter()
            .flat_map(|(_, f)| shelved(*f))
            .flat_map(|(_, l)| l)
            .map(|s| s.name)
            .collect();
        let mut one = on.clone();
        one.sort();
        one.dedup();
        assert_eq!(on.len(), one.len());
        assert_eq!(on.len(), ses_shapes::steel().len() + ses_shapes::lumber_names().len());
        let w = shelved(FAMILIES[0].1);
        // Square tubes are a shelf of their own.
        let names = |i: usize| shelved(FAMILIES[i].1).into_iter().flat_map(|(_, l)| l).map(|s| s.name).collect::<Vec<_>>();
        assert!(names(1).iter().any(|n| n == "HSS6x6x1/4") && !names(1).iter().any(|n| n == "HSS6x4x1/4"));
        assert!(names(2).iter().any(|n| n == "HSS6x4x1/4") && !names(2).iter().any(|n| n == "HSS6x6x1/4"));
        assert!(w.iter().find(|(n, _)| n == "W10").unwrap().1.iter().any(|s| s.name == "W10x22"));
    }

    #[test]
    fn a_size_alone_finds_the_shape() {
        assert!(search("10x22").iter().any(|s| s.name == "W10x22"));
        assert!(search("2x10").iter().any(|s| s.name == "2x10"));
        assert!(search("nonsense").is_empty());
    }

    #[test]
    fn members_and_assemblies_have_their_own_shelves() {
        let on = |s: Shelf| (0..GENERIC.len()).filter(|i| shelf_of(*i) == s).map(|i| GENERIC[i].1).collect::<Vec<_>>();
        assert_eq!(on(Shelf::Members), ["Beam", "Column", "Footing"]);
        assert_eq!(on(Shelf::Assemblies), ["Wall", "Floor", "Roof"]);
    }

    #[test]
    fn each_is_drawn_by_its_own_gesture() {
        let p = |kind: &str, by: &str| ProtoDto {
            own: false,
            came_from: None,
            office_changed: false,
            id: "x".into(),
            name: "X".into(),
            kind: kind.into(),
            draw_by: by.into(),
            from: None,
            connection: false,
            checked: true,
            values: Vec::new(),
            ports: Vec::new(),
        };
        let tool = |kind, by| taken(&p(kind, by)).map(|t| t.tool);
        assert_eq!(tool("wall", "path"), Some("path"));
        assert_eq!(tool("system/beam", "path"), Some("line"));
        assert_eq!(tool("system/column", "point"), Some("point"));
        assert_eq!(tool("floor/deck", "polygon"), Some("outline"));
        assert_eq!(tool("connection", "ports"), None);
    }

    #[test]
    fn a_door_is_placed_by_its_rough_opening_and_is_not_a_wall() {
        let all = ses_system::builtin_protos().unwrap();
        let mut seen = 0;
        for id in all.protos.keys() {
            let r = all.resolve(id).unwrap();
            if r.draw_by.as_deref() != Some("opening") {
                continue;
            }
            seen += 1;
            let values = r.params.iter().map(|p| suite_draft::dto::ProtoValueDto { name: p.item.name.clone(), text: p.item.text.clone(), from: String::new() }).collect();
            let p = ProtoDto {
                own: false,
                came_from: None,
                office_changed: false,
                id: id.as_str().into(),
                name: r.name.clone(),
                kind: r.kind.as_str().into(),
                draw_by: "opening".into(),
                from: None,
                connection: false,
                checked: true,
                values,
                ports: Vec::new(),
            };
            assert!(generic_of(&p.kind) >= DOOR, "{}", p.kind);
            let t = taken(&p).unwrap();
            let o = t.opening.unwrap();
            assert_eq!(t.tool, "opening");
            // Heads line up at 6'-10 1/2".
            assert!(o.width_in >= 34.0 && (o.sill_in + o.height_in - 82.5).abs() < 1e-6 && o.pack_in >= 3.0, "{o:?}");
        }
        assert_eq!(seen, 7);
    }

    #[test]
    fn a_roof_with_a_pitch_shows_its_shape_and_a_command_draws_the_usual_two() {
        let all = ses_system::builtin_protos().unwrap();
        let dto = |id: &str| {
            let r = all.resolve(&ses_system::ProtoRef::new(id)).unwrap();
            ProtoDto {
                own: false,
                came_from: None,
                office_changed: false,
                id: id.into(),
                name: r.name.clone(),
                kind: r.kind.as_str().into(),
                draw_by: r.draw_by.clone().unwrap(),
                from: None,
                connection: false,
                checked: true,
                values: r.params.iter().map(|p| suite_draft::dto::ProtoValueDto { name: p.item.name.clone(), text: p.item.text.clone(), from: String::new() }).collect(),
                ports: Vec::new(),
            }
        };
        let shapes = ["gable-attic-trusses", "hip-rafters", "gable-rafters", "gable-trusses", "shed-rafters"];
        for (i, shape) in shapes.into_iter().enumerate() {
            assert_eq!(picture_of(&dto(&format!("roof/{shape}"))), ATTIC + i, "{shape}");
        }
        assert_eq!(picture_of(&dto("roof/hip-trusses")), ATTIC + 1);
        for (id, label) in SLOPED {
            let (p, b) = (dto(id), built(id).unwrap());
            assert_eq!((b.label.as_str(), b.tool, b.hint), (p.name.as_str(), "outline", taken(&p).unwrap().hint), "{label}");
        }
    }
}
