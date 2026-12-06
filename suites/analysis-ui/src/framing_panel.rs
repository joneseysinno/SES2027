//! The framing of a floor part (ADR 0015): call out a template, change a
//! few numbers, swap details, and read the framing plan, the checks, the
//! lumber list and the fastener schedule. All of it is derived from the
//! floor's system, so every edit re-frames the floor.

use dioxus::prelude::*;
use ses_calc_ui::SketchView;
use ses_criteria::Structure;
use ses_framing::rec::{joist_code, parse_joist};
use ses_framing::{Connection, Level, OFFICE, details_for, fasteners, framing_plan, library, lumber, template};
use ses_ui::{Banner, Button, Commands, EngineerInput, Pod, Tone, bump_generation};
use ses_wood::joist::{IJOISTS, JoistSection};
use ses_wood::section::Nominal;

use super::criteria_save::ProjectCriteriaSave;

pub const FRAMING_CSS: &str = r#"
.ff-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 8px 12px; align-items: end; }
.ff-details { display: grid; grid-template-columns: minmax(160px, 1fr) minmax(220px, 2fr); gap: 4px 12px; font-size: 13px; align-items: center; }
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
    let mut out: Vec<(String, String)> = IJOISTS.iter().map(|j| (joist_code(&JoistSection::ijoist(j.key)), j.label.to_string())).collect();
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
pub fn FloorFramingPanel(save: ProjectCriteriaSave, generation: Signal<u64>, part: String) -> Element {
    let c = save.criteria();
    let s = c.building.parts.clone();
    let system = s.system(&part).cloned();
    let lib = library();

    let Some(system) = system else {
        return rsx! {
            Pod { title: "Framing",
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
        Pod { title: format!("Framing: {} {}", if system.mark.is_empty() { t.mark } else { system.mark.as_str() }, t.name),
            div { class: "ff-grid",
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
            Pod { title: "Framing plan",
                SketchView { sketch: framing_plan(&f, &OFFICE).sketch, on_pick: move |_: String| {} }
                p { class: "pe-legend", "Dashed: joists (office standard). Solid: rims, blocking and built-up members. Shaded: beams." }
            }
            Pod { title: "Joist checks",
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
            Pod { title: "Details",
                p { class: "muted", "Swap a detail and the fastener schedule and load path follow." }
                div { class: "ff-details",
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
            Pod { title: "Lumber list",
                table { class: "checks",
                    thead { tr { th { "Item" } th { "Stock" } th { "Pieces" } } }
                    tbody {
                        for (i, r) in lumber(&f).iter().enumerate() {
                            tr { key: "{i}", td { "{r.item}" } td { "{r.stock_ft}'" } td { "{r.pieces}" } }
                        }
                    }
                }
                p { class: "muted", "Rim: {t.rim}. Blocking: {t.blocking}. Beams are designed and ordered on their own." }
            }
            Pod { title: "Fastener schedule",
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
            if !f.evidence.is_empty() || !f.cites.is_empty() {
                Pod { title: "Where the numbers come from",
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
