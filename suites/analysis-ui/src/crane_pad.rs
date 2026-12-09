//! Crane pad calculator workbench: inputs on the left page, result on the right.

use calc_crane_pad::{CranePadInput, CranePadResult, ID, evaluate_crane_pad};
use dioxus::prelude::*;
use ses_ui::{
    Banner, EmptyState, EngineerInput, Inputs, KeyValue, Page, Pod, Tone, Wide, bump_generation,
    use_page_generation, use_sheet,
};
use suite_analysis::dto::*;

use super::history::HistoryRestore;
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::crane_pad_ratios;
use super::result_views::{
    AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultView, ResultViewTabs,
};

/// The crane pad inputs as typed: each blank until entered. Same field
/// names as [`CranePadInput`], so the saved input reads straight into it.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct CranePadDraft {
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
    let view = use_signal(|| ResultView::DetailSummary);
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
    let ratio_chips = live_result
        .as_ref()
        .map(crane_pad_ratios)
        .unwrap_or_default();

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
                {save.calc_status()}
                {action.error()}
            },
            on_commit,
            generation,
            Pod { collapsible: true, stack: true, title: "Inputs",
                Inputs {
                    EngineerInput { label: "Outrigger reaction", unit: "kips", optional: true,
                        value: inp().outrigger_reaction_kips,
                        on_value: move |v| inp.write().outrigger_reaction_kips = v }
                    EngineerInput { label: "Allowable pressure", unit: "psf", optional: true,
                        value: inp().allowable_pressure_psf,
                        locked: save.locked().into_iter().find(|(p, _)| p == "/allowable_pressure_psf").map(|(_, why)| why),
                        on_value: move |v| inp.write().allowable_pressure_psf = v }
                    EngineerInput { label: "Pad length", unit: "ft", optional: true,
                        value: inp().pad_length_ft,
                        on_value: move |v| inp.write().pad_length_ft = v }
                    EngineerInput { label: "Pad width", unit: "ft", optional: true,
                        value: inp().pad_width_ft,
                        on_value: move |v| inp.write().pad_width_ft = v }
                    EngineerInput { label: "Pad self weight", unit: "kips", optional: true,
                        value: inp().pad_self_weight_kips,
                        on_value: move |v| inp.write().pad_self_weight_kips = v }
                }
            }
        }
        Page {
            title: "Results",
            center: rsx! { ResultViewTabs { view } },
            commands: rsx! {
                PrintCommand {
                    on_print: {
                        let live = live_result.clone();
                        let chips = ratio_chips.clone();
                        let title = (save.title)();
                        move |_| {
                            if let Some(result) = live.clone() {
                                print_html(&crane_pad_report_html(
                                    &title,
                                    view(),
                                    &result,
                                    &chips,
                                ));
                            }
                        }
                    },
                }
            },
            Pod { collapsible: true, stack: true, title: "Result",
                Wide {
                match &live_result {
                    None => rsx! { EmptyState { message: "Enter the inputs to see the check." } },
                    Some(result) => rsx! {
                        match view() {
                            ResultView::OnePage => rsx! {
                                CranePadOnePage { result: result.clone(), chips: ratio_chips.clone() }
                            },
                            ResultView::DetailSummary => rsx! {
                                CranePadResultView { result: result.clone() }
                            },
                            ResultView::DetailResults => rsx! {
                                CranePadDetailResults { result: result.clone() }
                            },
                        }
                    },
                }
                }
            }
        }
    }
}

fn allowable_psf(result: &CranePadResult) -> f64 {
    if result.demand_capacity_ratio > 0.0 {
        result.applied_pressure_psf / result.demand_capacity_ratio
    } else {
        0.0
    }
}

#[component]
fn CranePadOnePage(result: CranePadResult, chips: Vec<super::ratios::RatioChip>) -> Element {
    let allow = allowable_psf(&result);
    rsx! {
        div { class: "verdict",
            span { class: if result.passes { "result-pass" } else { "result-fail" },
                if result.passes { "PASSES" } else { "FAILS" }
            }
        }
        RatioChips { chips }
        KeyValue { rows: vec![
            ("Applied pressure".into(), format!("{:.0} psf", result.applied_pressure_psf)),
            ("Allowable".into(), format!("{:.0} psf", allow)),
            ("Smallest square pad".into(), format!("{:.2} ft", result.min_square_pad_side_ft)),
        ] }
    }
}

