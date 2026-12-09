//! Wood diaphragm calculator workbench.

use calc_wood_lateral::diaphragm::{
    ID, Step, WoodDiaphragm, WoodDiaphragmInput, WoodDiaphragmResult, evaluate_wood_diaphragm,
    schema as diaphragm_schema, views,
};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc_ui::CalcForm;
use ses_ui::{
    Banner, Button, Commands, KeyValue, Page, Pod, Tone, Wide, bump_generation,
    use_page_generation, use_sheet,
};
use suite_analysis::dto::*;

use super::history::HistoryRestore;
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::{RatioChip, wood_diaphragm_ratios};
use super::result_views::{
    AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultView, ResultViewTabs,
};

const CSS: &str = r#"
.wd table.checks { width: 100%; border-collapse: collapse; font-size: 12.5px; margin-bottom: 14px; }
.wd table.checks td, .wd table.checks th { border-bottom: 1px solid var(--line-soft); padding: 4px 6px; text-align: left; vertical-align: top; }
.wd table.checks tr.ng td { background: var(--bad-tint); }
.wd table.checks td.num { text-align: right; font-variant-numeric: tabular-nums; }
.wd .step { border: 1px solid var(--line); border-radius: 6px; padding: 8px 10px; margin-bottom: 8px; background: var(--card); }
.wd .step .head { display: flex; gap: 8px; align-items: baseline; }
.wd .step .n { color: var(--muted); font-variant-numeric: tabular-nums; min-width: 36px; }
.wd .step h4 { margin: 0; font-size: 13.5px; }
.wd .refs { list-style: none; margin: 4px 0 6px 38px; padding: 0; font-size: 11.5px; }
.wd .refs li { display: flex; gap: 6px; flex-wrap: wrap; }
.wd .refs .src { font-weight: 600; min-width: 70px; }
.wd .refs .loc { min-width: 140px; }
.wd .math { margin: 4px 0 0 38px; font-size: 12.5px; }
.wd .math .subst { color: var(--muted); }
.wd .check { margin: 6px 0 0 38px; padding: 3px 8px; font-size: 12px; border-radius: 4px; display: flex; gap: 8px; }
.wd .check.ok { background: var(--ok-bg); color: var(--ok); }
.wd .check.ng { background: var(--bad-bg); color: var(--bad); }
.wd .check em { margin-left: auto; font-style: normal; }
.wd .note { margin: 6px 0 0 38px; font-size: 11.5px; color: var(--muted); }
.wd .field select { width: 100%; box-sizing: border-box; }
.wd .row2 { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.wd .listitem { border: 1px solid var(--line); border-radius: 6px; padding: 8px; margin-bottom: 8px; }
.wd label.chk { display: flex; gap: 8px; align-items: center; margin: 6px 0; font-size: 13px; }
"#;

#[component]
pub fn WoodDiaphragmWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Wood diaphragm", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(WoodDiaphragmInput::simple_example);
    // The input screen is derived from the method's description (schema +
    // pictures), the same one the API serves to other platforms.
    let schema = use_hook(diaphragm_schema);
    let view = use_signal(|| ResultView::DetailSummary);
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
                style { {CSS} }
                CalcForm {
                    schema: schema.clone(),
                        locked: save.locked(),
                    value: serde_json::to_value(&i).unwrap_or_default(),
                    governing: live_result.as_ref().map(calc_wood_lateral::diaphragm::governing).unwrap_or_default(),
                    views: views(&i),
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
            center: rsx! { ResultViewTabs { view } },
            commands: rsx! {
                PrintCommand {
                    on_print: {
                        let live = live_result.clone();
                        let chips = ratio_chips.clone();
                        let title = (save.title)();
                        move |_| {
                            if let Some(result) = live.clone() {
                                print_html(&wood_diaphragm_report_html(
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
            div { class: "wd",
                Pod { collapsible: true, stack: true, title: "Result",
                    Wide {
                    if let Some(e) = preview_error.clone() {
                        Banner { tone: Tone::Bad, message: e }
                    }
                    if let Some(result) = live_result.clone() {
                        match view() {
                            ResultView::OnePage => rsx! {
                                WoodDiaphragmOnePage { result: result.clone(), chips: ratio_chips.clone() }
                            },
                            ResultView::DetailSummary => rsx! {
                                WoodDiaphragmResultView { result: result.clone() }
                            },
                            // The calculation sheet in the result view already carries
                            // each step's formula, substitution, and code references.
                            ResultView::DetailResults => rsx! {
                                WoodDiaphragmResultView { result: result.clone() }
                            },
                        }
                    }
                    }
                }
            }
        }
    }
}

#[component]
fn WoodDiaphragmOnePage(result: WoodDiaphragmResult, chips: Vec<RatioChip>) -> Element {
    rsx! {
        div { class: "verdict",
            span { class: if result.passes { "result-pass" } else { "result-fail" },
                if result.passes { "PASSES" } else { "FAILS" }
            }
        }
        RatioChips { chips }
        KeyValue { rows: vec![
            ("Demand/capacity".into(), format!("{:.2}", result.demand_capacity_ratio)),
            ("Governing combo".into(), result.governing_combination.clone()),
            ("vn,adj".into(), format!("{:.0} plf", result.vn_plf)),
            ("Wind unit shear".into(), format!("{:.1} / {:.1} plf", result.v_wind_plf, result.v_allow_wind_plf)),
            ("Seismic unit shear".into(), format!("{:.1} / {:.1} plf", result.v_seismic_plf, result.v_allow_seismic_plf)),
            ("Earth unit shear".into(), format!("{:.1} / {:.1} plf", result.v_earth_plf, result.v_allow_earth_plf)),
        ] }
    }
}

fn wood_diaphragm_report_html(
    title: &str,
    view: ResultView,
    result: &WoodDiaphragmResult,
    chips: &[RatioChip],
) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut h = String::new();
    h.push_str("<!doctype html><html><head><meta charset=\"utf-8\"><title>");
    h.push_str(&esc(title));
    h.push_str(" — wood diaphragm</title><style>body{font:13px/1.45 Segoe UI,Arial,sans-serif;margin:0.6in}table{border-collapse:collapse;width:100%}td,th{border:1px solid #999;padding:4px 6px;text-align:left;vertical-align:top}.ok{color:#1d6b35;font-weight:700}.ng{color:#a11818;font-weight:700}.r{text-align:right}.step{margin-bottom:10px}.mono{font-family:Consolas,monospace}</style></head><body>");
    h.push_str(&format!(
        "<h1>{}</h1><p>Wood diaphragm (SDPWS 2021 / NDS 2024, ASD)</p>",
        esc(title)
    ));
    h.push_str(if result.passes {
        "<p class=\"ok\">PASSES</p>"
    } else {
        "<p class=\"ng\">FAILS</p>"
    });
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
                "<table><tr><td>Demand/capacity</td><td class=\"r\">{:.2}</td></tr>\
                 <tr><td>Governing combo</td><td class=\"r\">{}</td></tr>\
                 <tr><td>vn,adj</td><td class=\"r\">{:.0} plf</td></tr>\
                 <tr><td>Wind unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr>\
                 <tr><td>Seismic unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr>\
                 <tr><td>Earth unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr></table>",
                result.demand_capacity_ratio,
                esc(&result.governing_combination),
                result.vn_plf,
                result.v_wind_plf,
                result.v_allow_wind_plf,
                result.v_seismic_plf,
                result.v_allow_seismic_plf,
                result.v_earth_plf,
                result.v_allow_earth_plf
            ));
        }
        ResultView::DetailSummary | ResultView::DetailResults => {
            h.push_str(&format!(
                "<table><tr><td>Demand/capacity</td><td class=\"r\">{:.2}</td></tr>\
                 <tr><td>Governing combo</td><td class=\"r\">{}</td></tr>\
                 <tr><td>vn,adj</td><td class=\"r\">{:.0} plf</td></tr>\
                 <tr><td>Ga</td><td class=\"r\">{:.1} kip/in</td></tr>\
                 <tr><td>Wind unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr>\
                 <tr><td>Seismic unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr>\
                 <tr><td>Earth unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr>\
                 <tr><td>Chord force</td><td class=\"r\">{:.0} lb</td></tr>\
                 <tr><td>Distribution</td><td class=\"r\">{}</td></tr>\
                 <tr><td>Δ simple</td><td class=\"r\">{:.4} in</td></tr>\
                 <tr><td>Δ cantilever</td><td class=\"r\">{:.4} in</td></tr></table>",
                result.demand_capacity_ratio,
                esc(&result.governing_combination),
                result.vn_plf,
                result.ga_kip_in,
                result.v_wind_plf,
                result.v_allow_wind_plf,
                result.v_seismic_plf,
                result.v_allow_seismic_plf,
                result.v_earth_plf,
                result.v_allow_earth_plf,
                result.chord_force_lb,
                esc(result.distribution.label()),
                result.deflection_simple_in,
                result.deflection_cantilever_in
            ));
            h.push_str("<h2>Wall lines</h2><table><tr><th>Line</th><th>x</th><th>Reaction</th><th>From</th><th>Collector</th><th>Wall v</th></tr>");
            for l in &result.lines {
                h.push_str(&format!(
                    "<tr><td>{}</td><td class=\"r\">{:.1} ft</td><td class=\"r\">{:.0} lb</td><td>{}</td><td class=\"r\">{:.0} lb</td><td class=\"r\">{}</td></tr>",
                    esc(&l.label),
                    l.x_ft,
                    l.reaction_lb,
                    esc(&l.governing),
                    l.collector_lb,
                    l.wall_shear_plf.map(|v| format!("{v:.0} plf")).unwrap_or_else(|| "—".into())
                ));
            }
            h.push_str("</table>");
            if view == ResultView::DetailResults {
                h.push_str("<h2>Calculation sheet</h2>");
                for s in &result.steps {
                    h.push_str(&format!(
                        "<div class=\"step\"><strong>{}. {}</strong>",
                        s.n,
                        esc(&s.title)
                    ));
                    for c in &s.refs {
                        h.push_str(&format!(
                            "<div>{} {}{} — {}</div>",
                            esc(c.source.short()),
                            esc(&c.loc),
                            if c.confirm { "†" } else { "" },
                            esc(&c.title)
                        ));
                    }
                    h.push_str(&format!("<div class=\"mono\">{}</div>", esc(&s.formula)));
                    if !s.subst.is_empty() {
                        h.push_str(&format!("<div class=\"mono\">{}</div>", esc(&s.subst)));
                    }
                    h.push_str(&format!("<div class=\"mono\">{}</div>", esc(&s.result)));
                    if let Some(c) = &s.check {
                        h.push_str(&format!(
                            "<div class=\"{}\">{} — {}{}</div>",
                            if c.ok { "ok" } else { "ng" },
                            if c.ok { "OK" } else { "NOT OK" },
                            esc(&c.text),
                            c.ratio
                                .map(|x| format!(" (D/C = {x:.2})"))
                                .unwrap_or_default()
                        ));
                    }
                    if !s.note.is_empty() {
                        h.push_str(&format!("<div><em>{}</em></div>", esc(&s.note)));
                    }
                    h.push_str("</div>");
                }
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

#[component]
pub fn WoodDiaphragmResultView(result: WoodDiaphragmResult) -> Element {
    let verdict_class = if result.passes {
        "result-pass"
    } else {
        "result-fail"
    };
    let verdict = if result.passes { "PASSES" } else { "FAILS" };
    let checks: Vec<&Step> = result.steps.iter().filter(|s| s.check.is_some()).collect();
    let failing = checks
        .iter()
        .filter(|s| !s.check.as_ref().unwrap().ok)
        .count();

    rsx! {
        div { class: "verdict",
            span { class: "{verdict_class}", "{verdict}" }
            span { class: "muted", "  demand/capacity {result.demand_capacity_ratio:.2}" }
        }
        KeyValue { rows: vec![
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
        ] }

        h3 { style: "margin-top:14px", "Wall lines" }
        p { class: "muted", "The largest ASD force each line takes, over every combination (and both bases for the envelope). Wall unit shear is what the shear walls on the line must carry." }
        table { class: "checks",
            thead { tr { th { "Line" } th { "x" } th { "Rigidity" } th { "Walls" } th { "Reaction" } th { "From" } th { "Collector" } th { "Wall v" } } }
            tbody {
                for l in result.lines.iter() {
                    tr { key: "{l.label}",
                        td { "{l.label}" }
                        td { class: "num", "{l.x_ft:.1} ft" }
                        td { class: "num", "{l.rigidity:.1}" }
                        td { class: "num", {if l.wall_length_ft > 0.0 { format!("{:.1} ft", l.wall_length_ft) } else { "—".into() }} }
                        td { class: "num", "{l.reaction_lb:.0} lb" }
                        td { "{l.governing}" }
                        td { class: "num", "{l.collector_lb:.0} lb" }
                        td { class: "num", {l.wall_shear_plf.map(|v| format!("{v:.0} plf")).unwrap_or_else(|| "—".into())} }
                    }
                }
            }
        }

        h3 { style: "margin-top:14px", "Combinations" }
        table { class: "checks",
            thead { tr {
                th { "Combination" } th { "Basis" }
                for l in result.lines.iter() { th { key: "{l.label}", "R {l.label}" } }
                th { "v max" } th { "Chord" } th { "Sheathing D/C" }
            } }
            tbody {
                for (ix, c) in result.combos.iter().enumerate() {
                    tr { key: "{ix}", class: if c.ratio > 1.0 { "ng" } else { "" },
                        td { "{c.name}" }
                        td { "{c.basis}" }
                        for (k, r) in c.reactions_lb.iter().enumerate() { td { key: "{k}", class: "num", "{r:.0}" } }
                        td { class: "num", "{c.v_max_plf:.1} plf" }
                        td { class: "num", "{c.chord_lb:.0} lb" }
                        td { class: "num", "{c.ratio:.2}" }
                    }
                }
            }
        }

        h3 { style: "margin-top:14px", "Checks" }
        if checks.is_empty() {
            p { class: "muted", "No pass/fail checks in this run." }
        } else {
            p { class: "muted",
                if failing == 0 { "All {checks.len()} checks are satisfied." }
                else { "{failing} of {checks.len()} checks are not satisfied." }
            }
            table { class: "checks",
                thead { tr { th { "Step" } th { "Check" } th { "Result" } th { "D/C" } } }
                tbody {
                    for s in checks.iter() {
                        tr {
                            key: "{s.n}",
                            class: if s.check.as_ref().unwrap().ok { "" } else { "ng" },
                            td { "{s.n}" }
                            td { "{s.title}" }
                            td { "{s.check.as_ref().unwrap().text}" }
                            td { class: "num",
                                {s.check.as_ref().unwrap().ratio.map(|x| format!("{x:.2}")).unwrap_or_else(|| "—".into())}
                            }
                        }
                    }
                }
            }
        }

        h3 { style: "margin-top:14px", "Calculation sheet" }
        for s in result.steps.iter() {
            StepCard { key: "{s.n}", step: s.clone() }
        }

        h3 { style: "margin-top:14px", "Assumptions" }
        ul { class: "muted assumptions",
            for a in result.assumptions.iter() {
                li { "{a}" }
            }
        }
        p { class: "muted", "† Confirm flagged citations against the printed SDPWS / NDS." }
    }
}

#[component]
fn StepCard(step: Step) -> Element {
    rsx! {
        div { class: "step",
            div { class: "head", span { class: "n", "{step.n}" } h4 { "{step.title}" } }
            ul { class: "refs",
                for c in step.refs.iter() {
                    li {
                        span { class: "src", "{c.source.short()}" }
                        span { class: "loc", "{c.loc}" if c.confirm { "†" } }
                        span { "{c.title}" }
                    }
                }
            }
            div { class: "math",
                div { "{step.formula}" }
                if !step.subst.is_empty() {
                    div { class: "subst", "{step.subst}" }
                }
                div { "{step.result}" }
            }
            if let Some(c) = step.check.as_ref() {
                div { class: if c.ok { "check ok" } else { "check ng" },
                    strong { if c.ok { "OK" } else { "NOT OK" } }
                    span { "{c.text}" }
                    if let Some(x) = c.ratio { em { "D/C = {x:.2}" } }
                }
            }
            if !step.note.is_empty() { p { class: "note", "{step.note}" } }
        }
    }
}
