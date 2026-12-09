//! The node tree editor (ADR 0018), made to sit in a window of its own.
//!
//! Left: the containment tree (building > assemblies > elements > parts),
//! with a count of what each node still needs. Middle: the canvas (ADR
//! 0019), Blender-style: one scope of the place graph at a time, value
//! edges, relationship edges and hubs, higraph regions; Tab goes in.
//! Right: the side panel for the picked node (its sizes, numbers and
//! relationships as sentences), a region or a function node, with a plan
//! or section preview.
//!
//! Nothing here holds a position. Every edit changes the tree document,
//! which saves itself; the sheets window follows through the change feed.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_criteria::parts::{PartKind, Structure};
use ses_ports::NodeRef;
use ses_ui::{
    Badge, Banner, Button, SaveState, Tone, share_pick, use_doc, use_get, use_shared_pick,
};
use suite_draft::client;
use suite_draft::dto::LibraryEntry;
use suite_draft::expr::ft_in;
use suite_draft::tree::sheet::{floor_framing_plan, roof_framing_plan, section};
use suite_draft::tree::svg::view_svg;
use suite_draft::tree::{
    Face, FaceRef, Kind, Link, Node, Props, Rel, Role, Source, Template, Tree, face,
};

use dioxus::document;
use suite_draft::tree::canvas::{BUILDING, Canvas, EditorView, canvas_svg};

use crate::building::{SolvedView, pick_channel, spec, structure_of};

/// The editor as a window's whole content.
#[component]
pub fn NodeEditorWindow(project: NodeRef) -> Element {
    rsx! {
        style { {crate::BUILDING_CSS} }
        div { class: "ne-window",
            NodeEditor { project }
        }
    }
}

