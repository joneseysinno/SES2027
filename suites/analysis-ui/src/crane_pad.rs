//! Crane pad calculator workbench. Inputs come from the method's schema,
//! one pod each for the load, the pad and the ground, each with its picture.

use calc_crane_pad::{CranePad, CranePadInput, CranePadResult, ID, evaluate_crane_pad};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc_ui::CalcForm;
use ses_ui::{
    Banner, EmptyState, KeyValue, Page, Pod, Tone, Wide, bump_generation, use_page_generation,
    use_principal, use_sheet,
};
use suite_analysis::dto::*;

use super::history::HistoryRestore;
use super::page_save::use_page_save;
use super::ratios::crane_pad_ratios;
use super::report::{SheetDoc, work_steps};
use super::result_views::{
    ResultsPage, AnalysisCommands, AnalysisTitle, RatioChips, StepList, Verdict,
};

/// The crane pad inputs as typed: each blank until entered. Same field
/// names as [`CranePadInput`], so the saved input reads straight into it.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct CranePadDraft {
    #[serde(default)]
    outrigger_reaction_kips: Option<f64>,
    #[serde(default)]
    pad_length_ft: Option<f64>,
    #[serde(default)]
    pad_width_ft: Option<f64>,
    #[serde(default)]
    allowable_pressure_psf: Option<f64>,
    #[serde(default)]
    pad_self_weight_kips: Option<f64>,
    /// The engineer's own values.
    #[serde(default)]
    own: calc_crane_pad::OwnValues,
}

impl CranePadDraft {
    /// The calculator's input once every required value is there.
    fn complete(&self) -> Option<CranePadInput> {
        Some(CranePadInput {
            outrigger_reaction_kips: self.outrigger_reaction_kips?,
            pad_length_ft: self.pad_length_ft?,
            pad_width_ft: self.pad_width_ft?,
            allowable_pressure_psf: self.allowable_pressure_psf?,
            pad_self_weight_kips: self.pad_self_weight_kips.unwrap_or(0.0),
            own: self.own.clone(),
        })
    }
}

/// Two-page workbench for the crane pad check.
#[component]
pub fn CranePadWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Crane pad bearing check", seed.as_ref());
    let action = save.action();

    // The page's copy of the inputs: blank until typed (`None`).
    let mut inp = use_signal(CranePadDraft::default);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_for_load = seed.clone();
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
        if let Ok(draft) = serde_json::from_value::<CranePadDraft>(run.input.clone()) {
            inp.set(draft);
            bump_generation(generation);
        }
        seeded_from.set(Some(id));
    });

    {
        let save = save.clone();
        use_effect(move || {
            let _ = (save.title)();
            let _ = (save.picked)();
            let input = inp().complete();
            save.track(input.and_then(|i| serde_json::to_value(&i).ok()));
        });
    }
    save.use_follow(inp, generation, |d: &CranePadDraft| {
        d.complete().and_then(|i| serde_json::to_value(i).ok())
    });

    if let Some(HistoryRestore(mut restore)) = try_use_context::<HistoryRestore>() {
        let save = save.clone();
        use_effect(move || {
            let Some(entry) = restore() else {
                return;
            };
            if let Ok(draft) = serde_json::from_value::<CranePadDraft>(entry.input.clone()) {
                inp.set(draft);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let preview = use_sheet(generation, move || {
        inp()
            .complete()
            .map(|i| evaluate_crane_pad(&i).map_err(|e| e.to_string()))
            .and_then(|r| r.ok())
    });
    let live_result = preview();
    // Why a filled-in sheet has no result.
    let refused = if live_result.is_none() { inp().complete().and_then(|i| evaluate_crane_pad(&i).err()).map(|e| e.to_string()) } else { None };
    let ratio_chips = live_result
        .as_ref()
        .map(crane_pad_ratios)
        .unwrap_or_default();

    let schema = use_hook(|| CranePad.schema().unwrap_or_default());
    let draft_value = serde_json::to_value(inp()).unwrap_or_default();
    let work = live_result.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    let doc = SheetDoc::new(&CranePad, &(save.title)(), draft_value.clone())
        .governing(live_result.as_ref().map(calc_crane_pad::governing).unwrap_or_default(), live_result.as_ref().map(|r| r.passes))
        .work_from(&CranePad, live_result.as_ref())
        .own(|rep| {
            if let Some(result) = live_result.as_ref() {
                {
                                    rep.h2("Summary");
                                    rep.kv(&summary_rows(result));
                                };
            }
        })
        .warnings(live_result.as_ref().map(|r| r.assumptions.clone()).unwrap_or_default())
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
                            if let Some(input) = inp().complete() {
                                save.duplicate(serde_json::to_value(&input).unwrap_or_default());
                            }
                        }
                    },
                }
            },
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                if let Some(message) = refused {
                    Banner { tone: Tone::Bad, message }
                }
                {save.calc_status()}
                {action.error()}
            },
            on_commit,
            generation,
            CalcForm {
                method: Some(ses_calc_ui::MethodRef(&CranePad)),
                schema: schema.clone(),
                locked: save.locked(),
                uses: save.uses(),
                value: draft_value.clone(),
                governing: live_result.as_ref().map(calc_crane_pad::governing).unwrap_or_default(),
                views: CranePad.views(&draft_value),
                steps: work.clone(),
                on_edit: move |(path, val): (String, serde_json::Value)| {
                    let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                    CranePad.edit(&mut v, &path, val);
                    if let Ok(next) = serde_json::from_value::<CranePadDraft>(v) {
                        inp.set(next);
                    }
                },
            }
        }
        ResultsPage {
            doc: doc.clone(),
            sheet: (save.run_id)(),
            title: "Results",
            match &live_result {
                None => rsx! {
                    Pod { collapsible: true, stack: true, title: "Result",
                        EmptyState { message: "Enter the inputs to see the check." }
                    }
                },
                Some(result) => rsx! {
                    Pod { collapsible: true, stack: true, title: "Result",
                        Wide {
                            Verdict { passes: Some(result.passes) }
                            RatioChips { chips: ratio_chips.clone() }
                            KeyValue { rows: summary_rows(result) }
                        }
                    }
                    Pod { collapsible: true, stack: true, title: "How it is checked",
                        Wide { StepList { steps: work.clone() } }
                    }
                    Pod { collapsible: true, stack: true, title: "Assumptions",
                        Wide {
                            ul { class: "muted",
                                for a in result.assumptions.iter() {
                                    li { "{a}" }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

fn summary_rows(result: &CranePadResult) -> Vec<(String, String)> {
    vec![
        ("Contact area".into(), format!("{:.1} ft²", result.area_sf)),
        ("Total load".into(), format!("{:.1} kips", result.total_load_kips)),
        ("Applied pressure".into(), format!("{:.0} psf", result.applied_pressure_psf)),
        ("Allowable".into(), format!("{:.0} psf", allowable_psf(result))),
        ("Demand / capacity".into(), format!("{:.3}", result.demand_capacity_ratio)),
        ("Smallest square pad".into(), format!("{:.2} ft per side", result.min_square_pad_side_ft)),
    ]
}

fn allowable_psf(result: &CranePadResult) -> f64 {
    if result.demand_capacity_ratio > 0.0 {
        result.applied_pressure_psf / result.demand_capacity_ratio
    } else {
        0.0
    }
}
