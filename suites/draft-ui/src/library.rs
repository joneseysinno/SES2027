//! The company library: built-in items (read only, copy to change) and the
//! company's own assemblies, elements and parts, edited as parameters and
//! pieces with boundary functions, with a live 3D and elevation preview.

use dioxus::prelude::*;
use ses_ui::{Badge, Banner, Button, ConfirmButton, Pod, Tone, use_action, use_api, use_get};
use suite_draft::client;
use suite_draft::drawing::{
    Category, Draw, Drawing, Face, Item, Level, Param, Piece, Placed, Role, ViewSpec, svg, views,
};
use suite_draft::dto::{LibraryEntry, SaveLibraryItem};

#[component]
pub fn LibraryEditor() -> Element {
    let mut version = use_signal(|| 0u32);
    let library = use_get::<Vec<LibraryEntry>>(move || {
        let _ = version();
        format!("{}?v={}", client::library_path(), version())
    });
    let mut picked = use_signal(|| None::<String>);
    let entries: Vec<LibraryEntry> = match &*library.read() {
        Some(Ok(l)) => l.clone(),
        Some(Err(e)) => return rsx! { Banner { tone: Tone::Bad, message: e.to_string() } },
        None => return rsx! { div { class: "loading", "Loading the library…" } },
    };
    let current = picked().and_then(|k| entries.iter().find(|e| e.source() == k).cloned());
    rsx! {
        style { {svg::STYLE} }
        style { {crate::drawings::CSS} }
        div { class: "dw-grid lib-grid",
            div { class: "dw-palette",
                h3 { "Company library" }
                div { class: "muted small", "Everyone in the company sees these. Admins, engineers and drafters add and change them." }
                if entries.iter().any(|e| e.can_edit) || entries.iter().all(|e| e.builtin) {
                    Button { small: true, onclick: move |_| {
                        let mut item = suite_draft::drawing::builtins::post();
                        item.key = String::new();
                        item.name = "New item".into();
                        picked.set(Some("new".into()));
                        NEW.with(|n| *n.borrow_mut() = Some(item));
                    }, "New item" }
                }
                for level in Level::ALL {
                    div { class: "dw-level", "{level.label()}s" }
                    for e in entries.iter().filter(|e| e.item.level == level).cloned() {
                        div { key: "{e.source()}", class: if picked() == Some(e.source()) { "dw-entry on" } else { "dw-entry" },
                            onclick: { let k = e.source(); move |_| picked.set(Some(k.clone())) },
                            div {
                                div { "{e.item.name}" }
                                div { class: "muted small", "{e.item.category.label()} · " if e.builtin { "built-in" } else { "company, revision {e.revision}" } }
                            }
                        }
                    }
                }
            }
            div {
                match (picked().as_deref(), current) {
                    (Some("new"), _) => {
                        let item = NEW.with(|n| n.borrow().clone()).unwrap_or_else(suite_draft::drawing::builtins::post);
                        let k = "new";
                        rsx! { ItemForm { key: "{k}", entry: LibraryEntry { id: None, builtin: false, item, revision: 0, updated_at: 0, can_edit: true }, on_saved: move |k: String| { picked.set(Some(k)); version += 1; } } }
                    }
                    (_, Some(e)) => rsx! { ItemForm { key: "{e.source()}-{e.revision}", entry: e.clone(), on_saved: move |k: String| { picked.set(Some(k)); version += 1; } } },
                    _ => rsx! { Pod { title: "Pick an item".to_string(), note: "Pick a built-in to see how it is written, then copy it to make the company's own version. An assembly holds elements; an element can be made of parts. Sizes and positions are formulas over the item's parameters.".to_string() } },
                }
            }
        }
    }
}

thread_local! {
    static NEW: std::cell::RefCell<Option<Item>> = const { std::cell::RefCell::new(None) };
}

