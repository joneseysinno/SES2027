//! Building parts: the building as connected parts (or simple plan
//! blocks), the roof steps found between them, and drawings (plan, two
//! elevations, a section at each step) that follow the numbers.
//!
//! Since ADR 0047 this is a Drafting page (`/projects/:id/drafting/parts`):
//! geometry is drawn there, and the engineering side's criteria page is
//! Building criteria, which only reads it back. The old engineering id
//! (`building_geometry`) still opens it.

use dioxus::prelude::*;
use ses_calc_ui::SketchView;
use ses_criteria::{Axis, Block, DesignCriteria, RoofForm, evaluate_geometry};
use ses_ui::{
    Banner, Button, Commands, EmptyState, EngineerInput, Inputs, Page, Pod, Tone, Wide,
    bump_generation, use_action, use_page_generation, use_project_scope, use_sheet,
};
use suite_analysis::dto::REVIEW_NOTICE;

use super::criteria_save::{ProjectCriteriaSave, use_project_criteria};
use super::design_criteria::{
    SHEET_CSS, SheetPodView, project_picker, status_commands, use_history_restore,
};
use super::parts_editor::PartsEditor;

const GEOMETRY_CSS: &str = r#"
.block-card { border: 1px solid var(--line, #ddd); border-radius: 6px; padding: 8px; margin-bottom: 8px; }
.block-card.picked { border-color: var(--accent, #36c); }
.views { display: flex; flex-direction: column; gap: 12px; }
.views figure { margin: 0; }
.views figcaption { font-size: 12px; color: var(--muted, #666); margin-bottom: 4px; }
.parts-list { margin: 8px 0; }
.parts-list > summary { cursor: pointer; color: var(--muted, #666); }
.parts-outline { font-size: 12px; margin: 4px 0 0 16px; padding: 0; }
"#;

/// The next free block id (`b1`, `b2`...).
fn next_id(c: &DesignCriteria) -> String {
    (1..)
        .map(|n| format!("b{n}"))
        .find(|id| c.building.blocks.iter().all(|b| &b.id != id))
        .unwrap_or_default()
}

/// A new block east of the last one, so a second block makes a step at once.
fn new_block(c: &DesignCriteria) -> Block {
    let id = next_id(c);
    let n = c.building.blocks.len() + 1;
    let mut b = Block::new(&id, &format!("Block {n}"));
    if let Some(last) = c.building.blocks.last() {
        b.x = last.x + last.length;
        b.y = last.y;
        b.width = last.width;
        b.eave_ft = (last.eave_ft - 10.0).max(8.0);
        b.roof = RoofForm::Flat;
    }
    b
}

fn edit_block(
    save: ProjectCriteriaSave,
    generation: Signal<u64>,
    i: usize,
    f: impl FnOnce(&mut Block),
) {
    save.edit(|cr| {
        if let Some(b) = cr.building.blocks.get_mut(i) {
            f(b);
        }
        cr.building.blocks_edited();
    });
    bump_generation(generation);
}

/// One number input of block `i`.
fn block_num(
    save: ProjectCriteriaSave,
    generation: Signal<u64>,
    i: usize,
    label: &'static str,
    value: f64,
    set: fn(&mut Block, f64),
) -> Element {
    rsx! {
        EngineerInput {
            label: label, unit: "ft", value: Some(value),
            on_value: move |v: Option<f64>| if let Some(v) = v {
                edit_block(save, generation, i, |b| set(b, v));
            },
        }
    }
}

/// `/building/blocks/3/length` -> 3.
fn picked_block(path: &str) -> Option<usize> {
    path.strip_prefix("/building/blocks/")?
        .split('/')
        .next()?
        .parse()
        .ok()
}

/// The parts editor as a Drafting page.
#[component]
pub fn BuildingPartsPage(id: ReadSignal<String>) -> Element {
    let _ = id;
    rsx! { GeometryCriteriaWorkbench {} }
}

#[component]
pub fn GeometryCriteriaWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    use_history_restore(save, generation);
    let mut picked = use_signal(|| None::<String>);
    let preview = use_sheet(generation, move || evaluate_geometry(&save.criteria()));
    let sheet = preview().ok();
    let c = save.criteria();
    let on_commit = move |_| save.save_now();
    let picked_i = picked().as_deref().and_then(picked_block);
    // Blocks can only be edited while the parts are exactly what blocks
    // describe; a porch, overhangs or a heel would be lost (ADR 0013).
    let simple = c.building.block_editable();
    let outline = c.building.parts.outline();
    let surfaces: Vec<(String, String)> = c
        .surfaces
        .iter()
        .filter(|s| s.kind == ses_criteria::SurfaceKind::Roof)
        .map(|s| (s.id.clone(), s.name.clone()))
        .collect();

    rsx! {
        style { {SHEET_CSS} }
        style { {GEOMETRY_CSS} }
        Page {
            title: "Building parts",
            subtitle: Some("The building as connected parts, the roof steps they make, and drawings. Project-wide criteria are on Building criteria.".into()),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            PartsEditor { save, generation, problems: sheet.as_ref().map(|s| s.problems.clone()).unwrap_or_default() }
            if !outline.is_empty() {
                details { class: "parts-list",
                    summary { "Parts as a list (with heights)" }
                    ul { class: "parts-outline",
                        for (k, line) in outline.iter().enumerate() {
                            li { key: "{k}", "{line}" }
                        }
                    }
                }
            }
            if simple { details { class: "parts-list",
                summary { "Or enter simple boxes as blocks" }
                Pod { collapsible: true, stack: true, title: "Blocks",
                p { class: "muted",
                    "Enter the building as rectangles in plan (x east, y north, from the south-west corner). "
                    "Where a block sits against a taller one the step is found for you; roof snow drifts read it."
                }
                Commands {
                    Button {
                        onclick: move |_| {
                            save.edit(|cr| {
                                let b = new_block(cr);
                                cr.building.blocks.push(b);
                                cr.building.blocks_edited();
                            });
                            bump_generation(generation);
                            save.save_now();
                        },
                        "Add block"
                    }
                }
                if c.building.blocks.is_empty() {
                    EmptyState { message: "No blocks yet. Add one for each part of the building with its own roof height." }
                }
                for (i, b) in c.building.blocks.iter().enumerate() {
                    div {
                        key: "{b.id}",
                        class: if picked_i == Some(i) { "block-card picked" } else { "block-card" },
                        Inputs {
                            EngineerInput {
                                label: format!("Name ({})", b.id),
                                text: b.name.clone(),
                                on_text: move |v: String| edit_block(save, generation, i, |b| b.name = v),
                            }
                            label { class: "field",
                                span { "Roof" }
                                select {
                                    value: "{b.roof.id()}",
                                    onchange: move |e| {
                                        let v = e.value();
                                        edit_block(save, generation, i, |b| {
                                            b.roof = RoofForm::from_id(&v);
                                            if b.roof != RoofForm::Flat && b.pitch <= 0.0 {
                                                b.pitch = 4.0;
                                            }
                                        });
                                    },
                                    for r in RoofForm::ALL {
                                        option { key: "{r.id()}", value: "{r.id()}", "{r.label()}" }
                                    }
                                }
                            }
                            if b.roof != RoofForm::Flat {
                                label { class: "field",
                                    span { if b.roof == RoofForm::Mono { "High edge along" } else { "Ridge along" } }
                                    select {
                                        value: if b.ridge == Axis::X { "x" } else { "y" },
                                        onchange: move |e| {
                                            let v = e.value();
                                            edit_block(save, generation, i, |b| b.ridge = if v == "y" { Axis::Y } else { Axis::X });
                                        },
                                        option { value: "x", "x (east-west)" }
                                        option { value: "y", "y (north-south)" }
                                    }
                                }
                            }
                        }
                        Inputs {
                            {block_num(save, generation, i, "x (west edge)", b.x, |b, v| b.x = v)}
                            {block_num(save, generation, i, "y (south edge)", b.y, |b, v| b.y = v)}
                            {block_num(save, generation, i, "Eave height", b.eave_ft, |b, v| b.eave_ft = v)}
                            {block_num(save, generation, i, "Length (along x)", b.length, |b, v| b.length = v)}
                            {block_num(save, generation, i, "Width (along y)", b.width, |b, v| b.width = v)}
                            {block_num(save, generation, i, "Parapet", b.parapet_ft, |b, v| b.parapet_ft = v)}
                            if b.roof != RoofForm::Flat {
                                EngineerInput {
                                    label: "Pitch", unit: ses_ui::SLOPE_UNIT.to_string(), value: Some(b.pitch),
                                    summary: "Rise over run. Enter 6:12, 3:4, 6 (rise in 12), or an angle like 26.57deg.",
                                    on_value: move |v: Option<f64>| if let Some(v) = v {
                                        edit_block(save, generation, i, |b| b.pitch = v);
                                    },
                                }
                            }
                            EngineerInput {
                                label: "Stories", value: Some(b.stories as f64),
                                on_value: move |v: Option<f64>| if let Some(v) = v {
                                    edit_block(save, generation, i, |b| b.stories = v.max(1.0).round() as u32);
                                },
                            }
                            label { class: "field",
                                span { "Roof surface (Building loads)" }
                                select {
                                    value: b.roof_surface.clone().unwrap_or_default(),
                                    onchange: move |e| {
                                        let v = e.value();
                                        edit_block(save, generation, i, |b| b.roof_surface = (!v.is_empty()).then_some(v));
                                    },
                                    option { value: "", "None" }
                                    for (id, name) in surfaces.iter() {
                                        option { key: "{id}", value: "{id}", "{name}" }
                                    }
                                    if let Some(sf) = b.roof_surface.as_ref().filter(|sf| !surfaces.iter().any(|(id, _)| id == *sf)) {
                                        option { value: "{sf}", "{sf} (not on Building loads)" }
                                    }
                                }
                            }
                        }
                        Commands {
                            Button {
                                onclick: move |_| {
                                    save.edit(|cr| {
                                        if i < cr.building.blocks.len() {
                                            cr.building.blocks.remove(i);
                                        }
                                        cr.building.blocks_edited();
                                    });
                                    bump_generation(generation);
                                    save.save_now();
                                },
                                "Remove"
                            }
                        }
                    }
                }
            } } }
        }
        Page { title: "Sheet",
            match sheet {
                None => rsx! { EmptyState { message: "Add blocks to see the building." } },
                Some(s) => rsx! {
                    if !s.problems.is_empty() {
                        Banner { tone: Tone::Bad, message: s.problems.join(" ") }
                    }
                    if !s.views.is_empty() {
                        Pod { collapsible: true, stack: true, title: "Drawings",
                            Wide {
                            div { class: "views",
                                for v in s.views.iter() {
                                    figure { key: "{v.id}",
                                        figcaption { "{v.title}" }
                                        SketchView {
                                            sketch: v.sketch.clone(),
                                            highlight: picked(),
                                            on_pick: move |path: String| picked.set(Some(path)),
                                        }
                                    }
                                }
                            }
                            }
                        }
                    }
                    for pod in s.pods.iter() {
                        Pod { collapsible: true, stack: true, key: "{pod.id}", title: pod.title.clone(),
                            SheetPodView { pod: pod.clone() }
                        }
                    }
                    Pod { collapsible: true, stack: true, title: "Assumptions",
                        ul { class: "muted assumptions",
                            for a in s.assumptions.iter() {
                                li { "{a}" }
                            }
                        }
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_dimension_names_its_block() {
        assert_eq!(picked_block("/building/blocks/3/length"), Some(3));
        assert_eq!(picked_block("/wall/fc"), None);
    }

    #[test]
    fn a_new_block_lands_east_of_the_last_and_lower() {
        let mut c = DesignCriteria::default();
        c.building.blocks.push(Block::new("b1", "Main"));
        let b = new_block(&c);
        assert_eq!(b.id, "b2");
        assert_eq!(b.x, 40.0);
        assert_eq!(ses_criteria::building_steps(&c.building).len(), 0);
        c.building.blocks.push(b);
        assert_eq!(ses_criteria::building_steps(&c.building).len(), 1);
    }

    #[test]
    fn an_attached_roof_turns_the_block_editor_off() {
        let mut c = DesignCriteria::default();
        c.building.blocks.push(Block::new("b1", "Main"));
        c.building.blocks_edited();
        assert!(c.building.block_editable());
        c.building.parts.parts.push(ses_criteria::Part {
            id: "p1".into(),
            name: "Porch".into(),
            kind: ses_criteria::PartKind::Roof {
                form: RoofForm::Mono,
                pitch: 3.0,
                ridge: ses_criteria::Axis::X,
                reversed: false,
                heel_ft: 0.0,
                overhang: Default::default(),
                surface: None,
            },
        });
        c.building.parts.links.push(ses_criteria::Link::Attached {
            part: "p1".into(),
            host: "b1/w1s".into(),
            below_eave_ft: 1.0,
            depth_ft: 8.0,
            from_ft: 0.0,
            width_ft: 0.0,
        });
        c.building.sync();
        assert_eq!(c.building.blocks.len(), 2);
        assert!(!c.building.block_editable());
    }
}