#[component]
pub fn NodeEditor(project: NodeRef) -> Element {
    let doc = use_doc(Some(suite_draft::keys::tree(project)), move || {
        spec(project)
    });
    let library = use_get::<Vec<LibraryEntry>>(client::library_path);
    let channel = pick_channel(project);
    let mut picked = use_shared_pick(channel.clone());
    let mut scope_sig = use_signal(|| BUILDING.to_string());
    // Values show as chips on their sockets until the wires are turned on.
    let mut hide = use_signal(|| std::collections::BTreeSet::<&'static str>::from(["val"]));
    let mut pending = use_signal(|| None::<crate::canvas_view::Wire>);
    let Some(doc) = doc else { return rsx! {} };
    let dto = match (doc.get(), doc.status()) {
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
    let entries: Vec<LibraryEntry> = match &*library.read() {
        Some(Ok(l)) => l.clone(),
        _ => Vec::new(),
    };
    let pick = picked();
    let ch2 = channel.clone();
    let on_pick = EventHandler::new(move |id: String| {
        share_pick(&ch2, &id);
        picked.set(id);
    });
    let edit = EventHandler::new(move |f: TreeEdit| doc.edit(|d| (f.0)(&mut d.tree)));

    // Every face a relationship may name: the building's assemblies and the
    // tree's nodes.
    let mut targets: Vec<(String, String)> = s
        .parts
        .iter()
        .map(|p| {
            (
                p.id.clone(),
                format!(
                    "{} ({})",
                    if p.name.is_empty() { &p.id } else { &p.name },
                    p.kind.label().to_lowercase()
                ),
            )
        })
        .collect();
    targets.extend(
        tree.nodes
            .iter()
            .map(|n| (n.id.clone(), format!("{} ({})", n.label(), n.id))),
    );

    let flags_total = solved.flags.len();
    // The canvas scope: the building, or an assembly or node it is inside.
    let scope = scope_sig();
    let scope = if scope == BUILDING || s.part(&scope).is_some() || tree.node(&scope).is_some() {
        scope
    } else {
        BUILDING.to_string()
    };
    let canvas = tree.canvas(&s, &solved, &scope, &dto.view);
    let svg = canvas_svg(
        &canvas,
        if pick.is_empty() {
            None
        } else {
            Some(pick.as_str())
        },
    );
    let view_edit = EventHandler::new(move |f: ViewEdit| doc.edit(|d| (f.0)(&mut d.view)));
    let hidden = hide();
    rsx! {
        div { class: "ne-head",
            h2 { "Node editor" }
            {doc.status_bar()}
            span { class: "muted", "{tree.nodes.len()} nodes, {tree.links.len()} relationships, {tree.regions.len()} regions, {tree.values.len()} functions" }
            if flags_total > 0 {
                Badge { tone: Tone::Warn, text: format!("{flags_total} to place") }
            } else {
                Badge { tone: Tone::Ok, text: "Everything placed".to_string() }
            }
        }
        if !can {
            Banner { tone: Tone::Info, message: "You can look but not change this building.".to_string() }
        }
        div { class: "ne-bar",
            for (i, (id, label)) in canvas.path.iter().enumerate() {
                if i > 0 { span { key: "sep{id}", class: "ne-crumb-sep", "▸" } }
                button { class: if *id == scope { "ne-crumb on" } else { "ne-crumb" },
                    onclick: { let id = id.clone(); move |_| scope_sig.set(id.clone()) }, "{label}" }
            }
            span { class: "bd-grow" }
            for (k, label) in [("rel", "Relationships"), ("val", "Values"), ("region", "Regions")] {
                button { key: "{k}", class: if hidden.contains(k) { "dw-chip" } else { "dw-chip on" },
                    onclick: move |_| { let mut h = hide(); if !h.remove(k) { h.insert(k); } hide.set(h); }, "{label}" }
            }
            Button { small: true, ghost: true, onclick: { let scope = scope.clone(); move |_| { let sc = scope.clone(); view_edit.call(ViewEdit(std::rc::Rc::new(move |v: &mut EditorView| v.clear(&sc)))) } }, "Reset layout" }
            Button { small: true, ghost: true, onclick: move |_| { document::eval("window.sesNE && window.sesNE.home();"); }, "Frame all" }
        }
        div { class: "ne-grid2",
            div { class: "ne-tree",
                TreeOutline { tree: tree.clone(), building: s.clone(), solved: SolvedView(solved.clone()), picked: pick.clone(), on_pick }
            }
            crate::canvas_view::CanvasHost {
                svg: svg.clone(),
                hide: hidden.iter().map(|x| format!("hide-{x}")).collect::<Vec<_>>().join(" "),
                canvas: CanvasView(canvas.clone()),
                tree: tree.clone(),
                building: s.clone(),
                can,
                edit,
                view_edit,
                on_pick,
                on_scope: move |id: String| scope_sig.set(id),
                pending,
            }
            div { class: "ne-card",
                crate::canvas_view::AddBar { scope: scope.clone(), tree: tree.clone(), building: s.clone(), picked: pick.clone(), can, edit, on_pick }
                if let Some(w) = pending() {
                    crate::canvas_view::WireCard { wire: w, tree: tree.clone(), building: s.clone(), edit, on_done: move |_| pending.set(None) }
                }
                if pick.is_empty() {
                    p { class: "muted", "Read the canvas left to right: what a thing needs comes in on its left (its run, across and vertical slots, its sizes), what it offers goes out on its right (its faces). Relationships are the green verb nodes between them. Click a node to edit it; double-click or Tab to go inside; Shift Tab goes up. Drag a face from the right of one node onto a slot or a verb on the left of another to relate them." }
                } else if let Some(id) = pick.strip_prefix("region:") {
                    crate::canvas_view::RegionCard { key: "{pick}", id: id.to_string(), tree: tree.clone(), building: s.clone(), can, edit, on_pick }
                } else if let Some(i) = pick.strip_prefix("rel:").and_then(|i| i.parse::<usize>().ok()) {
                    if let Some(link) = tree.links.get(i).cloned() {
                        div { key: "{pick}",
                        h3 { "{link.rel.label()}" }
                        p { class: "muted", "Places "
                            button { class: "ne-mini", onclick: { let n = link.node.clone(); move |_| on_pick.call(n.clone()) }, "{tree.node(&link.node).map(|n| n.label().to_string()).unwrap_or(link.node.clone())}" }
                            " (sets its {link.rel.fixes()})." }
                        RelRow { index: i, link: link.clone(), targets: targets.clone(), can, edit, on_pick }
                        }
                    } else {
                        p { class: "muted", "That relationship is gone." }
                    }
                } else if pick.starts_with("plink:") {
                    p { class: "muted", "A relationship between assemblies. Change it on the criteria geometry screen (or in the drawing view)." }
                } else if tree.detail(&pick).is_some() {
                    crate::canvas_view::DetailCard { key: "{pick}", id: pick.clone(), tree: tree.clone(), building: s.clone(), can, edit, on_pick }
                } else if tree.value(&pick).is_some() {
                    crate::canvas_view::FunctionCard { key: "{pick}", id: pick.clone(), tree: tree.clone(), can, edit, on_pick }
                } else if s.part(&pick).is_some() {
                    AssemblyCard { key: "{pick}", id: pick.clone(), tree: tree.clone(), building: s.clone(), solved: SolvedView(solved.clone()), entries: entries.clone(), can, edit, on_pick }
                } else if tree.node(&pick).is_some() {
                    NodeCard { key: "{pick}", id: pick.clone(), tree: tree.clone(), building: s.clone(), solved: SolvedView(solved.clone()), targets: targets.clone(), can, edit, on_pick }
                } else {
                    p { class: "muted", "That node is gone." }
                }
                if tree.node(&pick).is_some() || s.part(&pick).is_some() {
                    details { class: "ne-previewbox",
                        summary { "Plan / section preview" }
                        Preview { tree: tree.clone(), building: s.clone(), solved: SolvedView(solved.clone()), picked: pick.clone() }
                    }
                }
            }
        }
    }
}

/// An edit to the editor's view, for props.
#[derive(Clone)]
pub(crate) struct ViewEdit(pub std::rc::Rc<dyn Fn(&mut EditorView)>);
impl PartialEq for ViewEdit {
    fn eq(&self, o: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &o.0)
    }
}

/// A canvas, for props.
#[derive(Clone)]
pub(crate) struct CanvasView(pub Canvas);
impl PartialEq for CanvasView {
    fn eq(&self, o: &Self) -> bool {
        self.0 == o.0
    }
}

/// An edit to the tree, for props.
#[derive(Clone)]
pub(crate) struct TreeEdit(pub std::rc::Rc<dyn Fn(&mut Tree)>);
impl PartialEq for TreeEdit {
    fn eq(&self, o: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &o.0)
    }
}
pub(crate) fn ed(f: impl Fn(&mut Tree) + 'static) -> TreeEdit {
    TreeEdit(std::rc::Rc::new(f))
}

