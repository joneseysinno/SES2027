//! Seismic (building): system, procedure and weight sources, then the
//! sheet of seismic weight by level (psf × area for every part, with
//! engineer-added components), ELF (12.8) and simplified (12.14) base
//! shear and level forces, with the forces drawn on an elevation.

use dioxus::prelude::*;
use ses_calc_ui::SketchView;
use ses_criteria::{SurfaceKind, WeightComponent, evaluate_seismic_building};
use ses_ui::{
    Banner, Button, Commands, EmptyState, EngineerInput, Inputs, Page, Pod, Tone, Wide,
    bump_generation, use_action, use_page_generation, use_project_scope, use_sheet,
};
use suite_analysis::dto::REVIEW_NOTICE;

use super::criteria_save::use_project_criteria;
use super::design_criteria::{
    SHEET_CSS, SheetPodView, project_picker, status_commands, use_history_restore,
};

const WEIGHT_CSS: &str = r#"
.weight-table { width: 100%; border-collapse: collapse; font-size: 13px; }
.weight-table th { text-align: left; padding: 4px 8px; border-bottom: 2px solid var(--line, #ddd); font-weight: 600; }
.weight-table td { padding: 4px 8px; border-bottom: 1px solid var(--line, #ddd); vertical-align: middle; }
.weight-table td.num { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
.weight-table tr.out td { color: var(--muted, #666); }
.weight-table tr.added td { background: var(--surface-2, #f7f7f5); }
.weight-table input, .weight-table select { width: 100%; max-width: 140px; }
.weight-table .name-in { max-width: 180px; }
.weight-notes { margin: 6px 0 0; padding-left: 18px; color: var(--muted, #666); font-size: 12px; }
"#;

fn fmt_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{v:.0}")
    } else if v.abs() >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    }
}

#[component]
pub fn SeismicBuildingWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    use_history_restore(save, generation);
    let preview = use_sheet(generation, move || {
        evaluate_seismic_building(&save.criteria())
    });
    let sheet = preview().ok();
    let c = save.criteria();
    let frame = c.frame();
    let asce = frame.edition_id("ASCE 7");
    let systems = frame.lookup_rows("ASCE 7", "Rsys");
    let structures = frame.lookup_rows("ASCE 7", "Ctp");
    let sb = c.seismic_building.clone();
    let of_kind = |k: SurfaceKind| -> Vec<(String, String)> {
        c.surfaces
            .iter()
            .filter(|s| s.kind == k)
            .map(|s| (s.id.clone(), format!("{} ({} psf)", s.name, s.dead_psf)))
            .collect()
    };
    let floors = of_kind(SurfaceKind::Floor);
    let walls = of_kind(SurfaceKind::Wall);
    let level_choices: Vec<f64> = sheet
        .as_ref()
        .map(|s| s.levels.iter().map(|l| l.elevation_ft).collect())
        .unwrap_or_default();
    let on_commit = move |_| save.save_now();

    rsx! {
        style { {SHEET_CSS} }
        style { {WEIGHT_CSS} }
        Page {
            title: "Seismic (building)",
            subtitle: Some(format!("{asce} Ch. 12: seismic weight, ELF and the simplified method")),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            Pod { collapsible: true, stack: true, title: "System and procedure",
                p { class: "muted", "SDS, SD1 and the SDC are on Site criteria; blocks on Building geometry; dead loads on Building loads." }
                Inputs {
                    label { class: "field",
                        span { "Seismic force-resisting system (Table 12.2-1)" }
                        select {
                            value: "{sb.system}",
                            onchange: move |e| {
                                let v = e.value();
                                save.edit(|cr| cr.seismic_building.system = v);
                                bump_generation(generation);
                            },
                            for s in systems.iter() {
                                option { key: "{s}", value: "{s}", "{s.replace('_', \" \")}" }
                            }
                        }
                    }
                    label { class: "field",
                        span { "Structure type for the period (Table 12.8-2)" }
                        select {
                            value: "{sb.period_structure}",
                            onchange: move |e| {
                                let v = e.value();
                                save.edit(|cr| cr.seismic_building.period_structure = v);
                                bump_generation(generation);
                            },
                            for s in structures.iter() {
                                option { key: "{s}", value: "{s}", "{s.replace('_', \" \")}" }
                            }
                        }
                    }
                    EngineerInput {
                        label: "Redundancy factor ρ", value: sb.rho, optional: true, placeholder: "by SDC",
                        on_value: move |v: Option<f64>| {
                            save.edit(|cr| cr.seismic_building.rho = v);
                            bump_generation(generation);
                        },
                    }
                    label { class: "field",
                        span { "Design procedure" }
                        select {
                            value: if sb.use_simplified { "simplified" } else { "elf" },
                            onchange: move |e| {
                                let v = e.value() == "simplified";
                                save.edit(|cr| cr.seismic_building.use_simplified = v);
                                bump_generation(generation);
                            },
                            option { value: "elf", "Equivalent lateral force (12.8)" }
                            option { value: "simplified", "Simplified alternative (12.14) where allowed" }
                        }
                    }
                    label { class: "field",
                        span { "Floor dead load from" }
                        select {
                            value: sb.floor_surface.clone().unwrap_or_default(),
                            onchange: move |e| {
                                let v = e.value();
                                save.edit(|cr| cr.seismic_building.floor_surface = (!v.is_empty()).then_some(v));
                                bump_generation(generation);
                            },
                            option { value: "", "First floor surface" }
                            for (id, name) in floors.iter() {
                                option { key: "{id}", value: "{id}", "{name}" }
                            }
                        }
                    }
                    label { class: "field",
                        span { "Wall dead load from" }
                        select {
                            value: sb.wall_surface.clone().unwrap_or_default(),
                            onchange: move |e| {
                                let v = e.value();
                                save.edit(|cr| cr.seismic_building.wall_surface = (!v.is_empty()).then_some(v));
                                bump_generation(generation);
                            },
                            option { value: "", "First wall surface" }
                            for (id, name) in walls.iter() {
                                option { key: "{id}", value: "{id}", "{name}" }
                            }
                        }
                    }
                }
            }
        }
        Page { title: "Sheet",
            match sheet {
                None => rsx! { EmptyState { message: "Enter the building to see seismic forces." } },
                Some(s) => rsx! {
                    if !s.notes.is_empty() {
                        Banner { tone: Tone::Warn, message: s.notes.join(" ") }
                    }
                    for v in s.views.iter() {
                        Pod { collapsible: true, stack: true, key: "{v.id}", title: v.title.clone(),
                            Wide {
                                SketchView { sketch: v.sketch.clone(), on_pick: move |_: String| {} }
                            }
                        }
                    }
                    Pod { collapsible: true, stack: true, title: "Seismic weight",
                        Commands {
                            Button {
                                onclick: move |_| {
                                    save.edit(|cr| {
                                        let n = cr
                                            .seismic_building
                                            .components
                                            .iter()
                                            .filter_map(|c| c.id.strip_prefix('c').and_then(|s| s.parse::<u32>().ok()))
                                            .max()
                                            .unwrap_or(0)
                                            + 1;
                                        let elev = cr.building.blocks.iter().map(|b| b.eave_ft).fold(0.0_f64, f64::max);
                                        cr.seismic_building.components.push(WeightComponent {
                                            id: format!("c{n}"),
                                            name: format!("Component {n}"),
                                            psf: None,
                                            area_ft2: None,
                                            elevation_ft: (elev > 0.0).then_some(elev),
                                        });
                                    });
                                    bump_generation(generation);
                                    save.save_now();
                                },
                                "Add component"
                            }
                        }
                        table { class: "weight-table",
                            thead {
                                tr {
                                    th { "Component" }
                                    th { "Level" }
                                    th { class: "num", "psf" }
                                    th { class: "num", "Area (ft²)" }
                                    th { class: "num", "Weight (kips)" }
                                    th { "In W" }
                                    th { "" }
                                }
                            }
                            tbody {
                                for p in s.pieces.iter().filter(|p| !p.added) {
                                    tr {
                                        key: "{p.id}",
                                        class: if p.in_w { "" } else { "out" },
                                        td {
                                            "{p.name}"
                                            span { class: "muted", " · {p.source}" }
                                        }
                                        td {
                                            match p.elevation_ft {
                                                Some(e) => rsx! { "{fmt_num(e)} ft" },
                                                None => rsx! { "grade" },
                                            }
                                        }
                                        td { class: "num", "{fmt_num(p.psf)}" }
                                        td { class: "num", "{fmt_num(p.area_ft2)}" }
                                        td { class: "num", "{fmt_num(p.weight_kips())}" }
                                        td { if p.in_w { "yes" } else { "no" } }
                                        td {}
                                    }
                                }
                                for (i, comp) in sb.components.iter().enumerate() {
                                    tr {
                                        key: "added-{comp.id}",
                                        class: "added",
                                        td {
                                            input {
                                                class: "name-in",
                                                value: "{comp.name}",
                                                oninput: move |e| {
                                                    let v = e.value();
                                                    save.edit(|cr| {
                                                        if let Some(c) = cr.seismic_building.components.get_mut(i) {
                                                            c.name = v;
                                                        }
                                                    });
                                                },
                                                onchange: move |_| {
                                                    bump_generation(generation);
                                                    save.save_now();
                                                },
                                            }
                                        }
                                        td {
                                            select {
                                                value: comp.elevation_ft.map(|e| format!("{e}")).unwrap_or_default(),
                                                onchange: move |e| {
                                                    let v = e.value();
                                                    let elev = v.parse::<f64>().ok();
                                                    save.edit(|cr| {
                                                        if let Some(c) = cr.seismic_building.components.get_mut(i) {
                                                            c.elevation_ft = elev;
                                                        }
                                                    });
                                                    bump_generation(generation);
                                                    save.save_now();
                                                },
                                                option { value: "", "—" }
                                                for e in level_choices.iter() {
                                                    option { key: "{e}", value: "{e}", "{fmt_num(*e)} ft" }
                                                }
                                            }
                                        }
                                        td { class: "num",
                                            input {
                                                value: comp.psf.map(|v| format!("{v}")).unwrap_or_default(),
                                                oninput: move |e| {
                                                    let v = e.value().parse::<f64>().ok();
                                                    save.edit(|cr| {
                                                        if let Some(c) = cr.seismic_building.components.get_mut(i) {
                                                            c.psf = v;
                                                        }
                                                    });
                                                },
                                                onchange: move |_| {
                                                    bump_generation(generation);
                                                    save.save_now();
                                                },
                                            }
                                        }
                                        td { class: "num",
                                            input {
                                                value: comp.area_ft2.map(|v| format!("{v}")).unwrap_or_default(),
                                                oninput: move |e| {
                                                    let v = e.value().parse::<f64>().ok();
                                                    save.edit(|cr| {
                                                        if let Some(c) = cr.seismic_building.components.get_mut(i) {
                                                            c.area_ft2 = v;
                                                        }
                                                    });
                                                },
                                                onchange: move |_| {
                                                    bump_generation(generation);
                                                    save.save_now();
                                                },
                                            }
                                        }
                                        td { class: "num",
                                            {
                                                let kips = match (comp.psf, comp.area_ft2) {
                                                    (Some(p), Some(a)) if a > 0.0 => p * a / 1000.0,
                                                    _ => 0.0,
                                                };
                                                fmt_num(kips)
                                            }
                                        }
                                        td {
                                            if comp.psf.is_some() && comp.area_ft2.unwrap_or(0.0) > 0.0 && comp.elevation_ft.is_some() {
                                                "yes"
                                            } else {
                                                "—"
                                            }
                                        }
                                        td {
                                            Button {
                                                small: true,
                                                ghost: true,
                                                onclick: move |_| {
                                                    save.edit(|cr| {
                                                        if i < cr.seismic_building.components.len() {
                                                            cr.seismic_building.components.remove(i);
                                                        }
                                                    });
                                                    bump_generation(generation);
                                                    save.save_now();
                                                },
                                                "Remove"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        {
                            let w_total = fmt_num(s.levels.iter().map(|l| l.weight_kips).sum::<f64>());
                            let weight_notes: Vec<String> = s.pods.iter().find(|p| p.id == "weight").map(|p| p.notes.clone()).unwrap_or_default();
                            rsx! {
                                p { style: "margin-top: 8px; font-weight: 600;",
                                    "W = {w_total} kips"
                                    span { class: "muted", " · sum of levels in W" }
                                }
                                if !weight_notes.is_empty() {
                                    ul { class: "weight-notes",
                                        for n in weight_notes.iter() {
                                            li { "{n}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for pod in s.pods.iter().filter(|p| p.id != "weight") {
                        Pod { collapsible: true, stack: true, key: "{pod.id}", title: pod.title.clone(),
                            SheetPodView { pod: pod.clone() }
                        }
                    }
                },
            }
        }
    }
}
