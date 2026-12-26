//! The building's sizes read from the 3D model (ADR 0218), at the top of
//! Building sizes: what the model says, what it does not say and a person
//! has to, what would change, and the button that takes it. The model never
//! changes a load on its own.

use dioxus::prelude::*;
use ses_criteria::parts::drawn::{Ask, DrawnShape, Said, differences, propose};
use ses_criteria::{RoofForm, geometry};
use ses_ui::{Banner, Button, Choice, Commands, EngineerInput, Inputs, Pod, Tone, bump_generation, use_get};

use super::criteria_save::ProjectCriteriaSave;

/// What a person should check in the sizes read from the model.
fn notes(notes: &[String]) -> Element {
    rsx! {
        if !notes.is_empty() {
            p { "Check these:" }
            ul { class: "notes",
                for (i, l) in notes.iter().enumerate() {
                    li { key: "{i}", "{l}" }
                }
            }
        }
    }
}

#[component]
pub fn ModelSizes(project: String, save: ProjectCriteriaSave, generation: Signal<u64>) -> Element {
    let store = try_use_context::<ses_ui::DocStore>();
    let shape = use_get::<DrawnShape>(move || {
        // Read again after an edit anywhere, such as in the 3D model.
        if let Some(s) = &store {
            let _ = s.changes();
        }
        suite_analysis::client::project_drawn_shape(&project)
    });
    let mut said = use_signal(Said::default);
    let read = shape.read();
    let shape = match read.as_ref() {
        Some(Ok(s)) => s,
        Some(Err(e)) => return rsx! { Banner { tone: Tone::Warn, message: format!("The 3D model could not be read: {e}") } },
        None => return rsx! {},
    };
    if !save.loaded() || shape.roofs.is_empty() && shape.walls.is_empty() {
        return rsx! {};
    }
    let c = save.criteria();
    let got = propose(shape, &said(), &c.building);
    let ready = got.asks.is_empty() && !got.building.blocks.is_empty();
    let changes = if ready { differences(&c.building, &got.building) } else { Vec::new() };
    let typed = !c.building.blocks.is_empty();
    if ready && changes.is_empty() {
        return rsx! {
            Banner { tone: Tone::Ok, message: "These sizes are the same as the 3D model.".to_string() }
            {notes(&got.notes)}
        };
    }
    let areas = shape.roofs.iter().any(|r| r.slope.is_none());
    // What it was worked out with: said now, else as the sizes have it.
    let first = got.building.blocks.iter().find(|b| shape.roofs.iter().any(|r| r.slope.is_none() && b.id.starts_with(&r.id)) || typed);
    let form = said().form.or(first.filter(|_| !got.asks.contains(&Ask::Roof)).map(|b| b.roof));
    let pitch = said().pitch.or(first.map(|b| b.pitch).filter(|p| *p > 0.0));
    let problems = if ready { geometry::problems(&got.building) } else { Vec::new() };
    let ground = got.ground;
    let building = got.building;
    let take = move |_| {
        let building = building.clone();
        save.edit(move |cr| cr.building = building);
        bump_generation(generation);
        save.save_now();
    };
    rsx! {
        Pod { title: if typed { "The 3D model has other sizes" } else { "Fill in from the 3D model" }, stack: true,
            p { class: "muted",
                "Wind, snow and seismic use the sizes on this page. They follow the 3D model only when you say so here."
            }
            Inputs {
                EngineerInput {
                    label: "Ground height in the model", unit: "ft", value: Some(ground),
                    summary: "Where the ground is, measured from the model's zero. Heights for wind and snow count from it. This is worked out from the lowest walls: check it.",
                    on_value: move |v: Option<f64>| said.write().ground = v,
                }
                if areas {
                    EngineerInput {
                        label: "Roof shape",
                        choice: Some(form.map(|f| f.id().to_string()).unwrap_or_default()),
                        choices: std::iter::once(Choice::new("", "Choose")).chain(RoofForm::ALL.iter().map(|r| Choice::new(r.id(), r.label()))).collect::<Vec<_>>(),
                        summary: "Some roofs in the model are drawn flat, as areas, so the model does not say their shape.",
                        on_choice: move |v: String| said.write().form = (!v.is_empty()).then(|| RoofForm::from_id(&v)),
                    }
                    if form.is_some_and(|f| f != RoofForm::Flat) {
                        EngineerInput {
                            label: "Roof pitch", unit: ses_ui::SLOPE_UNIT.to_string(), value: pitch,
                            summary: "Rise over run of the roofs drawn as areas. Enter 6:12 or 6.",
                            on_value: move |v: Option<f64>| said.write().pitch = v,
                        }
                    }
                }
            }
            for a in got.asks.iter() {
                Banner { tone: Tone::Warn, message: match a {
                    Ask::Roof => "Choose the roof shape: some roofs in the model are drawn without one.",
                    Ask::Pitch => "Type the roof pitch: some roofs in the model are drawn without one.",
                }.to_string() }
            }
            if !changes.is_empty() {
                p { if typed { "What would change:" } else { "What it would fill in:" } }
                ul { class: "notes",
                    for (i, l) in changes.iter().enumerate() {
                        li { key: "{i}", "{l}" }
                    }
                }
            }
            {notes(&got.notes)}
            if !problems.is_empty() {
                Banner { tone: Tone::Bad, message: problems.join(" ") }
            }
            if ready {
                Commands {
                    Button { onclick: take, "Use the model's sizes" }
                }
            }
        }
    }
}