#[component]
fn TreeOutline(
    tree: Tree,
    building: Structure,
    solved: SolvedView,
    picked: String,
    on_pick: EventHandler<String>,
) -> Element {
    let r = &solved.0;
    let mut rows: Vec<(usize, String, String, usize, String)> = Vec::new();
    fn walk(
        t: &Tree,
        r: &suite_draft::tree::Solved,
        parent: &str,
        depth: usize,
        rows: &mut Vec<(usize, String, String, usize, String)>,
    ) {
        for n in t.children(parent) {
            let count = if n.kind == Kind::Opening {
                0
            } else {
                r.members.get(&n.id).map(|m| m.stations.len()).unwrap_or(0)
            };
            let extra = if count > 1 {
                format!(" \u{d7}{count}")
            } else {
                String::new()
            };
            rows.push((
                depth,
                n.id.clone(),
                format!("{}{extra}", n.label()),
                r.flags_for(&n.id).len(),
                n.kind.label().to_string(),
            ));
            walk(t, r, &n.id, depth + 1, rows);
        }
    }
    // Assemblies from the bottom up, as the parts editor ranks them.
    let mut parts: Vec<_> = building.parts.iter().collect();
    parts.sort_by(|a, b| {
        let za = r.parts.placed.get(&a.id).map(|p| p.bottom).unwrap_or(0.0);
        let zb = r.parts.placed.get(&b.id).map(|p| p.bottom).unwrap_or(0.0);
        za.partial_cmp(&zb).unwrap_or(std::cmp::Ordering::Equal)
    });
    for p in parts {
        let kids = tree.children(&p.id).len();
        rows.push((
            0,
            p.id.clone(),
            if p.name.is_empty() {
                p.id.clone()
            } else {
                p.name.clone()
            },
            0,
            format!(
                "{}{}",
                p.kind.label(),
                if kids > 0 { "" } else { " \u{b7} not framed" }
            ),
        ));
        walk(&tree, r, &p.id, 1, &mut rows);
    }
    rsx! {
        div { class: "ne-outline",
            for (depth, id, label, flags, kind) in rows {
                div { key: "{id}",
                    class: if id == picked { "ne-row on" } else { "ne-row" },
                    style: "padding-left: {8 + depth * 16}px",
                    onclick: { let id = id.clone(); move |_| on_pick.call(id.clone()) },
                    span { class: if depth == 0 { "ne-asm" } else { "" }, "{label}" }
                    span { class: "ne-kind", "{kind}" }
                    if flags > 0 { span { class: "ne-flagcount", "{flags}" } }
                }
            }
        }
    }
}

