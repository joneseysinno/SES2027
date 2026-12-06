//! The drawing window: a project's drawings, the library palette, the
//! picture (any view worked out from the 3D items), and the inspector for
//! the picked item. Every edit changes the drawing document, which saves
//! itself; the views are recomputed here from the drawing on each change.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    Badge, Banner, Button, ConfirmButton, DocSpec, EmptyState, Pod, SaveState, Stored, Tone, show,
    use_action, use_api, use_doc, use_get,
};
use suite_draft::client;
use suite_draft::drawing::expr::ft_in;
use suite_draft::drawing::model::fmt_num;
use suite_draft::drawing::{
    Discipline, Drawing, Face, Item, Level, Model, Placed, Sheet, ViewSpec, svg, views,
};
use suite_draft::dto::{
    DrawingDto, DrawingSummary, LibraryEntry, NewDrawing, SaveDrawing, SaveLibraryItem,
};

/// A project's drawings: pick one or start one.
#[component]
pub fn DrawingsHome(project: String) -> Element {
    let mut version = use_signal(|| 0u32);
    let pid = project.clone();
    let list = use_get::<Vec<DrawingSummary>>(move || {
        let _ = version();
        client::drawings_path(&pid)
    });
    let mut open = use_signal(|| None::<NodeRef>);
    let body = show(list, move |drawings| {
        let current = open()
            .filter(|o| drawings.iter().any(|d| d.id == *o))
            .or(drawings.first().map(|d| d.id));
        let choices = drawings.clone();
        rsx! {
            div { class: "dw-bar",
                for d in choices {
                    button { key: "{d.id}",
                        class: if Some(d.id) == current { "dw-chip on" } else { "dw-chip" },
                        onclick: move |_| open.set(Some(d.id)),
                        "{d.name} ({d.items})"
                    }
                }
                NewDrawingForm { project: project.clone(), on_created: move |id: NodeRef| { open.set(Some(id)); version += 1; } }
            }
            match current {
                Some(id) => rsx! { DrawingWindow { key: "{id}", id, on_gone: move |_| { open.set(None); version += 1; } } },
                None => rsx! { EmptyState { message: "No drawings yet. Start one above: empty, or from the two-storey starter.".to_string() } },
            }
        }
    });
    rsx! {
        style { {svg::STYLE} }
        style { {CSS} }
        {body}
    }
}

#[component]
fn NewDrawingForm(project: String, on_created: EventHandler<NodeRef>) -> Element {
    let api = use_api();
    let action = use_action();
    let mut name = use_signal(String::new);
    let pid: Option<NodeRef> = project.parse().ok();
    let make = move |starter: bool| {
        let api = api.clone();
        let n = name();
        action.run(async move {
            let Some(pid) = pid else { return Ok(()) };
            let name = if n.trim().is_empty() {
                if starter {
                    "Two-storey starter".to_string()
                } else {
                    "Drawing".to_string()
                }
            } else {
                n
            };
            let d = client::create_drawing(&api, pid, &NewDrawing { name, starter }).await?;
            on_created.call(d.summary.id);
            Ok(())
        });
    };
    let make2 = make.clone();
    rsx! {
        span { class: "dw-new",
            input { placeholder: "New drawing name", value: "{name}", oninput: move |e| name.set(e.value()) }
            Button { small: true, busy: action.busy(), onclick: move |_| make(false), "New" }
            Button { small: true, ghost: true, busy: action.busy(), onclick: move |_| make2(true), "From starter" }
            {action.error()}
        }
    }
}

fn spec(id: NodeRef) -> DocSpec<DrawingDto> {
    DocSpec::new(
        move |api| async move { Ok(stored(client::get_drawing(&api, id).await?)) },
        move |api, d: DrawingDto, rev| async move {
            let body = SaveDrawing {
                revision: rev as u32,
                drawing: d.drawing,
            };
            Ok(stored(client::save_drawing(&api, id, &body).await?))
        },
    )
}

