//! Wood shear wall calculator workbench.

use calc_wood_lateral::shearwall::{
    ID, WoodShearwall, WoodShearwallInput, WoodShearwallResult, evaluate_wood_shearwall,
    schema as shearwall_schema, views,
};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc::loads::{CaseAmount, TypedLoad};
use ses_calc_ui::CalcForm;
use ses_ui::{
    Banner, Button, Commands, KeyValue, Page, Pod, Tone, Wide, bump_generation,
    use_page_generation, use_principal, use_sheet,
};
use suite_analysis::dto::*;

use super::history::HistoryRestore;
use super::load_entry::{LoadEntries, load_list};
use super::page_save::use_page_save;
use super::ratios::wood_shearwall_ratios;
use super::report::{SheetDoc, work_steps};
use super::result_views::{
    ResultsPage, AnalysisCommands, AnalysisTitle, RatioChips, ResultTable, StepList, Verdict,
};

const REVIEW_NOTICE: &str = "Design aid only. Confirm tabulated values and citations against the printed SDPWS / NDS before relying on these results.";

#[component]
pub fn WoodShearwallWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Wood shear wall", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(WoodShearwallInput::simple_example);
    // The input screen is derived from the method's description (schema +
    // pictures), the same one the API serves to other platforms.
    let schema = use_hook(shearwall_schema);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<WoodShearwallInput> = seed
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
            if let Ok(parsed) = serde_json::from_value::<WoodShearwallInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let preview = use_sheet(generation, move || {
        evaluate_wood_shearwall(&inp()).map_err(|e| e.to_string())
    });
    let i = inp();
    let live_result: Option<WoodShearwallResult> = preview().ok();
    let preview_error = preview().err();
    let ratio_chips = live_result
        .as_ref()
        .map(wood_shearwall_ratios)
        .unwrap_or_default();
    let gov = live_result.as_ref().map(calc_wood_lateral::shearwall::governing).unwrap_or_default();
    let work = live_result.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    let doc = SheetDoc::new(&WoodShearwall, &(save.title)(), serde_json::to_value(&i).unwrap_or_default())
        .governing(gov.clone(), live_result.as_ref().map(|r| r.passes))
        .work_from(&WoodShearwall, live_result.as_ref())
        .own(|rep| {
            if let Some(result) = live_result.as_ref() {
                report_body(rep, result);
            }
        })
        .warnings(live_result.as_ref().map(|r| r.assumptions.clone()).unwrap_or_default().into_iter().chain([REVIEW_NOTICE.to_string()]).collect())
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
            div { class: "wsw",
                CalcForm {
                    method: Some(ses_calc_ui::MethodRef(&WoodShearwall)),
                    schema: schema.clone(),
                    locked: save.locked(),
                    uses: save.uses(),
                    value: serde_json::to_value(&i).unwrap_or_default(),
                    governing: gov,
                    views: views(&i),
                    steps: work.clone(),
                    extras: vec![("loads".to_string(), rsx! {
                        LoadEntries {
                            loads: shown_story(&i),
                            list: load_list(&schema, "/loads"),
                            span_ft: i.length_ft,
                            show_width: true,
                            on_change: move |loads: Vec<TypedLoad>| { inp.write().loads = Some(loads); },
                        }
                    })],
                    on_edit: move |(path, val): (String, serde_json::Value)| {
                        let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                        WoodShearwall.edit(&mut v, &path, val);
                        if let Ok(next) = serde_json::from_value::<WoodShearwallInput>(v) {
                            inp.set(next);
                        }
                    },
                }
                if let Some(e) = preview_error.clone() {
                    Banner { tone: Tone::Bad, message: e }
                }
                Pod { collapsible: true, stack: true, title: "Examples",
                    Commands {
                        Button {
                            onclick: move |_| inp.set(WoodShearwallInput::simple_example()),
                            "Segmented example"
                        }
                        Button {
                            onclick: move |_| inp.set(WoodShearwallInput::perforated_example()),
                            "Perforated example"
                        }
                        Button {
                            onclick: move |_| inp.set(WoodShearwallInput::force_transfer_example()),
                            "Force-transfer example"
                        }
                    }
                }
            }
        }
        ResultsPage {
            doc: doc.clone(),
            sheet: (save.run_id)(),
            title: "Results",
            Pod { collapsible: true, stack: true, title: "Result",
                Wide {
                    if let Some(e) = preview_error.clone() {
                        Banner { tone: Tone::Bad, message: e }
                    }
                    if let Some(result) = live_result.clone() {
                        WoodShearwallResultView { result }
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

fn summary_rows(result: &WoodShearwallResult) -> Vec<(String, String)> {
    let mut rows = vec![
        ("Method".into(), result.method.label().into()),
        (
            "Demand/capacity".into(),
            format!("{:.2}", result.demand_capacity_ratio),
        ),
        ("vn,adj".into(), format!("{:.0} plf", result.vn_plf)),
        (
            "Wind unit shear".into(),
            format!(
                "{:.1} / {:.1} plf",
                result.v_wind_plf, result.v_allow_wind_plf
            ),
        ),
        (
            "Seismic unit shear".into(),
            format!(
                "{:.1} / {:.1} plf",
                result.v_seismic_plf, result.v_allow_seismic_plf
            ),
        ),
        (
            "Holdown tension".into(),
            format!("{:.0} lb", result.governing_tension_lb),
        ),
        (
            "Chord compression".into(),
            format!("{:.0} lb", result.governing_compression_lb),
        ),
        (
            "δ wind / seismic".into(),
            format!(
                "{:.4} / {:.4} in",
                result.deflection_wind_in, result.deflection_seismic_in
            ),
        ),
    ];
    if let Some(c) = result.co {
        rows.insert(2, ("Co".into(), format!("{c:.3}")));
    }
    rows
}

fn pier_rows(r: &WoodShearwallResult) -> Vec<Vec<String>> {
    r.piers
        .iter()
        .map(|p| {
            vec![
                format!("{}", p.index + 1),
                format!("{:.2}", p.width_ft),
                format!("{:.1}", p.unit_shear_wind_plf),
                format!("{:.1}", p.unit_shear_seismic_plf),
                format!("{:.0}", p.tension_lb),
                format!("{:.0}", p.compression_lb),
                format!("{:.2}", p.aspect),
            ]
        })
        .collect()
}

const PIER_HEAD: [&str; 7] = ["#", "Width, ft", "v wind, plf", "v seis, plf", "Tension, lb", "Compression, lb", "h/b"];

fn strap_rows(r: &WoodShearwallResult) -> Vec<Vec<String>> {
    r.straps
        .iter()
        .map(|s| {
            vec![
                format!("{}", s.opening_index + 1),
                s.zone.label().to_string(),
                format!("{:.0}", s.vertical_lb),
                format!("{:.0}", s.horizontal_lb),
            ]
        })
        .collect()
}

const STRAP_HEAD: [&str; 4] = ["Opening", "Zone", "Vertical, lb", "Horizontal, lb"];

fn strings(head: &[&str]) -> Vec<String> {
    head.iter().map(|s| s.to_string()).collect()
}

/// The sheet's own part of the printed report.
fn report_body(rep: &mut ses_report::Report, r: &WoodShearwallResult) {
    rep.h2("Summary");
    rep.kv(&summary_rows(r));
    if !r.piers.is_empty() {
        rep.h2("Piers");
        rep.table(&PIER_HEAD, &pier_rows(r), None);
    }
    if !r.straps.is_empty() {
        rep.h2("Force-transfer straps");
        rep.table(&STRAP_HEAD, &strap_rows(r), None);
    }
}

#[component]
pub fn WoodShearwallResultView(result: WoodShearwallResult) -> Element {
    rsx! {
        Verdict { passes: Some(result.passes), subject: format!("demand/capacity {:.2}", result.demand_capacity_ratio) }
        KeyValue { rows: summary_rows(&result) }
        if !result.piers.is_empty() {
            div { class: "rs-group", "Piers" }
            ResultTable { head: strings(&PIER_HEAD), rows: pier_rows(&result) }
        }
        if !result.straps.is_empty() {
            div { class: "rs-group", "Force-transfer straps" }
            ResultTable { head: strings(&STRAP_HEAD), rows: strap_rows(&result) }
        }
    }
}

fn shown_story(i: &WoodShearwallInput) -> Vec<TypedLoad> {
    if let Some(loads) = &i.loads {
        return loads.clone();
    }
    let mut t = TypedLoad::entered("Story");
    t.cases = vec![
        CaseAmount::new("wind", i.wind_lb, "lb"),
        CaseAmount::new("seismic", i.seismic_lb, "lb"),
        CaseAmount::new("dead", i.dead_plf, "plf"),
    ];
    vec![t]
}
