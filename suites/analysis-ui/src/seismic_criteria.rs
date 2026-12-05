//! Seismic (building): system, procedure and weight sources, then the
//! sheet of seismic weight by level, ELF (12.8) and simplified (12.14)
//! base shear and level forces, with the forces drawn on an elevation.

use dioxus::prelude::*;
use ses_calc_ui::SketchView;
use ses_criteria::{SurfaceKind, evaluate_seismic_building};
use ses_ui::{
    Banner, EmptyState, EngineerInput, Page, Pod, Tone, bump_generation, use_action,
    use_page_generation, use_project_scope, use_sheet,
};
use suite_analysis::dto::REVIEW_NOTICE;

use super::criteria_save::use_project_criteria;
use super::design_criteria::{
    SHEET_CSS, SheetPodView, project_picker, status_commands, use_history_restore,
};

#[component]
pub fn SeismicBuildingWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    use_history_restore(save, generation);
    let preview = use_sheet(generation, move || evaluate_seismic_building(&save.criteria()));
    let sheet = preview().ok();
    let c = save.criteria();
    let frame = c.frame();
    let asce = frame.edition_id("ASCE 7");
    let systems = frame.lookup_rows("ASCE 7", "Rsys");
    let structures = frame.lookup_rows("ASCE 7", "Ctp");
    let sb = c.seismic_building.clone();
    let of_kind = |k: SurfaceKind| -> Vec<(String, String)> {
        c.surfaces.iter().filter(|s| s.kind == k).map(|s| (s.id.clone(), format!("{} ({} psf)", s.name, s.dead_psf))).collect()
    };
    let floors = of_kind(SurfaceKind::Floor);
    let walls = of_kind(SurfaceKind::Wall);
    let on_commit = move |_| save.save_now();

    rsx! {
        style { {SHEET_CSS} }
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
            Pod { title: "System and procedure",
                p { class: "muted", "SDS, SD1 and the SDC are on Site criteria; blocks on Building geometry; dead loads on Building loads." }
                div { class: "pod-grid",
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
                        Pod { key: "{v.id}", title: v.title.clone(),
                            SketchView { sketch: v.sketch.clone(), on_pick: move |_: String| {} }
                        }
                    }
                    for pod in s.pods.iter() {
                        Pod { key: "{pod.id}", title: pod.title.clone(),
                            SheetPodView { pod: pod.clone() }
                        }
                    }
                },
            }
        }
    }
}
