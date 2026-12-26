//! Building criteria (ADR 0047): the decisions an engineer makes once for
//! the whole project. Which decisions there are, and their options, is
//! data (`ses_criteria::definitions`); this screen draws a control for
//! each and shows what they imply. Geometry is not entered here: it is
//! typed on Building sizes, and this sheet only reads it back.

use dioxus::prelude::*;
use ses_calc_ui::SketchView;
use ses_criteria::building_criteria::ids;
use ses_criteria::building_input_views::{building_pictures, paths as p};
use ses_criteria::definitions::{Answer, CriterionDef, OptionDef, library};
use ses_criteria::{DesignCriteria, Frame, RiskCategory, evaluate_building_criteria, evaluate_geometry};
use ses_ui::{
    Banner, Button, Choice, Citation, Commands, EngineerInput, InfoTable, Inputs, Page, Pod, Tone, Wide, bump_generation,
    project_path, use_action, use_page_generation, use_project_scope, use_sheet,
};
use suite_analysis::dto::REVIEW_NOTICE;

use super::criteria_save::{ProjectCriteriaSave, use_project_criteria};
use super::pictured::{At, Figures, Lit, Pictured};
use super::design_criteria::{
    SHEET_CSS, SheetPodView, project_picker, risk_choices, use_history_restore,
};

const CSS: &str = r#"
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

/// A criterion's options as dropdown choices: grouped under their table
/// headings, each saying where it comes from.
fn choices_of(def: &CriterionDef, options: &[OptionDef], frame: &Frame) -> Vec<Choice> {
    grouped(options)
        .into_iter()
        .flat_map(|(heading, list)| {
            list.into_iter().map(move |o| {
                let from = o
                    .cite
                    .as_ref()
                    .map(|r| match r.cite(frame) {
                        Some(c) => format!("From {}.", c.label()),
                        None => format!("From {} {}.", r.family, r.loc),
                    })
                    .unwrap_or_default();
                let row = def.row_summary(&o.id, frame);
                let about = if row.is_empty() { from } else { format!("{row}. {from}") };
                Choice::new(o.id.clone(), o.label.clone())
                    .about(about)
                    .group(heading.clone().unwrap_or_default())
            })
        })
        .collect()
}

/// The criterion's code tables, for the info part, the pick marked.
fn tables_of(def: &CriterionDef, frame: &Frame, chosen: &str) -> Vec<InfoTable> {
    def.tables_in(frame, chosen)
        .into_iter()
        .map(|t| InfoTable {
            cite: t.cite,
            title: t.title,
            verify: t.verify,
            head: t.head,
            rows: t.rows,
            mark_rows: t.mark_rows,
            mark_col: t.mark_col,
            note: t.note,
        })
        .collect()
}

/// The criterion's own provision, for the info part.
fn refs_of(def: &CriterionDef, frame: &Frame) -> Vec<Citation> {
    def.cite
        .iter()
        .map(|r| match r.cite(frame) {
            Some(c) => Citation::new(c.edition.clone(), c.loc.clone(), def.name.clone()),
            None => Citation::new(r.family.clone(), r.loc.clone(), def.name.clone()),
        })
        .collect()
}

#[component]
fn PickField(save: ProjectCriteriaSave, generation: Signal<u64>, def: CriterionDef, options: Vec<OptionDef>) -> Element {
    let c = save.criteria();
    let frame = c.frame();
    let value = picked(&c, &def);
    let id = def.id.clone();
    let choices = choices_of(&def, &options, &frame);
    let tables = tables_of(&def, &frame, &value);
    let uses = save.uses_pick(&format!("/building_criteria/picks/{}", def.id), &def.id, &choices);
    rsx! {
        EngineerInput {
            label: def.name.clone(),
            choice: Some(value),
            choices,
            summary: def.help.clone(),
            refs: refs_of(&def, &frame),
            tables,
            uses,
            on_choice: move |v: String| set_pick(save, generation, id.clone(), v),
        }
    }
}