fn preview(item: &Item) -> (Option<String>, Vec<(String, suite_draft::drawing::Sheet)>) {
    if let Err(e) = item.check() {
        return (Some(e), Vec::new());
    }
    let d = Drawing {
        name: item.name.clone(),
        items: vec![Placed::new("p", item.clone())],
    };
    let m = d.resolve();
    let mut out = Vec::new();
    for (name, spec) in [
        ("3D", ViewSpec::Iso),
        (
            "South",
            ViewSpec::Elevation {
                face: Face::South,
                structural: false,
            },
        ),
        (
            "East",
            ViewSpec::Elevation {
                face: Face::East,
                structural: false,
            },
        ),
    ] {
        if let Ok(s) = views::sheet(&d, &m, &spec) {
            out.push((name.to_string(), s));
        }
    }
    (m.findings.first().cloned(), out)
}

#[component]
fn ItemForm(entry: LibraryEntry, on_saved: EventHandler<String>) -> Element {
    let item = use_signal(|| entry.item.clone());
    let api = use_api();
    let action = use_action();
    let editable = !entry.builtin && entry.can_edit;
    let it = item();
    let (problem, sheets) = preview(&it);
    let set = move |f: Box<dyn FnOnce(&mut Item)>| {
        let mut it = item;
        it.with_mut(|i| f(i));
    };
    let entry2 = entry.clone();
    let save = move |_| {
        let api = api.clone();
        let e = entry2.clone();
        let body = SaveLibraryItem {
            revision: e.revision,
            item: item(),
        };
        action.run(async move {
            let saved = match e.id {
                Some(id) => client::save_library_item(&api, id, &body).await?,
                None => client::add_library_item(&api, &body).await?,
            };
            on_saved.call(saved.source());
            Ok(())
        });
    };
    let api2 = use_api();
    let copy = {
        let e = entry.clone();
        move |_| {
            let api = api2.clone();
            let mut it = e.item.clone();
            it.key = format!("{}-company", it.key);
            it.name = format!("{} (company)", it.name);
            action.run(async move {
                let saved = client::add_library_item(
                    &api,
                    &SaveLibraryItem {
                        revision: 0,
                        item: it,
                    },
                )
                .await?;
                on_saved.call(saved.source());
                Ok(())
            });
        }
    };
    let api3 = use_api();
    let remove = {
        let id = entry.id;
        move |_| {
            let api = api3.clone();
            action.run(async move {
                if let Some(id) = id {
                    client::delete_library_item(&api, id).await?;
                }
                on_saved.call(String::new());
                Ok(())
            });
        }
    };
    let txt = move |v: String, f: fn(&mut Item, String)| set(Box::new(move |i| f(i, v)));
    rsx! {
        Pod { title: it.name.clone(),
            note: if entry.builtin { "Built-in: copy it to the company library to change it.".to_string() } else { format!("Company item, revision {}", entry.revision) },
            commands: rsx! {
                if entry.builtin { Button { small: true, primary: true, busy: action.busy(), onclick: copy, "Copy to company library" } }
                if editable { Button { small: true, primary: true, busy: action.busy(), disabled: problem.is_some(), onclick: save, "Save" } }
                if editable && entry.id.is_some() {
                    ConfirmButton { label: "Delete".to_string(), confirm_label: "Delete it".to_string(), small: true, danger: true, prompt: "Drawings keep their own copies.".to_string(), on_confirm: remove }
                }
            },
            {action.error()}
            if let Some(p) = &problem { Banner { tone: Tone::Bad, message: p.clone() } }
            div { class: "lib-previews",
                for (name, s) in sheets {
                    div { key: "{name}", class: "lib-preview",
                        div { class: "muted small", "{name}" }
                        {
                            let vb = svg::view_box(&s);
                            let vbs = format!("{:.2} {:.2} {:.2} {:.2}", vb[0], vb[1], vb[2], vb[3]);
                            rsx! {
                                svg { class: "ses-sheet", view_box: "{vbs}", xmlns: "http://www.w3.org/2000/svg",
                                    for (k, g) in s.groups.iter().enumerate() {
                                        g { key: "{k}", class: "{g.class}",
                                            for (j, sh) in g.shapes.iter().enumerate() {
                                                path { key: "{j}", class: "{sh.class}", d: svg::path_d(&sh.pts, sh.open) }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            fieldset { disabled: !editable, class: "dw-fields",
                div { class: "dw-row",
                    label { class: "field", span { "Name" } input { value: "{it.name}", onchange: move |e| txt(e.value(), |i, v| i.name = v) } }
                    label { class: "field", span { "Key" } input { value: "{it.key}", onchange: move |e| txt(e.value(), |i, v| i.key = v) } }
                    label { class: "field", span { "Level" }
                        select { onchange: move |e| { let v = e.value(); set(Box::new(move |i| if let Some(l) = Level::ALL.into_iter().find(|l| l.label() == v) { i.level = l })) },
                            for l in Level::ALL { option { key: "{l.label()}", selected: it.level == l, "{l.label()}" } }
                        }
                    }
                }
                div { class: "dw-row",
                    label { class: "field", span { "Category" }
                        select { onchange: move |e| { let v = e.value(); set(Box::new(move |i| if let Some(c) = Category::ALL.into_iter().find(|c| c.label() == v) { i.category = c })) },
                            for c in Category::ALL { option { key: "{c.label()}", selected: it.category == c, "{c.label()}" } }
                        }
                    }
                    label { class: "field", style: "grid-column: span 2", span { "Note" } input { value: "{it.note}", onchange: move |e| txt(e.value(), |i, v| i.note = v) } }
                }
                div { class: "dw-level", "Parameters" }
                table { class: "dw-table lib-table",
                    thead { tr { th { "Name" } th { "Value or formula" } th { "Label" } th {} } }
                    tbody {
                        for (k, p) in it.params.iter().enumerate() {
                            tr { key: "p{k}",
                                td { input { value: "{p.name}", onchange: move |e| { let v = e.value(); set(Box::new(move |i| i.params[k].name = v)) } } }
                                td { input { value: "{p.value}", onchange: move |e| { let v = e.value(); set(Box::new(move |i| i.params[k].value = v)) } } }
                                td { input { value: "{p.label}", onchange: move |e| { let v = e.value(); set(Box::new(move |i| i.params[k].label = v)) } } }
                                td { if editable { button { class: "btn small ghost", onclick: move |_| set(Box::new(move |i| { i.params.remove(k); })), "✕" } } }
                            }
                        }
                    }
                }
                if editable { Button { small: true, ghost: true, onclick: move |_| set(Box::new(|i| i.params.push(Param::new("new", "0", "")))), "Add parameter" } }
                div { class: "dw-level", "Pieces (x along length, y across, z up; z = 0 is the face it bears on)" }
                div { class: "lib-pieces",
                    for (k, p) in it.pieces.iter().enumerate() {
                        PieceRow { key: "q{k}", k, piece: p.clone(), editable, on_change: move |(k, np): (usize, Option<Piece>)| set(Box::new(move |i| match np { Some(np) => i.pieces[k] = np, None => { i.pieces.remove(k); } })) }
                    }
                }
                if editable { Button { small: true, ghost: true, onclick: move |_| set(Box::new(|i| { let n = i.pieces.len() + 1; i.pieces.push(Piece::new(&format!("Piece {n}"), Level::Element, ["0", "0", "0"], ["12", "12", "12"])); })), "Add piece" } }
            }
        }
    }
}

#[component]
fn PieceRow(
    k: usize,
    piece: Piece,
    editable: bool,
    on_change: EventHandler<(usize, Option<Piece>)>,
) -> Element {
    let p = piece.clone();
    let upd = move |f: Box<dyn FnOnce(&mut Piece)>| {
        let mut q = piece.clone();
        f(&mut q);
        on_change.call((k, Some(q)));
    };
    let opt = |s: &Option<String>| s.clone().unwrap_or_default();
    let rep_count = p
        .repeat
        .as_ref()
        .map(|r| r.count.clone())
        .unwrap_or_default();
    rsx! {
        div { class: "lib-piece",
            div { class: "dw-row",
                label { class: "field", span { "Name" } input { value: "{p.name}", onchange: { let upd = upd.clone(); move |e: FormEvent| { let v = e.value(); upd(Box::new(move |q| q.name = v)) } } } }
                label { class: "field", span { "Level" }
                    select { onchange: { let upd = upd.clone(); move |e: FormEvent| { let v = e.value(); upd(Box::new(move |q| if let Some(l) = Level::ALL.into_iter().find(|l| l.label() == v) { q.level = l })) } },
                        for l in [Level::Element, Level::Part] { option { key: "{l.label()}", selected: p.level == l, "{l.label()}" } }
                    }
                }
                label { class: "field", span { "Role" }
                    select { onchange: { let upd = upd.clone(); move |e: FormEvent| { let v = e.value(); upd(Box::new(move |q| if let Some(r) = Role::ALL.into_iter().find(|r| r.label() == v) { q.role = r })) } },
                        for r in Role::ALL { option { key: "{r.label()}", selected: p.role == r, "{r.label()}" } }
                    }
                }
            }
            div { class: "dw-row",
                for (j, axis) in ["x", "y", "z"].into_iter().enumerate() {
                    label { key: "at{j}", class: "field", span { "At {axis}" } input { value: "{p.at[j]}", onchange: { let upd = upd.clone(); move |e: FormEvent| { let v = e.value(); upd(Box::new(move |q| q.at[j] = v)) } } } }
                }
            }
            div { class: "dw-row",
                for (j, axis) in ["Length (x)", "Width (y)", "Depth (z)"].into_iter().enumerate() {
                    label { key: "sz{j}", class: "field", span { "{axis}" } input { value: "{p.size[j]}", onchange: { let upd = upd.clone(); move |e: FormEvent| { let v = e.value(); upd(Box::new(move |q| q.size[j] = v)) } } } }
                }
            }
            div { class: "dw-row",
                label { class: "field", span { "Repeat count" } input { value: "{rep_count}", placeholder: "1", onchange: { let upd = upd.clone(); move |e: FormEvent| { let v = e.value(); upd(Box::new(move |q| { if v.trim().is_empty() { q.repeat = None } else { let step = q.repeat.as_ref().map(|r| r.step.clone()).unwrap_or_else(|| ["0".into(), "0".into(), "0".into()]); q.repeat = Some(suite_draft::drawing::Repeat { count: v, step }) } })) } } } }
                label { class: "field", span { "Tilt, ° about x" } input { value: "{opt(&p.tilt)}", onchange: { let upd = upd.clone(); move |e: FormEvent| { let v = e.value(); upd(Box::new(move |q| q.tilt = (!v.trim().is_empty()).then_some(v))) } } } }
                label { class: "field", span { "Only when" } input { value: "{opt(&p.when)}", placeholder: "always", onchange: { let upd = upd.clone(); move |e: FormEvent| { let v = e.value(); upd(Box::new(move |q| q.when = (!v.trim().is_empty()).then_some(v))) } } } }
            }
            div { class: "dw-row",
                label { class: "field", span { "Material" } input { value: "{p.material}", onchange: { let upd = upd.clone(); move |e: FormEvent| { let v = e.value(); upd(Box::new(move |q| q.material = v)) } } } }
                label { class: "field", span { "Part of element" } input { value: "{opt(&p.of)}", placeholder: "(none)", onchange: { let upd = upd.clone(); move |e: FormEvent| { let v = e.value(); upd(Box::new(move |q| q.of = (!v.trim().is_empty()).then_some(v))) } } } }
                label { class: "field", span { "In plan" }
                    select { onchange: { let upd = upd.clone(); move |e: FormEvent| { let v = e.value(); upd(Box::new(move |q| if let Some(d) = Draw::ALL.into_iter().find(|d| d.label() == v) { q.draw = d })) } },
                        for d in Draw::ALL { option { key: "{d.label()}", selected: p.draw == d, "{d.label()}" } }
                    }
                }
            }
            if editable {
                button { class: "btn small ghost", onclick: move |_| on_change.call((k, None)), "Remove piece" }
            }
            if p.of.is_some() { Badge { tone: Tone::Info, text: "Part".to_string() } }
        }
    }
}
