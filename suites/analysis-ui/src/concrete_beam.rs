//! Concrete beam and lintel workbench. Inputs come from the method's schema.
//! The chips are the method's governing ratios.

use calc_members::concrete_beam::{
    ConcreteBeamCalc, ConcreteBeamInput, ConcreteBeamResult, ID, check_beam, governing, schema,
    views,
};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc::loads::{CaseAmount, TypedLoad};
use ses_calc_ui::CalcForm;
use ses_ui::{
    Banner, KeyValue, Page, Pod, Tone, Wide, bump_generation, use_page_generation, use_principal,
    use_sheet,
};
use suite_analysis::dto::RunDto;

use super::history::HistoryRestore;
use super::load_entry::{LoadColumn, LoadEntries};
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::{RatioChip, chips};
use super::report::{SheetDoc, work_steps};
use super::result_views::{
    ResultsPage, AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, StepList, Verdict,
};

const REVIEW_NOTICE: &str = "Chapter 9 provisions on this sheet are flagged until they are checked against a printed ACI 318-19. The equations are our own; they are not the code text.";

#[component]
pub fn ConcreteBeamWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Concrete beam", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(ConcreteBeamInput::default);
    let schema = use_hook(schema);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<ConcreteBeamInput> = seed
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
            if let Ok(parsed) = serde_json::from_value::<ConcreteBeamInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let asce7 = super::criteria_save::use_project_asce7();
    let preview = use_sheet(generation, move || {
        check_beam(&ConcreteBeamInput { asce7: asce7(), ..inp() }).map_err(|e| e.to_string())
    });
    let i = inp();
    let live_result: Option<ConcreteBeamResult> = preview().ok();
    let preview_error = preview().err();
    let gov = live_result.as_ref().map(governing).unwrap_or_default();
    let ratio_chips = chips(gov.clone());
    let work = live_result.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    let doc = SheetDoc::new(&ConcreteBeamCalc, &(save.title)(), serde_json::to_value(&i).unwrap_or_default())
        .governing(gov.clone(), None)
        .steps(work.clone())
        .warnings(live_result.as_ref().map(|r| r.notes.clone()).unwrap_or_default())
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
            CalcForm {
                schema: schema.clone(),
                locked: save.locked(),
                uses: save.uses(),
                value: serde_json::to_value(&i).unwrap_or_default(),
                governing: gov,
                views: views(&i),
                steps: work.clone(),
                extras: vec![(
                    "loads".into(),
                    rsx! {
                        LoadEntries {
                            loads: shown_uniform(&i),
                            columns: beam_columns(),
                            span_ft: i.span_ft,
                            show_width: true,
                            on_change: move |loads: Vec<TypedLoad>| {
                                inp.write().uniform_loads = Some(loads);
                            },
                        }
                    },
                )],
                on_edit: move |(path, val): (String, serde_json::Value)| {
                    let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                    ConcreteBeamCalc.edit(&mut v, &path, val);
                    if let Ok(next) = serde_json::from_value::<ConcreteBeamInput>(v) {
                        inp.set(next);
                    }
                },
            }
            if let Some(e) = preview_error.clone() {
                Banner { tone: Tone::Bad, message: e }
            }
        }
        ResultsPage {
            method: doc.method.clone(),
            steps: doc.steps.clone(),
            title: "Results",
            commands: rsx! {
                PrintCommand {
                    on_print: {
                        let live = live_result.clone();
                        let doc = doc.clone();
                        move |_| {
                            if let Some(result) = live.clone() {
                                print_html(&doc.report(|rep| {
                                    rep.h2("Summary");
                                    rep.kv(&summary_rows(&result));
                                }));
                            }
                        }
                    },
                    audit: Some(doc.clone()),
                }
            },
            Pod { collapsible: true, stack: true, title: "Result",
                Wide {
                    if let Some(e) = preview_error.clone() {
                        Banner { tone: Tone::Bad, message: e }
                    }
                    if let Some(result) = live_result.clone() {
                        BeamResult { result, chips: ratio_chips.clone() }
                    }
                }
            }
            if !work.is_empty() {
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.clone() } }
                }
            }
        }
    }
}

#[component]
fn BeamResult(result: ConcreteBeamResult, chips: Vec<RatioChip>) -> Element {
    let passes = chips.iter().all(|c| c.ok);
    rsx! {
        Verdict { passes: Some(passes) }
        RatioChips { chips }
        KeyValue { rows: summary_rows(&result) }
        for note in result.notes.iter() {
            Banner { tone: Tone::Info, message: note.clone() }
        }
    }
}

fn summary_rows(r: &ConcreteBeamResult) -> Vec<(String, String)> {
    vec![
        ("Span".into(), format!("{:.2} in", r.span_in)),
        ("Clear span".into(), format!("{:.2} in", r.clear_in)),
        ("d".into(), format!("{:.2} in", r.d_in)),
        ("As".into(), format!("{:.2} in²", r.as_in2)),
        ("As,min".into(), format!("{:.3} in²", r.as_min_in2)),
        ("a".into(), format!("{:.2} in", r.a_in)),
        ("c".into(), format!("{:.2} in", r.c_in)),
        ("εt".into(), format!("{:.5}", r.et)),
        ("φ".into(), format!("{:.3}", r.phi_flexure)),
        ("φMn".into(), format!("{:.1} kip-ft", r.phi_mn_kip_ft)),
        ("Mu".into(), format!("{:.1} kip-ft", r.mu_kip_ft)),
        ("wu".into(), format!("{:.0} plf", r.wu_plf)),
        ("Vc".into(), format!("{:.2} kip", r.vc_kip)),
        ("Vs".into(), format!("{:.2} kip", r.vs_kip)),
        ("φVn".into(), format!("{:.2} kip", r.phi_vn_kip)),
        ("Vu".into(), format!("{:.2} kip", r.vu_kip)),
        ("Ie".into(), format!("{:.0} in⁴", r.ie_in4)),
        ("Deflection".into(), format!("{:.3} in", r.deflection_in)),
        ("L/240".into(), format!("{:.3} in", r.deflection_limit_in)),
        ("L/480".into(), format!("{:.3} in", r.span_in / 480.0)),
        (
            "Arching".into(),
            if r.arching { "Yes".into() } else { "No".into() },
        ),
        (
            "Deep beam".into(),
            if r.deep { "Yes".into() } else { "No".into() },
        ),
    ]
}

fn beam_columns() -> Vec<LoadColumn> {
    vec![
        LoadColumn { id: "dead", label: "D", unit: "plf" },
        LoadColumn { id: "live", label: "L", unit: "plf" },
        LoadColumn { id: "snow", label: "S", unit: "plf" },
        LoadColumn { id: "roof_live", label: "Lr", unit: "plf" },
    ]
}

fn shown_uniform(i: &ConcreteBeamInput) -> Vec<TypedLoad> {
    if let Some(loads) = &i.uniform_loads {
        return loads.clone();
    }
    let mut t = TypedLoad::entered("Superimposed");
    if i.dead_plf != 0.0 {
        t.cases.push(CaseAmount::new("dead", i.dead_plf, "plf"));
    }
    if i.live_plf != 0.0 {
        t.cases.push(CaseAmount::new("live", i.live_plf, "plf"));
    }
    if t.cases.is_empty() { Vec::new() } else { vec![t] }
}