#[component]
fn NumberField(save: ProjectCriteriaSave, generation: Signal<u64>, def: CriterionDef) -> Element {
    let c = save.criteria();
    let frame = c.frame();
    let unit = match &def.answer {
        Answer::Number { unit } => unit.clone(),
        _ => String::new(),
    };
    let drawn = if def.id == ids::STORIES { c.stories_drawn() } else { None };
    let placeholder = drawn.map(|d| format!("{d} (from Building sizes)")).unwrap_or_default();
    let id = def.id.clone();
    let integer = def.answer == Answer::Count;
    rsx! {
        EngineerInput {
            label: def.name.clone(),
            unit,
            integer,
            optional: true,
            placeholder,
            summary: def.help.clone(),
            refs: refs_of(&def, &frame),
            uses: save.uses(&format!("/building_criteria/numbers/{}", def.id)),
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
    let strength = move |set: fn(&mut DesignCriteria, f64)| {
        move |v: Option<f64>| {
            if let Some(v) = v {
                save.edit(|cr| set(cr, v));
                bump_generation(generation);
            }
        }
    };
    let on_commit = move |_| save.save_now();
    let project = scope.map(|s| s()).unwrap_or_default();
    let parts = project_path(&project, &format!("engineering/{}", ses_criteria::GEOMETRY_ID));
    let risk = c.site.risk_category;

    let lit: Lit = use_signal(|| None);
    let office = super::office::use_office_defaults().and_then(|d| d.get()).map(|d| d.defaults);
    let pictures = |group: &str| building_pictures(&c, group);

    let doc = super::report::SheetDoc::criteria(ses_criteria::BUILDING_CRITERIA_ID, &save.criteria(), &ses_ui::use_principal().name);

    rsx! {
        style { {SHEET_CSS} }
        style { {CSS} }
        Page {
            title: "Building criteria",
            subtitle: Some(format!("Project-wide decisions in {asce}: stories, diaphragms, the seismic system, framing, materials")),
            status: save.status_bar(),
            commands: rsx! {
                Commands {
                    if office.as_ref().is_some_and(|o| !o.are_in(&c)) {
                        Button {
                            icon: "import",
                            onclick: move |_| {
                                if let Some(o) = &office {
                                    save.edit(|cr| o.put(cr));
                                    bump_generation(generation);
                                }
                            },
                            "Take the office's values"
                        }
                    }
                    Button { icon: "book", onclick: move |_| { navigator().push(super::office::PATH); }, "Office defaults" }
                    Button { icon: "drafting", onclick: move |_| { navigator().push(parts.clone()); }, "Building sizes" }
                }
            },
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            for (group, title) in lib.groups.iter().cloned() {
                Pod { key: "{group}", collapsible: true, stack: true, title: title.clone(),
                    Pictured { views: pictures(&group), lit,
                        Inputs {
                            if group == "building" {
                                At { path: p::RISK, lit,
                                    EngineerInput {
                                        label: "Risk Category",
                                        choice: Some(risk.id().to_string()),
                                        choices: risk_choices(),
                                        summary: "The same value as on Site criteria: changing it here changes it there.",
                                        refs: vec![Citation::new("IBC", "Table 1604.5", "Risk category of buildings")],
                                        uses: save.uses_choice("/site/risk_category", &risk_choices()),
                                        on_choice: move |v: String| {
                                            save.edit(|cr| cr.site.risk_category = RiskCategory::from_id(&v));
                                            bump_generation(generation);
                                        },
                                    }
                                }
                            }
                            for def in lib.in_group(&group).cloned() {
                                match def.answer {
                                    Answer::Pick => {
                                        let options = def.options_in(&frame);
                                        rsx! { At { key: "{def.id}", path: p::pick(&def.id), lit, PickField { save, generation, def: def.clone(), options } } }
                                    }
                                    _ => rsx! { At { key: "{def.id}", path: p::number(&def.id), lit, NumberField { save, generation, def: def.clone() } } },
                                }
                            }
                        }
                    }
                }
            }
            Pod { collapsible: true, stack: true, title: "Materials (shared with every calculator)",
                Pictured { views: pictures("materials"), lit,
                    Inputs {
                        for b in super::office::wood_boxes() {
                            At { key: "{b.field}", path: p::wood(b.field), lit,
                                EngineerInput {
                                    label: b.label,
                                    choice: Some((b.now)(&c.materials.wood)),
                                    choices: b.options.clone(),
                                    summary: "{b.summary} Changing it checks every sheet that follows the project's wood again.",
                                    refs: vec![b.cite.clone()],
                                    uses: save.uses_choice(&p::wood(b.field), &b.options),
                                    on_choice: move |v: String| {
                                        save.edit(|cr| (b.put)(&mut cr.materials.wood, &v));
                                        bump_generation(generation);
                                    },
                                }
                            }
                        }
                        At { path: p::FC, lit, EngineerInput { label: "Concrete f′c", uses: save.uses("/materials/concrete_fc_psi"), unit: "psi", value: Some(c.materials.concrete_fc_psi),
                                summary: "The project's own, from the office's default until it is changed here.",
                                on_value: strength(|cr, v| cr.materials.concrete_fc_psi = v) } }
                        At { path: p::FY, lit, EngineerInput { label: "Reinforcement fy", uses: save.uses("/materials/rebar_fy_psi"), unit: "psi", value: Some(c.materials.rebar_fy_psi),
                                on_value: strength(|cr, v| cr.materials.rebar_fy_psi = v) } }
                    }
                }
            }
            Pod { collapsible: true, stack: true, title: "What a new sheet starts with",
                p { class: "muted", "From the office's defaults until it is changed here. Written once, when a sheet is made: changing it never moves a sheet that exists." }
                if let Some(why) = c.sheet_starts.problem() {
                    Banner { tone: Tone::Bad, message: format!("{why} Until then a new sheet starts with what SES ships with.") }
                }
                super::office::StartBoxes {
                    starts: c.sheet_starts.clone(),
                    on_change: move |s: ses_wood::SheetStarts| {
                        save.edit(|cr| cr.sheet_starts = s);
                        bump_generation(generation);
                    },
                    on_typed: move |s: ses_wood::SheetStarts| save.edit(|cr| cr.sheet_starts = s),
                    on_done: move |_| save.save_now(),
                }
            }
            Pod { collapsible: true, stack: true, title: "Geometry",
                p { class: "muted",
                    "These sheets read the building's heights, stories and roofs from Building sizes."
                }
                Figures { views: pictures("geometry"), lit }
            }
        }
        super::result_views::ResultsPage {
            doc,
            sheet: Some(save.project_id()).filter(|p| !p.is_empty()),
            title: "Sheet",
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
                Pod { collapsible: true, stack: true, title: "Drawings (from Building sizes)",
                    Wide {
                        div { class: "views",
                            for v in views.iter() {
                                figure { key: "{v.id}",
                                    figcaption { "{v.title}" }
                                    SketchView { sketch: v.sketch.clone() }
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

    #[test]
    fn construction_type_info_prints_table_601_with_the_pick_marked() {
        let frame = DesignCriteria::default().frame();
        let def = library().criterion("construction_type").unwrap();
        assert!(def.name.starts_with("Fire-resistance"), "{}", def.name);
        let tables = tables_of(def, &frame, "V-B");
        assert_eq!(tables.len(), 2, "Table 601 and the exterior-wall table of the adopted edition");
        let t601 = &tables[0];
        assert!(t601.cite.ends_with("Table 601"), "{}", t601.cite);
        assert_eq!(t601.head.last().map(String::as_str), Some("V-B (unprotected, no rating)"));
        assert_eq!(t601.mark_col, Some(t601.head.len() - 1));
        assert_eq!(t601.rows[0][0], "Primary structural frame (h)");
        let ht = t601.head.iter().position(|h| h.starts_with("IV-HT")).unwrap();
        assert_eq!(t601.rows[0][ht], "HT");
        let ia = t601.head.iter().position(|h| h.starts_with("I-A")).unwrap();
        assert_eq!(t601.rows.last().unwrap()[ia], "1-1/2", "roof, I-A");
        let about = choices_of(def, &def.options_in(&frame), &frame);
        let vb = about.iter().find(|c| c.id == "V-B").unwrap();
        assert!(vb.about.starts_with("Primary structural frame (h) 0;"), "{}", vb.about);
        assert!(!tables[1].mark_rows.is_empty(), "V-B rows of the exterior-wall table are marked");
    }
}
