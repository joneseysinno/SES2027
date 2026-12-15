//! Retaining wall workbench: criteria on the left page; the designed wall, its
//! cited calculation sheet and drawings on the right.
//!
//! The entered values are design criteria. Every change redesigns the wall
//! (thickness unless fixed, bars, footing) with `calc_retaining_wall::solve`,
//! the same function the server runs when the run is saved.

use calc_retaining_wall::{
    ID, Inputs, LoadKind, LoadLine, LoadPlace, MATH_CSS, RetainingWallResult, Step, WallType, detail_results_html,
    detail_summary_html, detail_svg, evaluate_retaining_wall, fbd_svg, fbd_table_html, loads_svg,
    one_page_html, schedule_html, sdc_requires_seismic_earth, section_detail_html,
};
use calc_retaining_wall::{RetainingWall, describe};
use dioxus::prelude::*;
use ses_calc::loads::{CaseAmount, TypedLoad};
use ses_calc::{Method, StepCheck, WorkStep};
use ses_calc_ui::CalcForm;
use ses_criteria::DesignCriteria;
use ses_ui::{
    Banner, Button, Commands, EngineerOutput, Page, Pod,
    Tone, Wide, bump_generation, use_page_generation, use_principal, use_project_scope, use_sheet,
};
use suite_analysis::dto::*;

use super::criteria_save::use_criteria_doc;
use super::history::HistoryRestore;
use super::load_entry::{LoadColumn, LoadEntries, LoadPlaceOpt};
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::retaining_wall_ratios;
use super::report::SheetDoc;
use super::result_views::{
    AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultTable, ResultView, ResultViewTabs,
    StepList,
};

