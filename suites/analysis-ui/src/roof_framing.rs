//! Roof framing and uplift workbench. Inputs come from the method's schema.
//! The Rafter pod ends with the sizing table: a size at each spacing (ADR
//! 0131). A truss has none, because its maker sizes it.

use calc_members::roof_framing::{ID, RafterOption, RoofFramingCalc, RoofInput, RoofResult, check, governing, rafter_options, resolved, schema, suggested, views};
use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::Method;
use ses_calc::work::Work;
use ses_calc_ui::CalcForm;
use ses_ui::{Banner, KeyValue, Page, Pod, Tone, Wide, bump_generation, use_page_generation, use_principal, use_sheet};
use suite_analysis::dto::RunDto;

use super::history::HistoryRestore;
use super::options::{OptionsPod, Ran, SizePicker, SizeRow, trade, use_picked};
use super::page_save::use_page_save;
use super::ratios::chips;
use super::report::SheetDoc;
use super::result_views::{AnalysisCommands, AnalysisTitle, RatioChips, ResultsPage, StepList, Verdict};

const REVIEW_NOTICE: &str = "Tie, hanger and girder tiedown values are typed from Simpson Strong-Tie catalog C-C-2026 and no engineer has checked them against the printed page yet. Trusses are the manufacturer's design: compare their reactions with these.";

#[component]
pub fn RoofFramingWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Roof framing", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(RoofInput::default);
    let schema = use_hook(schema);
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
        if let Ok(input) = serde_json::from_value::<RoofInput>(run.input.clone()) {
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
            if let Ok(parsed) = serde_json::from_value::<RoofInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let asce7 = super::criteria_save::use_project_asce7();
    super::criteria_save::use_project_wood(inp, generation, RoofInput::with_stock);
    // The size the sheet follows is worked out here, so every view below
    // shows the size that was checked.
    let used = move || resolved(&RoofInput { asce7: asce7(), ..inp() });
    let preview = use_sheet(generation, move || check(&used()));
    let i = inp();
    let live: Option<RoofResult> = preview().ok();
    let preview_error = preview().err();
    let gov = live.as_ref().map(governing).unwrap_or_default();
    let ratio_chips = chips(gov.clone());
    let options = use_memo(move || rafter_options(&RoofInput { asce7: asce7(), ..inp() }));
    let work: Work = live.as_ref().map(|r| calc_members::roof_framing::work::work_of(&used(), r)).unwrap_or_default();
    let engineer = use_principal().name;
    let alts = super::alternates::use_alternates((save.run_id)());
    let picked = use_picked(&RoofFramingCalc, alts.as_ref(), move || serde_json::to_value(used()).unwrap_or_default(), run_roof);
    let doc = {
        let input = serde_json::to_value(&i).unwrap_or_default();
        let (own, options) = picked();
        SheetDoc::new(&RoofFramingCalc, &(save.title)(), input)
            .governing(gov.clone(), live.as_ref().map(|r| r.passes))
            .work_from(&RoofFramingCalc, live.as_ref())
            .warnings(live.as_ref().map(|r| r.notes.clone()).unwrap_or_default())
            .engineer(&engineer)
            .options(own, options)
    };

    let on_commit = {
        let save = save.clone();
        move |_| save.commit()
    };
    let after = if i.sizes_member() {
        let own = choice_of(&used());
        let best = suggested(&i, &options());
        let rows: Vec<SizeRow> = options().iter().map(|o| size_row(&i, o, best == Some(o.nominal) && (o.spacing_in - i.spacing_in).abs() < 1e-6)).collect();
        let sizing = rsx! {
            SizePicker {
                head: ["Lumber, board ft per ft² of roof"].map(String::from).to_vec(),
                rows,
                own,
                alts: alts.clone(),
                empty: "Nothing to show: check the span and the loads.",
                on_use: {
                    let alts = alts.clone();
                    move |choice: Value| {
                        let before = serde_json::to_value(used()).unwrap_or_default();
                        let Ok(next) = serde_json::from_value::<RoofInput>(RoofFramingCalc.with_choice(&before, &choice)) else { return };
                        trade(alts.as_ref(), RoofFramingCalc.choice(&before), choice);
                        inp.set(next);
                        bump_generation(generation);
                    }
                },
            }
        };
        vec![("member".to_string(), sizing)]
    } else {
        Vec::new()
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
                method: Some(ses_calc_ui::MethodRef(&RoofFramingCalc)),
                schema: schema.clone(),
                locked: save.locked(),
                uses: save.uses(),
                value: serde_json::to_value(&i).unwrap_or_default(),
                governing: gov,
                views: views(&used()),
                steps: work.steps.clone(),
                after,
                on_edit: move |(path, val): (String, Value)| {
                    let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                    RoofFramingCalc.edit(&mut v, &path, val);
                    if let Ok(next) = serde_json::from_value::<RoofInput>(v) {
                        inp.set(next);
                    }
                },
            }
            if let Some(e) = preview_error.clone() {
                Banner { tone: Tone::Bad, message: e }
            }
        }
        ResultsPage {
            doc: doc.clone(),
            sheet: (save.run_id)(),
            title: "Results",
            if let Some(e) = preview_error.clone() {
                Banner { tone: Tone::Bad, message: e }
            }
            if let Some(result) = live.clone() {
                Pod { collapsible: true, stack: true, title: "Result",
                    Wide {
                        Verdict { passes: Some(result.passes), missing: result.missing.clone(), subject: result.label.clone() }
                        RatioChips { chips: ratio_chips.clone() }
                        KeyValue { rows: work.key.clone() }
                        for (k, note) in result.notes.iter().enumerate() {
                            Banner { key: "{k}", tone: Tone::Info, message: note.clone() }
                        }
                    }
                }
                OptionsPod { doc: doc.clone() }
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.steps.clone() } }
                }
            }
        }
    }
}

/// The choice an input holds, as a kept size.
fn choice_of(i: &RoofInput) -> Value {
    RoofFramingCalc.choice(&serde_json::to_value(RoofInput { kept: true, ..i.clone() }).unwrap_or_default())
}

fn size_row(i: &RoofInput, o: &RafterOption, best: bool) -> SizeRow {
    SizeRow {
        group: format!("At {:.0} in", o.spacing_in),
        label: o.nominal.label().into(),
        cells: vec![format!("{:.2}", o.bf_per_sf)],
        ratio: o.ratio,
        governs: o.governs.clone(),
        passes: o.passes,
        suggested: best,
        choice: choice_of(&RoofInput { nominal: o.nominal, spacing_in: o.spacing_in, ..i.clone() }),
    }
}

/// The sheet's whole check for one ticked option.
fn run_roof(input: &Value) -> Result<Ran, String> {
    let i: RoofInput = serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
    let i = resolved(&i);
    let r = check(&i)?;
    let rows = calc_members::roof_framing::work::work_of(&i, &r).key;
    Ok(Ran { governing: governing(&r), passes: r.passes, rows, result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
}