#[component]
fn AssemblyCard(
    id: String,
    tree: Tree,
    building: Structure,
    solved: SolvedView,
    entries: Vec<LibraryEntry>,
    can: bool,
    edit: EventHandler<TreeEdit>,
    on_pick: EventHandler<String>,
) -> Element {
    let part = building.part(&id).cloned().unwrap();
    let r = &solved.0;
    let placed = r.parts.placed.get(&id).copied();
    let nums: BTreeMap<String, String> = tree.assembly.get(&id).cloned().unwrap_or_default();
    let mut new_key = use_signal(String::new);
    let mut new_kind = use_signal(|| Kind::Joist);
    let mut tpl_key = use_signal(String::new);
    let mut tpl_name = use_signal(String::new);
    let mut message = use_signal(|| None::<(Tone, String)>);
    let api = ses_ui::use_api();
    let fitting: Vec<LibraryEntry> = entries
        .iter()
        .filter(|e| e.template.stand_ins(&building, &id).is_ok())
        .cloned()
        .collect();
    let children = tree.children(&id).len();
    let asm = id.clone();
    let depth = r.depths.get(&id).copied();
    rsx! {
        h3 { "{part.name}" }
        p { class: "muted", "{part.kind.label()} of the building. Its place comes from the criteria geometry screen (sits on, attached to, held by); its framing hangs here." }
        if let Some(p) = placed {
            p { "Bottom {ft_in(p.bottom * 12.0)}, top {ft_in(p.top * 12.0)} above grade." }
        }
        if let (Some(d), PartKind::Floor { .. }) = (depth, &part.kind) {
            p { "Depth from its framing: {ft_in(d * 12.0)} (the structural top of its members less its base)." }
        }
        h4 { "Numbers its framing uses (inches)" }
        div { class: "ne-fields",
            for (k, v) in nums.clone() {
                label { key: "{k}", class: "field",
                    span { "{k}" }
                    ses_ui::EngineerInput { compact: true, text: format!("{}", v), disabled: !can, live: false, on_text: { let k = k.clone(); let asm = asm.clone(); move |__t: String| { let (k, asm, v) = (k.clone(), asm.clone(), __t.clone()); edit.call(ed(move |t| { t.assembly.entry(asm.clone()).or_default().insert(k.clone(), v.clone()); })) } } }
                }
            }
            if can {
                label { class: "field",
                    span { "Add a number" }
                    ses_ui::EngineerInput { compact: true, placeholder: "name=value, e.g. joist_d=14", text: new_key(), on_text: move |t: String| new_key.set(t),
                        on_commit: { let asm = asm.clone(); move |_| {
                            let typed = new_key.peek().clone();
                            if let Some((k, v)) = typed.split_once('=') {
                                let (k, v, asm) = (k.trim().to_string(), v.trim().to_string(), asm.clone());
                                edit.call(ed(move |t| { t.assembly.entry(asm.clone()).or_default().insert(k.clone(), v.clone()); }));
                                new_key.set(String::new());
                            }
                        } }
                    }
                }
            }
        }
        if can {
            h4 { "Frame it from the library" }
            if fitting.is_empty() {
                p { class: "muted", "No template in the library fits a {part.kind.label().to_lowercase()} placed like this one." }
            }
            for e in fitting {
                div { key: "{e.source()}", class: "ne-tpl",
                    div {
                        b { "{e.template.name}" }
                        if !e.builtin { Badge { tone: Tone::Info, text: "Company".to_string() } }
                        div { class: "muted", "{e.template.note}" }
                    }
                    Button { small: true, ghost: children > 0,
                        onclick: { let e = e.clone(); let asm = asm.clone(); let b = building.clone(); move |_| {
                            let (e, asm, b) = (e.clone(), asm.clone(), b.clone());
                            edit.call(ed(move |t| { let _ = e.template.apply(t, &b, &asm, Source::Template, &e.source()); }));
                        } },
                        if children > 0 { "Replace framing" } else { "Apply" }
                    }
                }
            }
            h4 { "Add an element" }
            div { class: "ne-inline",
                select { value: "{new_kind().label()}",
                    onchange: move |e: FormEvent| { if let Some(k) = Kind::ALL.iter().find(|k| k.label() == e.value()) { new_kind.set(*k) } },
                    for k in Kind::ALL { option { key: "{k.label()}", value: "{k.label()}", "{k.label()}" } }
                }
                Button { small: true, onclick: { let asm = asm.clone(); let b = building.clone(); let tr = tree.clone(); move |_| {
                    let (asm, b, k) = (asm.clone(), b.clone(), new_kind());
                    let prefix = format!("{asm}.{}", k.label().to_lowercase());
                    let id = tr.next_id(&prefix, &b);
                    let nid = id.clone();
                    edit.call(ed(move |t| { t.add(Node::new(&nid, k.label(), &asm, k).size("1.5", "joist_d")); }));
                    on_pick.call(id);
                } }, "Add" }
            }
            if children > 0 {
                h4 { "Save this framing to the company library" }
                div { class: "ne-inline",
                    ses_ui::EngineerInput { compact: true, placeholder: "key, e.g. floor-tji-14-16", text: format!("{}", tpl_key), on_text: move |__t: String| tpl_key.set(__t.clone()) }
                    ses_ui::EngineerInput { compact: true, placeholder: "name", text: format!("{}", tpl_name), on_text: move |__t: String| tpl_name.set(__t.clone()) }
                    Button { small: true, onclick: { let asm = asm.clone(); let b = building.clone(); let t = tree.clone(); move |_| {
                        match Template::from_assembly(&t, &b, &asm, &tpl_key(), &tpl_name()) {
                            Ok(template) => {
                                let api = api.clone();
                                spawn(async move {
                                    let body = suite_draft::dto::SaveLibraryItem { revision: 0, template };
                                    match client::add_library_item(&api, &body).await {
                                        Ok(e) => message.set(Some((Tone::Ok, format!("Saved {} to the company library.", e.template.name)))),
                                        Err(e) => message.set(Some((Tone::Bad, e.message))),
                                    }
                                });
                            }
                            Err(e) => message.set(Some((Tone::Bad, e))),
                        }
                    } }, "Save template" }
                }
                if let Some((tone, m)) = message() { Banner { tone, message: m } }
            }
        }
    }
}

