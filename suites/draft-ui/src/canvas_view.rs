//! The node editor's canvas (ADR 0019) and the side-panel cards that go
//! with it: wiring, adding, regions and function nodes.
//!
//! The SVG is drawn in Rust (`suite_draft::tree::canvas`) and replaced on
//! each render. `canvas_view.js` turns gestures into messages; this module
//! turns messages into edits: a drag pins a node on the editor's view (never
//! on a building node), a wire writes a name into a formula or a face into a
//! relationship, Tab and double-click change the scope.

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::document;
use dioxus::prelude::*;
use serde::Deserialize;
use ses_criteria::parts::Structure;
use ses_ui::Button;
use suite_draft::expr::ft_in;
use suite_draft::tree::canvas::{BUILDING, EditorView, face_of_key};
use suite_draft::tree::{Face, FaceRef, Kind, Node, Region, RegionKind, Rel, Tree, ValueNode};

use crate::node_editor::{CanvasView, TreeEdit, ViewEdit, ed};

const JS: &str = include_str!("canvas_view.js");

/// A face dragged onto a node or a relationship row that needs a choice:
/// which relationship to make, or which of its faces to replace.
#[derive(Clone, PartialEq, Debug)]
pub struct Wire {
    pub face: FaceRef,
    pub to_node: String,
    /// `rel:i` when dropped on a relationship row, else empty.
    pub to_sock: String,
}

#[derive(Deserialize, Debug)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Msg {
    Pick {
        id: String,
    },
    Move {
        id: String,
        dx: f64,
        dy: f64,
    },
    Enter {
        id: String,
    },
    Up,
    Region {
        id: String,
    },
    Wire {
        from: (String, String),
        to: (String, String),
    },
}

/// What the message handler needs from the latest render.
struct Latest {
    canvas: CanvasView,
    tree: Tree,
    building: Structure,
    can: bool,
    edit: EventHandler<TreeEdit>,
    view_edit: EventHandler<ViewEdit>,
    on_pick: EventHandler<String>,
    on_scope: EventHandler<String>,
    pending: Signal<Option<Wire>>,
}

#[component]
pub fn CanvasHost(
    svg: String,
    hide: String,
    canvas: CanvasView,
    tree: Tree,
    building: Structure,
    can: bool,
    edit: EventHandler<TreeEdit>,
    view_edit: EventHandler<ViewEdit>,
    on_pick: EventHandler<String>,
    on_scope: EventHandler<String>,
    pending: Signal<Option<Wire>>,
) -> Element {
    let latest: Rc<RefCell<Option<Latest>>> = use_hook(|| Rc::new(RefCell::new(None)));
    *latest.borrow_mut() = Some(Latest {
        canvas: canvas.clone(),
        tree: tree.clone(),
        building: building.clone(),
        can,
        edit,
        view_edit,
        on_pick,
        on_scope,
        pending,
    });
    {
        let latest = latest.clone();
        use_hook(move || {
            let listen = format!(
                "{JS}\nwindow.sesNE.send = function (m) {{ dioxus.send(m); }};\nawait new Promise(function () {{}});"
            );
            let mut ev = document::eval(&listen);
            spawn(async move {
                while let Ok(m) = ev.recv::<serde_json::Value>().await {
                    if let Ok(m) = serde_json::from_value::<Msg>(m)
                        && let Some(l) = &*latest.borrow()
                    {
                        handle(l, m);
                    }
                }
            });
        });
    }
    // Frame the scope when it changes.
    let scope = canvas.0.scope.clone();
    use_effect(use_reactive!(|scope| {
        let _ = scope;
        document::eval(
            "setTimeout(function () { window.sesNE && window.sesNE.home && window.sesNE.home(); }, 60);",
        );
    }));
    rsx! {
        div { id: "ne-host", class: "{hide}", tabindex: "0", dangerous_inner_html: "{svg}" }
    }
}