fn stored(d: DrawingDto) -> Stored<DrawingDto> {
    Stored {
        revision: d.summary.revision as u64,
        doc: d,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Iso,
    Elev(Face),
    Plan(usize, Discipline),
}

#[component]
fn DrawingWindow(id: NodeRef, on_gone: EventHandler<()>) -> Element {
    let doc = use_doc(Some(suite_draft::keys::drawing(id)), move || spec(id));
    let library = use_get::<Vec<LibraryEntry>>(client::library_path);
    let mut picked = use_signal(|| None::<String>);
    let mut tab = use_signal(|| Tab::Iso);
    let mut reference = use_signal(|| false);
    let api = use_api();
    let action = use_action();
    let Some(doc) = doc else { return rsx! {} };
    let dto = match (doc.get(), doc.status()) {
        (Some(d), _) => d,
        (None, SaveState::Failed(message)) => return rsx! { Banner { tone: Tone::Bad, message } },
        (None, _) => return rsx! { div { class: "loading", "Loading the drawing…" } },
    };
    let can = dto.can_edit;
    let drawing = dto.drawing.clone();
    let model = drawing.resolve();
    let storeys = model.storeys(&drawing);
    let view = match tab() {
        Tab::Iso => ViewSpec::Iso,
        Tab::Elev(face) => ViewSpec::Elevation {
            face,
            structural: false,
        },
        Tab::Plan(i, discipline) => match storeys.get(i) {
            Some(s) => ViewSpec::Plan {
                storey: s.id.clone(),
                discipline,
                reference: reference(),
            },
            None => ViewSpec::Iso,
        },
    };
    let sheet = views::sheet(&drawing, &model, &view).unwrap_or_default();
    let entries: Vec<LibraryEntry> = match &*library.read() {
        Some(Ok(l)) => l.clone(),
        _ => Vec::new(),
    };
    let pick = picked().filter(|p| drawing.item(p).is_some());
    let edit = move |f: Box<dyn FnOnce(&mut Drawing)>| doc.edit(|d| f(&mut d.drawing));

    // Add an item from the library: it sits on the picked item, at its
    // origin, taking its length and width when both have them.
    let add = move |e: LibraryEntry| {
        let mut new_id = String::new();
        doc.edit(|d| {
            let dr = &mut d.drawing;
            let id = dr.next_id();
            let mut p = Placed::new(&id, e.item.clone());
            p.source = e.source();
            if let Some(base) = picked.peek().as_ref().and_then(|b| dr.item(b)).cloned() {
                p.at = base.at;
                p.rot = base.rot;
                p.on = vec![base.id.clone()];
                if let Ok(env) = base.item.env(&base.set) {
                    for k in ["L", "W"] {
                        if let (Some(v), Some(_)) = (env.get(k), p.item.param(k)) {
                            p.set.insert(k.into(), fmt_num(*v));
                        }
                    }
                }
            }
            dr.items.push(p);
            new_id = id;
        });
        picked.set(Some(new_id));
    };

    let save_svg = {
        let sheet = sheet.clone();
        let name = format!("{} - {}.svg", drawing.name, sheet.title);
        move |_| match ses_ui::files::save_and_open(
            "SES Drawings",
            &name,
            svg::to_svg(&sheet, None).as_bytes(),
        ) {
            Ok(_) => {}
            Err(e) => tracing_log(&e),
        }
    };

    let height = model.height();
    rsx! {
        div { class: "dw-head",
            h2 { "{drawing.name}" }
            span { class: "muted", "{drawing.items.len()} items" }
            if let Some((lo, hi)) = height {
                Badge { tone: Tone::Info, text: format!("Height {} (members)", ft_in(hi - lo)) }
            }
            if !model.findings.is_empty() {
                Badge { tone: Tone::Warn, text: format!("{} to check", model.findings.len()) }
            }
            span { class: "dw-grow" }
            {doc.status_bar()}
            if can {
                ConfirmButton { label: "Delete drawing".to_string(), confirm_label: "Delete it".to_string(), small: true, danger: true,
                    on_confirm: move |_| {
                        let api = api.clone();
                        action.run(async move {
                            client::delete_drawing(&api, id).await?;
                            on_gone.call(());
                            Ok(())
                        });
                    }
                }
            }
        }
        {action.error()}
        if !can {
            Banner { tone: Tone::Info, message: "You can look but not change this drawing.".to_string() }
        }
        div { class: "dw-grid",
            Palette { entries: entries.clone(), can, on_add: add }
            div { class: "dw-canvas",
                div { class: "dw-tabs",
                    button { class: if tab() == Tab::Iso { "dw-chip on" } else { "dw-chip" }, onclick: move |_| tab.set(Tab::Iso), "3D" }
                    for f in Face::ALL {
                        button { key: "{f.label()}", class: if tab() == Tab::Elev(f) { "dw-chip on" } else { "dw-chip" }, onclick: move |_| tab.set(Tab::Elev(f)), "{f.label()}" }
                    }
                    for (i, s) in storeys.iter().enumerate() {
                        button { key: "{s.id}",
                            class: if matches!(tab(), Tab::Plan(j, _) if j == i) { "dw-chip on" } else { "dw-chip" },
                            onclick: move |_| {
                                let d = match tab() { Tab::Plan(_, d) => d, _ => Discipline::Structural };
                                tab.set(Tab::Plan(i, d));
                            },
                            "Plan: {s.name}"
                        }
                    }
                }
                if let Tab::Plan(i, disc) = tab() {
                    div { class: "dw-tabs",
                        button { class: if disc == Discipline::Structural { "dw-chip on" } else { "dw-chip" }, onclick: move |_| tab.set(Tab::Plan(i, Discipline::Structural)), "Structural" }
                        button { class: if disc == Discipline::Architectural { "dw-chip on" } else { "dw-chip" }, onclick: move |_| tab.set(Tab::Plan(i, Discipline::Architectural)), "Architectural" }
                        if disc == Discipline::Structural {
                            label { class: "inline-check",
                                input { r#type: "checkbox", checked: reference(), onchange: move |e| reference.set(e.checked()) }
                                "Show non-bearing walls"
                            }
                        }
                    }
                }
                SheetView { sheet: sheet.clone(), picked: pick.clone(), on_pick: move |n: String| picked.set(if n.is_empty() { None } else { Some(n) }) }
                div { class: "dw-foot",
                    span { class: "muted", "{sheet.title}. Click an item to pick it; pick a floor before adding to set the new item on it." }
                    Button { small: true, ghost: true, onclick: save_svg, "Save SVG" }
                }
            }
            div { class: "dw-side",
                match pick.clone() {
                    Some(p) => rsx! { Inspector { key: "{p}", drawing: drawing.clone(), model_items: model.items.clone(), id: p, can, entries: entries.clone(), doc_edit: EventHandler::new(move |f: Box<dyn FnOnce(&mut Drawing)>| edit(f)), on_pick: move |n: Option<String>| picked.set(n) } },
                    None => rsx! { Heights { drawing: drawing.clone(), model: ModelView(model.clone()), on_pick: move |n: String| picked.set(Some(n)) } },
                }
            }
        }
    }
}

fn tracing_log(e: &str) {
    dioxus::document::eval(&format!(
        "console.warn({});",
        serde_json::to_string(e).unwrap_or_default()
    ));
}

/// `Model` for props (compared by its items).
#[derive(Clone)]
struct ModelView(Model);
impl PartialEq for ModelView {
    fn eq(&self, o: &Self) -> bool {
        self.0.items == o.0.items && self.0.findings == o.0.findings
    }
}

#[component]
fn SheetView(sheet: Sheet, picked: Option<String>, on_pick: EventHandler<String>) -> Element {
    let vb = svg::view_box(&sheet);
    let (_, text) = svg::scale_of(&sheet);
    let vbs = format!("{:.2} {:.2} {:.2} {:.2}", vb[0], vb[1], vb[2], vb[3]);
    rsx! {
        svg { class: "ses-sheet dw-svg", view_box: "{vbs}", xmlns: "http://www.w3.org/2000/svg",
            onclick: move |_| on_pick.call(String::new()),
            for (k, g) in sheet.groups.iter().enumerate() {
                g { key: "{k}",
                    class: if picked.as_deref() == Some(g.node.as_str()) && !g.node.is_empty() { format!("{} picked", g.class) } else { g.class.clone() },
                    onclick: {
                        let n = g.node.clone();
                        move |e: MouseEvent| {
                            if !n.is_empty() {
                                e.stop_propagation();
                                on_pick.call(n.clone());
                            }
                        }
                    },
                    title { "{g.name}" }
                    for (j, s) in g.shapes.iter().enumerate() {
                        path { key: "{j}", class: "{s.class}", d: svg::path_d(&s.pts, s.open) }
                    }
                }
            }
            for (k, n) in sheet.notes.iter().enumerate() {
                text { key: "n{k}", class: "{n.class}", x: "{n.at[0]:.2}", y: "{svg::y(n.at[1]):.2}", font_size: "{text:.2}", text_anchor: "{n.anchor}", "{n.text}" }
            }
        }
    }
}

#[component]
fn Palette(entries: Vec<LibraryEntry>, can: bool, on_add: EventHandler<LibraryEntry>) -> Element {
    let mut query = use_signal(String::new);
    let q = query().to_lowercase();
    rsx! {
        div { class: "dw-palette",
            h3 { "Library" }
            input { placeholder: "Search floors, walls, beams…", value: "{query}", oninput: move |e| query.set(e.value()) }
            for level in Level::ALL {
                {
                    let list: Vec<LibraryEntry> = entries.iter().filter(|e| e.item.level == level && (q.is_empty() || e.item.name.to_lowercase().contains(&q) || e.item.category.label().to_lowercase().contains(&q))).cloned().collect();
                    rsx! {
                        if !list.is_empty() {
                            div { class: "dw-level", "{level.label()}s" }
                            for e in list {
                                div { key: "{e.source()}", class: "dw-entry",
                                    div {
                                        div { "{e.item.name}" }
                                        div { class: "muted small", "{e.item.category.label()} · " if e.builtin { "built-in" } else { "company" } }
                                    }
                                    if can {
                                        Button { small: true, onclick: move |_| on_add.call(e.clone()), "Add" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Heights(drawing: Drawing, model: ModelView, on_pick: EventHandler<String>) -> Element {
    let m = &model.0;
    let storeys = m.storeys(&drawing);
    rsx! {
        Pod { title: "Storeys".to_string(), note: "Each storey is a floor, deck or roof and what holds it up. Heights come from the members: nothing here is typed.".to_string(),
            if storeys.is_empty() {
                EmptyState { message: "Add a floor, deck or roof to start a storey.".to_string() }
            }
            table { class: "dw-table",
                thead { tr { th { "Storey" } th { "Bears at" } th { "Top" } } }
                tbody {
                    for s in storeys.iter().rev() {
                        tr { key: "{s.id}", onclick: { let id = s.id.clone(); move |_| on_pick.call(id.clone()) },
                            td { "{s.name}" div { class: "muted small", "{s.supports.len()} holding it up" } }
                            td { "{ft_in(s.base)}" }
                            td { "{ft_in(s.top)}" }
                        }
                    }
                }
            }
            if let Some((lo, hi)) = m.height() {
                p { "Building height from its members: " b { "{ft_in(hi - lo)}" } " ({ft_in(lo)} to {ft_in(hi)})" }
            }
        }
        if !m.findings.is_empty() {
            Pod { title: "To check".to_string(),
                ul { for f in m.findings.iter() { li { "{f}" } } }
            }
        }
        Pod { title: "Items".to_string(),
            table { class: "dw-table",
                thead { tr { th { "Item" } th { "Bears at" } th { "Top" } } }
                tbody {
                    for r in m.items.iter() {
                        tr { key: "{r.id}", onclick: { let id = r.id.clone(); move |_| on_pick.call(id.clone()) },
                            td { "{r.name}" div { class: "muted small", "{r.category.label()} · {r.base_from}" } }
                            td { "{ft_in(r.base)}" }
                            td { "{ft_in(r.top)}" }
                        }
                    }
                }
            }
        }
    }
}

fn num(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

#[component]
fn Inspector(
    drawing: Drawing,
    model_items: Vec<suite_draft::drawing::Resolved>,
    id: String,
    can: bool,
    entries: Vec<LibraryEntry>,
    doc_edit: EventHandler<Box<dyn FnOnce(&mut Drawing)>>,
    on_pick: EventHandler<Option<String>>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let mut saved_note = use_signal(|| None::<String>);
    let Some(p) = drawing.item(&id).cloned() else {
        return rsx! {};
    };
    let r = model_items.iter().find(|r| r.id == id).cloned();
    let change = move |f: Box<dyn FnOnce(&mut Placed)>| {
        let id = id.clone();
        doc_edit.call(Box::new(move |d: &mut Drawing| {
            if let Some(x) = d.items.iter_mut().find(|x| x.id == id) {
                f(x);
            }
        }))
    };
    let others: Vec<(String, String)> = drawing
        .items
        .iter()
        .filter(|x| x.id != p.id)
        .map(|x| (x.id.clone(), x.name.clone()))
        .collect();
    let horizontal = p.item.category.horizontal();
    let wall = entries
        .iter()
        .find(|e| {
            e.item.category == suite_draft::drawing::Category::Wall
                && e.item.level == Level::Assembly
        })
        .map(|e| e.item.clone());
    let env = r.as_ref().map(|r| r.env.clone()).unwrap_or_default();
    let pid = p.id.clone();
    rsx! {
        Pod { title: p.name.clone(),
            note: format!("{} {} · {}", p.item.category.label(), p.item.level.label().to_lowercase(), if p.source.is_empty() { "placed".to_string() } else { p.source.clone() }),
            commands: rsx! { Button { small: true, ghost: true, onclick: move |_| on_pick.call(None), "Close" } },
            if let Some(r) = &r {
                p { class: "small", "Bears at " b { "{ft_in(r.base)}" } " ({r.base_from}); structural top " b { "{ft_in(r.top)}" }
                    if (r.finished_top - r.top).abs() > 1e-6 { "; finished top {ft_in(r.finished_top)}" }
                }
                if let Some(e) = &r.error { Banner { tone: Tone::Bad, message: e.clone() } }
            }
            fieldset { disabled: !can, class: "dw-fields",
                label { class: "field", span { "Name" }
                    input { value: "{p.name}", onchange: { let change = change.clone(); move |e: FormEvent| { let v = e.value(); change(Box::new(move |x| x.name = v)) } } }
                }
                div { class: "dw-row",
                    label { class: "field", span { "x, in" }
                        input { value: "{fmt_num(p.at[0])}", onchange: { let change = change.clone(); move |e: FormEvent| if let Some(v) = num(&e.value()) { change(Box::new(move |x| x.at[0] = v)) } } }
                    }
                    label { class: "field", span { "y, in" }
                        input { value: "{fmt_num(p.at[1])}", onchange: { let change = change.clone(); move |e: FormEvent| if let Some(v) = num(&e.value()) { change(Box::new(move |x| x.at[1] = v)) } } }
                    }
                    label { class: "field", span { "Turn, °" }
                        input { value: "{fmt_num(p.rot)}", onchange: { let change = change.clone(); move |e: FormEvent| if let Some(v) = num(&e.value()) { change(Box::new(move |x| x.rot = v)) } } }
                    }
                }
                if p.on.is_empty() {
                    label { class: "field", span { "Bears at (sits on nothing), in" }
                        input { value: "{fmt_num(p.z)}", onchange: { let change = change.clone(); move |e: FormEvent| if let Some(v) = num(&e.value()) { change(Box::new(move |x| x.z = v)) } } }
                    }
                }
                div { class: "dw-level", "Sits on (its load path down)" }
                div { class: "dw-on",
                    for (oid, oname) in others {
                        label { key: "{oid}", class: "inline-check",
                            input { r#type: "checkbox", checked: p.on.contains(&oid),
                                onchange: { let change = change.clone(); let oid = oid.clone(); move |e: FormEvent| {
                                    let on = e.checked();
                                    let oid = oid.clone();
                                    change(Box::new(move |x| { x.on.retain(|o| o != &oid); if on { x.on.push(oid); } }))
                                } }
                            }
                            "{oname}"
                        }
                    }
                }
                div { class: "dw-level", "Parameters (numbers or formulas)" }
                table { class: "dw-table",
                    tbody {
                        for prm in p.item.params.iter() {
                            {
                                let name = prm.name.clone();
                                let set = p.set.get(&name).cloned();
                                let shown = set.clone().unwrap_or_else(|| prm.value.clone());
                                let value = env.get(&name).copied();
                                let label = if prm.label.is_empty() { prm.name.clone() } else { prm.label.clone() };
                                rsx! {
                                    tr { key: "{name}",
                                        td { title: "{name}", "{label}" }
                                        td {
                                            input { class: if set.is_some() { "dw-set" } else { "" }, value: "{shown}",
                                                onchange: { let change = change.clone(); let name = name.clone(); let default = prm.value.clone(); move |e: FormEvent| {
                                                    let v = e.value().trim().to_string();
                                                    let name = name.clone();
                                                    let default = default.clone();
                                                    change(Box::new(move |x| { if v.is_empty() || v == default { x.set.remove(&name); } else { x.set.insert(name, v); } }))
                                                } }
                                            }
                                        }
                                        td { class: "muted small", if let Some(v) = value { "{fmt_num(v)}" } }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if can {
                div { class: "dw-actions",
                    if horizontal && wall.is_some() {
                        Button { small: true, onclick: { let wall = wall.clone(); let pid = pid.clone(); move |_| {
                            let wall = wall.clone().unwrap();
                            let pid = pid.clone();
                            doc_edit.call(Box::new(move |d: &mut Drawing| { let _ = d.walls_around(&pid, &wall); }))
                        } }, "Walls on its edges" }
                    }
                    Button { small: true, ghost: true, onclick: { let pid = pid.clone(); move |_| {
                        let pid = pid.clone();
                        doc_edit.call(Box::new(move |d: &mut Drawing| {
                            if let Some(src) = d.item(&pid).cloned() {
                                let mut c = src.clone();
                                c.id = d.next_id();
                                c.name = format!("{} (copy)", src.name);
                                c.at = [src.at[0] + 24.0, src.at[1] + 24.0];
                                d.items.push(c);
                            }
                        }))
                    } }, "Duplicate" }
                    Button { small: true, ghost: true, busy: action.busy(), onclick: { let p = p.clone(); let api = api.clone(); move |_| {
                        // The placed item with its values becomes a company item.
                        let mut item: Item = p.item.clone();
                        for prm in item.params.iter_mut() {
                            if let Some(v) = p.set.get(&prm.name) { prm.value = v.clone(); }
                        }
                        item.name = p.name.clone();
                        item.key = format!("{}-{}", ses_ui::files::safe_name(&p.name).to_lowercase().replace([' ', '.', '_'], "-"), NodeRefHint::now());
                        let api = api.clone();
                        action.run(async move {
                            let e = client::add_library_item(&api, &SaveLibraryItem { revision: 0, item }).await?;
                            saved_note.set(Some(format!("Saved to the company library as {}", e.item.name)));
                            Ok(())
                        });
                    } }, "Save to library" }
                    ConfirmButton { label: "Remove".to_string(), confirm_label: "Remove it".to_string(), small: true, danger: true,
                        on_confirm: { let pid = pid.clone(); move |_| {
                            let pid = pid.clone();
                            doc_edit.call(Box::new(move |d: &mut Drawing| d.remove(&pid)));
                            on_pick.call(None);
                        } }
                    }
                }
                {action.error()}
                if let Some(n) = saved_note() { div { class: "muted small", "{n}" } }
            }
            if let Some(r) = &r {
                details { class: "dw-pieces",
                    summary { "{r.solids.len()} pieces (elements and parts)" }
                    table { class: "dw-table",
                        tbody {
                            for s in r.solids.iter().take(200) {
                                tr { td { "{s.key}" } td { class: "muted small", "{s.level.label()} · {s.role.label()}" } td { class: "muted small", "{s.material}" } }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// A short suffix that keeps saved keys apart.
struct NodeRefHint;
impl NodeRefHint {
    fn now() -> String {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("{:x}", t % 0xffffff)
    }
}

pub(crate) const CSS: &str = r#"
.dw-bar, .dw-tabs { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin-bottom: 8px; }
.dw-chip { border: 1px solid var(--line, #d0d5dc); background: var(--panel, #fff); border-radius: 999px; padding: 3px 10px; font-size: 12px; cursor: pointer; }
.dw-chip.on { background: #2b6cb0; border-color: #2b6cb0; color: #fff; }
.dw-new { display: inline-flex; gap: 6px; align-items: center; margin-left: auto; }
.dw-new input { width: 180px; }
.dw-head { display: flex; gap: 10px; align-items: center; margin-bottom: 8px; }
.dw-head h2 { margin: 0; }
.dw-grow { flex: 1; }
.dw-grid { display: grid; grid-template-columns: 240px minmax(0, 1fr) 340px; gap: 12px; align-items: start; }
@media (max-width: 1200px) { .dw-grid { grid-template-columns: 200px minmax(0, 1fr); } .dw-side { grid-column: 1 / -1; } }
.dw-palette { border: 1px solid var(--line, #d0d5dc); border-radius: 8px; padding: 8px; max-height: 78vh; overflow: auto; background: var(--panel, #fff); }
.dw-palette h3 { margin: 0 0 6px; font-size: 14px; }
.dw-palette input { width: 100%; margin-bottom: 6px; }
.dw-level { font-size: 11px; text-transform: uppercase; letter-spacing: .05em; color: var(--muted, #6b7480); margin: 10px 0 4px; }
.dw-entry { display: flex; justify-content: space-between; gap: 6px; align-items: center; padding: 5px 0; border-bottom: 1px solid var(--line, #eceff3); font-size: 13px; }
.dw-canvas { border: 1px solid var(--line, #d0d5dc); border-radius: 8px; padding: 8px; background: #fff; }
.dw-svg { width: 100%; height: 66vh; display: block; cursor: default; }
.dw-svg g[data-node], .dw-svg g.item, .dw-svg g.system, .dw-svg g.bearing, .dw-svg g.reference, .dw-svg g.arch { cursor: pointer; }
.dw-svg g:hover path { stroke: #2b6cb0; }
.dw-foot { display: flex; justify-content: space-between; align-items: center; gap: 8px; margin-top: 6px; }
.dw-fields { border: 0; padding: 0; margin: 0; }
.dw-row { display: grid; grid-template-columns: 1fr 1fr 1fr; gap: 6px; }
.dw-on { display: flex; flex-direction: column; gap: 2px; max-height: 140px; overflow: auto; font-size: 13px; }
.dw-table { width: 100%; font-size: 13px; }
.dw-table td input { width: 100%; }
.dw-table tr { cursor: pointer; }
.dw-set { border-color: #2b6cb0 !important; font-weight: 600; }
.dw-actions { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 10px; }
.dw-pieces { margin-top: 10px; font-size: 13px; }
.small { font-size: 12px; }
.dw-entry.on { background: #eaf2fb; }
.lib-grid { grid-template-columns: 280px minmax(0, 1fr); }
.lib-previews { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; margin-bottom: 10px; }
.lib-preview svg { width: 100%; height: 200px; border: 1px solid var(--line, #eceff3); border-radius: 6px; }
.lib-piece { border: 1px solid var(--line, #eceff3); border-radius: 6px; padding: 6px 8px; margin-bottom: 8px; }
.dw-mode { display: flex; gap: 6px; margin-bottom: 10px; }
"#;