#[component]
pub fn CranePadResultView(result: CranePadResult) -> Element {
    let verdict_class = if result.passes {
        "result-pass"
    } else {
        "result-fail"
    };
    let verdict = if result.passes { "PASSES" } else { "FAILS" };
    rsx! {
        div { class: "verdict",
            span { class: "{verdict_class}", "{verdict}" }
            span { class: "muted", "  demand/capacity {result.demand_capacity_ratio:.2}" }
        }
        KeyValue { rows: vec![
            ("Contact area".into(), format!("{:.1} sf", result.area_sf)),
            ("Total load".into(), format!("{:.1} kips", result.total_load_kips)),
            ("Applied pressure".into(), format!("{:.0} psf", result.applied_pressure_psf)),
            ("Smallest square pad".into(), format!("{:.2} ft per side", result.min_square_pad_side_ft)),
        ] }
        h3 { style: "margin-top:14px", "Assumptions" }
        ul { class: "muted assumptions",
            for a in result.assumptions.iter() {
                li { "{a}" }
            }
        }
    }
}

#[component]
fn CranePadDetailResults(result: CranePadResult) -> Element {
    rsx! {
        CranePadResultView { result: result.clone() }
        h3 { style: "margin-top:14px", "Bearing equation" }
            p { class: "mono",
            "q = (R + W) / (L × B) = ({result.total_load_kips:.2} kips) / ({result.area_sf:.1} sf) = {result.applied_pressure_psf:.0} psf"
        }
        p { class: "mono",
            "D/C = q / q_allow = {result.applied_pressure_psf:.0} / {allowable_psf(&result):.0} = {result.demand_capacity_ratio:.3}"
        }
        p { class: "muted",
            "Uniform pressure over the pad area. Self-weight is included in the total load. The smallest square pad brings D/C to 1.0."
        }
    }
}

fn crane_pad_report_html(
    title: &str,
    view: ResultView,
    result: &CranePadResult,
    chips: &[super::ratios::RatioChip],
) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut h = String::new();
    h.push_str("<!doctype html><html><head><meta charset=\"utf-8\"><title>");
    h.push_str(&esc(title));
    h.push_str(" — crane pad</title><style>body{font:13px/1.45 Segoe UI,Arial,sans-serif;margin:0.6in}table{border-collapse:collapse;width:100%}td,th{border:1px solid #999;padding:4px 6px;text-align:left}.ok{color:#1d6b35;font-weight:700}.ng{color:#a11818;font-weight:700}.r{text-align:right}</style></head><body>");
    h.push_str(&format!(
        "<h1>{}</h1><p>Crane pad bearing check</p>",
        esc(title)
    ));
    let pass = if result.passes {
        "<p class=\"ok\">PASSES</p>"
    } else {
        "<p class=\"ng\">FAILS</p>"
    };
    h.push_str(pass);
    match view {
        ResultView::OnePage => {
            h.push_str(
                "<h2>Governing ratios</h2><table><tr><th>Check</th><th>Utilization</th></tr>",
            );
            for c in chips {
                h.push_str(&format!(
                    "<tr><td>{}</td><td class=\"r\">{}</td></tr>",
                    esc(&c.label),
                    c.percent()
                ));
            }
            h.push_str("</table>");
            h.push_str(&format!(
                "<p>Applied {:.0} psf vs allowable {:.0} psf. Smallest square pad {:.2} ft.</p>",
                result.applied_pressure_psf,
                allowable_psf(result),
                result.min_square_pad_side_ft
            ));
        }
        ResultView::DetailSummary | ResultView::DetailResults => {
            h.push_str(&format!(
                "<table><tr><td>Contact area</td><td class=\"r\">{:.1} sf</td></tr>\
                 <tr><td>Total load</td><td class=\"r\">{:.1} kips</td></tr>\
                 <tr><td>Applied pressure</td><td class=\"r\">{:.0} psf</td></tr>\
                 <tr><td>Demand/capacity</td><td class=\"r\">{:.3}</td></tr></table>",
                result.area_sf,
                result.total_load_kips,
                result.applied_pressure_psf,
                result.demand_capacity_ratio
            ));
            if view == ResultView::DetailResults {
                h.push_str(&format!(
                    "<h2>Bearing equation</h2><p class=\"mono\">q = (R + W) / (L × B) = {:.2} kips / {:.1} sf = {:.0} psf</p>\
                     <p class=\"mono\">D/C = q / q_allow = {:.0} / {:.0} = {:.3}</p>",
                    result.total_load_kips,
                    result.area_sf,
                    result.applied_pressure_psf,
                    result.applied_pressure_psf,
                    allowable_psf(result),
                    result.demand_capacity_ratio
                ));
            }
            h.push_str("<h2>Assumptions</h2><ul>");
            for a in &result.assumptions {
                h.push_str(&format!("<li>{}</li>", esc(a)));
            }
            h.push_str("</ul>");
        }
    }
    h.push_str("</body></html>");
    h
}