fn handle(l: &Latest, m: Msg) {
    let c = &l.canvas.0;
    match m {
        Msg::Pick { id } => {
            if id == "@numbers" && c.scope != BUILDING {
                l.on_pick.call(c.scope.clone());
            } else if !id.starts_with('@') {
                l.on_pick.call(id);
            }
        }
        Msg::Move { id, dx, dy } => {
            let Some(n) = c.node(&id) else { return };
            let (scope, at) = (c.scope.clone(), [n.x + dx, n.y + dy]);
            l.view_edit
                .call(ViewEdit(Rc::new(move |v: &mut EditorView| {
                    v.pin(&scope, &id, at)
                })));
        }
        Msg::Enter { id } => {
            let goes_in =
                l.building.part(&id).is_some() || c.node(&id).is_some_and(|n| n.inside > 0);
            if goes_in {
                l.on_pick.call(id.clone());
                l.on_scope.call(id);
            }
        }
        Msg::Up => {
            if c.path.len() > 1 {
                l.on_scope.call(c.path[c.path.len() - 2].0.clone());
            }
        }
        Msg::Region { id } => {
            if !id.starts_with('@') {
                l.on_pick.call(format!("region:{id}"));
            }
        }
        Msg::Wire { from, to } => {
            if l.can && from.0 != to.0 {
                wire(l, from, to);
            }
        }
    }
}

/// The name a value socket is read by.
fn source_name(from: &(String, String)) -> Option<String> {
    let (node, key) = (from.0.as_str(), from.1.as_str());
    if key == "val:out" {
        return Some(node.to_string());
    }
    if let Some(k) = key
        .strip_prefix("num:")
        .or_else(|| key.strip_prefix("ext:"))
    {
        return Some(k.to_string());
    }
    if let Some(k) = key.strip_prefix("val:")
        && !node.starts_with('@')
    {
        return Some(format!("{node}.{k}"));
    }
    None
}

fn wire(l: &Latest, from: (String, String), to: (String, String)) {
    // A face onto a relationship row or a node: a relationship.
    if let Some(face) = face_of_key(&from.1) {
        if l.tree.node(&to.0).is_none() {
            return;
        }
        if let Some(i) =
            to.1.strip_prefix("rel:")
                .and_then(|i| i.parse::<usize>().ok())
            && let Some(link) = l.tree.links.get(i)
            && link.node == to.0
            && link.rel.faces().len() == 1
        {
            l.edit.call(ed(move |t| {
                if let Some(link) = t.links.get_mut(i)
                    && let Some(f) = link.rel.faces_mut().into_iter().next()
                {
                    *f = face.clone();
                }
            }));
            return;
        }
        let to_sock = if to.1.starts_with("rel:") {
            to.1.clone()
        } else {
            String::new()
        };
        let mut p = l.pending;
        p.set(Some(Wire {
            face,
            to_node: to.0,
            to_sock,
        }));
        return;
    }
    // A value: the reader's formula now reads the source's name.
    let Some(name) = source_name(&from) else {
        return;
    };
    let (node, key) = to;
    if let Some(k) = key.strip_prefix("val:")
        && k != "out"
        && l.tree.node(&node).is_some()
    {
        let k = k.to_string();
        l.edit.call(ed(move |t| t.set_field(&node, &k, &name)));
    } else if let Some(input) = key.strip_prefix("in:")
        && l.tree.value(&node).is_some()
    {
        let input = input.to_string();
        l.edit.call(ed(move |t| {
            if let Some(v) = t.values.iter_mut().find(|v| v.id == node) {
                v.formula = replace_name(&v.formula, &input, &name);
            }
        }));
    } else if key.is_empty() && l.tree.value(&node).is_some() {
        l.edit.call(ed(move |t| {
            if let Some(v) = t.values.iter_mut().find(|v| v.id == node) {
                let f = v.formula.trim();
                v.formula = if f.is_empty() || f == "0" {
                    name.clone()
                } else {
                    format!("{f} + {name}")
                };
            }
        }));
    }
}