#[component]
fn NodeCard(
    id: String,
    tree: Tree,
    building: Structure,
    solved: SolvedView,
    targets: Vec<(String, String)>,
    can: bool,
    edit: EventHandler<TreeEdit>,
    on_pick: EventHandler<String>,
) -> Element {
    let n = tree.node(&id).cloned().unwrap();
    let r = &solved.0;
    let m = r.members.get(&id).cloned();
    let flags: Vec<String> = r.flags_for(&id).iter().map(|f| f.text.clone()).collect();
    let mine: Vec<(usize, Link)> = tree
        .links_of(&id)
        .into_iter()
        .map(|(i, l)| (i, l.clone()))
        .collect();
    let used: Vec<(usize, Link)> = tree
        .used_by(&id)
        .into_iter()
        .map(|(i, l)| (i, l.clone()))
        .collect();
    let mut add_kind = use_signal(|| "between".to_string());
    let asm = tree.assembly_of(&id).to_string();
    let set_node = move |f: std::rc::Rc<dyn Fn(&mut Node)>| {
        let id = id.clone();
        edit.call(ed(move |t| {
            if let Some(n) = t.node_mut(&id) {
                f(n)
            }
        }))
    };
    let field = |label: &'static str, value: String, f: fn(&mut Node, String)| {
        let set_node = set_node.clone();
        rsx! {
            label { class: "field",
                span { "{label}" }
                ses_ui::EngineerInput { compact: true, text: format!("{}", value), disabled: !can, live: false, on_text: move |__t: String| { let v = __t.clone(); set_node(std::rc::Rc::new(move |n: &mut Node| f(n, v.clone()))) } }
            }
        }
    };
    let nid = n.id.clone();
    rsx! {
        h3 { "{n.label()}" }
        p { class: "muted", "{n.kind.label()} in {tree.label_of(&n.parent, &building)} \u{b7} id {n.id}" }
        for f in flags.iter() {
            div { key: "{f}", class: "bd-flag", "{f}" }
        }
        if let Some(m) = &m {
            p { class: "ne-solved",
                {placed_line(m)}
            }
        }
        div { class: "ne-fields",
            {field("Name", n.name.clone(), |n, v| n.name = v)}
            {field("Mark", n.mark.clone(), |n, v| n.mark = v)}
            {field("Called out as", n.spec.clone(), |n, v| n.spec = v)}
            {field("Width b (in, formula)", n.b.clone(), |n, v| n.b = v)}
            {field("Depth d (in, formula)", n.d.clone(), |n, v| n.d = v)}
            label { class: "field",
                span { "Kind" }
                select { value: "{n.kind.label()}", disabled: !can,
                    onchange: { let set_node = set_node.clone(); move |e: FormEvent| { if let Some(k) = Kind::ALL.iter().find(|k| k.label() == e.value()).copied() { set_node(std::rc::Rc::new(move |n: &mut Node| n.kind = k)) } } },
                    for k in Kind::ALL { option { key: "{k.label()}", value: "{k.label()}", "{k.label()}" } }
                }
            }
            label { class: "field",
                span { "Role" }
                select { value: if n.role == Role::Structural { "structural" } else { "architectural" }, disabled: !can,
                    onchange: { let set_node = set_node.clone(); move |e: FormEvent| { let r = if e.value() == "structural" { Role::Structural } else { Role::Architectural }; set_node(std::rc::Rc::new(move |n: &mut Node| n.role = r)) } },
                    option { value: "structural", "Structural (in the height, on S sheets)" }
                    option { value: "architectural", "Architectural (finish, A sheets)" }
                }
            }
            for (k, v) in n.params.clone() {
                label { key: "p{k}", class: "field",
                    span { "{k}" }
                    ses_ui::EngineerInput { compact: true, text: format!("{}", v), disabled: !can, live: false, on_text: { let set_node = set_node.clone(); let k = k.clone(); move |__t: String| { let (k, v) = (k.clone(), __t.clone()); set_node(std::rc::Rc::new(move |n: &mut Node| { n.params.insert(k.clone(), v.clone()); })) } } }
                }
            }
        }
        h4 { "Relationships" }
        p { class: "muted", "These place it. Nothing else does." }
        for (i, l) in mine {
            RelRow { key: "{i}", index: i, link: l, targets: targets.clone(), can, edit, on_pick }
        }
        if can {
            div { class: "ne-inline",
                select { value: "{add_kind}", onchange: move |e: FormEvent| add_kind.set(e.value()),
                    for (k, label) in Rel::KINDS { option { key: "{k}", value: "{k}", "{label}" } }
                }
                Button { small: true, onclick: { let nid = nid.clone(); let asm = asm.clone(); move |_| {
                    if let Some(rel) = Rel::blank(&add_kind(), &asm) {
                        let nid = nid.clone();
                        edit.call(ed(move |t| t.links.push(Link { node: nid.clone(), rel: rel.clone(), props: Props::default() })));
                    }
                } }, "Add relationship" }
            }
        }
        if !used.is_empty() {
            h4 { "Used by" }
            for (i, l) in used {
                div { key: "u{i}", class: "ne-used", onclick: { let o = l.node.clone(); move |_| on_pick.call(o.clone()) },
                    "{tree.label_of(&l.node, &building)} {l.rel.label()} its {l.rel.faces().iter().find(|f| f.node == nid).map(|f| f.face.label()).unwrap_or(\"\")}"
                }
            }
        }
        if can {
            div { class: "ne-inline ne-actions",
                if tree.links_of(&nid).iter().any(|(_, l)| matches!(l.rel, Rel::Repeats { .. })) {
                    Button { small: true, ghost: true, onclick: { let nid = nid.clone(); let b = building.clone(); let tr = tree.clone(); move |_| {
                        let (nid, b) = (nid.clone(), b.clone());
                        let mut new_id = String::new();
                        let mut t0 = tr.clone();
                        if split_first(&mut t0, &b, &nid, &mut new_id) {
                            edit.call(ed(move |t| { let mut x = String::new(); split_first(t, &b, &nid, &mut x); }));
                            on_pick.call(new_id);
                        }
                    } }, "Split the first one off the pattern" }
                }
                Button { small: true, ghost: true, onclick: { let nid = nid.clone(); let b = building.clone(); let tr = tree.clone(); move |_| {
                    let mut t0 = tr.clone();
                    if let Some(new) = t0.duplicate(&nid, &b) {
                        let (nid, b) = (nid.clone(), b.clone());
                        edit.call(ed(move |t| { t.duplicate(&nid, &b); }));
                        on_pick.call(new);
                    }
                } }, "Duplicate" }
                Button { small: true, danger: true, onclick: { let nid = nid.clone(); let parent = n.parent.clone(); move |_| {
                    let nid = nid.clone();
                    edit.call(ed(move |t| t.remove(&nid)));
                    on_pick.call(parent.clone());
                } }, "Remove (and what names it)" }
            }
        }
    }
}

