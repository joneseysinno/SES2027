//! Seismic (building): system, procedure and weight sources, then the
//! sheet of seismic weight by level (psf × area for every part, with
//! engineer-added components), ELF (12.8) and simplified (12.14) base
//! shear and level forces, with the forces drawn on an elevation.

use dioxus::prelude::*;
use ses_calc_ui::SketchView;
use ses_criteria::seismic_input_views::{input_pictures, paths};
use ses_criteria::{SurfaceKind, WeightComponent, WeightFrom, evaluate_seismic_building};
use ses_ui::{
    Banner, Button, Choice, Citation, Commands, EmptyState, EngineerInput, Inputs, Page, Pod, Tone, Wide,
    bump_generation, use_action, use_page_generation, use_project_scope, use_sheet,
};
use suite_analysis::dto::REVIEW_NOTICE;

use super::criteria_save::use_project_criteria;
use super::pictured::{At, Figures, Lit, Pictured};
use super::seismic_stories::StoryTable;
use super::design_criteria::{
    SHEET_CSS, SheetPodView, TypeBuilding, project_picker, status_commands, use_history_restore,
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
/* One picture alone, no wider than it needs: its boxes stay on the screen. */
.seis-one { max-width: 460px; }
.seis-level { max-width: 340px; }
.weight-notes { margin: 6px 0 0; padding-left: 18px; color: var(--muted, #666); font-size: 12px; }
"#;

fn fmt_num(v: f64) -> String {
    // An empty sum is -0.
    let v = v + 0.0;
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
    let lit: Lit = use_signal(|| None);
    let pics = use_sheet(generation, move || input_pictures(&save.criteria()))();
    let c = save.criteria();
    let frame = c.frame();
    let asce = frame.edition_id("ASCE 7");
    let system_label = {
        let id = c.seismic_system();
        ses_criteria::definitions::library()
            .criterion(ses_criteria::building_criteria::ids::SEISMIC_SYSTEM)
            .map_or_else(|| id.replace('_', " "), |d| d.label_of(&id))
    };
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
    let with_first = |first: &str, list: &[(String, String)]| -> Vec<Choice> {
        std::iter::once(Choice::new("", first))
            .chain(list.iter().map(|(id, name)| Choice::new(id.clone(), name.clone())))
            .collect()
    };
    let floor_choices = with_first("First floor surface", &floors);
    let wall_choices = with_first("First wall surface", &walls);
    let structure_choices: Vec<Choice> = structures
        .iter()
        .map(|s| Choice::new(s.clone(), s.replace('_', " ")))
        .collect();
    let level_choices: Vec<f64> = sheet
        .as_ref()
        .map(|s| s.levels.iter().map(|l| l.elevation_ft).collect())
        .unwrap_or_default();
    let on_commit = move |_| save.save_now();
    let from_stories = sb.weight_from == WeightFrom::Stories;
    let line_value = |key: &str| -> f64 {
        sheet
            .as_ref()
            .and_then(|s| ses_criteria::seismic_building::line(s, key))
            .and_then(|l| l.value)
            .unwrap_or(0.0)
    };
    let snow_psf = line_value("seismic_building/snow");
    let partition_psf = line_value("seismic_building/partitions");
    let story_rows = sheet.as_ref().map(|s| s.items.clone()).unwrap_or_default();
    let weight_choices = vec![
        Choice::new("stories", "Story table (components × areas)")
            .about("List each level and, under it, the Building loads components that weigh on it with the area of each. The sheet adds the 12.7.2 shares (roof snow, partitions, storage) and sums wx per level."),
        Choice::new("building", "Drawn building (automatic)")
            .about("Weights from the building on Building sizes: surface dead loads times plan areas, walls half a story up and down."),
    ];

    let doc = super::report::SheetDoc::criteria(ses_criteria::SEISMIC_BUILDING_ID, &save.criteria(), &ses_ui::use_principal().name);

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
            if !from_stories && save.criteria().building.blocks.is_empty() {
                TypeBuilding {
                    needs: "No building to weigh yet.",
                    instead: "Or list the weights yourself: set \"Seismic weight from\" to the story table.",
                }
            }
            Pod { collapsible: true, stack: true, title: "System and procedure",
                p { class: "muted", "SDS, SD1 and the SDC are on Site criteria; the system (R, Ω0, Cd), diaphragms and stories on Building criteria; the building on Building sizes; dead loads on Building loads." }
                Pictured { views: pics.system.clone(), lit,
                    Inputs {
                        p { class: "muted",
                            "Seismic force-resisting system: {system_label}. Choose it on Building criteria."
                        }
                        At { path: paths::PERIOD, lit, EngineerInput {
                            label: "Structure type for the period",
                            choice: Some(sb.period_structure.clone()),
                            choices: structure_choices.clone(),
                            summary: "Picks Ct and x for the approximate period Ta = Ct·hn^x.",
                            refs: vec![Citation::new("ASCE 7", "Table 12.8-2", "Values of approximate period parameters Ct and x")],
                            uses: save.uses_choice("/seismic_building/period_structure", &structure_choices),
                            on_choice: move |v: String| {
                                save.edit(|cr| cr.seismic_building.period_structure = v);
                                bump_generation(generation);
                            },
                        } }
                        At { path: paths::RHO, lit, EngineerInput {
                            label: "Redundancy factor ρ", value: sb.rho, optional: true, placeholder: "by SDC",
                            summary: "Blank: 1.0 in SDC B and C, 1.3 in D to F unless 12.3.4.2 lets it be 1.0.",
                            refs: vec![Citation::new("ASCE 7", "12.3.4", "Redundancy")],
                            uses: save.uses("/seismic_building/rho"),
                            on_value: move |v: Option<f64>| {
                                save.edit(|cr| cr.seismic_building.rho = v);
                                bump_generation(generation);
                            },
                        } }
                        At { path: paths::PROCEDURE, lit, EngineerInput {
                            label: "Design procedure",
                            choice: Some(if sb.use_simplified { "simplified" } else { "elf" }.to_string()),
                            choices: vec![
                                Choice::new("elf", "Equivalent lateral force (12.8)")
                                    .about("Base shear V = Cs·W from the period, distributed up the height by Cvx."),
                                Choice::new("simplified", "Simplified alternative (12.14) where allowed")
                                    .about("V = F·SDS·W/R for simple bearing-wall and frame buildings of three stories or fewer (12.14.1.1); the sheet falls back to ELF where it is not allowed."),
                            ],
                            uses: save.uses_choice("/seismic_building/use_simplified", &[]),
                            on_choice: move |v: String| {
                                let v = v == "simplified";
                                save.edit(|cr| cr.seismic_building.use_simplified = v);
                                bump_generation(generation);
                            },
                        } }
                    }
                }
            }
            if !pics.body.is_empty() {
                Pod { collapsible: true, stack: true, title: "Free body: seismic forces on the building",
                    div { class: "seis-one", Figures { views: pics.body.clone(), lit } }
                }
            }
            Pod { collapsible: true, stack: true, title: "Seismic weight",
                Pictured { views: pics.weight.clone(), lit,
                    Inputs {
                        At { path: paths::WEIGHT_FROM, lit, EngineerInput {
                            label: "Seismic weight from",
                            choice: Some(if from_stories { "stories" } else { "building" }.to_string()),
                            choices: weight_choices.clone(),
                            summary: "Where the effective seismic weight W and its split by level come from.",
                            refs: vec![Citation::new("ASCE 7", "12.7.2", "Effective seismic weight")],
                            uses: save.uses_choice("/seismic_building/weight_from", &weight_choices),
                            on_choice: move |v: String| {
                                save.edit(|cr| {
                                    cr.seismic_building.weight_from = if v == "stories" { WeightFrom::Stories } else { WeightFrom::Building };
                                });
                                bump_generation(generation);
                                save.save_now();
                            },
                        } }
                        At { path: paths::PARTITIONS, lit, EngineerInput {
                            label: "Partition load in floor design", unit: "psf", value: sb.partitions_psf, optional: true, placeholder: "none",
                            summary: "Blank where floors are not designed for a partition load (homes, where the live load covers partitions). Entered: floors in W carry the larger of it and 10 psf.",
                            refs: vec![Citation::new("ASCE 7", "12.7.2", "Effective seismic weight, item 2"), Citation::new("ASCE 7", "4.3.2", "Provision for partitions")],
                            uses: save.uses("/seismic_building/partitions_psf"),
                            on_value: move |v: Option<f64>| {
                                save.edit(|cr| cr.seismic_building.partitions_psf = v);
                                bump_generation(generation);
                            },
                        } }
                        if !from_stories {
                        At { path: paths::FLOOR, lit, EngineerInput {
                            label: "Floor dead load from",
                            choice: Some(sb.floor_surface.clone().unwrap_or_default()),
                            choices: floor_choices.clone(),
                            summary: "The Building loads surface whose dead load is the floor weight in W.",
                            on_choice: move |v: String| {
                                save.edit(|cr| cr.seismic_building.floor_surface = (!v.is_empty()).then_some(v));
                                bump_generation(generation);
                            },
                        } }
                        At { path: paths::WALL, lit, EngineerInput {
                            label: "Wall dead load from",
                            choice: Some(sb.wall_surface.clone().unwrap_or_default()),
                            choices: wall_choices.clone(),
                            summary: "The Building loads surface whose dead load is the wall weight in W (half a story above and below each level).",
                            on_choice: move |v: String| {
                                save.edit(|cr| cr.seismic_building.wall_surface = (!v.is_empty()).then_some(v));
                                bump_generation(generation);
                            },
                        } }
                        }
                    }
                }
                if from_stories {
                    StoryTable { save, generation, rows: story_rows.clone(), snow_psf, partition_psf, pictures: pics.levels.clone(), lit }
                }
            }
        }
        super::result_views::ResultsPage {
            doc,
            sheet: Some(save.project_id()).filter(|p| !p.is_empty()),
            title: "Sheet",
            match sheet {
                None => rsx! { EmptyState { message: "Enter the building to see seismic forces." } },
                Some(s) => rsx! {
                    if !s.notes.is_empty() {
                        Banner { tone: Tone::Warn, message: s.notes.join(" ") }
                    }
                    for v in s.views.iter() {
                        Pod { collapsible: true, stack: true, key: "{v.id}", title: v.title.clone(),
                            Wide {
                                SketchView { sketch: v.sketch.clone() }
                            }
                        }
                    }
                    if !from_stories {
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
                                            EngineerInput {
                                                compact: true,
                                                text: comp.name.clone(),
                                                live: false,
                                                on_text: move |v: String| {
                                                    save.edit(|cr| {
                                                        if let Some(c) = cr.seismic_building.components.get_mut(i) {
                                                            c.name = v;
                                                        }
                                                    });
                                                    bump_generation(generation);
                                                    save.save_now();
                                                },
                                            }
                                        }
                                        td {
                                            EngineerInput {
                                                compact: true,
                                                choice: Some(comp.elevation_ft.map(|e| format!("{e}")).unwrap_or_default()),
                                                choices: std::iter::once(Choice::new("", "—"))
                                                    .chain(level_choices.iter().map(|e| Choice::new(format!("{e}"), format!("{} ft", fmt_num(*e)))))
                                                    .collect::<Vec<_>>(),
                                                on_choice: move |v: String| {
                                                    let elev = v.parse::<f64>().ok();
                                                    save.edit(|cr| {
                                                        if let Some(c) = cr.seismic_building.components.get_mut(i) {
                                                            c.elevation_ft = elev;
                                                        }
                                                    });
                                                    bump_generation(generation);
                                                    save.save_now();
                                                },
                                            }
                                        }
                                        td { class: "num",
                                            EngineerInput {
                                                compact: true,
                                                optional: true,
                                                unit: "psf",
                                                value: comp.psf,
                                                on_value: move |v: Option<f64>| {
                                                    save.edit(|cr| {
                                                        if let Some(c) = cr.seismic_building.components.get_mut(i) {
                                                            c.psf = v;
                                                        }
                                                    });
                                                    bump_generation(generation);
                                                },
                                            }
                                        }
                                        td { class: "num",
                                            EngineerInput {
                                                compact: true,
                                                optional: true,
                                                unit: "ft²",
                                                value: comp.area_ft2,
                                                on_value: move |v: Option<f64>| {
                                                    save.edit(|cr| {
                                                        if let Some(c) = cr.seismic_building.components.get_mut(i) {
                                                            c.area_ft2 = v;
                                                        }
                                                    });
                                                    bump_generation(generation);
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
                    }
                    for pod in s.pods.iter().filter(|p| p.id != "weight" || from_stories) {
                        Pod { collapsible: true, stack: true, key: "{pod.id}", title: pod.title.clone(),
                            SheetPodView { pod: pod.clone() }
                        }
                    }
                },
            }
        }
    }
}
