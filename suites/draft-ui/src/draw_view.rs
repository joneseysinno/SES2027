//! The drawing view (ADR 0020): where a drafter draws, not a sheet viewer.
//!
//! Storeys are translucent tabs down the left. The middle is the storey's
//! plan; click to select, drag a grip to change an assembly's size, or pick
//! a tool and click to place a piece (it lands as relationships, never as a
//! coordinate). The right side is the library (assemblies, elements,
//! details) and the selected thing's numbers.

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::document;
use dioxus::prelude::*;
use serde::Deserialize;
use ses_criteria::parts::Structure;
use ses_framing::detail::DETAILS;
use ses_ports::NodeRef;
use ses_ui::{Banner, Button, SaveState, Tone, share_pick, use_doc, use_get, use_shared_pick};
use suite_draft::client;
use suite_draft::dto::{BuildingEdit, LibraryEntry, TreeDto};
use suite_draft::expr::ft_in;
use suite_draft::tree::draw::{self, Level, ROOFS};
use suite_draft::tree::{DetailNode, Source, Tree};

use crate::building::{pick_channel, spec, stored, structure_of};

const JS: &str = include_str!("draw_view.js");

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool {
    Select,
    BeamNs,
    BeamEw,
    Joists,
}

impl Tool {
    fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::BeamNs => "Beam (north-south)",
            Tool::BeamEw => "Beam (east-west)",
            Tool::Joists => "Joist bay",
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Tool::Select => "Click to select. Drag a blue grip to change a size.",
            Tool::BeamNs | Tool::BeamEw => {
                "Click on the floor where the beam's centre line goes. It is placed as an offset from the floor's face, not a coordinate."
            }
            Tool::Joists => {
                "Click between two supports (rims or beams) to fill that bay with joists."
            }
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Msg {
    Click {
        id: String,
        x: f64,
        y: f64,
    },
    Grip {
        part: String,
        key: String,
        value: f64,
    },
}

#[component]
pub fn DrawView(project: NodeRef) -> Element {
    let doc = use_doc(Some(suite_draft::keys::tree(project)), move || {
        spec(project)
    });
    let library = use_get::<Vec<LibraryEntry>>(client::library_path);
    let channel = pick_channel(project);
    let mut picked = use_shared_pick(channel.clone());
    let mut storey = use_signal(String::new);
    let mut tool = use_signal(|| Tool::Select);
    let mut message = use_signal(|| None::<(Tone, String)>);

    // The latest building and storey, for the message handler.
    let latest: Rc<RefCell<Option<(Structure, Tree, String)>>> =
        use_hook(|| Rc::new(RefCell::new(None)));
    {
        let latest = latest.clone();
        let channel = channel.clone();
        use_hook(move || {
            let mut ev = document::eval(&format!(
                "{JS}\nwindow.sesDraw.send = function (m) {{ dioxus.send(m); }};\nawait new Promise(function () {{}});"
            ));
            spawn(async move {
                while let Ok(m) = ev.recv::<serde_json::Value>().await {
                    let Ok(m) = serde_json::from_value::<Msg>(m) else {
                        continue;
                    };
                    let Some(doc) = doc else { continue };
                    let Some((s, t, at)) = latest.borrow().clone() else {
                        continue;
                    };
                    match m {
                        Msg::Click { id, x, y } => match tool() {
                            Tool::Select => {
                                share_pick(&channel, &id);
                                picked.set(id);
                            }
                            tl => {
                                let r = t.solve(&s);
                                let mut t2 = t.clone();
                                let placed = match tl {
                                    Tool::BeamNs => {
                                        draw::place_beam(&mut t2, &s, &r, &at, [x, y], true)
                                    }
                                    Tool::BeamEw => {
                                        draw::place_beam(&mut t2, &s, &r, &at, [x, y], false)
                                    }
                                    _ => draw::place_joists(&mut t2, &s, &r, &at, [x, y]),
                                };
                                match placed {
                                    Ok(id) => {
                                        doc.edit(|d| d.tree = t2.clone());
                                        share_pick(&channel, &id);
                                        picked.set(id);
                                        message.set(None);
                                    }
                                    Err(e) => message.set(Some((Tone::Warn, e))),
                                }
                            }
                        },
                        Msg::Grip { part, key, value } => {
                            building_edit(doc, project, part, key, value);
                        }
                    }
                }
            });
        });
    }

    let Some(doc) = doc else { return rsx! {} };
    let dto: TreeDto = match (doc.get(), doc.status()) {
        (Some(d), _) => d,
        (None, SaveState::Failed(message)) => return rsx! { Banner { tone: Tone::Bad, message } },
        (None, _) => return rsx! { div { class: "loading", "Loading the building…" } },
    };
    let Some(s) = structure_of(&dto) else {
        return rsx! { Banner { tone: Tone::Info, message: "This project has no building yet: draw its assemblies on the criteria geometry screen first.".to_string() } };
    };
    let can = dto.can_edit;
    let tree = dto.tree.clone();
    let solved = tree.solve(&s);
    let tabs = draw::storeys(&s, &solved);
    let at = {
        let cur = storey();
        if tabs.iter().any(|t| t.id == cur) {
            cur
        } else {
            tabs.iter()
                .find(|t| t.level == Level::Floor)
                .or(tabs.first())
                .map(|t| t.id.clone())
                .unwrap_or_default()
        }
    };
    *latest.borrow_mut() = Some((s.clone(), tree.clone(), at.clone()));
    let pick = picked();
    let level = tabs.iter().find(|t| t.id == at).map(|t| t.level);
    let view = draw::plan(&tree, &solved, &at);
    let grips = if can {
        draw::grips(&s, &solved, &pick)
    } else {
        Vec::new()
    };
    let svg = draw::plan_svg(&view, (!pick.is_empty()).then_some(pick.as_str()), &grips);
    let entries: Vec<LibraryEntry> = match &*library.read() {
        Some(Ok(l)) => l.clone(),
        _ => Vec::new(),
    };
    // Assembly templates that fit the picked assembly, or this storey's.
    let target = if s.part(&pick).is_some() {
        pick.clone()
    } else if at != ROOFS {
        at.clone()
    } else {
        String::new()
    };
    let fitting: Vec<LibraryEntry> = entries
        .iter()
        .filter(|e| !target.is_empty() && e.template.stand_ins(&s, &target).is_ok())
        .cloned()
        .collect();
    let props = draw::props(&s, &pick);
    let node = tree.node(&pick).cloned();
    let floor_tools = level == Some(Level::Floor) && can;
    let cur_tool = tool();
    rsx! {
        div { class: "dv",
            div { class: "dv-tabs",
                for t in tabs.iter() {
                    button { key: "{t.id}", class: if t.id == at { "dv-tab on" } else { "dv-tab" },
                        onclick: { let id = t.id.clone(); move |_| { storey.set(id.clone()); tool.set(Tool::Select); } },
                        span { "{t.label}" }
                    }
                }
            }
            div { class: "dv-main",
                div { class: "dv-tools",
                    for tl in [Tool::Select, Tool::BeamNs, Tool::BeamEw, Tool::Joists] {
                        if tl == Tool::Select || floor_tools {
                            button { key: "{tl.label()}", class: if tl == cur_tool { "dw-chip on" } else { "dw-chip" },
                                onclick: move |_| tool.set(tl), "{tl.label()}" }
                        }
                    }
                    span { class: "muted dv-hint", "{cur_tool.hint()}" }
                }
                if let Some((tone, m)) = message() {
                    Banner { tone, message: m }
                }
                div { id: "draw-host", class: if cur_tool == Tool::Select { "dv-plan" } else { "dv-plan placing" }, dangerous_inner_html: "{svg}" }
            }
            div { class: "dv-side",
                h4 { "Library" }
                if can {
                    div { class: "dv-group", "Assemblies" }
                    if fitting.is_empty() {
                        p { class: "muted", "Select a floor or roof to see the framing that fits it." }
                    }
                    for e in fitting {
                        div { key: "{e.source()}", class: "dv-item",
                            span { class: "dv-sw asm" }
                            span { class: "bd-grow", "{e.template.name}" }
                            Button { small: true, ghost: true, onclick: { let e = e.clone(); let b = s.clone(); let target = target.clone(); move |_| {
                                let (e, b, target) = (e.clone(), b.clone(), target.clone());
                                doc.edit(|d| { let _ = e.template.apply(&mut d.tree, &b, &target, Source::Template, &e.source()); });
                            } }, "Apply" }
                        }
                    }
                    div { class: "dv-group", "Elements" }
                    if floor_tools {
                        for tl in [Tool::BeamNs, Tool::BeamEw, Tool::Joists] {
                            div { key: "{tl.label()}", class: "dv-item",
                                span { class: "dv-sw el" }
                                span { class: "bd-grow", "{tl.label()}" }
                                Button { small: true, ghost: tl != cur_tool, onclick: move |_| tool.set(tl), "Place" }
                            }
                        }
                    } else {
                        p { class: "muted", "Pick a floor tab to place beams and joists." }
                    }
                    div { class: "dv-group", "Details" }
                    if node.is_some() {
                        for d in DETAILS.iter() {
                            div { key: "{d.key}", class: "dv-item",
                                span { class: "dv-sw det" }
                                span { class: "bd-grow", "{d.name}" }
                                Button { small: true, ghost: true, onclick: { let pick = pick.clone(); let b = s.clone(); move |_| {
                                    let (pick, key, b) = (pick.clone(), d.key.to_string(), b.clone());
                                    doc.edit(|doc| add_detail(&mut doc.tree, &b, &pick, &key));
                                } }, "Add" }
                            }
                        }
                    } else {
                        p { class: "muted", "Select a member to add a detail where it meets the next one." }
                    }
                }
                h4 { "Selected" }
                if pick.is_empty() {
                    p { class: "muted", "Nothing. Click something on the plan." }
                } else {
                    p { b { "{tree.label_of(&pick, &s)}" } }
                    for pr in props {
                        PropRow { key: "{pr.part}/{pr.key}", prop: pr, can, project }
                    }
                    if let Some(n) = node {
                        p { class: "muted", "{n.kind.label()} · {n.spec}" }
                        if let Some(m) = solved.members.get(&n.id) {
                            p { class: "muted", {member_line(m)} }
                        }
                        for f in solved.flags_for(&n.id) {
                            p { class: "bd-flag", "{f.text}" }
                        }
                        p { class: "muted", "Open the node editor to see what places it and change its relationships." }
                        if can {
                            Button { small: true, danger: true, onclick: { let id = n.id.clone(); move |_| {
                                let id = id.clone();
                                doc.edit(|d| d.tree.remove(&id));
                                picked.set(String::new());
                            } }, "Remove" }
                        }
                    }
                }
            }
        }
    }
}

/// A detail at the picked member's first joint.
fn add_detail(t: &mut Tree, s: &Structure, member: &str, key: &str) {
    let Some(n) = t.node(member) else { return };
    let parent = n.parent.clone();
    let at: Vec<String> = t
        .links
        .iter()
        .find(|l| l.node == member && l.rel.joint().is_some())
        .map(|l| {
            let mut at = vec![l.node.clone()];
            for f in l.rel.faces() {
                if !at.contains(&f.node) {
                    at.push(f.node.clone());
                }
            }
            at
        })
        .unwrap_or_else(|| vec![member.to_string()]);
    let id = t.next_id(&format!("{parent}.detail"), s);
    t.details.push(DetailNode {
        id,
        name: String::new(),
        parent,
        key: key.into(),
        at,
        fastener: String::new(),
    });
}

fn building_edit(
    doc: ses_ui::Doc<TreeDto>,
    project: NodeRef,
    part: String,
    key: String,
    value: f64,
) {
    let body = BuildingEdit { part, key, value };
    doc.command(move |api, _| {
        let body = body.clone();
        async move { Ok(stored(client::edit_building(&api, project, &body).await?)) }
    });
}

/// One number of the selected assembly.
#[component]
fn PropRow(prop: draw::Prop, can: bool, project: NodeRef) -> Element {
    let doc = use_doc(Some(suite_draft::keys::tree(project)), move || {
        spec(project)
    });
    let shown = match prop.unit {
        "ft" => ft_in(prop.value * 12.0),
        "in12" => format!("{}:12", trim(prop.value)),
        _ => trim(prop.value),
    };
    let hint = match prop.unit {
        "ft" => "feet, e.g. 38 or 38.5",
        "in12" => "rise in 12, e.g. 8",
        _ => "",
    };
    rsx! {
        label { class: "dv-prop",
            span { "{prop.label}" }
            ses_ui::EngineerInput { compact: true, value: Some(prop.value), unit: if prop.unit == "ft" { "ft" } else { "" },
                title: "{hint}", disabled: !can, live: false,
                on_value: move |v: Option<f64>| {
                    // Lengths read like any other (38'-6", 462 in); unreadable
                    // text stays red in the box instead of being ignored.
                    if let (Some(v), Some(doc)) = (v, doc) {
                        building_edit(doc, project, prop.part.clone(), prop.key.clone(), v);
                    }
                } }
            span { class: "muted", "{shown}" }
            if !prop.note.is_empty() { span { class: "dv-note", "{prop.note}" } }
        }
    }
}

fn trim(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn member_line(m: &suite_draft::tree::Member) -> String {
    let mut out = format!("{} long", ft_in((m.end - m.start) * 12.0));
    if m.stations.len() > 1 {
        out.push_str(&format!(", {} of them", m.stations.len()));
        if let Some(x) = m.spacing {
            out.push_str(&format!(" at {}\" o.c.", trim(x)));
        }
    }
    out
}
