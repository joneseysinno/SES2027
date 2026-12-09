//! The parts editor (ADR 0013, phase B): the building as a graph of parts.
//! Each part is a node; lines are its relationships (solid: sits on,
//! dashed: attached to, dotted: held by). Click a node to edit it and to
//! connect it to another part. The load path reads bottom to top.

use dioxus::prelude::*;
use ses_criteria::parts::starters;
use ses_criteria::{
    Axis, FoundationForm, Link, Overhangs, PartKind, Porch, Relation, RoofForm, Side, Structure,
};
use ses_ui::{
    Banner, Button, Commands, ConfirmButton, EngineerInput, Inputs, Pod, Tone, Wide,
    bump_generation,
};

use super::criteria_save::ProjectCriteriaSave;

pub const PARTS_CSS: &str = r#"
.pe-graph svg { width: 100%; height: auto; display: block; background: var(--panel, #fafafa); border: 1px solid var(--line, #ddd); border-radius: 6px; }
.pe-node rect { stroke: #888; stroke-width: 1; rx: 5; cursor: pointer; }
.pe-node.sel rect { stroke: var(--accent, #36c); stroke-width: 3; }
.pe-node text { pointer-events: none; }
.pe-k-foundation rect, .pe-k-footing rect { fill: #e2dccf; }
.pe-k-floor rect { fill: #dfe9f3; }
.pe-k-wall rect { fill: #eeeeee; }
.pe-k-roof rect { fill: #f6e3d3; }
.pe-k-beam rect, .pe-k-posts rect { fill: #e5f0df; }
.pe-on { stroke: #666; stroke-width: 1.2; }
.pe-att { stroke: #b55; stroke-width: 1.5; stroke-dasharray: 6 4; }
.pe-held { stroke: #393; stroke-width: 1.5; stroke-dasharray: 2 3; }
.pe-bes { stroke: #999; stroke-width: 1; stroke-dasharray: 8 3; }
.pe-panel h4 { margin: 0 0 6px; }
.pe-conn { list-style: none; margin: 4px 0; padding: 0; font-size: 13px; }
.pe-conn li { display: flex; gap: 6px; align-items: center; margin: 2px 0; flex-wrap: wrap; }
.pe-legend { font-size: 12px; color: var(--muted, #666); margin: 4px 0; }
"#;

const W: f64 = 128.0;
const H: f64 = 40.0;
const GAP_X: f64 = 14.0;
const GAP_Y: f64 = 46.0;

/// Edit the parts, then remake the blocks the sheets read.
fn edit_parts(save: ProjectCriteriaSave, generation: Signal<u64>, f: impl FnOnce(&mut Structure)) {
    save.edit(|cr| {
        f(&mut cr.building.parts);
        cr.building.parts_edited();
    });
    bump_generation(generation);
}

fn kind_class(k: &PartKind) -> &'static str {
    match k {
        PartKind::Foundation { .. } => "foundation",
        PartKind::Footing { .. } => "footing",
        PartKind::Floor { .. } => "floor",
        PartKind::Wall { .. } => "wall",
        PartKind::Roof { .. } => "roof",
        PartKind::Beam { .. } => "beam",
        PartKind::Posts { .. } => "posts",
    }
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

/// Node positions: one row per rank, highest rank on top, parts in entry
/// order within a row. Returns (positions, width, height).
pub fn layout(s: &Structure) -> (std::collections::HashMap<String, (f64, f64)>, f64, f64) {
    let ranks = s.ranks();
    let top = ranks.values().copied().max().unwrap_or(0);
    let mut rows: Vec<Vec<&str>> = vec![Vec::new(); top + 1];
    for p in &s.parts {
        rows[top - ranks.get(&p.id).copied().unwrap_or(0)].push(&p.id);
    }
    let widest = rows.iter().map(Vec::len).max().unwrap_or(1).max(1) as f64;
    let width = widest * (W + GAP_X) + GAP_X;
    let mut pos = std::collections::HashMap::new();
    for (r, row) in rows.iter().enumerate() {
        let used = row.len() as f64 * (W + GAP_X) - GAP_X;
        let x0 = (width - used) / 2.0;
        for (i, id) in row.iter().enumerate() {
            pos.insert(
                id.to_string(),
                (x0 + i as f64 * (W + GAP_X), GAP_X + r as f64 * (H + GAP_Y)),
            );
        }
    }
    let height = GAP_X * 2.0 + rows.len() as f64 * (H + GAP_Y) - GAP_Y;
    (pos, width, height)
}

/// The parts that sit on the same supports as `wall` (its story's walls).
fn story_walls(s: &Structure, wall: &str) -> Vec<String> {
    let under: Vec<String> = s
        .connections(wall)
        .into_iter()
        .filter(|c| c.label == "sits on")
        .map(|c| c.other)
        .collect();
    if under.is_empty() {
        return vec![wall.to_string()];
    }
    s.parts
        .iter()
        .filter(|p| matches!(p.kind, PartKind::Wall { .. }))
        .filter(|p| {
            s.connections(&p.id)
                .iter()
                .any(|c| c.label == "sits on" && under.contains(&c.other))
        })
        .map(|p| p.id.clone())
        .collect()
}

/// Add a part of kind `what` next to the selected one, connected the
/// obvious way (walls on a floor, a floor or roof on a story's walls, a
/// foundation on a footing). Returns the new part to select.
fn add_part(s: &mut Structure, what: &str, sel: Option<&str>) -> Option<String> {
    let sel_kind = sel.and_then(|id| s.part(id)).map(|p| p.kind.clone());
    let floors = s
        .parts
        .iter()
        .filter(|p| matches!(p.kind, PartKind::Floor { .. }))
        .count();
    let roofs = s
        .parts
        .iter()
        .filter(|p| matches!(p.kind, PartKind::Roof { .. }))
        .count();
    let new = match what {
        "porch_set" => {
            let wall = sel.filter(|_| matches!(sel_kind, Some(PartKind::Wall { .. })))?;
            // Meet the roof over this wall: same heel.
            let heel = s
                .links
                .iter()
                .find_map(|l| match l {
                    Link::On { upper, lower } if lower.iter().any(|x| x == wall) => {
                        match s.part(upper).map(|p| &p.kind) {
                            Some(PartKind::Roof { heel_ft, .. }) => Some(*heel_ft),
                            _ => None,
                        }
                    }
                    _ => None,
                })
                .unwrap_or(0.0);
            return s
                .add_porch(
                    wall,
                    &Porch {
                        heel_ft: heel,
                        ..Porch::default()
                    },
                )
                .ok()
                .map(|(roof, _, _)| roof);
        }
        "walls4" => {
            let on = sel.filter(|_| {
                matches!(
                    sel_kind,
                    Some(PartKind::Floor { .. } | PartKind::Foundation { .. })
                )
            })?;
            let label = format!("Wall {}", floors.max(1));
            return s.add_walls(on, 9.0, &label).into_iter().next();
        }
        "footing" => s.add(
            "Footing",
            PartKind::Footing {
                width_ft: 1.67,
                thickness_ft: 0.83,
                bottom_ft: 3.0,
            },
        ),
        "foundation" => s.add(
            "Foundation",
            PartKind::Foundation {
                form: FoundationForm::Slab,
                length: 40.0,
                width: 30.0,
                top_ft: 0.0,
                at: None,
            },
        ),
        "floor" => s.add(
            &format!("Floor {}", floors + 1),
            PartKind::Floor { thickness_ft: 1.0 },
        ),
        "wall" => s.add(
            "Wall",
            PartKind::Wall {
                side: Side::South,
                height_ft: 9.0,
                parapet_ft: 0.0,
            },
        ),
        "roof" => s.add(
            if roofs == 0 { "Roof" } else { "Roof 2" },
            PartKind::Roof {
                form: RoofForm::Gable,
                pitch: 6.0,
                ridge: Axis::X,
                reversed: false,
                heel_ft: 0.0,
                overhang: Overhangs::default(),
                surface: Some("roof".into()),
            },
        ),
        "porch" => s.add(
            "Porch roof",
            PartKind::Roof {
                form: RoofForm::Mono,
                pitch: 4.0,
                ridge: Axis::X,
                reversed: false,
                heel_ft: 0.0,
                overhang: Overhangs::default(),
                surface: Some("roof".into()),
            },
        ),
        "beam" => s.add("Beam", PartKind::Beam { depth_ft: 1.0 }),
        "posts" => s.add("Posts", PartKind::posts(2)),
        _ => return None,
    };
    if let (Some(sel), Some(k)) = (sel, sel_kind) {
        let new_kind = s.part(&new).map(|p| p.kind.clone());
        match (new_kind, k) {
            (
                Some(
                    PartKind::Floor { .. }
                    | PartKind::Roof {
                        form: RoofForm::Gable | RoofForm::Hip | RoofForm::Flat,
                        ..
                    },
                ),
                PartKind::Wall { .. },
            ) => {
                for w in story_walls(s, sel) {
                    s.sit_on(&new, &w);
                }
            }
            (
                Some(PartKind::Roof {
                    form: RoofForm::Mono,
                    ..
                }),
                PartKind::Wall { .. },
            ) => {
                let _ = s.connect(&new, Relation::AttachedTo, sel);
            }
            (
                Some(PartKind::Wall { .. } | PartKind::Floor { .. }),
                PartKind::Floor { .. } | PartKind::Foundation { .. },
            ) => s.sit_on(&new, sel),
            (Some(PartKind::Foundation { .. }), PartKind::Footing { .. }) => s.sit_on(&new, sel),
            (
                Some(PartKind::Footing { .. }),
                PartKind::Foundation { .. } | PartKind::Posts { .. },
            ) => {
                let _ = s.connect(sel, Relation::SitsOn, &new);
            }
            (
                Some(PartKind::Beam { .. } | PartKind::Posts { .. }),
                PartKind::Roof { .. } | PartKind::Beam { .. },
            ) => {
                let _ = s.connect(sel, Relation::HeldBy, &new);
            }
            _ => {}
        }
    }
    Some(new)
}

fn num(
    label: &'static str,
    unit: &'static str,
    value: f64,
    set: impl Fn(f64) + 'static,
) -> Element {
    rsx! {
        EngineerInput {
            label: label, unit: unit, value: Some(value),
            on_value: move |v: Option<f64>| if let Some(v) = v { set(v) },
        }
    }
}

#[component]
pub fn PartsEditor(
    save: ProjectCriteriaSave,
    generation: Signal<u64>,
    problems: Vec<String>,
) -> Element {
    let mut sel = use_signal(|| None::<String>);
    let mut target = use_signal(String::new);
    let mut rel = use_signal(|| "on".to_string());
    let mut adding = use_signal(|| "walls4".to_string());
    let mut starter = use_signal(|| starters::ALL[2].0.to_string());
    let mut error = use_signal(|| None::<String>);
    let c = save.criteria();
    let s = c.building.parts.clone();
    let (pos, width, height) = layout(&s);
    let sel_id = sel().filter(|id| s.part(id).is_some());

    // Edges, drawn under the nodes.
    let mut lines: Vec<(f64, f64, f64, f64, &'static str)> = Vec::new();
    let mid_bottom = |id: &str| pos.get(id).map(|(x, y)| (x + W / 2.0, y + H));
    let mid_top = |id: &str| pos.get(id).map(|(x, y)| (x + W / 2.0, *y));
    for l in &s.links {
        match l {
            Link::On { upper, lower } => {
                for lo in lower {
                    if let (Some(a), Some(b)) = (mid_bottom(upper), mid_top(lo)) {
                        lines.push((a.0, a.1, b.0, b.1, "pe-on"));
                    }
                }
            }
            Link::Attached { part, host, .. } => {
                if let (Some(a), Some(b)) = (mid_bottom(part), mid_top(host)) {
                    lines.push((a.0, a.1, b.0, b.1, "pe-att"));
                }
            }
            Link::Held { part, support } => {
                if let (Some(a), Some(b)) = (mid_bottom(part), mid_top(support)) {
                    lines.push((a.0, a.1, b.0, b.1, "pe-held"));
                }
            }
            Link::Beside { part, host, .. } => {
                if let (Some(a), Some(b)) = (pos.get(part), pos.get(host)) {
                    lines.push((
                        a.0 + W / 2.0,
                        a.1 + H / 2.0,
                        b.0 + W / 2.0,
                        b.1 + H / 2.0,
                        "pe-bes",
                    ));
                }
            }
        }
    }
    let selected = sel_id.as_deref().and_then(|id| s.part(id)).cloned();
    let framed_floor = selected
        .as_ref()
        .filter(|p| matches!(p.kind, PartKind::Floor { .. }))
        .map(|p| p.id.clone());
    let others: Vec<(String, String)> = s
        .parts
        .iter()
        .filter(|p| Some(&p.id) != sel_id.as_ref())
        .map(|p| (p.id.clone(), format!("{} ({})", p.name, p.kind.label())))
        .collect();

    rsx! {
        style { {PARTS_CSS} }
        Pod { collapsible: true, stack: true, title: "Parts",
            p { class: "muted",
                "Build the building from parts and connect them: roof on its walls, walls on a floor, floor on walls or the foundation, foundation on its footing. "
                "A porch roof is attached to a wall and held by a beam and posts. Only sizes and heights are typed; where things are comes from the connections."
            }
            Commands {
                select {
                    value: "{starter}",
                    onchange: move |e| starter.set(e.value()),
                    for (id, label, _) in starters::ALL {
                        option { value: "{id}", "{label}" }
                    }
                }
                if s.is_empty() {
                    Button {
                        onclick: move |_| {
                            let pick = starter();
                            if let Some((_, _, make)) = starters::ALL.iter().find(|(id, _, _)| *id == pick) {
                                let b = make();
                                edit_parts(save, generation, move |p| *p = b);
                                save.save_now();
                            }
                        },
                        "Start from this"
                    }
                } else {
                    ConfirmButton {
                        label: "Replace with this".to_string(),
                        confirm_label: "Replace the building".to_string(),
                        prompt: Some("Every part and connection is replaced.".to_string()),
                        small: true,
                        on_confirm: move |_| {
                            let pick = starter();
                            if let Some((_, _, make)) = starters::ALL.iter().find(|(id, _, _)| *id == pick) {
                                let b = make();
                                edit_parts(save, generation, move |p| *p = b);
                                sel.set(None);
                                save.save_now();
                            }
                        },
                    }
                }
                select {
                    value: "{adding}",
                    onchange: move |e| adding.set(e.value()),
                    option { value: "walls4", "4 walls (on the selected floor)" }
                    option { value: "wall", "One wall" }
                    option { value: "floor", "Floor" }
                    option { value: "roof", "Roof" }
                    option { value: "porch_set", "Porch: roof, beam and posts (on the selected wall)" }
                    option { value: "porch", "Porch roof only (attached to the selected wall)" }
                    option { value: "beam", "Beam" }
                    option { value: "posts", "Posts" }
                    option { value: "foundation", "Foundation" }
                    option { value: "footing", "Footing" }
                }
                Button {
                    onclick: move |_| {
                        let what = adding();
                        let at = sel();
                        let mut made = None;
                        if what == "porch_set" && !at.as_deref().is_some_and(|id| matches!(save.criteria().building.parts.part(id).map(|p| &p.kind), Some(PartKind::Wall { .. }))) {
                            error.set(Some("Select the wall the porch hangs from first (an upper wall for a porch at the eave).".into()));
                            return;
                        }
                        if what == "walls4" && !at.as_deref().is_some_and(|id| matches!(save.criteria().building.parts.part(id).map(|p| &p.kind), Some(PartKind::Floor { .. } | PartKind::Foundation { .. }))) {
                            error.set(Some("Select the floor the walls sit on first.".into()));
                            return;
                        }
                        edit_parts(save, generation, |p| made = add_part(p, &what, at.as_deref()));
                        error.set(None);
                        if made.is_some() {
                            sel.set(made);
                        }
                        save.save_now();
                    },
                    "Add"
                }
            }
            p { class: "pe-legend", "Solid line: sits on. Dashed: attached to. Dotted: held by. Click a part to edit it. A beam \"sits on\" posts and posts \"hold up\" a beam mean the same; say it either way." }
            if let Some(e) = error() {
                Banner { tone: Tone::Warn, message: e }
            }
            if !problems.is_empty() {
                Banner { tone: Tone::Bad, message: problems.join(" ") }
            }
            Wide {
                div { class: "pe-graph",
                    if !s.is_empty() {
                        svg { view_box: "0 0 {width} {height}", xmlns: "http://www.w3.org/2000/svg", role: "img",
                            for (i, (x1, y1, x2, y2, class)) in lines.iter().enumerate() {
                                line { key: "l{i}", class: *class, x1: "{x1}", y1: "{y1}", x2: "{x2}", y2: "{y2}" }
                            }
                            for p in s.parts.iter() {
                                if let Some((x, y)) = pos.get(&p.id).copied() {
                                    g {
                                        key: "{p.id}",
                                        class: if sel_id.as_ref() == Some(&p.id) { "pe-node sel pe-k-{kind_class(&p.kind)}" } else { "pe-node pe-k-{kind_class(&p.kind)}" },
                                        onclick: {
                                            let id = p.id.clone();
                                            move |_| {
                                                sel.set(Some(id.clone()));
                                                error.set(None);
                                            }
                                        },
                                        rect { x: "{x}", y: "{y}", width: "{W}", height: "{H}" }
                                        text { x: "{x + W / 2.0}", y: "{y + 16.0}", font_size: "12", text_anchor: "middle", "{short(&p.name, 20)}" }
                                        text { x: "{x + W / 2.0}", y: "{y + 31.0}", font_size: "10", text_anchor: "middle", fill: "#666", "{p.kind.label()}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "pe-panel",
                    match selected {
                        None => rsx! { p { class: "muted", "Select a part in the graph." } },
                        Some(part) => {
                            let id = part.id.clone();
                            let conns = s.connections(&id);
                            let name_of = |o: &str| s.part(o).map(|p| p.name.clone()).unwrap_or_else(|| o.to_string());
                            rsx! {
                                h4 { "{part.kind.label()}" }
                                Inputs {
                                EngineerInput {
                                    label: "Name",
                                    text: part.name.clone(),
                                    on_text: {
                                        let id = id.clone();
                                        move |v: String| {
                                            let id = id.clone();
                                            edit_parts(save, generation, move |s| if let Some(p) = s.parts.iter_mut().find(|p| p.id == id) { p.name = v });
                                        }
                                    },
                                }
                                {kind_fields(save, generation, id.clone(), part.kind.clone())}
                                }
                                h4 { "Connections" }
                                ul { class: "pe-conn",
                                    for (k, cn) in conns.iter().enumerate() {
                                        li { key: "{k}",
                                            span { "{cn.label} {name_of(&cn.other)}" }
                                            Button { small: true, ghost: true,
                                                onclick: {
                                                    let (a, b) = (id.clone(), cn.other.clone());
                                                    move |_| {
                                                        let (a, b) = (a.clone(), b.clone());
                                                        edit_parts(save, generation, move |s| s.disconnect(&a, &b));
                                                        save.save_now();
                                                    }
                                                },
                                                "Disconnect"
                                            }
                                            {link_fields(save, generation, &s, cn.link, &id)}
                                        }
                                    }
                                }
                                Commands {
                                    span { "This part" }
                                    select {
                                        value: "{rel}",
                                        onchange: move |e| rel.set(e.value()),
                                        for r in Relation::ALL {
                                            option { value: "{r.id()}", "{r.label()}" }
                                        }
                                    }
                                    select {
                                        value: "{target}",
                                        onchange: move |e| target.set(e.value()),
                                        option { value: "", "Pick a part" }
                                        for (oid, label) in others.iter() {
                                            option { value: "{oid}", "{label}" }
                                        }
                                    }
                                    Button {
                                        onclick: {
                                            let id = id.clone();
                                            move |_| {
                                                let (Some(r), t) = (Relation::from_id(&rel()), target()) else { return };
                                                let mut result = Ok(());
                                                let id = id.clone();
                                                edit_parts(save, generation, |s| result = s.connect(&id, r, &t));
                                                match result {
                                                    Ok(()) => {
                                                        error.set(None);
                                                        save.save_now();
                                                    }
                                                    Err(e) => error.set(Some(e)),
                                                }
                                            }
                                        },
                                        "Connect"
                                    }
                                }
                                Commands {
                                    ConfirmButton {
                                        label: "Delete part".to_string(),
                                        confirm_label: "Delete".to_string(),
                                        prompt: Some("The part and its connections go.".to_string()),
                                        danger: true,
                                        small: true,
                                        on_confirm: {
                                            let id = id.clone();
                                            move |_| {
                                                let id = id.clone();
                                                edit_parts(save, generation, move |s| s.remove(&id));
                                                sel.set(None);
                                                save.save_now();
                                            }
                                        },
                                    }
                                }
                            }
                        }
                    }
                }
            if let Some(part) = framed_floor {
                super::framing_panel::FloorFramingPanel { key: "{part}", save, generation, part: part.clone() }
            }
        }
    }
}

/// Change part `id`'s kind data.
fn set_kind(
    save: ProjectCriteriaSave,
    generation: Signal<u64>,
    id: String,
    f: impl FnOnce(&mut PartKind) + 'static,
) {
    edit_parts(save, generation, move |s| {
        if let Some(p) = s.parts.iter_mut().find(|p| p.id == id) {
            f(&mut p.kind);
        }
    });
}

/// The inputs of one part, by kind.
fn kind_fields(
    save: ProjectCriteriaSave,
    generation: Signal<u64>,
    id: String,
    kind: PartKind,
) -> Element {
    let field = {
        let id = id.clone();
        move |label: &'static str, unit: &'static str, value: f64, f: fn(&mut PartKind, f64)| {
            let id = id.clone();
            num(label, unit, value, move |v| {
                set_kind(save, generation, id.clone(), move |k| f(k, v))
            })
        }
    };
    let pick = {
        let id = id.clone();
        move |f: fn(&mut PartKind, &str)| {
            let id = id.clone();
            move |e: FormEvent| {
                let v = e.value();
                set_kind(save, generation, id.clone(), move |k| f(k, &v));
            }
        }
    };
    match kind {
        PartKind::Foundation {
            form,
            length,
            width,
            top_ft,
            ..
        } => rsx! {
            label { class: "field",
                span { "Type" }
                select {
                    value: "{form.id()}",
                    onchange: pick(|k, v| if let PartKind::Foundation { form, .. } = k { *form = FoundationForm::from_id(v) }),
                    for f in FoundationForm::ALL {
                        option { value: "{f.id()}", "{f.label()}" }
                    }
                }
            }
            Inputs {
                {field("Length (along x)", "ft", length, |k, v| if let PartKind::Foundation { length, .. } = k { *length = v.max(1.0) })}
                {field("Width (along y)", "ft", width, |k, v| if let PartKind::Foundation { width, .. } = k { *width = v.max(1.0) })}
                {field("Top above grade", "ft", top_ft, |k, v| if let PartKind::Foundation { top_ft, .. } = k { *top_ft = v })}
            }
        },
        PartKind::Footing {
            width_ft,
            thickness_ft,
            bottom_ft,
        } => rsx! {
            Inputs {
                {field("Width", "ft", width_ft, |k, v| if let PartKind::Footing { width_ft, .. } = k { *width_ft = v.max(0.0) })}
                {field("Thickness", "ft", thickness_ft, |k, v| if let PartKind::Footing { thickness_ft, .. } = k { *thickness_ft = v.max(0.0) })}
                {field("Bottom below grade", "ft", bottom_ft, |k, v| if let PartKind::Footing { bottom_ft, .. } = k { *bottom_ft = v.max(0.0) })}
            }
        },
        PartKind::Floor { thickness_ft } => rsx! {
            {field("Floor depth", "ft", thickness_ft, |k, v| if let PartKind::Floor { thickness_ft } = k { *thickness_ft = v.max(0.0) })}
        },
        PartKind::Wall {
            side,
            height_ft,
            parapet_ft,
        } => rsx! {
            label { class: "field",
                span { "Side" }
                select {
                    value: "{side.label()}",
                    onchange: pick(|k, v| if let PartKind::Wall { side, .. } = k {
                        *side = match v { "north" => Side::North, "east" => Side::East, "west" => Side::West, _ => Side::South };
                    }),
                    for sd in [Side::South, Side::East, Side::North, Side::West] {
                        option { value: "{sd.label()}", "{sd.label()}" }
                    }
                }
            }
            Inputs {
                {field("Height (floor to plate)", "ft", height_ft, |k, v| if let PartKind::Wall { height_ft, .. } = k { *height_ft = v.max(0.0) })}
                {field("Parapet", "ft", parapet_ft, |k, v| if let PartKind::Wall { parapet_ft, .. } = k { *parapet_ft = v.max(0.0) })}
            }
        },
        PartKind::Roof {
            form,
            pitch,
            ridge,
            heel_ft,
            overhang,
            ..
        } => {
            let (end_sides, eave_sides) = match ridge {
                Axis::X => ("east and west", "north and south"),
                Axis::Y => ("north and south", "east and west"),
            };
            let rake = match ridge {
                Axis::X => overhang.east,
                Axis::Y => overhang.north,
            };
            let eave = match ridge {
                Axis::X => overhang.north,
                Axis::Y => overhang.east,
            };
            let id2 = id.clone();
            let id3 = id.clone();
            rsx! {
                Inputs {
                    label { class: "field",
                        span { "Form" }
                        select {
                            value: "{form.id()}",
                            onchange: pick(|k, v| if let PartKind::Roof { form, .. } = k { *form = RoofForm::from_id(v) }),
                            for f in RoofForm::ALL {
                                option { value: "{f.id()}", "{f.label()}" }
                            }
                        }
                    }
                    label { class: "field",
                        span { "Ridge along" }
                        select {
                            value: if ridge == Axis::X { "x" } else { "y" },
                            onchange: pick(|k, v| if let PartKind::Roof { ridge, .. } = k { *ridge = if v == "y" { Axis::Y } else { Axis::X } }),
                            option { value: "x", "x (east-west)" }
                            option { value: "y", "y (north-south)" }
                        }
                    }
                    {num("Slope", ses_ui::SLOPE_UNIT, pitch, {
                        let id = id.clone();
                        move |v| set_kind(save, generation, id.clone(), move |k| if let PartKind::Roof { pitch, .. } = k { *pitch = v.max(0.0) })
                    })}
                    {field("Heel (plate to roof)", "ft", heel_ft, |k, v| if let PartKind::Roof { heel_ft, .. } = k { *heel_ft = v.max(0.0) })}
                    {num("Overhang, gable ends", "ft", rake, move |v| { let id = id2.clone(); edit_parts(save, generation, move |s| s.set_rake(&id, v.max(0.0))) })}
                    {num("Overhang, eaves", "ft", eave, move |v| { let id = id3.clone(); edit_parts(save, generation, move |s| s.set_eaves(&id, v.max(0.0))) })}
                }
                p { class: "muted", "Gable ends face {end_sides}; eaves face {eave_sides}. Each side on its own:" }
                Inputs {
                    {field("North", "ft", overhang.north, |k, v| if let PartKind::Roof { overhang, .. } = k { overhang.north = v.max(0.0) })}
                    {field("South", "ft", overhang.south, |k, v| if let PartKind::Roof { overhang, .. } = k { overhang.south = v.max(0.0) })}
                    {field("East", "ft", overhang.east, |k, v| if let PartKind::Roof { overhang, .. } = k { overhang.east = v.max(0.0) })}
                    {field("West", "ft", overhang.west, |k, v| if let PartKind::Roof { overhang, .. } = k { overhang.west = v.max(0.0) })}
                }
            }
        }
        PartKind::Beam { depth_ft } => rsx! {
            {field("Depth", "ft", depth_ft, |k, v| if let PartKind::Beam { depth_ft } = k { *depth_ft = v.max(0.0) })}
        },
        PartKind::Posts {
            count,
            bays_ft,
            base_ft,
        } => {
            let spacing = bays_ft
                .iter()
                .map(|v| format!("{}", (v * 10000.0).round() / 10000.0))
                .collect::<Vec<_>>()
                .join(", ");
            let id2 = id.clone();
            rsx! {
                Inputs {
                    EngineerInput {
                        label: "Number of posts",
                        value: Some(count as f64),
                        integer: true,
                        disabled: !bays_ft.is_empty(),
                        restrictions: "A whole number, 1 or more. Set by the spacing list when one is given.",
                        on_value: {
                            let id = id.clone();
                            move |v: Option<f64>| {
                                let Some(v) = v else { return };
                                let n = (v.max(1.0)) as u32;
                                set_kind(save, generation, id.clone(), move |k| if let PartKind::Posts { count, .. } = k { *count = n });
                            }
                        },
                    }
                    {field("Base above grade (deck top)", "ft", base_ft, |k, v| if let PartKind::Posts { base_ft, .. } = k { *base_ft = v })}
                }
                EngineerInput {
                    label: "Spacing, post to post (ft, comma separated; blank = equal)",
                    text: spacing.clone(),
                    placeholder: "e.g. 10.94, 15.27, 10.94",
                    live: false,
                    on_text: move |t: String| {
                            // Each bay reads like any other length: 10.94, 10'-11.3", 131.3 in.
                            let parts: Vec<&str> = if t.contains([',', ';']) { t.split([',', ';']).collect() } else { t.split_whitespace().collect() };
                            let bays: Vec<f64> = parts.into_iter().filter_map(|t| ses_ui::read_number(t, "ft", false).ok()).filter(|v| *v > 0.0).collect();
                            set_kind(save, generation, id2.clone(), move |k| if let PartKind::Posts { count, bays_ft, .. } = k {
                                if !bays.is_empty() {
                                    *count = bays.len() as u32 + 1;
                                }
                                *bays_ft = bays;
                            });
                        },
                }
                p { class: "muted", "Posts are placed under what they hold. Stand them on a floor or deck part to take its height as their base, or on a footing for pads or screws under each post." }
            }
        }
    }
}

/// An attached roof's overhang at its ends.
fn porch_ends(s: &Structure, roof: &str) -> f64 {
    match (s.free_side(roof), s.part(roof).map(|p| &p.kind)) {
        (Some(side), Some(PartKind::Roof { overhang, .. })) => {
            let end = if side.axis() == Axis::X {
                Side::North
            } else {
                Side::East
            };
            overhang.get(end)
        }
        _ => 0.0,
    }
}

/// The numbers of relationship `i`, shown on the part it places.
fn link_fields(
    save: ProjectCriteriaSave,
    generation: Signal<u64>,
    s: &Structure,
    i: usize,
    id: &str,
) -> Element {
    let edit = move |f: fn(&mut Link, f64)| {
        move |v: f64| {
            edit_parts(save, generation, move |s| {
                if let Some(l) = s.links.get_mut(i) {
                    f(l, v)
                }
            })
        }
    };
    match s.links.get(i) {
        Some(Link::Attached {
            part,
            below_eave_ft,
            depth_ft,
            from_ft,
            width_ft,
            ..
        }) if part == id => rsx! {
            Inputs {
                {num("High edge below top of wall", "ft", *below_eave_ft, edit(|l, v| if let Link::Attached { below_eave_ft, .. } = l { *below_eave_ft = v }))}
                {num("Projects out", "ft", *depth_ft, edit(|l, v| if let Link::Attached { depth_ft, .. } = l { *depth_ft = v.max(0.0) }))}
                {num("Starts along wall", "ft", *from_ft, edit(|l, v| if let Link::Attached { from_ft, .. } = l { *from_ft = v.max(0.0) }))}
                {num("Width (0 = rest of wall)", "ft", *width_ft, edit(|l, v| if let Link::Attached { width_ft, .. } = l { *width_ft = v.max(0.0) }))}
                {num("Roof past the beam", "ft", s.past_beam(id), {
                    let id = id.to_string();
                    move |v| { let id = id.clone(); edit_parts(save, generation, move |s| s.set_past_beam(&id, v)) }
                })}
                {num("Roof past the ends", "ft", porch_ends(s, id), {
                    let id = id.to_string();
                    move |v| { let id = id.clone(); edit_parts(save, generation, move |s| s.set_porch_ends(&id, v)) }
                })}
            }
            p { class: "muted", "Projects out = wall face to the beam line. The roof surface at the wall is the wall top plus the roof's heel, so give the porch the main roof's heel to meet its eave." }
        },
        Some(Link::Beside {
            part,
            side,
            offset_ft,
            ..
        }) if part == id => {
            let side = *side;
            rsx! {
                label { class: "field",
                    span { "Against its" }
                    select {
                        value: "{side.label()}",
                        onchange: move |e: FormEvent| {
                            let v = e.value();
                            edit_parts(save, generation, move |s| if let Some(Link::Beside { side, .. }) = s.links.get_mut(i) {
                                *side = match v.as_str() { "north" => Side::North, "south" => Side::South, "west" => Side::West, _ => Side::East };
                            });
                        },
                        for sd in [Side::East, Side::West, Side::North, Side::South] {
                            option { value: "{sd.label()}", "{sd.label()} side" }
                        }
                    }
                }
                {num("Shifted along that side", "ft", *offset_ft, edit(|l, v| if let Link::Beside { offset_ft, .. } = l { *offset_ft = v }))}
            }
        }
        _ => rsx! {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_graph_puts_the_roof_on_top_and_the_footing_at_the_bottom() {
        let s = starters::two_story_with_porches();
        let (pos, _, h) = layout(&s);
        assert!(pos["roof1"].1 < pos["floor2"].1);
        assert!((pos["ftg1"].1 - (h - GAP_X - H)).abs() < 1e-9);
    }

    #[test]
    fn adding_next_to_a_selection_connects_the_obvious_way() {
        let mut s = starters::one_story();
        // A roof added with a wall selected sits on that story's four walls.
        let r = add_part(&mut s, "roof", Some("wall1")).unwrap();
        assert_eq!(
            s.connections(&r)
                .iter()
                .filter(|c| c.label == "sits on")
                .count(),
            4
        );
        // A porch roof added on a wall is attached to it; a beam under it holds it.
        let p = add_part(&mut s, "porch", Some("wall3")).unwrap();
        assert!(
            s.connections(&p)
                .iter()
                .any(|c| c.label == "attached to" && c.other == "wall3")
        );
        let b = add_part(&mut s, "beam", Some(&p)).unwrap();
        assert!(
            s.connections(&p)
                .iter()
                .any(|c| c.label == "held by" && c.other == b)
        );
        add_part(&mut s, "posts", Some(&b)).unwrap();
        assert!(s.resolve().flags.is_empty(), "{:?}", s.resolve().flags);
        // A whole porch in one click on a wall, meeting the roof's heel.
        let mut s2 = starters::rickert();
        let wall = s2
            .parts
            .iter()
            .find(|p| p.name == "Knee wall east")
            .unwrap()
            .id
            .clone();
        let roof = add_part(&mut s2, "porch_set", Some(&wall)).unwrap();
        assert!(s2.resolve().flags.is_empty(), "{:?}", s2.resolve().flags);
        assert!(
            matches!(s2.part(&roof).unwrap().kind, PartKind::Roof { heel_ft, .. } if heel_ft == 0.5)
        );
        assert_eq!(
            s2.parts
                .iter()
                .filter(|p| p.name.starts_with("East porch"))
                .count(),
            4
        );
        assert!(
            add_part(&mut s2, "porch_set", Some(&roof)).is_none(),
            "needs a wall"
        );
        // Four walls need a floor.
        assert!(add_part(&mut s, "walls4", Some("wall1")).is_none());
        assert_eq!(
            add_part(&mut s, "walls4", Some("floor1")).as_deref(),
            Some("wall5")
        );
    }
}

/// A still SVG of the graph (same layout and colours as the editor), for
/// docs and previews: `SES_PARTS_SVG=path cargo test -p suite-analysis-ui preview`.
#[cfg(test)]
mod preview {
    use super::*;

    #[test]
    fn preview_svg() {
        let Ok(path) = std::env::var("SES_PARTS_SVG") else {
            return;
        };
        let s = starters::rickert();
        let (pos, w, h) = layout(&s);
        let fill = |k: &PartKind| match kind_class(k) {
            "foundation" | "footing" => "#e2dccf",
            "floor" => "#dfe9f3",
            "wall" => "#eeeeee",
            "roof" => "#f6e3d3",
            _ => "#e5f0df",
        };
        let mut out = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {w} {h}' width='{}' style='background:#fafafa;font-family:sans-serif'>",
            w * 1.2
        );
        let c = |id: &str, top: bool| {
            pos.get(id)
                .map(|(x, y)| (x + W / 2.0, if top { *y } else { y + H }))
        };
        for l in &s.links {
            let (pairs, style): (Vec<(&String, &String)>, &str) = match l {
                Link::On { upper, lower } => (
                    lower.iter().map(|lo| (upper, lo)).collect(),
                    "stroke='#666'",
                ),
                Link::Attached { part, host, .. } => (
                    vec![(part, host)],
                    "stroke='#b55' stroke-width='1.5' stroke-dasharray='6 4'",
                ),
                Link::Held { part, support } => (
                    vec![(part, support)],
                    "stroke='#393' stroke-width='1.5' stroke-dasharray='2 3'",
                ),
                Link::Beside { .. } => (vec![], ""),
            };
            for (a, b) in pairs {
                if let (Some(a), Some(b)) = (c(a, false), c(b, true)) {
                    out += &format!(
                        "<line x1='{}' y1='{}' x2='{}' y2='{}' {style}/>",
                        a.0, a.1, b.0, b.1
                    );
                }
            }
        }
        for p in &s.parts {
            let (x, y) = pos[&p.id];
            out += &format!(
                "<rect x='{x}' y='{y}' width='{W}' height='{H}' rx='5' fill='{}' stroke='#888'/>",
                fill(&p.kind)
            );
            out += &format!(
                "<text x='{}' y='{}' font-size='12' text-anchor='middle'>{}</text>",
                x + W / 2.0,
                y + 16.0,
                short(&p.name, 20)
            );
            out += &format!(
                "<text x='{}' y='{}' font-size='10' fill='#666' text-anchor='middle'>{}</text>",
                x + W / 2.0,
                y + 31.0,
                p.kind.label()
            );
        }
        out += "</svg>";
        std::fs::write(path, out).unwrap();
    }
}