/// Split the first station off a pattern: a copy placed by "offset from"
/// the pattern's start face at its first distance, and the pattern starting
/// one spacing later. Both stay related to the same faces.
fn split_first(t: &mut Tree, s: &Structure, id: &str, new_id: &mut String) -> bool {
    let Some((
        i,
        Rel::Repeats {
            from,
            spacing,
            first,
            ..
        },
    )) = t
        .links
        .iter()
        .enumerate()
        .find_map(|(i, l)| (l.node == id).then_some((i, l.rel.clone())))
        .filter(|(_, r)| matches!(r, Rel::Repeats { .. }))
    else {
        return false;
    };
    let Some(copy) = t.duplicate(id, s) else {
        return false;
    };
    let at = if first.trim().is_empty() {
        spacing.clone()
    } else {
        first.clone()
    };
    // The copy: same relationships, but "offset from" instead of repeating.
    for l in t.links.iter_mut().filter(|l| l.node == copy) {
        if matches!(l.rel, Rel::Repeats { .. }) {
            l.rel = Rel::OffsetFrom {
                face: from.clone(),
                offset: at.clone(),
                own: Face::Axis,
            };
        }
    }
    if let Some(n) = t.node_mut(&copy) {
        n.name = format!("{} (split)", n.name.trim_end_matches(" copy"));
    }
    if let Rel::Repeats { first: f, .. } = &mut t.links[i].rel {
        *f = format!("({at}) + ({spacing})");
    }
    *new_id = copy;
    true
}