/// Replace every whole name `old` in a formula with `new`.
pub(crate) fn replace_name(formula: &str, old: &str, new: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            out.push_str(if word == old { new } else { word });
            word.clear();
        }
    };
    for ch in formula.chars() {
        let starts = ch.is_ascii_alphabetic() || ch == '_';
        let goes_on = ch.is_ascii_alphanumeric() || ch == '_' || ch == '.';
        if (word.is_empty() && starts) || (!word.is_empty() && goes_on) {
            word.push(ch);
        } else {
            flush(&mut word, &mut out);
            out.push(ch);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// A face dropped on a node: pick the relationship, or which face of a
/// relationship to replace.
#[component]
pub fn WireCard(
    wire: Wire,
    tree: Tree,
    building: Structure,
    edit: EventHandler<TreeEdit>,
    on_done: EventHandler<()>,
) -> Element {
    let mut face = use_signal(|| wire.face.clone());
    let target = tree
        .node(&wire.to_node)
        .map(|n| n.label().to_string())
        .unwrap_or_default();
    let from = tree
        .node(&wire.face.node)
        .map(|n| n.label().to_string())
        .or_else(|| building.part(&wire.face.node).map(|p| p.name.clone()))
        .unwrap_or_else(|| wire.face.node.clone());
    let index = wire
        .to_sock
        .strip_prefix("rel:")
        .and_then(|i| i.parse::<usize>().ok());
    let rel = index.and_then(|i| tree.links.get(i)).map(|l| l.rel.clone());
    let to_node = wire.to_node.clone();
    rsx! {
        div { class: "ne-wire",
            h3 { "Link {from} to {target}" }
            label { class: "ne-inline",
                span { "face of {from}" }
                select { value: "{face().face.label()}",
                    onchange: move |e: FormEvent| { if let Some(f) = Face::ALL.iter().find(|f| f.label() == e.value()).copied() { let mut x = face(); x.face = f; face.set(x); } },
                    for f in Face::ALL { option { key: "{f.label()}", value: "{f.label()}", "{f.label()}" } }
                }
            }
            if let (Some(i), Some(rel)) = (index, rel) {
                p { class: "muted", "{target} {rel.label()} more than one face. Which one does this face replace?" }
                div { class: "ne-inline",
                    for (j, old) in rel.faces().into_iter().enumerate() {
                        Button { key: "{j}", small: true, onclick: move |_| {
                            let f = face();
                            edit.call(ed(move |t| { if let Some(l) = t.links.get_mut(i) && let Some(x) = l.rel.faces_mut().into_iter().nth(j) { *x = f.clone(); } }));
                            on_done.call(());
                        }, "{slot_name(&rel, j)} (now {old.node} {old.face.label()})" }
                    }
                    if matches!(rel, Rel::SitsOn { .. }) {
                        Button { small: true, onclick: move |_| {
                            let f = face();
                            edit.call(ed(move |t| { if let Some(l) = t.links.get_mut(i) && let Rel::SitsOn { on } = &mut l.rel { on.push(f.clone()); } }));
                            on_done.call(());
                        }, "also sits on it" }
                    }
                }
            } else {
                p { class: "muted", "{target} …" }
                div { class: "ne-inline",
                    for (kind, words) in Rel::KINDS {
                        Button { key: "{kind}", small: true, onclick: { let to_node = to_node.clone(); move |_| {
                            let f = face();
                            let to_node = to_node.clone();
                            edit.call(ed(move |t| {
                                if let Some(mut r) = Rel::blank(kind, &f.node) {
                                    if let Some(x) = r.faces_mut().into_iter().next() { *x = f.clone(); }
                                    t.link(&to_node, r);
                                }
                            }));
                            on_done.call(());
                        } }, "{words}" }
                    }
                }
                p { class: "muted", "Pick the second face of a \"runs between\" or \"repeats\" on the node's card." }
            }
            Button { small: true, ghost: true, onclick: move |_| on_done.call(()), "Cancel" }
        }
    }
}

fn slot_name(rel: &Rel, j: usize) -> String {
    match (rel, j) {
        (Rel::Between { .. }, 0) | (Rel::Repeats { .. }, 0) => "from".into(),
        (Rel::Between { .. }, _) => "to".into(),
        (Rel::Repeats { .. }, _) => "up to".into(),
        (Rel::SitsOn { .. }, j) => format!("on #{}", j + 1),
        _ => "face".into(),
    }
}

/// Add an element, a function node or a region in the current scope.
#[component]
pub fn AddBar(
    scope: String,
    tree: Tree,
    building: Structure,
    picked: String,
    can: bool,
    edit: EventHandler<TreeEdit>,
    on_pick: EventHandler<String>,
) -> Element {
    let mut kind = use_signal(|| Kind::Joist);
    let mut region_kind = use_signal(|| RegionKind::Diaphragm);
    let mut into = use_signal(String::new);
    if !can {
        return rsx! {};
    }
    let inside = scope != BUILDING;
    let member = !picked.is_empty() && !picked.starts_with("region:") && !picked.starts_with('@');
    let regions: Vec<(String, String)> = tree
        .regions
        .iter()
        .map(|r| (r.id.clone(), r.name.clone()))
        .collect();
    rsx! {
        div { class: "ne-addbar",
            if inside {
                div { class: "ne-inline",
                    select { value: "{kind().label()}",
                        onchange: move |e: FormEvent| { if let Some(k) = Kind::ALL.iter().find(|k| k.label() == e.value()) { kind.set(*k) } },
                        for k in Kind::ALL { option { key: "{k.label()}", value: "{k.label()}", "{k.label()}" } }
                    }
                    Button { small: true, onclick: { let (scope, b, tr) = (scope.clone(), building.clone(), tree.clone()); move |_| {
                        let k = kind();
                        let id = tr.next_id(&format!("{scope}.{}", k.label().to_lowercase().replace(' ', "_")), &b);
                        let (nid, sc) = (id.clone(), scope.clone());
                        edit.call(ed(move |t| { t.add(Node::new(&nid, k.label(), &sc, k).size("1.5", "joist_d")); }));
                        on_pick.call(id);
                    } }, "+ Element" }
                    Button { small: true, onclick: { let (scope, b, tr) = (scope.clone(), building.clone(), tree.clone()); move |_| {
                        let id = tr.next_id(&format!("{scope}.fn"), &b);
                        let (vid, sc) = (id.clone(), scope.clone());
                        edit.call(ed(move |t| t.values.push(ValueNode { id: vid.clone(), name: String::new(), parent: sc.clone(), formula: "0".into() })));
                        on_pick.call(id);
                    } }, "+ Function" }
                }
            }
            div { class: "ne-inline",
                select { value: "{region_kind().label()}",
                    onchange: move |e: FormEvent| { if let Some(k) = RegionKind::ALL.iter().find(|k| k.label() == e.value()) { region_kind.set(*k) } },
                    for k in RegionKind::ALL { option { key: "{k.label()}", value: "{k.label()}", "{k.label()}" } }
                }
                Button { small: true, onclick: { let (b, tr, picked) = (building.clone(), tree.clone(), picked.clone()); move |_| {
                    let k = region_kind();
                    let id = tr.next_id(&k.label().to_lowercase().replace(' ', "_"), &b);
                    let members = if member { vec![picked.clone()] } else { Vec::new() };
                    let rid = id.clone();
                    edit.call(ed(move |t| t.regions.push(Region { id: rid.clone(), name: format!("{} {}", k.label(), rid.trim_start_matches(|c: char| !c.is_ascii_digit())), kind: k, members: members.clone(), parent: String::new() })));
                    on_pick.call(format!("region:{id}"));
                } }, if member { "+ Region with the picked node" } else { "+ Region" } }
            }
            if member && !regions.is_empty() {
                div { class: "ne-inline",
                    select { value: "{into}", onchange: move |e: FormEvent| into.set(e.value()),
                        option { value: "", "add the picked node to…" }
                        for (id, name) in regions { option { key: "{id}", value: "{id}", "{name}" } }
                    }
                    Button { small: true, onclick: { let picked = picked.clone(); move |_| {
                        let (rid, m) = (into(), picked.clone());
                        if rid.is_empty() { return; }
                        edit.call(ed(move |t| { if let Some(r) = t.regions.iter_mut().find(|r| r.id == rid) && !r.members.contains(&m) { r.members.push(m.clone()); } }));
                    } }, "Add" }
                }
            }
        }
    }
}

/// A higraph region: a set of nodes, not a container.
#[component]
pub fn RegionCard(
    id: String,
    tree: Tree,
    building: Structure,
    can: bool,
    edit: EventHandler<TreeEdit>,
    on_pick: EventHandler<String>,
) -> Element {
    let Some(r) = tree.region(&id).cloned() else {
        return rsx! { p { class: "muted", "That region is gone." } };
    };
    let set = move |f: Rc<dyn Fn(&mut Region)>| {
        let id = id.clone();
        edit.call(ed(move |t| {
            if let Some(r) = t.regions.iter_mut().find(|r| r.id == id) {
                f(r)
            }
        }))
    };
    let label = |m: &str| {
        tree.node(m)
            .map(|n| n.label().to_string())
            .or_else(|| building.part(m).map(|p| p.name.clone()))
            .unwrap_or_else(|| format!("{m} (missing)"))
    };
    let rid = r.id.clone();
    rsx! {
        h3 { "{r.name}" }
        p { class: "muted", "A region (higraph blob): a set of nodes that may overlap other regions. Membership never moves a node." }
        div { class: "ne-fields",
            label { class: "field", span { "Name" }
                input { value: "{r.name}", disabled: !can, onchange: { let set = set.clone(); move |e: FormEvent| { let v = e.value(); set(Rc::new(move |r: &mut Region| r.name = v.clone())) } } }
            }
            label { class: "field", span { "Kind" }
                select { value: "{r.kind.label()}", disabled: !can,
                    onchange: { let set = set.clone(); move |e: FormEvent| { if let Some(k) = RegionKind::ALL.iter().find(|k| k.label() == e.value()).copied() { set(Rc::new(move |r: &mut Region| r.kind = k)) } } },
                    for k in RegionKind::ALL { option { key: "{k.label()}", value: "{k.label()}", "{k.label()}" } }
                }
            }
        }
        h4 { "Members ({r.members.len()})" }
        if r.members.is_empty() { p { class: "muted", "None yet: pick a node, then add it here from the bar above." } }
        for m in r.members.clone() {
            div { key: "{m}", class: "ne-inline",
                button { class: "ne-mini", onclick: { let m = m.clone(); move |_| on_pick.call(m.clone()) }, "{label(&m)}" }
                if can {
                    button { class: "ne-mini", onclick: { let set = set.clone(); let m = m.clone(); move |_| { let m = m.clone(); set(Rc::new(move |r: &mut Region| r.members.retain(|x| *x != m))) } }, "remove" }
                }
            }
        }
        if can {
            div { class: "ne-actions",
                Button { small: true, danger: true, onclick: move |_| { let rid = rid.clone(); edit.call(ed(move |t| t.regions.retain(|r| r.id != rid))); on_pick.call(String::new()); }, "Remove region" }
            }
        }
    }
}

/// A function node: one value worked out from others.
#[component]
pub fn FunctionCard(
    id: String,
    tree: Tree,
    can: bool,
    edit: EventHandler<TreeEdit>,
    on_pick: EventHandler<String>,
) -> Element {
    let Some(v) = tree.value(&id).cloned() else {
        return rsx! { p { class: "muted", "That function is gone." } };
    };
    let set = {
        let id = id.clone();
        move |f: Rc<dyn Fn(&mut ValueNode)>| {
            let id = id.clone();
            edit.call(ed(move |t| {
                if let Some(v) = t.values.iter_mut().find(|v| v.id == id) {
                    f(v)
                }
            }))
        }
    };
    let result = tree.eval_for(&v.id, &v.formula);
    let inputs: Vec<(String, Option<f64>)> = Tree::names_in(&v.formula)
        .into_iter()
        .map(|n| {
            let x = tree.value_of(&v.id, &n);
            (n, x)
        })
        .collect();
    let readers: Vec<String> = tree
        .nodes
        .iter()
        .filter(|n| {
            Tree::fields(n)
                .iter()
                .any(|(_, f)| Tree::names_in(f).contains(&v.id))
        })
        .map(|n| n.id.clone())
        .chain(
            tree.values
                .iter()
                .filter(|x| Tree::names_in(&x.formula).contains(&v.id))
                .map(|x| x.id.clone()),
        )
        .collect();
    let vid = v.id.clone();
    rsx! {
        h3 { "{v.label()}" }
        p { class: "muted", "A function node: other nodes read it by its id, {v.id}. Drag a value onto it to add an input." }
        div { class: "ne-fields",
            label { class: "field", span { "Name" }
                input { value: "{v.name}", disabled: !can, onchange: { let set = set.clone(); move |e: FormEvent| { let x = e.value(); set(Rc::new(move |v: &mut ValueNode| v.name = x.clone())) } } }
            }
            label { class: "field", span { "Formula (inches)" }
                input { value: "{v.formula}", disabled: !can, onchange: { let set = set.clone(); move |e: FormEvent| { let x = e.value(); set(Rc::new(move |v: &mut ValueNode| v.formula = x.clone())) } } }
            }
        }
        p { b { "= " }
            match result { Some(x) => rsx! { "{x:.4} in ({ft_in(x)})" }, None => rsx! { span { class: "bd-flag", "cannot be worked out: a name is missing" } } }
        }
        if !inputs.is_empty() {
            h4 { "Reads" }
            for (n, x) in inputs {
                div { key: "{n}", class: "ne-inline",
                    code { "{n}" }
                    span { class: "muted", match x { Some(x) => format!("= {x:.4}"), None => "not found".to_string() } }
                }
            }
        }
        if !readers.is_empty() {
            h4 { "Read by" }
            for r in readers {
                button { key: "{r}", class: "ne-mini", onclick: { let r = r.clone(); move |_| on_pick.call(r.clone()) }, "{r}" }
            }
        }
        if can {
            div { class: "ne-actions",
                Button { small: true, danger: true, onclick: move |_| { let vid = vid.clone(); edit.call(ed(move |t| t.remove(&vid))); on_pick.call(String::new()); }, "Remove function" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_whole_names_only() {
        assert_eq!(
            replace_name("a + ab * 2", "a", "floor1.d"),
            "floor1.d + ab * 2"
        );
        assert_eq!(replace_name("joist_d+1.5", "joist_d", "x.y"), "x.y+1.5");
        assert_eq!(replace_name("f1.d - f1", "f1", "g"), "f1.d - g");
    }

    #[test]
    fn value_sources_have_names() {
        assert_eq!(
            source_name(&("@numbers".into(), "num:joist_d".into())).as_deref(),
            Some("joist_d")
        );
        assert_eq!(
            source_name(&("floor1.fn1".into(), "val:out".into())).as_deref(),
            Some("floor1.fn1")
        );
        assert_eq!(
            source_name(&("floor1.rimS".into(), "val:d".into())).as_deref(),
            Some("floor1.rimS.d")
        );
        assert_eq!(source_name(&("floor1.j".into(), "der:count".into())), None);
    }
}
