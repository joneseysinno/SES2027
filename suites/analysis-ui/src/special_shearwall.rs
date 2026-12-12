//! Special concrete shear wall workbench. Inputs come from the method's
//! schema. The chips are the method's governing ratios.

use calc_concrete_lateral::{
    ID, LoadSource, SpecialShearwall, SpecialWallInput, SpecialWallResult, Step, detail_views,
    result_views,
    evaluate, governing, schedule, schema, views,
};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc_ui::{CalcForm, SketchView};
use ses_ui::{
    Banner, KeyValue, Page, Pod, Tone, Wide, bump_generation, use_get_when, use_page_generation,
    use_project_scope, use_sheet,
};
use suite_analysis::client;
use suite_analysis::dto::*;

use super::history::HistoryRestore;
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::{RatioChip, special_shearwall_ratios};
use super::result_views::{
    AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultView, ResultViewTabs,
};

const REVIEW_NOTICE: &str = "Chapter 18 provisions on this sheet are flagged until they are checked against a printed ACI 318-19. The equations are our own; they are not the code text.";

const CSS: &str = r#"
.sw table.checks { width: 100%; border-collapse: collapse; font-size: 12.5px; margin-bottom: 14px; }
.sw table.checks td, .sw table.checks th { border-bottom: 1px solid var(--line-soft); padding: 4px 6px; text-align: left; vertical-align: top; }
.sw table.checks tr.ng td { background: var(--bad-tint); }
.sw table.checks td.num { text-align: right; font-variant-numeric: tabular-nums; }
.sw .step { border: 1px solid var(--line); border-radius: 6px; padding: 8px 10px; margin-bottom: 8px; background: var(--card); }
.sw .step .head { display: flex; gap: 8px; align-items: baseline; }
.sw .step .n { color: var(--muted); font-variant-numeric: tabular-nums; min-width: 36px; }
.sw .step h4 { margin: 0; font-size: 13.5px; }
.sw .refs { list-style: none; margin: 4px 0 6px 38px; padding: 0; font-size: 11.5px; }
.sw .refs li { display: flex; gap: 6px; flex-wrap: wrap; }
.sw .refs .src { font-weight: 600; min-width: 70px; }
.sw .refs .loc { min-width: 140px; }
.sw .math { margin: 4px 0 0 38px; font-size: 12.5px; }
.sw .math .subst { color: var(--muted); }
.sw .check { margin: 6px 0 0 38px; padding: 3px 8px; font-size: 12px; border-radius: 4px; display: flex; gap: 8px; }
.sw .check.ok { background: var(--ok-bg); color: var(--ok); }
.sw .check.ng { background: var(--bad-bg); color: var(--bad); }
.sw .check em { margin-left: auto; font-style: normal; }
.sw .note { margin: 6px 0 0 38px; font-size: 11.5px; color: var(--muted); }
.sw .basis { margin: 8px 0 0; padding: 8px 10px; border-left: 3px solid var(--line); background: var(--card); font-size: 12px; }
.sw .basis .chosen { font-weight: 600; font-size: 12.5px; }
.sw .basis .why { color: var(--muted); margin-top: 4px; }
.sw .basis .refs { margin: 4px 0 0; }
"#;

