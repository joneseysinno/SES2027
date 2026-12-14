//! Building criteria (ADR 0047): the decisions an engineer makes once for
//! the whole project. Which decisions there are, and their options, is
//! data (`ses_criteria::definitions`); this screen draws a control for
//! each and shows what they imply. Geometry is not entered here: it is
//! drawn in Drafting, and this sheet only reads it back.

use dioxus::prelude::*;
use ses_calc_ui::SketchView;
use ses_criteria::building_criteria::ids;
use ses_criteria::definitions::{Answer, CriterionDef, OptionDef, library};
use ses_criteria::{DesignCriteria, RiskCategory, evaluate_building_criteria, evaluate_geometry};
use ses_ui::{
    Banner, Button, Commands, EngineerInput, Inputs, Page, Pod, Tone, Wide, bump_generation,
    project_path, use_action, use_page_generation, use_project_scope, use_sheet,
};
use suite_analysis::dto::REVIEW_NOTICE;

use super::criteria_save::{ProjectCriteriaSave, use_project_criteria};
use super::design_criteria::{
    SHEET_CSS, SheetPodView, project_picker, status_commands, use_history_restore,
};

const CSS: &str = r#"
.bc-help { font-size: 12px; color: var(--muted, #666); margin: -4px 0 8px; }
.views { display: flex; flex-direction: column; gap: 12px; }
.views figure { margin: 0; }
.views figcaption { font-size: 12px; color: var(--muted, #666); margin-bottom: 4px; }
"#;

/// The option picked for `def`, as the select shows it.
fn picked(c: &DesignCriteria, def: &CriterionDef) -> String {
    if def.id == ids::SEISMIC_SYSTEM {
        return c.seismic_system();
    }
    c.building_criteria
        .pick(library(), &def.id)
        .unwrap_or_default()
        .to_string()
}

fn set_pick(save: ProjectCriteriaSave, generation: Signal<u64>, criterion: String, option: String) {
    save.edit(|cr| {
        // The seismic sheet still keeps its own copy for older readers.
        if criterion == ids::SEISMIC_SYSTEM {
            cr.seismic_building.system = option.clone();
        }
        cr.building_criteria.picks.insert(criterion, option);
    });
    bump_generation(generation);
}

/// Options grouped under their headings, in order.
fn grouped(options: &[OptionDef]) -> Vec<(Option<String>, Vec<OptionDef>)> {
    let mut out: Vec<(Option<String>, Vec<OptionDef>)> = Vec::new();
    for o in options {
        match out.last_mut() {
            Some((h, list)) if *h == o.heading => list.push(o.clone()),
            _ => out.push((o.heading.clone(), vec![o.clone()])),
        }
    }
    out
}

#[component]
fn PickField(save: ProjectCriteriaSave, generation: Signal<u64>, def: CriterionDef, options: Vec<OptionDef>) -> Element {
    let c = save.criteria();
    let value = picked(&c, &def);
    let id = def.id.clone();
    rsx! {
        label { class: "field",
            span { "{def.name}" }
            select {
                value: "{value}",
                onchange: move |e| set_pick(save, generation, id.clone(), e.value()),
                for (k, (heading, list)) in grouped(&options).into_iter().enumerate() {
                    match heading {
                        Some(h) => rsx! {
                            optgroup { key: "{k}", label: "{h}",
                                for o in list {
                                    option { key: "{o.id}", value: "{o.id}", selected: o.id == value, "{o.label}" }
                                }
                            }
                        },
                        None => rsx! {
                            for o in list {
                                option { key: "{o.id}", value: "{o.id}", selected: o.id == value, "{o.label}" }
                            }
                        },
                    }
                }
            }
        }
        if !def.help.is_empty() {
            p { class: "bc-help", "{def.help}" }
        }
    }
}

#[component]
fn NumberField(save: ProjectCriteriaSave, generation: Signal<u64>, def: CriterionDef) -> Element {
    let c = save.criteria();
    let unit = match &def.answer {
        Answer::Number { unit } => unit.clone(),
        _ => String::new(),
    };
    let drawn = if def.id == ids::STORIES { c.stories_drawn() } else { None };
    let placeholder = drawn.map(|d| format!("{d} (from Drafting)")).unwrap_or_default();
    let id = def.id.clone();
    let integer = def.answer == Answer::Count;
    rsx! {
        EngineerInput {
            label: def.name.clone(),
            unit,
            integer,
            optional: true,
            placeholder,
            value: c.building_criteria.number(&def.id),
            on_value: move |v: Option<f64>| {
                let id = id.clone();
                save.edit(|cr| match v {
                    Some(v) => {
                        let v = if integer { v.round().max(1.0) } else { v };
                        cr.building_criteria.numbers.insert(id, v);
                    }
                    None => {
                        cr.building_criteria.numbers.remove(&id);
                    }
                });
                bump_generation(generation);
            },
        }
        if !def.help.is_empty() {
            p { class: "bc-help", "{def.help}" }
        }
    }
}

#[component]
pub fn BuildingCriteriaWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    use_history_restore(save, generation);
    let preview = use_sheet(generation, move || evaluate_building_criteria(&save.criteria()));
    let drawings = use_sheet(generation, move || evaluate_geometry(&save.criteria()));
    let sheet = preview().ok();
    let views = drawings().ok().map(|g| g.views).unwrap_or_default();
    let c = save.criteria();
    let frame = c.frame();
    let lib = library();
    let asce = frame.edition_id("ASCE 7");
    let on_commit = move |_| save.save_now();
    let project = scope.map(|s| s()).unwrap_or_default();
    let drafting = project_path(&project, "drafting");
    let parts = project_path(&project, "drafting/parts");
    let risk = c.site.risk_category;

    rsx! {
        style { {SHEET_CSS} }
        style { {CSS} }
        Page {
            title: "Building criteria",
            subtitle: Some(format!("Project-wide decisions in {asce}: stories, diaphragms, the seismic system, framing")),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            for (group, title) in lib.groups.iter().cloned() {
                Pod { key: "{group}", collapsible: true, stack: true, title: title.clone(),
                    Inputs {
                        if group == "building" {
                            label { class: "field",
                                span { "Risk Category" }
                                select {
                                    value: "{risk.id()}",
                                    onchange: move |e| {
                                        let v = e.value();
                                        save.edit(|cr| cr.site.risk_category = RiskCategory::from_id(&v));
                                        bump_generation(generation);
                                    },
                                    for r in [RiskCategory::I, RiskCategory::II, RiskCategory::III, RiskCategory::IV] {
                                        option { key: "{r.id()}", value: "{r.id()}", selected: r == risk, "{r.id()}" }
                                    }
                                }
                            }
                            p { class: "bc-help", "IBC Table 1604.5. The same value as on Site criteria." }
                        }
                        for def in lib.in_group(&group).cloned() {
                            match def.answer {
                                Answer::Pick => {
                                    let options = def.options_in(&frame);
                                    rsx! { PickField { key: "{def.id}", save, generation, def: def.clone(), options } }
                                }
                                _ => rsx! { NumberField { key: "{def.id}", save, generation, def: def.clone() } },
                            }
                        }
                    }
                }
            }
            Pod { collapsible: true, stack: true, title: "Geometry",
                p { class: "muted",
                    "The building is drawn in Drafting. These sheets read its heights, stories and roofs from there; nothing about its shape is entered here."
                }
                Commands {
                    Button { onclick: move |_| { navigator().push(drafting.clone()); }, "Open the building in Drafting" }
                    Button { onclick: move |_| { navigator().push(parts.clone()); }, "Edit building parts" }
                }
            }
        }
        Page { title: "Sheet",
            if let Some(s) = sheet {
                if !s.problems.is_empty() {
                    Banner { tone: Tone::Bad, message: s.problems.join(" ") }
                }
                for pod in s.pods.iter() {
                    Pod { collapsible: true, stack: true, key: "{pod.id}", title: pod.title.clone(),
                        SheetPodView { pod: pod.clone() }
                    }
                }
            }
            if !views.is_empty() {
                Pod { collapsible: true, stack: true, title: "Drawings (from Drafting)",
                    Wide {
                        div { class: "views",
                            for v in views.iter() {
                                figure { key: "{v.id}",
                                    figcaption { "{v.title}" }
                                    SketchView { sketch: v.sketch.clone(), on_pick: move |_| {} }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_rows_group_under_their_headings_in_order() {
        let frame = DesignCriteria::default().frame();
        let sys = library().criterion(ids::SEISMIC_SYSTEM).unwrap();
        let groups = grouped(&sys.options_in(&frame));
        let heads: Vec<_> = groups.iter().map(|(h, _)| h.clone().unwrap_or_default()).collect();
        assert_eq!(heads.first().map(String::as_str), Some("A. Bearing wall systems"));
        assert_eq!(heads.len(), 8, "{heads:?}");
    }
}
