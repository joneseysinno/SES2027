//! The side panel of a design (ADR 0027, ADR 0028): every size, place,
//! group and repeat the window's tools made, as boundary functions you
//! can type over. Groups show as one tree: systems > assemblies >
//! elements > parts.
//!
//! Edits go into the design document (the one save path); the window
//! redraws from the document, so a typed size and a drawn one are the
//! same thing.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use ses_ui::Doc;
use suite_draft::design::{
    Axis, Body, Design, Face, GroupLevel, Place, RelKind, Relate, Repeat, Source, Value,
};
use suite_draft::dto::DesignDto;

fn body_fields(b: &Body) -> Vec<(&'static str, String)> {
    match b {
        Body::Block { x, y, z } => vec![("x", x.clone()), ("y", y.clone()), ("z", z.clone())],
        Body::Rod { d, length } => vec![("⌀", d.clone()), ("length", length.clone())],
        Body::Profile { depth, outer } => vec![
            ("depth", depth.clone()),
            ("corners", outer.len().to_string()),
        ],
        Body::Section {
            shape,
            length,
            along,
        } => vec![
            ("shape", shape.clone()),
            ("length", length.clone()),
            ("along", along.name().to_string()),
        ],
    }
}

fn set_body(b: &mut Body, field: &str, v: String) {
    match (b, field) {
        (Body::Block { x, .. }, "x") => *x = v,
        (Body::Block { y, .. }, "y") => *y = v,
        (Body::Block { z, .. }, "z") => *z = v,
        (Body::Rod { d, .. }, "⌀") => *d = v,
        (Body::Rod { length, .. }, "length") => *length = v,
        (Body::Profile { depth, .. }, "depth") => *depth = v,
        (Body::Section { shape, .. }, "shape") => *shape = v,
        (Body::Section { length, .. }, "length") => *length = v,
        (Body::Section { along, .. }, "along") => {
            if let Some(a) = Axis::from_name(v.trim()) {
                *along = a
            }
        }
        _ => {}
    }
}

type RepeatEdit = Box<dyn FnOnce(&mut Option<Repeat>)>;

/// The repeat of a part or a group, by key.
fn repeat_of<'a>(d: &'a mut Design, key: &str) -> Option<&'a mut Option<Repeat>> {
    if let Some(i) = d.part(key) {
        return Some(&mut d.parts[i].repeat);
    }
    let g = d.group_at(key)?;
    Some(&mut d.groups[g].repeat)
}