#[component]
pub fn SpecialShearwallWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Special concrete shear wall", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(SpecialWallInput::starter);
    let schema = use_hook(schema);
    let view = use_signal(|| ResultView::DetailSummary);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<SpecialWallInput> = seed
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
            if let Ok(parsed) = serde_json::from_value::<SpecialWallInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let scope = use_project_scope();
    let diaphragms = use_get_when::<Vec<RunDto>>(move || {
        let project = scope.map(|s| s()).unwrap_or_default();
        if project.is_empty() {
            None
        } else {
            Some(client::project_runs(project))
        }
    });

    let preview = use_sheet(generation, move || {
        let input = inp();
        let bound = diaphragms.read().as_ref().and_then(|result| {
            result.as_ref().ok().and_then(|list| {
                list.as_ref()?
                    .iter()
                    .find(|run| {
                        run.calculator == "wood_diaphragm"
                            && run.id.to_string() == input.diaphragm_id
                    })
                    .map(|run| run.result.clone())
            })
        });
        evaluate(&input, bound.as_ref()).map_err(|e| e.to_string())
    });
    let i = inp();
    let live_result: Option<SpecialWallResult> = preview().ok();
    let preview_error = preview().err();
    let ratio_chips = live_result
        .as_ref()
        .map(special_shearwall_ratios)
        .unwrap_or_default();
    let gov = live_result.as_ref().map(governing).unwrap_or_default();
    let diaphragm_runs: Vec<RunDto> = diaphragms
        .read()
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .and_then(|list| list.as_ref())
        .map(|list| {
            list.iter()
                .filter(|r| r.calculator == "wood_diaphragm")
                .cloned()
                .collect()
        })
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
            div { class: "sw",
                style { {CSS} }
                CalcForm {
                    schema: schema.clone(),
                    locked: save.locked(),
                    value: serde_json::to_value(&i).unwrap_or_default(),
                    governing: gov,
                    views: views(&i),
                    extras: design_extras(live_result.as_ref()),
                    insert_into: "loading",
                    insert: Some(rsx! {
                        DiaphragmPick {
                            inp,
                            generation,
                            runs: diaphragm_runs.clone(),
                            line_label: i.line_label.clone(),
                        }
                    }),
                    on_edit: move |(path, val): (String, serde_json::Value)| {
                        let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                        SpecialShearwall.edit(&mut v, &path, val);
                        if let Ok(next) = serde_json::from_value::<SpecialWallInput>(v) {
                            inp.set(next);
                        }
                    },
                }
                if let Some(e) = preview_error.clone() {
                    Banner { tone: Tone::Bad, message: e }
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
                                print_html(&report_html(&title, view(), &result, &chips));
                            }
                        }
                    },
                }
            },
            div { class: "sw",
                Pod { collapsible: true, stack: true, title: "Result",
                    Wide {
                        if let Some(e) = preview_error.clone() {
                            Banner { tone: Tone::Bad, message: e }
                        }
                        if let Some(result) = live_result.clone() {
                            match view() {
                                ResultView::OnePage => rsx! {
                                    WallPictures { input: i.clone(), result: result.clone() }
                                    WallOnePage { result: result.clone(), chips: ratio_chips.clone() }
                                },
                                ResultView::DetailSummary => rsx! {
                                    WallPictures { input: i.clone(), result: result.clone() }
                                    WallResultView { result: result.clone(), steps: true }
                                },
                                ResultView::DetailResults => rsx! {
                                    WallPictures { input: i.clone(), result: result.clone() }
                                    WallResultView { result: result.clone(), steps: true }
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

/// What the sheet chose in each construction pod, with the provisions and
/// the reason, taken from the calculation sheet's own steps.
fn design_extras(result: Option<&SpecialWallResult>) -> Vec<(String, Element)> {
    let Some(r) = result else {
        return Vec::new();
    };
    let pairs = [
        ("3", "construction.properties"),
        ("4", "construction.web"),
        ("5", "construction.boundary"),
    ];
    pairs
        .iter()
        .filter_map(|(n, group)| {
            let step = r.steps.iter().find(|s| s.n == *n)?.clone();
            Some((group.to_string(), rsx! { DesignBasis { step } }))
        })
        .collect()
}

#[component]
fn DesignBasis(step: Step) -> Element {
    let bad = step.check.as_ref().map(|c| !c.ok).unwrap_or(false);
    rsx! {
        div { class: "basis",
            div { class: "chosen", "{step.result}" }
            if let Some(c) = step.check.as_ref() {
                if bad {
                    div { class: "check ng", style: "margin-left: 0",
                        strong { "NOT OK" }
                        span { "{c.text}" }
                        if let Some(x) = c.ratio { em { "D/C = {x:.2}" } }
                    }
                }
            }
            div { class: "why", "{step.subst}" }
            ul { class: "refs",
                for c in step.refs.iter() {
                    li {
                        span { class: "src", "{c.source.short()}" }
                        span { class: "loc", "{c.loc}" if c.confirm { "†" } }
                        span { "{c.title}" }
                    }
                }
            }
            div { class: "why", "{step.note}" }
        }
    }
}

#[component]
fn WallOnePage(result: SpecialWallResult, chips: Vec<RatioChip>) -> Element {
    rsx! {
        for w in result.warnings.iter() {
            Banner { tone: Tone::Warn, message: w.clone() }
        }
        div { class: "verdict",
            span { class: if result.passes { "result-pass" } else { "result-fail" },
                if result.passes { "PASSES" } else { "FAILS" }
            }
        }
        RatioChips { chips }
        KeyValue { rows: summary_rows(&result) }
    }
}

fn summary_rows(result: &SpecialWallResult) -> Vec<(String, String)> {
    let mut rows = vec![
        ("hw/ℓw".into(), format!("{:.2}", result.hw_over_lw)),
        ("Acv".into(), format!("{:.0} in²", result.acv_in2)),
        ("ρℓ".into(), format!("{:.5}", result.rho_l)),
        ("ρt".into(), format!("{:.5}", result.rho_t)),
        ("Web".into(), result.design.web_text.clone()),
        ("Cover".into(), result.design.cover_text.clone()),
        ("End zones".into(), result.design.extent_text.clone()),
    ];
    for c in &result.cases {
        rows.push((
            format!("{} case", c.name),
            format!("Vu {:.1} kip, Mu {:.1} kip-ft", c.vu_kips, c.mu_kip_ft),
        ));
    }
    for c in &result.combos {
        rows.push((
            format!("{} φMn", c.name),
            format!("{:.1} kip-ft", c.phi_mn_kip_ft),
        ));
        rows.push((
            format!("{} φVn", c.name),
            format!("{:.1} kip", c.phi_vn_kips),
        ));
        rows.push((
            format!("{} boundary", c.name),
            format!("{} ({})", need_text(&c.boundary_need), c.boundary_trigger),
        ));
    }
    rows
}

fn need_text(need: &str) -> &'static str {
    match need {
        "special" => "Special boundary element required",
        "ordinary" => "Not required; edge ties per 18.10.6.5",
        "none" => "Not required",
        _ => "—",
    }
}

#[component]
fn WallResultView(result: SpecialWallResult, steps: bool) -> Element {
    let verdict = if result.passes { "PASSES" } else { "FAILS" };
    rsx! {
        for w in result.warnings.iter() {
            Banner { tone: Tone::Warn, message: w.clone() }
        }
        div { class: "verdict",
            span { class: if result.passes { "result-pass" } else { "result-fail" }, "{verdict}" }
        }
        KeyValue { rows: summary_rows(&result) }
        table { class: "checks",
            thead { tr {
                th { "Combination" } th { "Pu" } th { "Mu" } th { "Vu" }
                th { "φMn" } th { "φVn" } th { "Flexure" } th { "Shear" } th { "Boundary" } th { "Edge (18.10.6)" }
            } }
            tbody {
                for (ix, c) in result.combos.iter().enumerate() {
                    tr { key: "{ix}", class: if c.flexure_ratio > 1.0 || c.shear_ratio > 1.0 || c.boundary_ratio > 1.0 { "ng" } else { "" },
                        td { "{c.name}" }
                        td { class: "num", "{c.pu_kips:.1}" }
                        td { class: "num", "{c.mu_kip_ft:.1}" }
                        td { class: "num", "{c.vu_kips:.1}" }
                        td { class: "num", "{c.phi_mn_kip_ft:.1}" }
                        td { class: "num", "{c.phi_vn_kips:.1}" }
                        td { class: "num", "{c.flexure_ratio:.2}" }
                        td { class: "num", "{c.shear_ratio:.2}" }
                        td { class: "num", "{c.boundary_ratio:.2}" }
                        td { title: "{c.boundary_trigger}", "{need_text(&c.boundary_need)}" }
                    }
                }
            }
        }
        if !result.segments.is_empty() {
            h3 { style: "margin-top:14px", "Piers and lintels" }
            table { class: "checks",
                thead { tr {
                    th { "Segment" } th { "Shape" } th { "Vu" } th { "Mu" } th { "Pu" }
                    th { "Case" } th { "τ" } th { "σ max" } th { "σ min" } th { "Flexure" } th { "Shear" } th { "Edge σ/0.2f′c" } th { "One curtain" }
                } }
                tbody {
                    for (ix, s) in result.segments.iter().enumerate() {
                        tr { key: "seg-{ix}",
                            td { "{s.name}" }
                            td { "{s.shape}" }
                            td { class: "num", "{s.vu_kips:.1}" }
                            td { class: "num", "{s.mu_kip_ft:.1}" }
                            td { class: "num", "{s.pu_kips:.1}" }
                            td { "{s.case}" }
                            td { class: "num", "{s.shear_stress_psi:.1}" }
                            td { class: "num", "{s.sigma_max_psi:.0}" }
                            td { class: "num", "{s.sigma_min_psi:.0}" }
                            td { class: "num", "{s.flexure_ratio:.2}" }
                            td { class: "num", "{s.shear_ratio:.2}" }
                            td { class: "num", "{s.edge_ratio:.2}" }
                            td { class: "num", "{s.curtain_ratio:.2}" }
                        }
                    }
                }
            }
        }
        if steps {
            h3 { style: "margin-top:14px", "Calculation sheet" }
            for s in result.steps.iter() {
                StepCard { key: "{s.n}", step: s.clone() }
            }
            p { class: "note", "† Confirm flagged citations against a printed ACI 318-19." }
        }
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

fn report_html(
    title: &str,
    view: ResultView,
    result: &SpecialWallResult,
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
    h.push_str(" — special shear wall</title><style>body{font:13px/1.45 Segoe UI,Arial,sans-serif;margin:0.6in}table{border-collapse:collapse;width:100%}td,th{border:1px solid #999;padding:4px 6px;text-align:left}.ok{color:#1d6b35;font-weight:700}.ng{color:#a11818;font-weight:700}.r{text-align:right}.mono{font-family:Consolas,monospace}</style></head><body>");
    h.push_str(&format!(
        "<h1>{}</h1><p>Special structural wall, ACI 318-19 §18.10</p>",
        esc(title)
    ));
    h.push_str(if result.passes {
        "<p class=\"ok\">PASSES</p>"
    } else {
        "<p class=\"ng\">FAILS</p>"
    });
    h.push_str(
        "<p>Chapter 18 provisions are flagged until checked against a printed ACI 318-19.</p>",
    );
    h.push_str("<table><tr><th>Check</th><th>Utilization</th></tr>");
    for c in chips {
        h.push_str(&format!(
            "<tr><td>{}</td><td class=\"r\">{}</td></tr>",
            esc(&c.label),
            c.percent()
        ));
    }
    h.push_str("</table>");
    if view != ResultView::OnePage {
        h.push_str("<h2>Calculation sheet</h2>");
        for s in &result.steps {
            h.push_str(&format!(
                "<div><strong>{}. {}</strong></div>",
                s.n,
                esc(&s.title)
            ));
            if !s.refs.is_empty() {
                let refs: Vec<String> = s
                    .refs
                    .iter()
                    .map(|c| {
                        format!(
                            "{} {}{} ({})",
                            c.source.short(),
                            c.loc,
                            if c.confirm { "†" } else { "" },
                            c.title
                        )
                    })
                    .collect();
                h.push_str(&format!(
                    "<div><small>{}</small></div>",
                    esc(&refs.join("; "))
                ));
            }
            h.push_str(&format!("<div class=\"mono\">{}</div>", esc(&s.formula)));
            if !s.subst.is_empty() {
                h.push_str(&format!("<div class=\"mono\">{}</div>", esc(&s.subst)));
            }
            h.push_str(&format!("<div class=\"mono\">{}</div>", esc(&s.result)));
            if let Some(c) = s.check.as_ref() {
                h.push_str(&format!(
                    "<div class=\"{}\">{} {}{}</div>",
                    if c.ok { "ok" } else { "ng" },
                    if c.ok { "OK" } else { "NOT OK" },
                    esc(&c.text),
                    c.ratio
                        .map(|x| format!(", D/C = {x:.2}"))
                        .unwrap_or_default()
                ));
            }
            if !s.note.is_empty() {
                h.push_str(&format!("<p><em>{}</em></p>", esc(&s.note)));
            }
        }
    }
    h.push_str("</body></html>");
    h
}

#[component]
fn WallPictures(input: SpecialWallInput, result: SpecialWallResult) -> Element {
    let input = input.with_design(&result.design);
    let mut pictures = detail_views(&input);
    // The old jamb sketch is replaced by the result pictures' plan at the jamb.
    pictures.retain(|v| v.id != "jamb");
    let schedule_at = pictures.iter().position(|v| v.id == "schedule").unwrap_or(pictures.len());
    for (k, v) in result_views(&input, &result).into_iter().enumerate() {
        pictures.insert(schedule_at + k, v);
    }
    let rows = schedule(&input);
    rsx! {
        for v in pictures {
            h3 { style: "margin: 8px 0 2px", "{v.title}" }
            SketchView { sketch: v.sketch.clone(), on_pick: move |_: String| {} }
        }
        table { class: "checks",
            thead { tr {
                th { "Mark" } th { "Bar" } th { "Count or spacing" } th { "Length" } th { "Where" }
            } }
            tbody {
                for (ix, row) in rows.iter().enumerate() {
                    tr { key: "mark-{ix}",
                        td { "{row.mark}" }
                        td { "{row.bar}" }
                        td { "{row.how}" }
                        td { "{row.length}" }
                        td { "{row.place}" }
                    }
                }
            }
        }
    }
}

/// The diaphragm run is a calc in this project, so the schema cannot list it.
#[component]
fn DiaphragmPick(
    mut inp: Signal<SpecialWallInput>,
    generation: Signal<u64>,
    runs: Vec<RunDto>,
    line_label: String,
) -> Element {
    let selected = inp.read().diaphragm_id.clone();
    let hint = runs
        .iter()
        .find(|r| r.id.to_string() == selected)
        .map(|run| line_hint(run, &line_label));
    rsx! {
        label { class: "field",
            span { "Diaphragm run" }
            select {
                value: "{selected}",
                onchange: move |e: Event<FormData>| {
                    let v = e.value();
                    let mut next = inp.peek().clone();
                    next.diaphragm_id = v.clone();
                    if !v.is_empty() {
                        next.load_source = LoadSource::Diaphragm;
                    }
                    inp.set(next);
                    bump_generation(generation);
                },
                option { value: "", "None" }
                for run in runs.iter() {
                    option { value: "{run.id}", "{run.title}" }
                }
            }
        }
        if let Some(hint) = hint {
            p { class: "note", "{hint}" }
        }
    }
}

fn line_hint(run: &RunDto, label: &str) -> String {
    let Some(lines) = run.result.get("lines").and_then(|v| v.as_array()) else {
        return "This run has no wall lines.".into();
    };
    if label.trim().is_empty() {
        let names: Vec<_> = lines
            .iter()
            .filter_map(|l| l.get("label").and_then(|v| v.as_str()))
            .collect();
        return if names.is_empty() {
            "This run has no wall lines.".into()
        } else {
            format!("Wall lines: {}.", names.join(", "))
        };
    }
    match lines
        .iter()
        .find(|l| l.get("label").and_then(|v| v.as_str()) == Some(label.trim()))
    {
        None => format!("No wall line named \"{}\".", label.trim()),
        Some(line) => {
            let lb = line
                .get("reaction_lb")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let g = line.get("governing").and_then(|v| v.as_str()).unwrap_or("");
            format!("ASD reaction {:.0} lb, governing {g}.", lb.abs())
        }
    }
}