#[component]
pub(crate) fn RelRow(
    index: usize,
    link: Link,
    targets: Vec<(String, String)>,
    can: bool,
    edit: EventHandler<TreeEdit>,
    on_pick: EventHandler<String>,
) -> Element {
    let set = move |f: std::rc::Rc<dyn Fn(&mut Link)>| {
        edit.call(ed(move |t| {
            if let Some(l) = t.links.get_mut(index) {
                f(l)
            }
        }))
    };
    let text = |label: &'static str, value: String, f: fn(&mut Rel, String)| {
        let set = set.clone();
        rsx! {
            label { class: "ne-num",
                span { "{label}" }
                ses_ui::EngineerInput { compact: true, text: format!("{}", value), disabled: !can, live: false, on_text: move |__t: String| { let v = __t.clone(); set(std::rc::Rc::new(move |l: &mut Link| f(&mut l.rel, v.clone()))) } }
            }
        }
    };
    let face_pick = |label: &'static str,
                     value: FaceRef,
                     f: fn(&mut Rel) -> Option<&mut FaceRef>| {
        let set = set.clone();
        rsx! {
            FacePick { label, value, targets: targets.clone(), can, on_change: move |v: FaceRef| set(std::rc::Rc::new(move |l: &mut Link| { if let Some(x) = f(&mut l.rel) { *x = v.clone(); } })), on_pick }
        }
    };
    let own_pick = |label: &'static str, value: Face, f: fn(&mut Rel, Face)| {
        let set = set.clone();
        rsx! {
            label { class: "ne-num",
                span { "{label}" }
                select { value: "{value.label()}", disabled: !can, onchange: move |e: FormEvent| { if let Some(x) = Face::ALL.iter().find(|x| x.label() == e.value()).copied() { set(std::rc::Rc::new(move |l: &mut Link| f(&mut l.rel, x))) } },
                    for x in Face::ALL { option { key: "{x.label()}", value: "{x.label()}", "{x.label()}" } }
                }
            }
        }
    };
    let body = match link.rel.clone() {
        Rel::Between {
            a,
            b,
            past_a,
            past_b,
        } => rsx! {
            {face_pick("from", a, |r| match r { Rel::Between { a, .. } => Some(a), _ => None })}
            {face_pick("to", b, |r| match r { Rel::Between { b, .. } => Some(b), _ => None })}
            {text("past the first (in)", past_a, |r, v| if let Rel::Between { past_a, .. } = r { *past_a = v })}
            {text("past the second (in)", past_b, |r, v| if let Rel::Between { past_b, .. } = r { *past_b = v })}
        },
        Rel::Along {
            face: f,
            flush,
            offset,
        } => rsx! {
            {face_pick("face", f, |r| match r { Rel::Along { face, .. } => Some(face), _ => None })}
            {own_pick("its side on the face", flush, |r, x| if let Rel::Along { flush, .. } = r { *flush = x })}
            {text("moved in (in)", offset, |r, v| if let Rel::Along { offset, .. } = r { *offset = v })}
        },
        Rel::OffsetFrom {
            face: f,
            offset,
            own,
        } => rsx! {
            {face_pick("face", f, |r| match r { Rel::OffsetFrom { face, .. } => Some(face), _ => None })}
            {text("by (in)", offset, |r, v| if let Rel::OffsetFrom { offset, .. } = r { *offset = v })}
            {own_pick("measured to its", own, |r, x| if let Rel::OffsetFrom { own, .. } = r { *own = x })}
        },
        Rel::Repeats {
            from,
            spacing,
            up_to,
            first,
            range,
        } => rsx! {
            {face_pick("from", from, |r| match r { Rel::Repeats { from, .. } => Some(from), _ => None })}
            {face_pick("up to", up_to, |r| match r { Rel::Repeats { up_to, .. } => Some(up_to), _ => None })}
            {text("@ (in o.c.)", spacing, |r, v| if let Rel::Repeats { spacing, .. } = r { *spacing = v })}
            {text("first at (in)", first, |r, v| if let Rel::Repeats { first, .. } = r { *first = v })}
            if let Some([lo, hi]) = range { span { class: "muted", "allowed {lo}\" to {hi}\"" } }
        },
        Rel::SitsOn { on } => rsx! {
            for (j, f) in on.iter().cloned().enumerate() {
                FacePick { key: "{j}", label: "on", value: f, targets: targets.clone(), can,
                    on_change: { let set = set.clone(); move |v: FaceRef| set(std::rc::Rc::new(move |l: &mut Link| { if let Rel::SitsOn { on } = &mut l.rel { if let Some(x) = on.get_mut(j) { *x = v.clone(); } } })) },
                    on_pick }
            }
            if can {
                button { class: "ne-mini", onclick: { let set = set.clone(); move |_| set(std::rc::Rc::new(|l: &mut Link| { if let Rel::SitsOn { on } = &mut l.rel { let f = on.last().cloned().unwrap_or_else(|| face("", Face::Top)); on.push(f); } })) }, "+ also on" }
            }
        },
        Rel::Flush { own, with, offset } => rsx! {
            {own_pick("its", own, |r, x| if let Rel::Flush { own, .. } = r { *own = x })}
            {face_pick("level with", with, |r| match r { Rel::Flush { with, .. } => Some(with), _ => None })}
            {text("plus (in)", offset, |r, v| if let Rel::Flush { offset, .. } = r { *offset = v })}
        },
    };
    let props = link.props;
    rsx! {
        div { class: "ne-rel",
            div { class: "ne-rel-head",
                b { "{link.rel.label()}" }
                span { class: "muted", " sets {link.rel.fixes()}" }
                span { class: "bd-grow" }
                label { class: "inline-check", title: "AI may not change it",
                    input { r#type: "checkbox", checked: props.locked, disabled: !can, onchange: { let set = set.clone(); move |e: FormEvent| { let v = e.checked(); set(std::rc::Rc::new(move |l: &mut Link| l.props.locked = v)) } } }
                    "locked"
                }
                label { class: "inline-check", title: "Not on the load path (a reference wall)",
                    input { r#type: "checkbox", checked: props.touches_only, disabled: !can, onchange: { let set = set.clone(); move |e: FormEvent| { let v = e.checked(); set(std::rc::Rc::new(move |l: &mut Link| l.props.touches_only = v)) } } }
                    "touches only"
                }
                select { value: "{props.source.label()}", disabled: !can,
                    onchange: { let set = set.clone(); move |e: FormEvent| { if let Some(x) = Source::ALL.iter().find(|x| x.label() == e.value()).copied() { set(std::rc::Rc::new(move |l: &mut Link| l.props.source = x)) } } },
                    for x in Source::ALL { option { key: "{x.label()}", value: "{x.label()}", "{x.label()}" } }
                }
                if can {
                    button { class: "ne-mini", onclick: move |_| edit.call(ed(move |t| { if index < t.links.len() { t.links.remove(index); } })), "remove" }
                }
            }
            div { class: "ne-rel-body", {body} }
        }
    }
}

#[component]
fn FacePick(
    label: &'static str,
    value: FaceRef,
    targets: Vec<(String, String)>,
    can: bool,
    on_change: EventHandler<FaceRef>,
    on_pick: EventHandler<String>,
) -> Element {
    let v1 = value.clone();
    let v2 = value.clone();
    let known = targets.iter().any(|(id, _)| *id == value.node);
    rsx! {
        span { class: "ne-face",
            span { class: "muted", "{label} " }
            select { value: "{value.node}", disabled: !can,
                onchange: move |e: FormEvent| on_change.call(FaceRef { node: e.value(), face: v1.face }),
                if !known { option { value: "{value.node}", "{value.node} (missing)" } }
                for (id, name) in targets.iter() { option { key: "{id}", value: "{id}", "{name}" } }
            }
            select { value: "{value.face.label()}", disabled: !can,
                onchange: move |e: FormEvent| { if let Some(f) = Face::ALL.iter().find(|f| f.label() == e.value()).copied() { on_change.call(FaceRef { node: v2.node.clone(), face: f }) } },
                for f in Face::ALL { option { key: "{f.label()}", value: "{f.label()}", "{f.label()}" } }
            }
            button { class: "ne-mini", title: "Go to it", onclick: { let n = value.node.clone(); move |_| on_pick.call(n.clone()) }, "\u{2192}" }
        }
    }
}

/// A plan of the picked node's assembly (floor or roof framing), or a
/// section through it, drawn like the sheets.
#[component]
fn Preview(tree: Tree, building: Structure, solved: SolvedView, picked: String) -> Element {
    let r = &solved.0;
    let asm = tree.assembly_of(&picked).to_string();
    let mut cut = use_signal(|| false);
    let view = match building.part(&asm).map(|p| &p.kind) {
        _ if cut() => {
            let at = r
                .members
                .get(&picked)
                .map(|m| {
                    if m.run == 0 {
                        (m.start + m.end) / 2.0
                    } else {
                        m.stations[0]
                    }
                })
                .or_else(|| {
                    r.parts
                        .placed
                        .get(&asm)
                        .map(|p| p.rect.x + p.rect.length / 3.0)
                })
                .unwrap_or(5.0);
            Some(section(&tree, r, true, at, "SECTION THROUGH THE PICK"))
        }
        Some(PartKind::Floor { .. }) => Some(floor_framing_plan(&tree, r, &asm, "FRAMING PLAN")),
        Some(PartKind::Roof { .. }) => Some(roof_framing_plan(&tree, r, "ROOF FRAMING PLAN")),
        _ => None,
    };
    let svg = view.map(|v| {
        view_svg(
            &v,
            if picked.is_empty() {
                None
            } else {
                Some(picked.as_str())
            },
        )
    });
    rsx! {
        div { class: "ne-inline",
            button { class: if !cut() { "dw-chip on" } else { "dw-chip" }, onclick: move |_| cut.set(false), "Plan" }
            button { class: if cut() { "dw-chip on" } else { "dw-chip" }, onclick: move |_| cut.set(true), "Section" }
        }
        match svg {
            Some(svg) => rsx! { div { class: "ne-svg", dangerous_inner_html: "{svg}" } },
            None => rsx! { p { class: "muted", "Pick a floor, a roof or something in one to see it." } },
        }
    }
}

fn placed_line(m: &suite_draft::tree::Member) -> String {
    let n = m.stations.len();
    format!(
        "Placed: runs {} {}, {} station{}, bottom {}, top {}.",
        if m.run == 0 {
            "east-west"
        } else {
            "north-south"
        },
        ft_in((m.end - m.start) * 12.0),
        n,
        if n == 1 { "" } else { "s" },
        ft_in(m.z0 * 12.0),
        ft_in(m.z1 * 12.0)
    )
}
