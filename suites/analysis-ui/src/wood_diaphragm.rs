//! Wood diaphragm calculator workbench.

use calc_wood_lateral::diaphragm::{
    ID, WoodDiaphragm, WoodDiaphragmInput, WoodDiaphragmResult, evaluate_wood_diaphragm,
    schema as diaphragm_schema, views,
};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc_ui::CalcForm;
use ses_report::pct;
use ses_ui::{
    Banner, Button, Commands, KeyValue, Page, Pod, Tone, Wide, bump_generation,
    use_page_generation, use_principal, use_sheet,
};
use suite_analysis::dto::*;

use super::history::HistoryRestore;
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::wood_diaphragm_ratios;
use super::report::{SheetDoc, work_steps};
use super::result_views::{
    AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultTable, StepList, Verdict,
};



#[component]
pub fn WoodDiaphragmWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Wood diaphragm", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(WoodDiaphragmInput::simple_example);
    // The input screen is derived from the method's description (schema +
    // pictures), the same one the API serves to other platforms.
    let schema = use_hook(diaphragm_schema);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<WoodDiaphragmInput> = seed
        .as_ref()
        .and_then(|r| serde_json::from_value(r.input.clone()).ok());

    let seed_for_load = seed.clone();
    let seed_input_for_load = seed_input.clone();
    use_effect(move || {
        let Some(run) = seed_for_load.clone() else {
            if seeded_from().is_some() {
                seeded_from.set(None);
            }
            return;
        };
        let id = run.id.to_string();
        if seeded_from() == Some(id.clone()) {
            return;
        }
        if let Some(input) = seed_input_for_load.clone() {
            inp.set(input);
            bump_generation(generation);
        }
        seeded_from.set(Some(id));
    });

    {
        let save = save.clone();
        use_effect(move || {
            let _ = (save.title)();
            let _ = (save.picked)();
            let snapshot = inp();
            save.track(serde_json::to_value(&snapshot).ok());
        });
    }
    save.use_follow(inp, generation, |i| serde_json::to_value(i).ok());

    if let Some(HistoryRestore(mut restore)) = try_use_context::<HistoryRestore>() {
        let save = save.clone();
        use_effect(move || {
            let Some(entry) = restore() else {
                return;
            };
            if let Ok(parsed) = serde_json::from_value::<WoodDiaphragmInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let preview = use_sheet(generation, move || {
        evaluate_wood_diaphragm(&inp()).map_err(|e| e.to_string())
    });
    let i = inp();
    let live_result: Option<WoodDiaphragmResult> = preview().ok();
    let preview_error = preview().err();
    let ratio_chips = live_result
        .as_ref()
        .map(wood_diaphragm_ratios)
        .unwrap_or_default();
    let gov = live_result.as_ref().map(calc_wood_lateral::diaphragm::governing).unwrap_or_default();
    let work = live_result.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    let doc = SheetDoc::new(&WoodDiaphragm, &(save.title)(), serde_json::to_value(&i).unwrap_or_default())
        .governing(gov.clone(), live_result.as_ref().map(|r| r.passes))
        .steps(work.clone())
        .warnings(live_result.as_ref().map(|r| r.assumptions.clone()).unwrap_or_default())
        .linked(save.locked())
        .engineer(&engineer);

    let on_commit = {
        let save = save.clone();
        move |_| save.commit()
    };

    rsx! {
        Page {
            leading: rsx! { AnalysisTitle { save: save.clone() } },
            center: rsx! { RatioChips { chips: ratio_chips.clone() } },
            commands: rsx! {
                AnalysisCommands {
                    save: save.clone(),
                    show_project_picker: save.needs_project(),
                    on_duplicate: {
                        let save = save.clone();
                        move |_| {
                            save.duplicate(serde_json::to_value(&inp()).unwrap_or_default());
                        }
                    },
                }
            },
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {save.calc_status()}
                {action.error()}
            },
            on_commit,
            generation,
            div { class: "wd",
                CalcForm {
                    schema: schema.clone(),
                    locked: save.locked(),
                    uses: save.uses(),
                    value: serde_json::to_value(&i).unwrap_or_default(),
                    governing: gov,
                    views: views(&i),
                    steps: work.clone(),
                    on_edit: move |(path, val): (String, serde_json::Value)| {
                        let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                        WoodDiaphragm.edit(&mut v, &path, val);
                        if let Ok(next) = serde_json::from_value::<WoodDiaphragmInput>(v) {
                            inp.set(next);
                        }
                    },
                }
                if let Some(e) = preview_error.clone() {
                    Banner { tone: Tone::Bad, message: e }
                }
                Pod { collapsible: true, stack: true, title: "Examples",
                    Commands {
                        Button { onclick: move |_| inp.set(WoodDiaphragmInput::simple_example()), "Simple roof" }
                        Button { onclick: move |_| inp.set(WoodDiaphragmInput::three_lines_earth_example()), "Three lines, partial basement" }
                        Button { onclick: move |_| inp.set(WoodDiaphragmInput::open_front_example()), "Open front" }
                    }
                }
            }
        }
        Page {
            title: "Results",
            commands: rsx! {
                PrintCommand {
                    on_print: {
                        let live = live_result.clone();
                        let doc = doc.clone();
                        move |_| {
                            if let Some(result) = live.clone() {
                                print_html(&doc.report(|rep| report_body(rep, &result)));
                            }
                        }
                    },
                    on_audit: {
                        let doc = doc.clone();
                        move |roles: Vec<String>| print_html(&doc.audit(&roles))
                    },
                }
            },
            Pod { collapsible: true, stack: true, title: "Result",
                Wide {
                    if let Some(e) = preview_error.clone() {
                        Banner { tone: Tone::Bad, message: e }
                    }
                    if let Some(result) = live_result.clone() {
                        WoodDiaphragmResultView { result }
                    }
                }
            }
            if !work.is_empty() {
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.clone() } }
                }
            }
            if let Some(result) = live_result.clone() {
                Pod { collapsible: true, stack: true, title: "Assumptions",
                    ul { class: "muted assumptions",
                        for a in result.assumptions.iter() {
                            li { "{a}" }
                        }
                    }
                }
            }
        }
    }
}

