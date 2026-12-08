//! The side panel of a design (ADR 0027): every size, place and grouping
//! the window's tools made, as boundary functions you can type over.
//!
//! Edits go into the design document (the one save path); the window
//! redraws from the document, so a typed size and a drawn one are the
//! same thing.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use ses_ui::Doc;
use suite_draft::design::{Body, Design, Face, Place, Source, Value};
use suite_draft::dto::DesignDto;

fn body_fields(b: &Body) -> Vec<(&'static str, String)> {
    match b {
        Body::Block { x, y, z } => vec![("x", x.clone()), ("y", y.clone()), ("z", z.clone())],
        Body::Rod { d, length } => vec![("⌀", d.clone()), ("length", length.clone())],
        Body::Profile { depth, outer } => vec![
            ("depth", depth.clone()),
            ("corners", outer.len().to_string()),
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
        _ => {}
    }
}

#[component]
pub fn DesignPanel(doc: Doc<DesignDto>, picked: String) -> Element {
    let mut checked = use_signal(BTreeSet::<String>::new);
    let mut group_name = use_signal(String::new);
    let Some(dto) = doc.get() else {
        return rsx! { div { class: "dw3-side", "Loading the design…" } };
    };
    let d: Design = dto.design.clone();
    let solved = d.solve();
    let can = dto.can_edit;
    let part_ids: Vec<String> = d.parts.iter().map(|p| p.id.clone()).collect();
    let element_ids: Vec<(String, String)> = d
        .elements
        .iter()
        .map(|e| (e.id.clone(), e.name.clone()))
        .collect();

    let edit = move |f: Box<dyn FnOnce(&mut Design)>| {
        doc.edit(|dto| f(&mut dto.design));
    };

    rsx! {
        div { class: "dw3-side",
            div { class: "dw3-head",
                input {
                    r#type: "text",
                    value: "{d.name}",
                    disabled: !can,
                    style: "font-weight: 600; width: 180px;",
                    onchange: move |e| { let v = e.value(); edit(Box::new(move |d| d.name = v)); },
                }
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

            h4 { "Values" }
            for (i, v) in d.values.iter().enumerate() {
                div { class: "dw3-row", key: "v{i}",
                    input {
                        value: "{v.name}", disabled: !can,
                        onchange: move |e| { let s = e.value(); edit(Box::new(move |d| if let Some(v) = d.values.get_mut(i) { v.name = s })); },
                    }
                    input {
                        value: "{v.formula}", disabled: !can, placeholder: "3/4\" or t * 2",
                        onchange: move |e| { let s = e.value(); edit(Box::new(move |d| if let Some(v) = d.values.get_mut(i) { v.formula = s })); },
                    }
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
                    let element = p.element.clone().unwrap_or_default();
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
                                    button { class: "dw-chip",
                                        onclick: move |_| { let k = id2.clone(); edit(Box::new(move |d| d.remove_part(&k))); },
                                        "Remove"
                                    }
                                }
                            }
                            div { class: "dw3-row",
                                span { "name" }
                                input { value: "{p.name}", disabled: !can,
                                    onchange: move |e| { let s = e.value(); edit(Box::new(move |d| d.parts[i].name = s)); } }
                                span { "material" }
                                input { value: "{p.material}", disabled: !can, placeholder: "A36, SPF #2, concrete",
                                    onchange: move |e| { let s = e.value(); edit(Box::new(move |d| d.parts[i].material = s)); } }
                                span { "element" }
                                select { disabled: !can,
                                    onchange: move |e| { let s = e.value(); edit(Box::new(move |d| d.parts[i].element = (!s.is_empty()).then_some(s))); },
                                    option { value: "", selected: element.is_empty(), "none" }
                                    for (eid, ename) in element_ids.iter() {
                                        option { value: "{eid}", selected: element == *eid, "{eid} {ename}" }
                                    }
                                }
                            }
                            div { class: "dw3-dims",
                                for (name, value) in fields {
                                    label { key: "{name}",
                                        span { class: "dw3-note", "{name}" }
                                        input { value: "{value}", disabled: !can || name == "corners",
                                            onchange: move |e| { let s = e.value(); edit(Box::new(move |d| set_body(&mut d.parts[i].body, name, s))); } }
                                    }
                                }
                            }
                            if holes > 0 {
                                div { class: "dw3-note", "{holes} hole(s) through it" }
                            }
                            match place {
                                None => rsx! { div { class: "dw3-note", "Starts the design (everything else is related to it)." } },
                                Some(pl) => rsx! {
                                    PlaceRow { doc, index: i, place: pl, others, can }
                                },
                            }
                        }
                    }
                }
            }

            h4 { "Elements" }
            for (k, e) in d.elements.iter().enumerate() {
                div { class: "dw3-row", key: "{e.id}",
                    b { "{e.id}" }
                    div { style: "display: flex; gap: 4px;",
                        input { value: "{e.name}", disabled: !can, placeholder: "name",
                            onchange: move |ev| { let s = ev.value(); edit(Box::new(move |d| d.elements[k].name = s)); } }
                        input { value: "{e.kind}", disabled: !can, placeholder: "beam, lug, post",
                            onchange: move |ev| { let s = ev.value(); edit(Box::new(move |d| d.elements[k].kind = s)); } }
                    }
                }
            }
            if can {
                div { style: "display: flex; gap: 4px; margin-top: 4px;",
                    input {
                        value: "{group_name}", placeholder: "Element name",
                        oninput: move |e| group_name.set(e.value()),
                    }
                    button { class: "dw-chip",
                        disabled: checked().is_empty(),
                        onclick: move |_| {
                            let parts: Vec<String> = checked.peek().iter().cloned().collect();
                            let name = group_name.peek().clone();
                            edit(Box::new(move |d| { d.group(&parts, &name, ""); }));
                            checked.write().clear();
                            group_name.set(String::new());
                        },
                        "Make element from checked parts"
                    }
                }
            }
        }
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
                input { value: "{place.at[0]}", disabled: !can || place.locked,
                    onchange: move |e| { let s = e.value(); edit(Box::new(move |pl| pl.at[0] = s)); } }
                input { value: "{place.at[1]}", disabled: !can || place.locked,
                    onchange: move |e| { let s = e.value(); edit(Box::new(move |pl| pl.at[1] = s)); } }
            }
            span { "gap" }
            div { style: "display: flex; gap: 6px; align-items: center;",
                input { value: "{place.gap}", disabled: !can || place.locked, style: "width: 70px;",
                    onchange: move |e| { let s = e.value(); edit(Box::new(move |pl| pl.gap = s)); } }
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