/// Styles for the calculation sheet and the drawings, scoped under `.rw`.
const CSS: &str = r#"
.rw-view { display: flex; gap: 8px; align-items: center; font-size: 12px; color: var(--muted); margin-bottom: 8px; }
.rw-view .seg { display: inline-flex; border: 1px solid var(--line, #ccc); border-radius: 6px; overflow: hidden; }
.rw-view .seg button { border: 0; background: transparent; padding: 3px 10px; cursor: pointer; font: inherit; color: inherit; }
.rw-view .seg button.on { background: var(--accent, #2b6cb0); color: #fff; }
.rw .field input, .rw .field select { width: 100%; box-sizing: border-box; }
.rw .loadline { border: 1px solid var(--line); border-radius: 6px; padding: 8px; margin-bottom: 8px; }
.rw .loadline .head { display: flex; gap: 6px; margin-bottom: 6px; }
.rw .loadline .head input { flex: 1; }
.rw .loadline .body { display: flex; flex-direction: column; gap: 6px; width: min(28rem, 100%); margin-inline: auto; margin-bottom: 6px; }
.rw .addrow { display: flex; flex-wrap: wrap; gap: 6px; }
/* Drawn 1000 units wide: at 680px their 15-unit labels read about 10px, like the other sheets. */
.rw .svg svg { width: 100%; max-width: 680px; height: auto; display: block; margin: 0 auto; border: 1px solid var(--line); }
.rw .one-page { display: flex; flex-direction: column; gap: 12px; }
.rw .fbd-wrap table, .rw .sched-wrap table { width: 100%; border-collapse: collapse; font-size: 11px; }
.rw .fbd-wrap td, .rw .fbd-wrap th, .rw .sched-wrap td, .rw .sched-wrap th { border-bottom: 1px solid var(--line-soft); padding: 3px 6px; text-align: left; vertical-align: top; }
.rw .fbd-wrap .r, .rw .sched-wrap .r { text-align: right; font-variant-numeric: tabular-nums; }
.rw .fbd-wrap table.fbd-sums { width: auto; margin-top: 6px; }
.rw .sched-wrap tr.fixed td { background: var(--warn-bg, #fff6d6); }
.rw .fbd-wrap .note, .rw .sched-wrap .note { margin: 4px 0 0; }
.rw .ratio-row { display: flex; flex-wrap: wrap; gap: 8px; }
.rw h3.group { margin: 12px 0 6px; font-size: 12.5px; }
.rw table.compare tr.diff td { background: var(--warn-bg, #fff6d6); }
.rw table.compare th { font-weight: 600; }
"#;

/// Workbench for the retaining wall calculator. A saved run seeds the criteria;
/// until they change, the stored (server) result is shown.
#[component]
pub fn RetainingWallWorkbench(seed: Option<RunDto>) -> Element {
    let scope = use_project_scope();
    let save = use_page_save(ID, "Retaining wall", seed.as_ref());
    let action = save.action();

    // A new sheet starts from the cantilever example at the designer's sizes.
    let mut inp = use_signal(|| Inputs::cantilever_example().with_optimized_sizes());
    let schema = use_hook(describe::schema);
    let view = use_signal(|| ResultView::DetailSummary);
    // Which wall the results page (and Print) shows: yours, or the designer's.
    let mut show_opt = use_signal(|| false);
    let mut seeded_from = use_signal(|| None::<String>);
    let mut criteria = use_signal(DesignCriteria::default);
    let generation = use_page_generation();

    let seed_input: Option<Inputs> = seed
        .as_ref()
        .and_then(|r| serde_json::from_value(r.input.clone()).ok());

    // The project's criteria come from the shared store, so an edit on a
    // criteria page reaches this sheet at once (no reload, no tick).
    let project = match scope {
        Some(id) => id(),
        None => (save.picked)(),
    };
    let criteria_doc = use_criteria_doc(Some(project));
    let mut criteria_seen = use_signal(|| None::<DesignCriteria>);
    use_effect(use_reactive!(|criteria_doc| {
        let Some(c) = criteria_doc.and_then(|d| d.get()) else {
            return;
        };
        if criteria_seen.peek().as_ref() == Some(&c) {
            return;
        }
        criteria.set(c.clone());
        criteria_seen.set(Some(c));
        bump_generation(generation);
    }));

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
        if let Some(i) = seed_input_for_load.clone() {
            inp.set(i);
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
            if let Ok(parsed) = serde_json::from_value::<Inputs>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let preview = use_sheet(generation, move || {
        let input = inp();
        let site = criteria();
        evaluate_retaining_wall(&input, &site)
    });
    let result = preview();
    let i = inp();
    let ratio_chips = retaining_wall_ratios(&result.sheet);
    let shown = match result.optimized.as_ref().filter(|_| show_opt()) {
        Some(o) => RetainingWallResult {
            designed: o.designed,
            message: o.message.clone(),
            wall: o.wall.clone(),
            sheet: o.sheet.clone(),
            optimized: None,
        },
        None => result.clone(),
    };
    let shown_chips = retaining_wall_ratios(&shown.sheet);
    let sdc = criteria.read().seismic.as_ref().map(|s| s.sdc.clone());
    let pgam = criteria.read().seismic.as_ref().map(|s| s.pgam);
    // The project's seismic category and a k_h prefill for the chosen method
    // (⅔ PGA_M, halved for a wall that can yield).
    let kh_prefill = pgam
        .filter(|p| *p > 0.0 && i.soil.seismic.computes())
        .map(|p| i.soil.seismic.kh_from_pgam(p))
        .filter(|kh| (kh - i.soil.kh).abs() > 1e-9);
    let seismic_note = match (&sdc, pgam) {
        (Some(cat), Some(p)) if sdc_requires_seismic_earth(cat) => Some(format!(
            "Project Seismic Design Category {cat} · PGA_M = {p:.3} g. IBC 1803.5.12 requires earthquake earth pressures: pick a method under Seismic earth pressure."
        )),
        (Some(cat), Some(p)) => Some(format!("Project Seismic Design Category {cat} · PGA_M = {p:.3} g.")),
        (Some(cat), None) => Some(format!("Project Seismic Design Category {cat}.")),
        _ => None,
    };
    let seismic_note = seismic_note.map(|n| match kh_prefill {
        Some(kh) => format!(
            "{n} For {} the prefill is k_h = {kh:.3} g (⅔ PGA_M{}).",
            i.soil.seismic.name(),
            if i.soil.seismic.yielding() { ", halved because the wall can yield" } else { "" }
        ),
        None => n,
    });

    let engineer = use_principal().name;
    let doc = SheetDoc::new(&RetainingWall, &(save.title)(), serde_json::to_value(&shown.wall).unwrap_or_default())
        .governing(calc_retaining_wall::governing(&shown.sheet), None)
        .steps(work_steps(&shown.sheet))
        .warnings(shown.sheet.warnings.clone())
        .linked(save.locked())
        .engineer(&engineer);

    let on_commit = {
        let save = save.clone();
        move |_| save.commit()
    };

    rsx! {
        style { {CSS} {MATH_CSS} }
        Page {
            leading: rsx! { AnalysisTitle { save: save.clone() } },
            center: rsx! { RatioChips { chips: ratio_chips.clone() } },
            commands: rsx! {
                AnalysisCommands {
                    save: save.clone(),
                    show_project_picker: save.needs_project(),
                    on_duplicate: {
                        let inp = inp;
                        let save = save.clone();
                        move |_| {
                            let v = serde_json::to_value(&inp()).unwrap_or_default();
                            save.duplicate(v);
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
            div { class: "rw",
                if let Some(o) = result.optimized.as_ref() {
                    DesignCompare {
                        yours: result.clone(),
                        optimized: (**o).clone(),
                        on_adopt: move |_| {
                            let Some(o) = preview.peek().optimized.clone() else { return };
                            inp.write().adopt_sizes(&o.wall);
                            bump_generation(generation);
                        },
                    }
                }
                if let Some(note) = seismic_note.clone() {
                    Pod { collapsible: true, stack: true, title: "Project seismic",
                        p { class: "muted", "{note}" }
                        if let Some(kh) = kh_prefill {
                            Commands {
                                Button {
                                    small: true,
                                    onclick: move |_| {
                                        inp.write().soil.kh = kh;
                                        bump_generation(generation);
                                    },
                                    "Use k_h = {kh:.3} g"
                                }
                            }
                        }
                    }
                }
                CalcForm {
                    schema: schema.clone(),
                    locked: save.locked(),
                    uses: save.uses(),
                    value: serde_json::to_value(&i).unwrap_or_default(),
                    governing: calc_retaining_wall::governing(&result.sheet),
                    views: describe::views(&i),
                    steps: work_steps(&result.sheet),
                    extras: vec![(
                        "loads".into(),
                        rsx! {
                            LoadEntries {
                                loads: shown_retaining(&i.loads.lines),
                                columns: retaining_columns(),
                                show_width: true,
                                places: retaining_places(),
                                on_change: move |loads: Vec<TypedLoad>| {
                                    inp.write().loads.lines = store_retaining(loads);
                                },
                            }
                        },
                    )],
                    on_edit: move |(path, val): (String, serde_json::Value)| {
                        let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                        RetainingWall.edit(&mut v, &path, val);
                        if let Ok(next) = serde_json::from_value::<Inputs>(v) {
                            inp.set(next);
                        }
                    },
                }
                Pod { collapsible: true, stack: true, title: "Examples",
                    note: "Each example starts with the designer's sizes, so it passes as entered.".to_string(),
                    Commands {
                        Button { onclick: move |_| { inp.set(Inputs::cantilever_example().with_optimized_sizes()); bump_generation(generation); }, "Cantilever example" }
                        Button { onclick: move |_| { inp.set(Inputs::basement_open_example().with_optimized_sizes()); bump_generation(generation); }, "Basement wall open above" }
                        Button { onclick: move |_| { inp.set(Inputs::default().with_optimized_sizes()); bump_generation(generation); }, "Basement wall example" }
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
                        let shown = shown.clone();
                        let chips = shown_chips.clone();
                        move |_| {
                            let ratios: Vec<(String, f64, bool)> = chips
                                .iter()
                                .map(|c| (c.label.to_string(), c.ratio, !c.bad()))
                                .collect();
                            let html = match view() {
                                ResultView::OnePage => one_page_html(
                                    &shown.wall,
                                    &shown.sheet,
                                    &shown.message,
                                    &ratios,
                                ),
                                ResultView::DetailSummary => detail_summary_html(
                                    &shown.wall,
                                    &shown.sheet,
                                    &shown.message,
                                ),
                                ResultView::DetailResults => detail_results_html(
                                    &shown.wall,
                                    &shown.sheet,
                                    &shown.message,
                                ),
                            };
                            print_html(&html);
                        }
                    },
                    on_audit: {
                        let doc = doc.clone();
                        move |roles: Vec<String>| print_html(&doc.audit(&roles))
                    },
                }
                Commands {
                    Button {
                        small: true,
                        disabled: shown.sheet.steps.is_empty(),
                        onclick: {
                            let shown = shown.clone();
                            move |_| print_html(&section_detail_html(&shown.wall, &shown.sheet))
                        },
                        "Print section detail"
                    }
                }
            },
            Pod { collapsible: true, stack: true, title: "Result",
                Wide {
            div { class: "rw",
                if result.optimized.is_some() {
                    div { class: "rw-view",
                        span { "Sheet for" }
                        div { class: "seg",
                            button { r#type: "button", class: if !show_opt() { "on" } else { "" }, onclick: move |_| show_opt.set(false), "Your design" }
                            button { r#type: "button", class: if show_opt() { "on" } else { "" }, onclick: move |_| show_opt.set(true), "Optimized" }
                        }
                    }
                }
                Banner { tone: if shown.designed { Tone::Ok } else { Tone::Bad }, message: shown.message.clone() }
                for s in shown.sheet.steps.iter().filter(|s| s.check.as_ref().is_some_and(|c| !c.ok)) {
                    Banner {
                        tone: Tone::Bad,
                        message: format!("{}: {}", s.title, s.check.as_ref().unwrap().text),
                    }
                }
                match view() {
                    ResultView::OnePage => rsx! {
                        OnePageView { result: shown.clone(), chips: shown_chips.clone() }
                    },
                    ResultView::DetailSummary => rsx! {
                        if !shown.sheet.steps.is_empty() {
                            LeadDrawings { result: shown.clone() }
                            ResultOutputs { result: shown.clone() }
                        }
                        CalcSheet { result: shown.clone() }
                    },
                    ResultView::DetailResults => rsx! {
                        if !shown.sheet.steps.is_empty() {
                            ResultOutputs { result: shown.clone() }
                        }
                        CalcSheet { result: shown.clone() }
                        if !shown.sheet.steps.is_empty() {
                            h3 { class: "group", "Section detail and design diagrams" }
                            div { class: "svg", dangerous_inner_html: detail_svg(&shown.wall, &shown.sheet) }
                            h3 { class: "group", "Loads on the wall" }
                            div { class: "svg", dangerous_inner_html: loads_svg(&shown.wall, &shown.sheet) }
                        }
                    },
                }
            }
                }
            }
        }
    }
}

/// Headline numbers from the designed wall, above the calculation tabs.
#[component]
fn ResultOutputs(result: RetainingWallResult) -> Element {
    let r = &result.sheet;
    rsx! {
        div { class: "eng-strip",
            EngineerOutput {
                label: "Lateral coefficient K",
                value: r.k,
                summary: "Lateral pressure coefficient used for the designed wall.",
            }
            EngineerOutput {
                label: "Base soil pressure",
                unit: "psf",
                value: r.p_soil,
                summary: "Soil pressure at the base of the wall.",
            }
            EngineerOutput {
                label: "Surcharge pressure",
                unit: "psf",
                value: r.p_sur,
                summary: "Horizontal pressure from surcharge on the retained soil.",
            }
            EngineerOutput {
                label: "Top reaction",
                unit: "lb/ft",
                value: r.r_top,
                summary: "Service reaction at the top support, per foot of wall.",
            }
            EngineerOutput {
                label: "Base reaction",
                unit: "lb/ft",
                value: r.r_bot,
                summary: "Service reaction at the base, per foot of wall.",
            }
            EngineerOutput {
                label: "Maximum moment",
                unit: "lb-ft/ft",
                value: r.m_max,
                summary: "Service maximum span moment, per foot of wall.",
            }
            if r.cant.is_none() && r.magnifier > 0.0 {
                EngineerOutput {
                    label: "Factored span moment with P–Δ",
                    unit: "lb-ft/ft",
                    value: r.mu_span,
                    summary: "M_u = M_ua × δ for the governing combination (ACI 318-19 11.8.3.1). The maximum moment above is first-order and service.",
                }
                EngineerOutput {
                    label: "P–Δ magnifier δ",
                    value: r.magnifier,
                    summary: "1 / [1 − 5 P_u ℓc² / (0.75 × 48 E_c I_cr)] for the governing combination. Grows with the axial load and the wall height.",
                }
            }
            if r.base_bar_top > 0.0 {
                EngineerOutput {
                    label: "Soil-face base bars stop at",
                    unit: "ft",
                    value: r.base_bar_top,
                    summary: "Height above the top of footing where the extra soil-face bars of the fixed base end (ACI 318-19 7.7.3).",
                }
            }
            EngineerOutput {
                label: "Bearing at heel",
                unit: "psf",
                value: r.q_heel,
                summary: "Service bearing pressure at the soil-side edge of the footing.",
            }
            EngineerOutput {
                label: "Bearing at toe",
                unit: "psf",
                value: r.q_toe,
                summary: "Service bearing pressure at the interior edge of the footing.",
            }
            if r.delta_pah > 0.0 {
                EngineerOutput {
                    label: "Seismic ΔP_AE",
                    unit: "lb/ft",
                    value: r.delta_pah,
                    summary: "Horizontal seismic earth-pressure increment, applied at 0.6H in seismic combinations.",
                }
            }
            if let Some(c) = r.cant.as_ref() {
                EngineerOutput {
                    label: "Earth thrust (horizontal)",
                    unit: "lb/ft",
                    value: c.pah,
                    summary: "Service earth thrust on the virtual back, horizontal component.",
                }
                EngineerOutput {
                    label: "FS overturning (governing)",
                    value: c.fs_ot_min,
                    summary: "Governing overturning safety factor over every service case.",
                }
                EngineerOutput {
                    label: "FS sliding (governing)",
                    value: c.fs_sl_min,
                    summary: "Governing sliding safety factor over every service case.",
                }
            }
        }
    }
}

#[component]
fn OnePageView(result: RetainingWallResult, chips: Vec<super::ratios::RatioChip>) -> Element {
    rsx! {
        div { class: "one-page",
            if result.sheet.steps.is_empty() {
                Banner { tone: Tone::Bad, message: "Enter valid criteria to run the analysis.".to_string() }
            } else {
                LeadDrawings { result: result.clone() }
                p { class: "muted", "{result.message}" }
                div { class: "ratio-row",
                    RatioChips { chips }
                }
                ResultOutputs { result: result.clone() }
                h3 { class: "group", "Free body diagram" }
                div { class: "svg", dangerous_inner_html: fbd_svg(&result.wall, &result.sheet) }
                div { class: "fbd-wrap", dangerous_inner_html: fbd_table_html(&result.wall, &result.sheet) }
                h3 { class: "group", "Reinforcement schedule" }
                div { class: "sched-wrap", dangerous_inner_html: schedule_html(&result.wall) }
            }
        }
    }
}

/// The loads on the wall and the section detail, shown first on the summaries.
#[component]
fn LeadDrawings(result: RetainingWallResult) -> Element {
    rsx! {
        h3 { class: "group", "Loads on the wall" }
        div { class: "svg", dangerous_inner_html: loads_svg(&result.wall, &result.sheet) }
        h3 { class: "group", "Section detail and design diagrams" }
        div { class: "svg", dangerous_inner_html: detail_svg(&result.wall, &result.sheet) }
    }
}

/// The worked steps in the shared shape, each under its group's title.
fn work_steps(r: &calc_retaining_wall::Results) -> Vec<WorkStep> {
    r.steps
        .iter()
        .map(|s| WorkStep {
            n: s.n.clone(),
            group: s.group.title_for(r.kind),
            title: s.title.clone(),
            formula: s.formula.clone(),
            subst: s.subst.clone(),
            result: s.result.clone(),
            refs: s
                .refs
                .iter()
                .map(|c| {
                    let q = if c.confirm { " (?)" } else { "" };
                    format!("{} {} — {}{q}", c.source.short(), c.loc, c.title)
                })
                .collect(),
            check: s.check.as_ref().map(|c| StepCheck { ok: c.ok, text: c.text.clone(), ratio: c.ratio }),
            note: s.note.clone(),
        })
        .collect()
}

/// The cited calculation sheet: the checks, then every step by group.
#[component]
fn CalcSheet(result: RetainingWallResult) -> Element {
    let r = &result.sheet;
    let checks: Vec<&Step> = r.steps.iter().filter(|s| s.check.is_some()).collect();
    let failing = checks
        .iter()
        .filter(|s| !s.check.as_ref().unwrap().ok)
        .count();
    let head: Vec<String> = ["Step", "Check", "Result", "D/C"].iter().map(|s| s.to_string()).collect();
    let rows: Vec<Vec<String>> = checks
        .iter()
        .map(|s| {
            let c = s.check.as_ref().unwrap();
            vec![
                s.n.clone(),
                s.title.clone(),
                c.text.clone(),
                c.ratio.map(ses_report::pct).unwrap_or_else(|| "—".into()),
            ]
        })
        .collect();
    rsx! {
        if r.steps.is_empty() {
            Banner { tone: Tone::Bad, message: "Enter valid criteria to run the analysis.".to_string() }
        } else {
            p { class: "muted",
                if failing == 0 { "All {checks.len()} checks are satisfied." } else { "{failing} of {checks.len()} checks are not satisfied." }
            }
            ResultTable { head, rows }
            StepList { steps: work_steps(r) }
            p { class: "muted", "(?) Bowles section confirmed against the 5th edition contents; the equation or table number should be checked against the printed copy." }
        }
    }
}

/// Feet and inches to the nearest half inch: 12'-6", 2'-0".
fn ft_in(ft: f64) -> String {
    let total = (ft * 24.0).round() / 2.0;
    let feet = (total / 12.0).trunc();
    let inches = total - feet * 12.0;
    if inches.fract() == 0.0 {
        format!("{feet:.0}'-{inches:.0}\"")
    } else {
        format!("{feet:.0}'-{inches:.1}\"")
    }
}

fn num(x: f64) -> String {
    calc_retaining_wall::rebar::trim(x)
}

/// One row of the comparison: what, yours, optimized.
fn compare_rows(y: &Inputs, o: &Inputs, ys: &calc_retaining_wall::Results, os: &calc_retaining_wall::Results) -> Vec<(String, String, String)> {
    let cant = y.kind == WallType::Cantilever;
    let mut rows: Vec<(String, String, String)> = vec![];
    let mut row = |what: &str, f: &dyn Fn(&Inputs) -> String| {
        rows.push((what.to_string(), f(y), f(o)));
    };
    row("Stem thickness", &|d| format!("{} in.", num(d.wall.thickness)));
    if cant {
        row("Stem curtains", &|d| d.wall.curtain.name().to_string());
    }
    row("Footing width", &|d| ft_in(d.footing.width));
    row("Footing thickness", &|d| format!("{} in.", num(d.footing.thickness)));
    row("Past the soil face (heel)", &|d| format!("{} in.", num(d.footing.heel)));
    row(if cant { "Toe" } else { "Past the interior face" }, &|d| {
        format!("{} in.", num(d.footing.width * 12.0 - d.footing.heel - d.wall.thickness))
    });
    row("Vertical bars, soil face", &|d| d.wall.vert_outside.label());
    if !cant || y.wall.curtain.is_double() || o.wall.curtain.is_double() {
        row(if cant { "Vertical bars, exposed face" } else { "Vertical bars, interior face" }, &|d| {
            if cant && d.wall.curtain.single() { "—".into() } else { d.wall.vert_inside.label() }
        });
    }
    if y.wall.base_bars.is_some() || o.wall.base_bars.is_some() {
        row("Extra base bars, soil face", &|d| d.wall.base_bars.map(|l| l.label()).unwrap_or_else(|| "—".into()));
    }
    row("Horizontal bars", &|d| d.wall.horiz.label());
    row("Footing bottom bars", &|d| d.footing.bars.label());
    if cant {
        row("Footing top (heel) bars", &|d| d.footing.top_bars.label());
    }
    row("Footing longitudinal", &|d| format!("{} {}", d.footing.long_count, d.footing.long_bar.label()));
    row("Concrete", &|d| {
        format!("{:.2} ft³/ft", d.wall.thickness / 12.0 * d.wall.height + d.footing.width * d.footing.thickness / 12.0)
    });
    row("Reinforcing steel", &|d| format!("{:.1} lb/ft", calc_retaining_wall::steel_weight(d)));
    // Demand / capacity, by the governing chips of each sheet.
    let yc = retaining_wall_ratios(ys);
    let oc = retaining_wall_ratios(os);
    let mut labels: Vec<String> = yc.iter().map(|c| c.label.clone()).collect();
    for c in &oc {
        if !labels.contains(&c.label) {
            labels.push(c.label.clone());
        }
    }
    for l in labels {
        let pick = |cs: &[super::ratios::RatioChip]| {
            cs.iter()
                .find(|c| c.label == l)
                .map(|c| format!("{}{}", c.percent(), if c.bad() { " ✗" } else { "" }))
                .unwrap_or_else(|| "—".into())
        };
        rows.push((format!("D/C {l}"), pick(&yc), pick(&oc)));
    }
    rows
}

/// Your design and the designer's, side by side: sizes, bars, D/C ratios.
/// Your sizes are never changed by the designer; "Use optimized sizes"
/// copies the designer's stem and footing into your inputs.
#[component]
fn DesignCompare(
    yours: RetainingWallResult,
    optimized: calc_retaining_wall::DesignOption,
    on_adopt: EventHandler<()>,
) -> Element {
    let rows = compare_rows(&yours.wall, &optimized.wall, &yours.sheet, &optimized.sheet);
    let same_sizes = {
        let (a, b) = (&yours.wall, &optimized.wall);
        a.wall.thickness == b.wall.thickness
            && a.footing.width == b.footing.width
            && a.footing.thickness == b.footing.thickness
            && a.footing.heel == b.footing.heel
    };
    let status = |ok: bool, sheet: &calc_retaining_wall::Results| {
        let n = sheet
            .steps
            .iter()
            .filter(|s| s.check.as_ref().is_some_and(|c| !c.ok))
            .count();
        if ok {
            "Passes".to_string()
        } else if n > 0 {
            format!("Fails {n} check{}", if n == 1 { "" } else { "s" })
        } else {
            "No design".to_string()
        }
    };
    let ys = status(yours.designed, &yours.sheet);
    let os = status(optimized.designed, &optimized.sheet);
    rsx! {
        Pod { collapsible: true, stack: true, title: "Your design and the optimized design",
            note: "Your design keeps the stem and footing you entered and the bars you fixed; the designer picks only the bars left on Designer. The optimized design is the designer's lightest wall for the same criteria. The sheet and the ratio chips are for your design.".to_string(),
            Wide {
                table { class: "checks compare",
                    thead {
                        tr { th { "" } th { "Your design" } th { "Optimized" } }
                    }
                    tbody {
                        tr { class: if yours.designed { "" } else { "ng" },
                            td { strong { "Status" } }
                            td { strong { "{ys}" } }
                            td { "{os}" }
                        }
                        for (what, y, o) in rows {
                            tr { key: "{what}", class: if y != o { "diff" } else { "" },
                                td { "{what}" }
                                td { class: "num", "{y}" }
                                td { class: "num", "{o}" }
                            }
                        }
                    }
                }
                p { class: "muted", "{yours.message}" }
                if !optimized.designed {
                    p { class: "muted", "Optimized: {optimized.message}" }
                }
                Commands {
                    Button {
                        small: true,
                        disabled: same_sizes || !optimized.designed,
                        onclick: move |_| on_adopt.call(()),
                        "Use optimized sizes"
                    }
                }
            }
        }
    }
}

fn retaining_columns() -> Vec<LoadColumn> {
    vec![
        LoadColumn { id: "dead", label: "D", unit: "" },
        LoadColumn { id: "live", label: "L", unit: "" },
        LoadColumn { id: "roof_live", label: "Lr", unit: "" },
        LoadColumn { id: "snow", label: "S", unit: "" },
        LoadColumn { id: "wind", label: "W", unit: "" },
        LoadColumn { id: "seismic", label: "E", unit: "" },
    ]
}

fn retaining_places() -> Vec<LoadPlaceOpt> {
    vec![
        LoadPlaceOpt { id: "WallTop", label: "Top of wall (plf)" },
        LoadPlaceOpt { id: "Backfill", label: "Backfill (psf)" },
    ]
}

fn kind_id(kind: LoadKind) -> &'static str {
    match kind {
        LoadKind::Dead => "dead",
        LoadKind::Live => "live",
        LoadKind::RoofLive => "roof_live",
        LoadKind::Snow => "snow",
    }
}

fn shown_retaining(lines: &[LoadLine]) -> Vec<TypedLoad> {
    lines.iter().map(|l| {
        let mut t = TypedLoad::default();
        t.label = l.title.clone();
        t.place = match l.place {
            LoadPlace::WallTop => "WallTop".into(),
            LoadPlace::Backfill => "Backfill".into(),
        };
        t.source = l.source.clone();
        t.surface_id = l.surface_id.clone();
        t.diaphragm_id = l.diaphragm_id.clone();
        t.line = l.line.clone();
        t.width_ft = l.width_ft;
        t.cases = if l.cases.is_empty() {
            vec![CaseAmount::new(kind_id(l.kind), l.value, l.place.unit())]
        } else {
            l.cases.clone()
        };
        t
    }).collect()
}

fn store_retaining(loads: Vec<TypedLoad>) -> Vec<LoadLine> {
    loads.into_iter().map(|t| {
        let place = if t.place == "Backfill" {
            LoadPlace::Backfill
        } else {
            LoadPlace::WallTop
        };
        let mut line = LoadLine::new(&t.label, LoadKind::Dead, place, 0.0);
        line.source = t.source;
        line.surface_id = t.surface_id;
        line.diaphragm_id = t.diaphragm_id;
        line.line = t.line;
        line.width_ft = t.width_ft;
        line.cases = t.cases;
        line
    }).collect()
}