/// Groups in tree order (a parent before its children), with depth.
fn tree_order(d: &Design) -> Vec<(usize, usize)> {
    fn walk(d: &Design, parent: Option<&str>, depth: usize, out: &mut Vec<(usize, usize)>) {
        for (k, g) in d.groups.iter().enumerate() {
            let top =
                parent.is_none() && g.parent.as_deref().is_none_or(|p| d.group_at(p).is_none());
            if (top || g.parent.as_deref() == parent) && !out.iter().any(|(j, _)| *j == k) {
                out.push((k, depth));
                walk(d, Some(&g.id), depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(d, None, 0, &mut out);
    out
}

#[component]
pub fn DesignPanel(doc: Doc<DesignDto>, picked: String) -> Element {
    let mut checked = use_signal(BTreeSet::<String>::new);
    let mut group_name = use_signal(String::new);
    let mut level = use_signal(|| GroupLevel::Element);
    let mut said = use_signal(|| None::<String>);
    let Some(dto) = doc.get() else {
        return rsx! { div { class: "dw3-side", "Loading the design…" } };
    };
    let d: Design = dto.design.clone();
    let solved = d.solve();
    let can = dto.can_edit;
    let part_ids: Vec<String> = d.parts.iter().map(|p| p.id.clone()).collect();
    let group_ids: Vec<(String, String)> = d
        .groups
        .iter()
        .map(|g| {
            (
                g.id.clone(),
                format!("{} {} ({})", g.id, g.name, g.level.name()),
            )
        })
        .collect();
    let tree = tree_order(&d);

    let edit = move |f: Box<dyn FnOnce(&mut Design)>| {
        doc.edit(|dto| f(&mut dto.design));
    };

    rsx! {
        div { class: "dw3-side",
            div { class: "dw3-head",
                ses_ui::EngineerInput { compact: true, text: format!("{}", d.name), disabled: !can, style: "font-weight: 600; width: 180px;", live: false, on_text: move |__t: String| { let v = __t.clone(); edit(Box::new(move |d| d.name = v)); } }
                {doc.status_bar()}
            }
            if d.parts.is_empty() {
                p { class: "dw3-note",
                    "Empty. Pick Block, Rod or Sketch over the window, click the grid, type sizes (4'-6, 300mm) and Enter. The first part is where the design starts; every other part sits on a face of another."
                }
            }
            for f in solved.flags.iter() {
                div { class: "dw3-flag", "⚠ {f.message}" }
            }

            datalist { id: "dw3-shapes-panel",
                for h in ses_shapes::suggest("", 2000) { option { value: "{h}" } }
            }
            h4 { "Values" }
            for (i, v) in d.values.iter().enumerate() {
                div { class: "dw3-row", key: "v{i}",
                    ses_ui::EngineerInput { compact: true, text: format!("{}", v.name), disabled: !can, live: false, on_text: move |__t: String| { let s = __t.clone(); edit(Box::new(move |d| if let Some(v) = d.values.get_mut(i) { v.name = s })); } }
                    ses_ui::EngineerInput { compact: true, text: format!("{}", v.formula), disabled: !can, placeholder: "3/4\" or t * 2", live: false, on_text: move |__t: String| { let s = __t.clone(); edit(Box::new(move |d| if let Some(v) = d.values.get_mut(i) { v.formula = s })); } }
                }
            }
            if can {
                button { class: "dw-chip",
                    onclick: move |_| edit(Box::new(|d| {
                        let n = d.values.len() + 1;
                        d.values.push(Value { name: format!("v{n}"), formula: "1\"".into() });
                    })),
                    "+ value"
                }
            }

            h4 { "Parts" }
            for (i, p) in d.parts.iter().enumerate() {
                {
                    let id = p.id.clone();
                    let id2 = p.id.clone();
                    let is_checked = checked().contains(&p.id);
                    let fields = body_fields(&p.body);
                    let place = p.place.clone();
                    let others: Vec<String> = part_ids.iter().filter(|x| **x != p.id).cloned().collect();
                    let group = p.group.clone().unwrap_or_default();
                    let id3 = p.id.clone();
                    let rep = p.repeat.clone();
                    let holes = p.holes.len();
                    rsx! {
                        div { key: "{p.id}", class: if picked == p.id { "dw3-part picked" } else { "dw3-part" },
                            div { class: "dw3-head",
                                label {
                                    input {
                                        r#type: "checkbox", checked: is_checked,
                                        onchange: move |_| {
                                            let mut c = checked.write();
                                            if !c.remove(&id) { c.insert(id.clone()); }
                                        },
                                    }
                                    b { " {p.id}" }
                                }
                                if can {
                                    span {
                                        button { class: "dw-chip", title: "a new part beside it, related the same way",
                                            onclick: move |_| { let k = id3.clone(); edit(Box::new(move |d| { let r = d.copy(&k); said.set(Some(match r { Ok(c) => format!("Copied {k} as {c}"), Err(e) => e })); })); },
                                            "Copy"
                                        }
                                        button { class: "dw-chip",
                                            onclick: move |_| { let k = id2.clone(); edit(Box::new(move |d| d.remove_part(&k))); },
                                            "Remove"
                                        }
                                    }
                                }
                            }
                            div { class: "dw3-row",
                                span { "name" }
                                ses_ui::EngineerInput { compact: true, text: format!("{}", p.name), disabled: !can, live: false, on_text: move |__t: String| { let s = __t.clone(); edit(Box::new(move |d| d.parts[i].name = s)); } }
                                span { "material" }
                                ses_ui::EngineerInput { compact: true, text: format!("{}", p.material), disabled: !can, placeholder: "A36, SPF #2, concrete", live: false, on_text: move |__t: String| { let s = __t.clone(); edit(Box::new(move |d| d.parts[i].material = s)); } }
                                span { "in" }
                                select { disabled: !can,
                                    onchange: move |e| { let s = e.value(); edit(Box::new(move |d| d.parts[i].group = (!s.is_empty()).then_some(s))); },
                                    option { value: "", selected: group.is_empty(), "none" }
                                    for (gid, glabel) in group_ids.iter() {
                                        option { value: "{gid}", selected: group == *gid, "{glabel}" }
                                    }
                                }
                            }
                            div { class: "dw3-dims",
                                for (name, value) in fields {
                                    label { key: "{name}",
                                        span { class: "dw3-note", "{name}" }
                                        ses_ui::EngineerInput { compact: true, text: format!("{}", value), disabled: !can || name == "corners", list: (if name == "shape" { "dw3-shapes-panel" } else { "" }).to_string(), title: if name == "shape" { "W12x26, HSS6x6x1/4, L4x4x1/2, C10x15.3, Pipe4STD, 2x10, 6x6" } else if name == "along" { "x, y or z" } else { "" }, live: false, on_text: move |__t: String| { let s = __t.clone(); edit(Box::new(move |d| set_body(&mut d.parts[i].body, name, s))); } }
                                    }
                                }
                            }
                            if holes > 0 {
                                div { class: "dw3-note", "{holes} hole(s) through it" }
                            }
                            RepeatRow { doc, of: p.id.clone(), repeat: rep, can }
                            match place {
                                None => rsx! { div { class: "dw3-note", "Starts the design (everything else is related to it)." } },
                                Some(pl) => rsx! {
                                    PlaceRow { doc, index: i, place: pl, others: others.clone(), can }
                                    RelRows { doc, index: i, rels: p.rels.clone(), others, can }
                                },
                            }
                        }
                    }
                }
            }

            h4 { "Groups" }
            p { class: "dw3-note",
                "Elements gather parts, assemblies gather elements, systems gather assemblies. A group moves by its base part: pick Place, click one of its parts, press Tab until the group lights up, then click where it goes."
            }
            for (k, depth) in tree.iter().copied() {
                {
                    let g = d.groups[k].clone();
                    let gid = g.id.clone();
                    let (gid2, gid3, gid4) = (g.id.clone(), g.id.clone(), g.id.clone());
                    let is_checked = checked().contains(&g.id);
                    let base = match d.base_part(&g.id) {
                        Ok(b) => format!("moves with {}", d.parts[b].id),
                        Err(e) => e,
                    };
                    let count = d.parts_in(&g.id).len();
                    let bigger: Vec<(String, String)> = d
                        .groups
                        .iter()
                        .filter(|x| x.level > g.level)
                        .map(|x| (x.id.clone(), format!("{} {}", x.id, x.name)))
                        .collect();
                    let parent = g.parent.clone().unwrap_or_default();
                    let indent = depth * 14;
                    rsx! {
                        div { key: "{g.id}", class: if picked == g.id { "dw3-part picked" } else { "dw3-part" },
                            style: "margin-left: {indent}px;",
                            div { class: "dw3-head",
                                label {
                                    input {
                                        r#type: "checkbox", checked: is_checked,
                                        onchange: move |_| {
                                            let mut c = checked.write();
                                            if !c.remove(&gid) { c.insert(gid.clone()); }
                                        },
                                    }
                                    b { " {g.id}" }
                                    span { class: "dw3-note", " {g.level.name()} · {count} part(s)" }
                                }
                                if can {
                                    span {
                                        button { class: "dw-chip", title: "new records for it and everything in it, beside it",
                                            onclick: move |_| { let k = gid2.clone(); edit(Box::new(move |d| { let r = d.copy(&k); said.set(Some(match r { Ok(c) => format!("Copied {k} as {c}"), Err(e) => e })); })); },
                                            "Copy"
                                        }
                                        button { class: "dw-chip", title: "take the group away; what was in it moves up",
                                            onclick: move |_| { let k = gid3.clone(); edit(Box::new(move |d| d.ungroup(&k))); },
                                            "Ungroup"
                                        }
                                    }
                                }
                            }
                            div { class: "dw3-row",
                                span { "name" }
                                div { style: "display: flex; gap: 4px;",
                                    ses_ui::EngineerInput { compact: true, text: format!("{}", g.name), disabled: !can, placeholder: "name", live: false, on_text: move |__t: String| { let s = __t.clone(); edit(Box::new(move |d| d.groups[k].name = s)); } }
                                    ses_ui::EngineerInput { compact: true, text: format!("{}", g.kind), disabled: !can, placeholder: "beam, lug, floor", live: false, on_text: move |__t: String| { let s = __t.clone(); edit(Box::new(move |d| d.groups[k].kind = s)); } }
                                }
                                span { "in" }
                                select { disabled: !can || bigger.is_empty(),
                                    onchange: move |e| {
                                        let s = e.value();
                                        let k = gid4.clone();
                                        edit(Box::new(move |d| {
                                            if let Err(e) = d.set_parent(&k, (!s.is_empty()).then_some(s.as_str())) { said.set(Some(e)); }
                                        }));
                                    },
                                    option { value: "", selected: parent.is_empty(), "none" }
                                    for (bid, blabel) in bigger.iter() {
                                        option { value: "{bid}", selected: parent == *bid, "{blabel}" }
                                    }
                                }
                            }
                            div { class: "dw3-note", "{base}" }
                            RepeatRow { doc, of: g.id.clone(), repeat: g.repeat.clone(), can }
                        }
                    }
                }
            }
            if let Some(m) = said() {
                div { class: "dw3-note", "{m}" }
            }
            if can {
                div { style: "display: flex; gap: 4px; margin-top: 4px; flex-wrap: wrap;",
                    ses_ui::EngineerInput { compact: true, text: format!("{}", group_name), placeholder: "Name", on_text: move |__t: String| group_name.set(__t.clone()) }
                    select {
                        onchange: move |e| if let Some(l) = GroupLevel::from_name(&e.value()) { level.set(l) },
                        for l in GroupLevel::ALL {
                            option { value: "{l.name()}", selected: l == level(), "{l.name()}" }
                        }
                    }
                    button { class: "dw-chip",
                        disabled: checked().is_empty(),
                        onclick: move |_| {
                            let members: Vec<String> = checked.peek().iter().cloned().collect();
                            let name = group_name.peek().clone();
                            let lv = *level.peek();
                            edit(Box::new(move |d| {
                                match d.group(&members, lv, &name, "") {
                                    Ok(id) => said.set(Some(format!("Made {} {id}", lv.name()))),
                                    Err(e) => said.set(Some(e)),
                                }
                            }));
                            checked.write().clear();
                            group_name.set(String::new());
                        },
                        "Make {level().name()} from checked"
                    }
                }
            }
        }
    }
}

/// A part's or group's repeat: one record, drawn `count` times, `spacing`
/// apart along its own (or its base part's) x, y or z.
#[component]
fn RepeatRow(doc: Doc<DesignDto>, of: String, repeat: Option<Repeat>, can: bool) -> Element {
    // A Copy handle on the key, so every handler can use it. Rows are
    // keyed by id, so a row's key never changes.
    let key = use_signal(|| of.clone());
    let mut split_k = use_signal(|| 1u32);
    let edit = move |f: RepeatEdit| {
        let k = key.peek().clone();
        doc.edit(move |dto| {
            if let Some(r) = repeat_of(&mut dto.design, &k) {
                f(r);
            }
        });
    };
    match repeat {
        None => rsx! {
            if can {
                button { class: "dw-chip", title: "one record, many copies (joists at 16\" o.c.)",
                    onclick: move |_| edit(Box::new(|r| *r = Some(Repeat { count: 2, spacing: "16\"".into(), along: Axis::X, skip: vec![] }))),
                    "+ repeat"
                }
            }
        },
        Some(r) => rsx! {
            div { class: "dw3-row",
                span { "repeat" }
                div { style: "display: flex; gap: 4px; align-items: center;",
                    ses_ui::EngineerInput { compact: true, integer: true, value: Some(r.count as f64), disabled: !can, style: "width: 56px;", live: false,
                        on_value: move |v: Option<f64>| { let Some(v) = v else { return }; let n = v.max(1.0) as u32; edit(Box::new(move |r| if let Some(r) = r { r.count = n })); } }
                    span { class: "dw3-note", "×" }
                    ses_ui::EngineerInput { compact: true, text: format!("{}", r.spacing), disabled: !can, style: "width: 70px;", placeholder: "16\"", live: false, on_text: move |__t: String| { let s = __t.clone(); edit(Box::new(move |r| if let Some(r) = r { r.spacing = s })); } }
                    select { disabled: !can,
                        onchange: move |e| { let a = Axis::from_name(&e.value()).unwrap_or_default(); edit(Box::new(move |r| if let Some(r) = r { r.along = a })); },
                        for a in Axis::ALL {
                            option { value: "{a.name()}", selected: a == r.along, "along {a.name()}" }
                        }
                    }
                    if can {
                        button { class: "dw-chip", onclick: move |_| edit(Box::new(|r| *r = None)), "×" }
                    }
                    if can && r.count > 1 {
                        ses_ui::EngineerInput { compact: true, integer: true, style: "width: 48px;",
                            title: "which copy (1 = the first after the original)",
                            value: Some(split_k() as f64), on_value: move |v: Option<f64>| if let Some(v) = v { split_k.set((v.max(1.0) as u32).min(r.count.saturating_sub(1).max(1)) as _) } }
                        button { class: "dw-chip", title: "make that copy a part (or group) of its own, where it is",
                            onclick: move |_| {
                                let k = key.peek().clone();
                                let n = *split_k.peek();
                                doc.edit(move |dto| { let _ = dto.design.split(&k, n); });
                            },
                            "Split copy"
                        }
                    }
                }
            }
        },
    }
}

/// One part's relationship: which face of which part it sits on, and the
/// offsets, each a boundary function.
#[component]
fn PlaceRow(
    doc: Doc<DesignDto>,
    index: usize,
    place: Place,
    others: Vec<String>,
    can: bool,
) -> Element {
    let i = index;
    let edit = move |f: Box<dyn FnOnce(&mut Place)>| {
        doc.edit(|dto| {
            if let Some(pl) = dto.design.parts.get_mut(i).and_then(|p| p.place.as_mut()) {
                f(pl);
                pl.source = Source::Typed;
            }
        });
    };
    let on = place.on.clone();
    rsx! {
        div { class: "dw3-row",
            span { "sits on" }
            div { style: "display: flex; gap: 4px;",
                select { disabled: !can || place.locked,
                    onchange: move |e| {
                        let s = e.value();
                        doc.edit(|dto| {
                            // Refuse a circle here too.
                            let me = dto.design.parts[i].id.clone();
                            if !dto.design.depends_on(&s, &me)
                                && let Some(pl) = dto.design.parts[i].place.as_mut()
                            {
                                pl.on = s;
                                pl.source = Source::Typed;
                            }
                        });
                    },
                    for o in others {
                        option { value: "{o}", selected: o == on, "{o}" }
                    }
                }
                select { disabled: !can || place.locked,
                    onchange: move |e| { let s = e.value(); edit(Box::new(move |pl| if let Some(f) = Face::from_name(&s) { pl.face = f })); },
                    for f in Face::ALL {
                        option { value: "{f.name()}", selected: f == place.face, "{f.name()}" }
                    }
                }
            }
            span { "at" }
            div { style: "display: flex; gap: 4px;",
                ses_ui::EngineerInput { compact: true, text: format!("{}", place.at[0]), disabled: !can || place.locked, live: false, on_text: move |__t: String| { let s = __t.clone(); edit(Box::new(move |pl| pl.at[0] = s)); } }
                ses_ui::EngineerInput { compact: true, text: format!("{}", place.at[1]), disabled: !can || place.locked, live: false, on_text: move |__t: String| { let s = __t.clone(); edit(Box::new(move |pl| pl.at[1] = s)); } }
            }
            span { "gap" }
            div { style: "display: flex; gap: 6px; align-items: center;",
                ses_ui::EngineerInput { compact: true, text: format!("{}", place.gap), disabled: !can || place.locked, style: "width: 70px;", live: false, on_text: move |__t: String| { let s = __t.clone(); edit(Box::new(move |pl| pl.gap = s)); } }
                select { disabled: !can || place.locked, title: "quarter turns",
                    onchange: move |e| { let t: u8 = e.value().parse().unwrap_or(0); edit(Box::new(move |pl| pl.turn = t)); },
                    for t in 0..4u8 {
                        option { value: "{t}", selected: t == place.turn, "{t as u32 * 90}°" }
                    }
                }
                label { title: "grow into the face's side",
                    input { r#type: "checkbox", checked: place.flip, disabled: !can || place.locked,
                        onchange: move |e| { let b = e.checked(); edit(Box::new(move |pl| pl.flip = b)); } }
                    "flip"
                }
                label { title: "locked: nobody (and no assistant) changes it",
                    input { r#type: "checkbox", checked: place.locked, disabled: !can,
                        onchange: move |e| {
                            let b = e.checked();
                            doc.edit(|dto| if let Some(pl) = dto.design.parts.get_mut(i).and_then(|p| p.place.as_mut()) { pl.locked = b });
                        } }
                    "lock"
                }
            }
        }
    }
}

/// A part's relationships after its place: its face flush with, running up
/// to, or centred on another part's face, with an offset (ADR 0029).
#[component]
fn RelRows(
    doc: Doc<DesignDto>,
    index: usize,
    rels: Vec<Relate>,
    others: Vec<String>,
    can: bool,
) -> Element {
    let i = index;
    let edit = move |k: usize, f: Box<dyn FnOnce(&mut Relate)>| {
        doc.edit(move |dto| {
            if let Some(r) = dto.design.parts.get_mut(i).and_then(|p| p.rels.get_mut(k)) {
                f(r);
                r.source = Source::Typed;
            }
        });
    };
    let first = others.first().cloned();
    rsx! {
        for (k, r) in rels.iter().enumerate() {
            div { class: "dw3-row", key: "r{k}",
                span { "its" }
                div { style: "display: flex; gap: 4px; flex-wrap: wrap; align-items: center;",
                    select { disabled: !can || r.locked,
                        onchange: move |e| { let s = e.value(); edit(k, Box::new(move |r| if let Some(f) = Face::from_name(&s) { r.own = f })); },
                        for f in Face::ALL { option { value: "{f.name()}", selected: f == r.own, "{f.name()}" } }
                    }
                    select { disabled: !can || r.locked,
                        onchange: move |e| { let s = e.value(); edit(k, Box::new(move |r| if let Some(x) = RelKind::from_name(&s) { r.kind = x })); },
                        for x in RelKind::ALL { option { value: "{x.name()}", selected: x == r.kind, "{x.words()}" } }
                    }
                    span { "the" }
                    select { disabled: !can || r.locked,
                        onchange: move |e| { let s = e.value(); edit(k, Box::new(move |r| if let Some(f) = Face::from_name(&s) { r.face = f })); },
                        for f in Face::ALL { option { value: "{f.name()}", selected: f == r.face, "{f.name()}" } }
                    }
                    span { "of" }
                    select { disabled: !can || r.locked,
                        onchange: move |e| {
                            let s = e.value();
                            doc.edit(move |dto| {
                                let me = dto.design.parts[i].id.clone();
                                if !dto.design.depends_on(&s, &me)
                                    && let Some(r) = dto.design.parts[i].rels.get_mut(k)
                                {
                                    r.to = s;
                                    r.source = Source::Typed;
                                }
                            });
                        },
                        for o in others.iter() { option { value: "{o}", selected: *o == r.to, "{o}" } }
                    }
                    ses_ui::EngineerInput { compact: true, text: format!("{}", r.offset), disabled: !can || r.locked, placeholder: "offset", style: "width: 60px;", live: false, on_text: move |__t: String| { let s = __t.clone(); edit(k, Box::new(move |r| r.offset = s)); } }
                    if can {
                        button { class: "dw-chip",
                            onclick: move |_| doc.edit(move |dto| { if let Some(p) = dto.design.parts.get_mut(i) && k < p.rels.len() { p.rels.remove(k); } }),
                            "×"
                        }
                    }
                }
            }
        }
        if can && let Some(to) = first {
            button { class: "dw-chip", title: "flush, up to or centred on another part's face",
                onclick: move |_| {
                    let to = to.clone();
                    doc.edit(move |dto| {
                        let me = dto.design.parts[i].id.clone();
                        if !dto.design.depends_on(&to, &me) {
                            dto.design.parts[i].rels.push(Relate {
                                kind: RelKind::Flush,
                                own: Face::Left,
                                to,
                                face: Face::Left,
                                offset: String::new(),
                                locked: false,
                                source: Source::Typed,
                            });
                        }
                    });
                },
                "+ relationship"
            }
        }
    }
}
