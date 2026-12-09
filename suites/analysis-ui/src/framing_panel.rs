//! The framing of a floor part (ADR 0015): call out a template, change a
//! few numbers, swap details, and read the framing plan, the checks, the
//! lumber list and the fastener schedule. All of it is derived from the
//! floor's system, so every edit re-frames the floor.

use dioxus::prelude::*;
use ses_calc::sketch::{Fill, Item, Sketch, Stroke};
use ses_calc_ui::SketchView;
use ses_criteria::{PlanProposal, Structure};
use ses_framing::rec::{joist_code, parse_joist};
use ses_framing::{
    Connection, Level, OFFICE, details_for, fasteners, framing_plan, library, lumber, template,
};
use ses_plan_read::PlanView;
use ses_ui::{Banner, Button, Commands, EngineerInput, Inputs, Pod, Tone, Wide, bump_generation};
use ses_wood::joist::{IJOISTS, JoistSection};
use ses_wood::section::Nominal;

use super::criteria_save::ProjectCriteriaSave;

pub const FRAMING_CSS: &str = r#"
.ff-verify { color: #a60; font-size: 11px; }
.ff-ok { color: #393; }
.ff-bad { color: #b33; font-weight: 600; }
.ff-evidence { font-size: 12px; color: var(--muted, #666); }
"#;

fn edit(save: ProjectCriteriaSave, generation: Signal<u64>, f: impl FnOnce(&mut Structure)) {
    save.edit(|cr| {
        f(&mut cr.building.parts);
        cr.building.parts_edited();
    });
    bump_generation(generation);
    save.save_now();
}

/// Joists offered for a floor: the office I-joists and DF-L No.2 lumber.
fn joist_choices() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = IJOISTS
        .iter()
        .map(|j| {
            (
                joist_code(&JoistSection::ijoist(j.key)),
                j.label.to_string(),
            )
        })
        .collect();
    for n in [Nominal::N2x8, Nominal::N2x10, Nominal::N2x12] {
        let j = JoistSection::sawn(n);
        out.push((joist_code(&j), j.label()));
    }
    out
}

fn ratio_class(r: f64) -> &'static str {
    if r > 1.0 { "ff-bad" } else { "ff-ok" }
}

#[component]
pub fn FloorFramingPanel(
    save: ProjectCriteriaSave,
    generation: Signal<u64>,
    part: String,
) -> Element {
    let c = save.criteria();
    let s = c.building.parts.clone();
    let system = s.system(&part).cloned();
    let lib = library();

    let Some(system) = system else {
        return rsx! {
            Pod { collapsible: true, stack: true, title: "Framing",
                p { class: "muted", "No framing called out on this floor. Pick a floor template to frame it, check the joists and draw the framing plan." }
                Commands {
                    for t in lib.iter() {
                        Button {
                            key: "{t.key}",
                            onclick: {
                                let (part, key) = (part.clone(), t.key);
                                move |_| {
                                    let part = part.clone();
                                    edit(save, generation, move |s| {
                                        let _ = s.set_system(&part, Some(ses_framing::FloorSystem::new(key)));
                                    });
                                }
                            },
                            "{t.mark}: {t.name}"
                        }
                    }
                }
            }
        };
    };

    let Some(t) = template(&system.template) else {
        return rsx! { Banner { tone: Tone::Bad, message: format!("Template {} is not in the library.", system.template) } };
    };
    let framing = s.frame_floor(&part, &s.resolve()).map(|f| f.framing);
    let joist_now = system.joist.as_ref().map(joist_code).unwrap_or_default();
    let spacing = system.spacing_in.unwrap_or(t.spacing_in);
    let live = system.live_psf.unwrap_or(t.live_psf);
    let span_y = system.span == ses_framing::Axis::Y;

    rsx! {
        style { {FRAMING_CSS} }
        Pod { collapsible: true, stack: true, title: format!("Framing: {} {}", if system.mark.is_empty() { t.mark } else { system.mark.as_str() }, t.name),
            Inputs {
                label { class: "field",
                    span { "Template" }
                    select {
                        value: "{system.template}",
                        onchange: {
                            let part = part.clone();
                            move |e: FormEvent| {
                                let (part, v) = (part.clone(), e.value());
                                edit(save, generation, move |s| {
                                    if v.is_empty() {
                                        let _ = s.set_system(&part, None);
                                    } else {
                                        s.edit_system(&part, |x| x.template = v);
                                    }
                                });
                            }
                        },
                        option { value: "", "No framing" }
                        for x in lib.iter() {
                            option { key: "{x.key}", value: "{x.key}", "{x.mark}: {x.name}" }
                        }
                    }
                }
                label { class: "field",
                    span { "Mark" }
                    input {
                        value: "{system.mark}",
                        placeholder: "{t.mark}",
                        onchange: {
                            let part = part.clone();
                            move |e: FormEvent| {
                                let (part, v) = (part.clone(), e.value());
                                edit(save, generation, move |s| { s.edit_system(&part, |x| x.mark = v); });
                            }
                        },
                    }
                }
                label { class: "field",
                    span { "Joists span" }
                    select {
                        value: if span_y { "y" } else { "x" },
                        onchange: {
                            let part = part.clone();
                            move |e: FormEvent| {
                                let (part, y) = (part.clone(), e.value() == "y");
                                edit(save, generation, move |s| {
                                    s.edit_system(&part, |x| x.span = if y { ses_framing::Axis::Y } else { ses_framing::Axis::X });
                                });
                            }
                        },
                        option { value: "x", "Along the length (x)" }
                        option { value: "y", "Across the width (y)" }
                    }
                }
                label { class: "field",
                    span { "Joist" }
                    select {
                        value: "{joist_now}",
                        onchange: {
                            let part = part.clone();
                            move |e: FormEvent| {
                                let (part, v) = (part.clone(), e.value());
                                edit(save, generation, move |s| { s.edit_system(&part, |x| x.joist = parse_joist(&v)); });
                            }
                        },
                        option { value: "", "Template's ({t.joist.label()})" }
                        for (code, label) in joist_choices() {
                            option { key: "{code}", value: "{code}", "{label}" }
                        }
                    }
                }
                EngineerInput {
                    label: "Spacing", unit: "in", value: Some(spacing),
                    on_value: {
                        let part = part.clone();
                        let default = t.spacing_in;
                        move |v: Option<f64>| {
                            let part = part.clone();
                            let v = v.filter(|v| *v > 0.0 && (*v - default).abs() > 1e-9);
                            edit(save, generation, move |s| { s.edit_system(&part, |x| x.spacing_in = v); });
                        }
                    },
                }
                EngineerInput {
                    label: "Live load", unit: "psf", value: Some(live),
                    on_value: {
                        let part = part.clone();
                        let default = t.live_psf;
                        move |v: Option<f64>| {
                            let part = part.clone();
                            let v = v.filter(|v| *v >= 0.0 && (*v - default).abs() > 1e-9);
                            edit(save, generation, move |s| { s.edit_system(&part, |x| x.live_psf = v); });
                        }
                    },
                }
            }
            Commands {
                Button {
                    small: true,
                    onclick: {
                        let part = part.clone();
                        move |_| {
                            let part = part.clone();
                            edit(save, generation, move |s| { s.fit_floor_to_framing(&part); });
                        }
                    },
                    "Fit floor thickness to framing"
                }
                span { class: "muted",
                    "Dead load {t.dead_psf():.1} psf from the layers; "
                    "{t.depth_in(system.joist.as_ref().unwrap_or(&t.joist)):.3} in deep (joist + sheathing). "
                    if t.checked.is_none() { "Template not yet checked by an engineer." }
                }
            }
        }
        PlanReader { save, generation, part: part.clone() }
        if let Some(f) = framing {
            if !f.findings.is_empty() {
                for (i, x) in f.findings.iter().enumerate() {
                    Banner {
                        key: "{i}",
                        tone: match x.level { Level::Problem => Tone::Bad, Level::Warn => Tone::Warn, Level::Info => Tone::Info },
                        message: x.text.clone(),
                    }
                }
            }
            Pod { collapsible: true, stack: true, title: "Framing plan",
                Wide {
                    SketchView { sketch: framing_plan(&f, &OFFICE).sketch, on_pick: move |_: String| {} }
                }
                p { class: "pe-legend", "Dashed: joists (office standard). Solid: rims, blocking and built-up members. Shaded: beams." }
            }
            Pod { collapsible: true, stack: true, title: "Joist checks",
                Wide {
                table { class: "checks",
                    thead { tr { th { "Group" } th { "Section" } th { "Span, ft" } th { "Count" } th { "Reaction, lb" } th { "Ratio" } th { "Governs" } } }
                    tbody {
                        for (i, ch) in f.checks.iter().enumerate() {
                            tr { key: "{i}",
                                td { "{ch.label}" }
                                td { "{ch.section.label()}" }
                                td { "{ch.demand.span_ft:.2}" }
                                td { "{ch.count}" }
                                match &ch.result {
                                    Ok(r) => {
                                        let gov = r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)).map(|it| it.name.clone()).unwrap_or_default();
                                        rsx! {
                                            td { "{r.reaction_lb:.0}" }
                                            td { class: ratio_class(r.ratio), "{r.ratio:.2}" }
                                            td { "{gov}" }
                                        }
                                    }
                                    Err(e) => rsx! { td { colspan: "3", class: "ff-bad", "{e}" } },
                                }
                            }
                        }
                    }
                }
            }
            Pod { collapsible: true, stack: true, title: "Details",
                p { class: "muted", "Swap a detail and the fastener schedule and load path follow." }
                Inputs {
                    for conn in Connection::ALL {
                        {
                            let used = system.detail_for(conn.id(), t.detail(conn)).to_string();
                            let template_key = t.detail(conn);
                            let use_row = f.details.iter().find(|d| d.connection == conn).cloned();
                            let part = part.clone();
                            rsx! {
                                span { key: "{conn.id()}-l", "{conn.label()}" }
                                span {
                                    select {
                                        value: "{used}",
                                        onchange: move |e: FormEvent| {
                                            let (part, v) = (part.clone(), e.value());
                                            let v = if v == template_key { String::new() } else { v };
                                            edit(save, generation, move |s| { s.edit_system(&part, |x| x.swap_detail(conn.id(), &v)); });
                                        },
                                        for d in details_for(conn) {
                                            option { key: "{d.key}", value: "{d.key}",
                                                if d.key == template_key { "{d.name} (template)" } else { "{d.name}" }
                                            }
                                        }
                                    }
                                    if let Some(u) = use_row {
                                        if let (Some(r), Some(dm)) = (u.ratio, u.demand_lb) {
                                            span { class: ratio_class(r), " {dm:.0} lb, ratio {r:.2}" }
                                        } else if let Some(dm) = u.demand_lb {
                                            span { class: "ff-verify", " {dm:.0} lb, capacity not set" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                }
            }
            Pod { collapsible: true, stack: true, title: "Lumber list",
                Wide {
                table { class: "checks",
                    thead { tr { th { "Item" } th { "Stock" } th { "Pieces" } } }
                    tbody {
                        for (i, r) in lumber(&f).iter().enumerate() {
                            tr { key: "{i}", td { "{r.item}" } td { "{r.stock_ft}'" } td { "{r.pieces}" } }
                        }
                    }
                }
                }
                p { class: "muted", "Rim: {t.rim}. Blocking: {t.blocking}. Beams are designed and ordered on their own." }
            }
            Pod { collapsible: true, stack: true, title: "Fastener schedule",
                Wide {
                table { class: "checks",
                    thead { tr { th { "Connection" } th { "Detail" } th { "Fastener" } th { "Places" } th { "Qty (est.)" } th { "Source" } } }
                    tbody {
                        for (i, r) in fasteners(&f).iter().enumerate() {
                            tr { key: "{i}",
                                td { "{r.connection}" }
                                td { "{r.detail}" }
                                td { "{r.fastener}" }
                                td { "{r.places}" }
                                td { "{r.quantity}" }
                                td { "{r.source}" if r.verify { span { class: "ff-verify", " (verify)" } } }
                            }
                        }
                    }
                }
                }
            }
            if !f.evidence.is_empty() || !f.cites.is_empty() {
                Pod { collapsible: true, stack: true, title: "Where the numbers come from",
                    ul { class: "ff-evidence",
                        for (i, e) in f.evidence.iter().enumerate() {
                            li { key: "e{i}", "{e.what}: {e.sheet}. {e.note}" }
                        }
                        for (i, c) in f.cites.iter().enumerate() {
                            li { key: "c{i}", "{c}" }
                        }
                    }
                }
            }
        }
    }
}

/// Views read from a plan set: (sheet, view).
#[derive(Clone, PartialEq)]
struct ReadSet {
    file: String,
    views: Vec<(String, PlanView)>,
}

/// The plan as read: walls by their centerlines (exterior heavy), stairs
/// shaded, over the floor's outline.
fn plan_sketch(v: &PlanView) -> Sketch {
    let mut items = Vec::new();
    for w in &v.walls {
        let (dx, dy) = (w.b[0] - w.a[0], w.b[1] - w.a[1]);
        let len = (dx * dx + dy * dy).sqrt().max(1e-9);
        let h = w.thickness_in / 24.0;
        let (nx, ny) = (-dy / len * h, dx / len * h);
        items.push(Item::Region {
            id: w.id.clone(),
            points: vec![
                [w.a[0] + nx, w.a[1] + ny],
                [w.b[0] + nx, w.b[1] + ny],
                [w.b[0] - nx, w.b[1] - ny],
                [w.a[0] - nx, w.a[1] - ny],
            ],
            fill: Fill::Structure,
        });
        items.push(Item::Label {
            id: format!("{}-l", w.id),
            at: [
                (w.a[0] + w.b[0]) / 2.0 + nx * 3.0,
                (w.a[1] + w.b[1]) / 2.0 + ny * 3.0,
            ],
            text: w.id.clone(),
            input: None,
        });
    }
    for (i, st) in v.stairs.iter().enumerate() {
        items.push(Item::Region {
            id: format!("stair{i}"),
            points: vec![
                [st.x0, st.y0],
                [st.x1, st.y0],
                [st.x1, st.y1],
                [st.x0, st.y1],
            ],
            fill: Fill::Soil,
        });
        items.push(Item::Label {
            id: format!("stair{i}-l"),
            at: [(st.x0 + st.x1) / 2.0, (st.y0 + st.y1) / 2.0],
            text: "Stair".into(),
            input: None,
        });
    }
    let o = &v.outline;
    for (a, b) in [
        ([o.x0, o.y0], [o.x1, o.y0]),
        ([o.x1, o.y0], [o.x1, o.y1]),
        ([o.x1, o.y1], [o.x0, o.y1]),
        ([o.x0, o.y1], [o.x0, o.y0]),
    ] {
        items.push(Item::Line {
            a,
            b,
            stroke: Stroke::Hidden,
        });
    }
    Sketch {
        items,
        warnings: vec![],
    }
}

/// Read a plan PDF and put its interior walls and stairs into the floor's
/// framing, after a look.
#[component]
fn PlanReader(save: ProjectCriteriaSave, generation: Signal<u64>, part: String) -> Element {
    let mut set = use_signal(|| None::<ReadSet>);
    let mut pick = use_signal(|| 0usize);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let s = save.criteria().building.parts.clone();

    let mut read_files = {
        let part = part.clone();
        move |list: Vec<dioxus::html::FileData>| {
            let Some(file) = list.into_iter().next() else {
                return;
            };
            let part = part.clone();
            busy.set(true);
            spawn(async move {
                let name = file.name();
                let read = match file.read_bytes().await {
                    Ok(bytes) => ses_plan_read::read_all(&bytes),
                    Err(e) => Err(format!("Could not read {name}: {e}")),
                };
                busy.set(false);
                match read {
                    Ok(sheets) => {
                        let views: Vec<(String, PlanView)> = sheets
                            .iter()
                            .flat_map(|sh| {
                                let label =
                                    sh.number().unwrap_or_else(|| format!("Page {}", sh.page));
                                ses_plan_read::plans(sh, &Default::default())
                                    .into_iter()
                                    .map(move |v| (label.clone(), v))
                            })
                            .collect();
                        if views.is_empty() {
                            error.set(Some(format!("No plans with wall layers found in {name}. Walls are read from vector PDFs exported from CAD (layers like A-WALL); scans are not read yet.")));
                            set.set(None);
                            return;
                        }
                        let only: Vec<PlanView> = views.iter().map(|(_, v)| v.clone()).collect();
                        let best = save
                            .criteria()
                            .building
                            .parts
                            .plan_for(&part, &only)
                            .and_then(|b| views.iter().position(|(_, v)| v == b))
                            .unwrap_or(0);
                        pick.set(best);
                        error.set(None);
                        set.set(Some(ReadSet { file: name, views }));
                    }
                    Err(e) => {
                        error.set(Some(e));
                        set.set(None);
                    }
                }
            });
        }
    };

    let chosen = set().and_then(|r| r.views.get(pick()).cloned());
    let proposal: Option<Result<PlanProposal, String>> = chosen
        .as_ref()
        .map(|(sheet, v)| s.propose_from_plan(&part, v, sheet));

    rsx! {
        Pod { collapsible: true, stack: true, title: "Read walls and stairs from a plan",
            p { class: "muted", "A plan PDF exported from CAD keeps its layers and lines. Its interior walls become the walls standing on this floor (joists double under walls running with them) and its stair becomes the stair opening. Nothing changes until you accept." }
            Commands {
                input { r#type: "file", accept: ".pdf", onchange: move |e| read_files(e.files()) }
                if busy() { span { class: "muted", "Reading..." } }
            }
            if let Some(e) = error() {
                Banner { tone: Tone::Warn, message: e }
            }
            if let Some(r) = set() {
                label { class: "field",
                    span { "Plan ({r.file})" }
                    select {
                        value: "{pick}",
                        onchange: move |e: FormEvent| pick.set(e.value().parse().unwrap_or(0)),
                        for (i, (sheet, v)) in r.views.iter().enumerate() {
                            option { key: "{i}", value: "{i}", "{sheet} {v.title} ({v.outline.width():.2} x {v.outline.height():.2} ft)" }
                        }
                    }
                }
            }
            if let Some((_, v)) = chosen.clone() {
                Wide {
                    SketchView { sketch: plan_sketch(&v), on_pick: move |_: String| {} }
                }
                p { class: "pe-legend",
                    "{v.exterior().count()} exterior walls, {v.interior().count()} interior walls, {v.stairs.len()} stair(s), read at {v.scale_text}. "
                    "Interior: "
                    {v.interior().map(|w| format!("{} {}", w.id, w.stud())).collect::<Vec<_>>().join(", ")}
                }
            }
            match proposal {
                Some(Ok(p)) => rsx! {
                    for (i, n) in p.notes.iter().enumerate() {
                        Banner { key: "{i}", tone: Tone::Warn, message: n.clone() }
                    }
                    Commands {
                        Button {
                            onclick: {
                                let p = p.clone();
                                move |_| {
                                    let p = p.clone();
                                    let mut result = Ok(());
                                    edit(save, generation, |s| result = s.accept_plan(&p));
                                    match result {
                                        Ok(()) => {
                                            set.set(None);
                                            error.set(None);
                                        }
                                        Err(e) => error.set(Some(e)),
                                    }
                                }
                            },
                            "Accept {p.walls_above.len()} walls and {p.openings.len()} stair opening(s)"
                        }
                        Button { ghost: true, onclick: move |_| set.set(None), "Discard" }
                    }
                },
                Some(Err(e)) => rsx! { Banner { tone: Tone::Bad, message: e } },
                None => rsx! {},
            }
        }
    }
}
