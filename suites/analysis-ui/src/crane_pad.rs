//! Crane pad calculator workbench: inputs on the left page, result on the right.

use dioxus::prelude::*;
use ses_ui::{Banner, EmptyState, Fields, KeyValue, NumberField, Page, Pod, Tone};
use suite_analysis::crane_pad::{CranePadInput, CranePadResult, ID, evaluate_crane_pad};
use suite_analysis::dto::*;
use suite_analysis::parse_crane_pad;

use super::history::HistoryRestore;
use super::page_save::{AutoSaveShell, use_page_save};
use super::print::print_html;
use super::ratios::crane_pad_ratios;
use super::result_views::{
    AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultView, ResultViewTabs,
};

/// Two-page workbench for the crane pad check.
#[component]
pub fn CranePadWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Crane pad bearing check", seed.as_ref());
    let action = save.action();

    let mut reaction = use_signal(String::new);
    let mut length = use_signal(String::new);
    let mut width = use_signal(String::new);
    let mut allowable = use_signal(String::new);
    let mut self_weight = use_signal(|| "0".to_string());
    let mut edited = use_signal(|| false);
    let mut seeded_from = use_signal(|| None::<String>);
    let view = use_signal(|| ResultView::DetailSummary);

    let seed_for_load = seed.clone();
    use_effect(move || {
        let Some(run) = seed_for_load.clone() else {
            if seeded_from().is_some() {
                seeded_from.set(None);
                edited.set(false);
            }
            return;
        };
        let id = run.id.to_string();
        if seeded_from() == Some(id.clone()) {
            return;
        }
        if let Ok(input) = serde_json::from_value::<CranePadInput>(run.input.clone()) {
            reaction.set(input.outrigger_reaction_kips.to_string());
            length.set(input.pad_length_ft.to_string());
            width.set(input.pad_width_ft.to_string());
            allowable.set(input.allowable_pressure_psf.to_string());
            self_weight.set(input.pad_self_weight_kips.to_string());
        }
        edited.set(false);
        seeded_from.set(Some(id));
    });

    let seed_for_edit = seed.clone();
    use_effect(move || {
        let _ = (
            reaction(),
            length(),
            width(),
            allowable(),
            self_weight(),
            (save.title)(),
        );
        let Some(run) = seed_for_edit.clone() else {
            return;
        };
        if seeded_from().as_deref() != Some(&run.id.to_string()) {
            return;
        }
        if edited() {
            return;
        }
        let Ok(input) = serde_json::from_value::<CranePadInput>(run.input.clone()) else {
            return;
        };
        let changed = reaction() != input.outrigger_reaction_kips.to_string()
            || length() != input.pad_length_ft.to_string()
            || width() != input.pad_width_ft.to_string()
            || allowable() != input.allowable_pressure_psf.to_string()
            || self_weight() != input.pad_self_weight_kips.to_string()
            || (save.title)() != run.title;
        if changed {
            edited.set(true);
        }
    });

    {
        let save = save.clone();
        use_effect(move || {
            let _ = (save.title)();
            let _ = (save.picked)();
            let parsed = parse_crane_pad(
                &reaction(),
                &length(),
                &width(),
                &allowable(),
                &self_weight(),
            );
            save.track(parsed.ok().and_then(|i| serde_json::to_value(&i).ok()));
        });
    }

    if let Some(HistoryRestore(mut restore)) = try_use_context::<HistoryRestore>() {
        let save = save.clone();
        use_effect(move || {
            let Some(entry) = restore() else {
                return;
            };
            if let Ok(input) = serde_json::from_value::<CranePadInput>(entry.input.clone()) {
                reaction.set(input.outrigger_reaction_kips.to_string());
                length.set(input.pad_length_ft.to_string());
                width.set(input.pad_width_ft.to_string());
                allowable.set(input.allowable_pressure_psf.to_string());
                self_weight.set(input.pad_self_weight_kips.to_string());
                edited.set(true);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let parsed = parse_crane_pad(
        &reaction(),
        &length(),
        &width(),
        &allowable(),
        &self_weight(),
    );
    let preview = parsed
        .as_ref()
        .ok()
        .map(|i| evaluate_crane_pad(i).map_err(|e| e.to_string()));

    let stored_result = seed
        .as_ref()
        .and_then(|r| serde_json::from_value::<CranePadResult>(r.result.clone()).ok());
    let show_stored = seed.is_some() && !edited();
    let live_result = if show_stored {
        stored_result.clone()
    } else {
        preview.and_then(|r| r.ok())
    };
    let ratio_chips = live_result
        .as_ref()
        .map(crane_pad_ratios)
        .unwrap_or_default();

    rsx! {
        AutoSaveShell { save: save.clone(),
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
                            if let Ok(input) = parse_crane_pad(
                                &reaction(),
                                &length(),
                                &width(),
                                &allowable(),
                                &self_weight(),
                            ) {
                                save.duplicate(serde_json::to_value(&input).unwrap_or_default());
                            }
                        }
                    },
                }
            },
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            Pod { title: "Inputs",
                Fields {
                    NumberField { label: "Outrigger reaction (kips)", value: reaction }
                    NumberField { label: "Allowable pressure (psf)", value: allowable }
                    NumberField { label: "Pad length (ft)", value: length }
                    NumberField { label: "Pad width (ft)", value: width }
                    NumberField { label: "Pad self weight (kips)", value: self_weight }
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
            Pod { title: "Result",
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
    h.push_str(&format!("<h1>{}</h1><p>Crane pad bearing check</p>", esc(title)));
    let pass = if result.passes {
        "<p class=\"ok\">PASSES</p>"
    } else {
        "<p class=\"ng\">FAILS</p>"
    };
    h.push_str(pass);
    match view {
        ResultView::OnePage => {
            h.push_str("<h2>Governing ratios</h2><table><tr><th>Check</th><th>Utilization</th></tr>");
            for c in chips {
                h.push_str(&format!(
                    "<tr><td>{}</td><td class=\"r\">{}</td></tr>",
                    esc(c.label),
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