fn summary_rows(result: &WoodDiaphragmResult) -> Vec<(String, String)> {
    vec![
        ("Demand/capacity".into(), format!("{:.2}", result.demand_capacity_ratio)),
        ("Governing combo".into(), result.governing_combination.clone()),
        ("vn,adj".into(), format!("{:.0} plf", result.vn_plf)),
        ("Ga".into(), format!("{:.1} kip/in", result.ga_kip_in)),
        ("Wind unit shear".into(), format!("{:.1} / {:.1} plf", result.v_wind_plf, result.v_allow_wind_plf)),
        ("Seismic unit shear".into(), format!("{:.1} / {:.1} plf", result.v_seismic_plf, result.v_allow_seismic_plf)),
        ("Earth unit shear".into(), format!("{:.1} / {:.1} plf", result.v_earth_plf, result.v_allow_earth_plf)),
        ("Chord force".into(), format!("{:.0} lb", result.chord_force_lb)),
        ("Distribution".into(), result.distribution.label().to_string()),
        ("Δ simple".into(), format!("{:.4} in", result.deflection_simple_in)),
        ("Δ cantilever".into(), format!("{:.4} in", result.deflection_cantilever_in)),
    ]
}

fn line_rows(result: &WoodDiaphragmResult) -> (Vec<String>, Vec<Vec<String>>) {
    let head = ["Line", "x, ft", "Rigidity", "Walls, ft", "Reaction, lb", "From", "Collector, lb", "Wall v, plf"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let rows = result
        .lines
        .iter()
        .map(|l| {
            vec![
                l.label.clone(),
                format!("{:.1}", l.x_ft),
                format!("{:.1}", l.rigidity),
                if l.wall_length_ft > 0.0 { format!("{:.1}", l.wall_length_ft) } else { "—".into() },
                format!("{:.0}", l.reaction_lb),
                l.governing.clone(),
                format!("{:.0}", l.collector_lb),
                l.wall_shear_plf.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into()),
            ]
        })
        .collect();
    (head, rows)
}

fn combo_rows(result: &WoodDiaphragmResult) -> (Vec<String>, Vec<Vec<String>>, Option<usize>) {
    let mut head = vec!["Combination".to_string(), "Basis".to_string()];
    head.extend(result.lines.iter().map(|l| format!("R {}, lb", l.label)));
    head.extend(["v max, plf", "Chord, lb", "Sheathing D/C"].iter().map(|s| s.to_string()));
    let rows = result
        .combos
        .iter()
        .map(|c| {
            let mut row = vec![c.name.clone(), c.basis.to_string()];
            row.extend(c.reactions_lb.iter().map(|r| format!("{r:.0}")));
            row.push(format!("{:.1}", c.v_max_plf));
            row.push(format!("{:.0}", c.chord_lb));
            row.push(pct(c.ratio));
            row
        })
        .collect();
    let strong = result.combos.iter().position(|c| c.name == result.governing_combination);
    (head, rows, strong)
}

/// The sheet's own part of the printed report.
fn report_body(rep: &mut ses_report::Report, r: &WoodDiaphragmResult) {
    rep.banner("warn", REVIEW_NOTICE);
    rep.h2("Summary");
    rep.kv(&summary_rows(r));
    rep.h2("Wall lines");
    let (head, rows) = line_rows(r);
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    rep.table(&head, &rows, None);
    rep.h2("Combinations");
    let (head, rows, strong) = combo_rows(r);
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    rep.table(&head, &rows, strong);
}

#[component]
pub fn WoodDiaphragmResultView(result: WoodDiaphragmResult) -> Element {
    let (lhead, lrows) = line_rows(&result);
    let (chead, crows, strong) = combo_rows(&result);
    rsx! {
        Verdict { passes: Some(result.passes), subject: format!("demand/capacity {:.2}", result.demand_capacity_ratio) }
        KeyValue { rows: summary_rows(&result) }
        div { class: "rs-group", "Wall lines" }
        p { class: "muted", "The largest ASD force each line takes, over every combination (and both bases for the envelope). Wall unit shear is what the shear walls on the line must carry." }
        ResultTable { head: lhead, rows: lrows }
        div { class: "rs-group", "Combinations" }
        ResultTable { head: chead, rows: crows, strong }
    }
}
