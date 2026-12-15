//! Special concrete shear wall workbench. Inputs come from the method's
//! schema. The chips are the method's governing ratios.

use calc_concrete_lateral::{
    ID, LoadKind, LoadSource, SpecialShearwall, SpecialWallInput, SpecialWallResult, Step, WallLoad,
    detail_views, result_views, evaluate, governing, schedule, schema, views,
};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc::loads::{CaseAmount, TypedLoad};
use ses_calc_ui::{CalcForm, SketchView};
use ses_report::{pct, svg::view_html};
use ses_ui::{
    Banner, KeyValue, Page, Pod, Tone, Wide, bump_generation, use_get_when, use_page_generation,
    use_principal, use_project_scope, use_sheet,
};
use suite_analysis::client;
use suite_analysis::dto::*;

use super::history::HistoryRestore;
use super::load_entry::{LoadColumn, LoadEntries};
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::special_shearwall_ratios;
use super::report::{SheetDoc, work_steps};
use super::result_views::{
    ResultsPage, AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultTable, StepList, Verdict,
};

const REVIEW_NOTICE: &str = "Chapter 18 provisions on this sheet are flagged until they are checked against a printed ACI 318-19. The equations are our own; they are not the code text.";

const CSS: &str = r#"
.sw .basis { margin: 6px 0 0; padding: 6px 8px; border-left: 3px solid var(--line); background: var(--card); font-size: 11.5px; }
.sw .basis .chosen { font-weight: 600; font-size: 12px; }
.sw .basis .why { color: var(--muted); margin-top: 3px; }
.sw .basis .refs { list-style: none; margin: 3px 0 0; padding: 0; font-size: 11px; }
.sw .basis .refs li { display: flex; gap: 6px; flex-wrap: wrap; }
.sw .basis .refs .src { font-weight: 600; min-width: 60px; }
.sw .basis .bad { color: var(--bad); margin-top: 3px; }
"#;

#[component]
pub fn SpecialShearwallWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Special concrete shear wall", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(SpecialWallInput::starter);
    let schema = use_hook(schema);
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

    let asce7 = super::criteria_save::use_project_asce7();
    let preview = use_sheet(generation, move || {
        let input = SpecialWallInput { asce7: asce7(), ..inp() };
        let bound = diaphragms
            .read()
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .and_then(|list| list.as_ref())
            .map(|list| {
            let mut map = serde_json::Map::new();
            for run in list.iter().filter(|r| r.calculator == "wood_diaphragm") {
                map.insert(run.id.to_string(), run.result.clone());
            }
            serde_json::Value::Object(map)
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
    let work = live_result.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    let doc = SheetDoc::new(&SpecialShearwall, &(save.title)(), serde_json::to_value(&i).unwrap_or_default())
        .governing(gov.clone(), live_result.as_ref().map(|r| r.passes))
        .steps(work.clone())
        .work_from(&SpecialShearwall, &live_result.as_ref().map(|r| serde_json::to_value(r).unwrap_or_default()).unwrap_or_default())
        .warnings(live_result.as_ref().map(|r| r.warnings.clone()).unwrap_or_default())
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
            div { class: "sw",
                style { {CSS} }
                CalcForm {
                    schema: schema.clone(),
                    locked: save.locked(),
                    uses: save.uses(),
                    value: serde_json::to_value(&i).unwrap_or_default(),
                    governing: gov,
                    views: views(&i),
                    steps: work.clone(),
                    extras: {
                        let mut extras = design_extras(live_result.as_ref());
                        extras.insert(0, (
                            "loading".into(),
                            rsx! {
                                LoadEntries {
                                    loads: shown_wall(&i),
                                    columns: wall_columns(),
                                    span_ft: i.lw_ft,
                                    show_width: true,
                                    show_height: true,
                                    refresh: wall_refresh(&i),
                                    on_change: move |loads: Vec<TypedLoad>| {
                                        let mut next = inp.peek().clone();
                                        apply_wall(&mut next, loads);
                                        inp.set(next);
                                        bump_generation(generation);
                                    },
                                }
                            },
                        ));
                        extras
                    },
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
        ResultsPage {
            method: doc.method.clone(),
            steps: doc.steps.clone(),
            title: "Results",
            commands: rsx! {
                PrintCommand {
                    on_print: {
                        let live = live_result.clone();
                        let doc = doc.clone();
                        let input = i.clone();
                        move |_| {
                            if let Some(result) = live.clone() {
                                print_html(&doc.report(|rep| report_body(rep, &input, &result)));
                            }
                        }
                    },
                    audit: Some(doc.clone()),
                }
            },
            div { class: "sw",
                Pod { collapsible: true, stack: true, title: "Result",
                    Wide {
                        if let Some(e) = preview_error.clone() {
                            Banner { tone: Tone::Bad, message: e }
                        }
                        if let Some(result) = live_result.clone() {
                            WallResult { result }
                        }
                    }
                }
                if let Some(result) = live_result.clone() {
                    Pod { collapsible: true, stack: true, title: "Drawings and bar schedule",
                        Wide { WallPictures { input: i.clone(), result } }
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
                    div { class: "bad",
                        strong { "NOT OK " }
                        span { "{c.text}" }
                        if let Some(x) = c.ratio { em { " D/C = {x:.2}" } }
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
fn WallResult(result: SpecialWallResult) -> Element {
    let (head, rows) = combo_rows(&result);
    let (shead, srows) = segment_rows(&result);
    rsx! {
        Verdict { passes: Some(result.passes), subject: "Special structural wall, ACI 318-19 §18.10" }
        for w in result.warnings.iter() {
            Banner { tone: Tone::Warn, message: w.clone() }
        }
        KeyValue { rows: summary_rows(&result) }
        ResultTable { head, rows }
        if !srows.is_empty() {
            h3 { class: "rs-group", "Piers and lintels" }
            ResultTable { head: shead, rows: srows }
        }
        if !result.point_loads.is_empty() {
            h3 { class: "rs-group", "Point loads (11.2.3.1, 11.5.3.1, 22.8)" }
            ResultTable { head: strings(&POINT_HEAD), rows: point_rows(&result) }
        }
    }
}

fn strings(head: &[&str]) -> Vec<String> {
    head.iter().map(|s| s.to_string()).collect()
}

const COMBO_HEAD: [&str; 10] = [
    "Combination", "Pu, kip", "Mu, kip-ft", "Vu, kip", "φMn, kip-ft", "φVn, kip", "Flexure",
    "Shear", "Boundary", "Edge (18.10.6)",
];

fn combo_rows(r: &SpecialWallResult) -> (Vec<String>, Vec<Vec<String>>) {
    let rows = r
        .combos
        .iter()
        .map(|c| {
            vec![
                c.name.clone(),
                format!("{:.1}", c.pu_kips),
                format!("{:.1}", c.mu_kip_ft),
                format!("{:.1}", c.vu_kips),
                format!("{:.1}", c.phi_mn_kip_ft),
                format!("{:.1}", c.phi_vn_kips),
                pct(c.flexure_ratio),
                pct(c.shear_ratio),
                pct(c.boundary_ratio),
                need_text(&c.boundary_need).to_string(),
            ]
        })
        .collect();
    (strings(&COMBO_HEAD), rows)
}

const SEGMENT_HEAD: [&str; 14] = [
    "Segment", "Shape", "Vu, kip", "Mu, kip-ft", "Pu, kip", "Gravity, kip", "Case", "τ, psi", "σ max, psi",
    "σ min, psi", "Flexure", "Shear", "Edge σ/0.2f′c", "One curtain",
];

fn segment_rows(r: &SpecialWallResult) -> (Vec<String>, Vec<Vec<String>>) {
    let rows = r
        .segments
        .iter()
        .map(|s| {
            vec![
                s.name.clone(),
                s.shape.clone(),
                format!("{:.1}", s.vu_kips),
                format!("{:.1}", s.mu_kip_ft),
                format!("{:.1}", s.pu_kips),
                format!("{:.1}", s.gravity_kips),
                s.case.clone(),
                format!("{:.1}", s.shear_stress_psi),
                format!("{:.0}", s.sigma_max_psi),
                format!("{:.0}", s.sigma_min_psi),
                pct(s.flexure_ratio),
                pct(s.shear_ratio),
                pct(s.edge_ratio),
                pct(s.curtain_ratio),
            ]
        })
        .collect();
    (strings(&SEGMENT_HEAD), rows)
}

const POINT_HEAD: [&str; 9] = [
    "Point load", "x, ft", "Combination", "Pu, kip", "be, in", "φPn, kip", "Wall", "φBn, kip",
    "Bearing",
];

fn point_rows(r: &SpecialWallResult) -> Vec<Vec<String>> {
    r.point_loads
        .iter()
        .map(|p| {
            vec![
                p.name.clone(),
                format!("{:.2}", p.x_ft),
                p.combo.clone(),
                format!("{:.1}", p.pu_kips + p.pu_wall_kips),
                format!("{:.1}", p.be_in),
                format!("{:.1}", p.phi_pn_kips),
                pct(p.axial_ratio),
                format!("{:.1}", p.phi_bn_kips),
                pct(p.bearing_ratio),
            ]
        })
        .collect()
}

const SCHEDULE_HEAD: [&str; 5] = ["Mark", "Bar", "Count or spacing", "Length", "Where"];

fn schedule_rows(input: &SpecialWallInput) -> Vec<Vec<String>> {
    schedule(input)
        .into_iter()
        .map(|row| vec![row.mark, row.bar, row.how, row.length, row.place])
        .collect()
}

/// The drawings the result page shows: the detail views with the result
/// pictures placed before the bar schedule.
fn wall_pictures(input: &SpecialWallInput, result: &SpecialWallResult) -> Vec<ses_calc::sketch::View> {
    let input = input.with_design(&result.design);
    let mut pictures = detail_views(&input);
    // The old jamb sketch is replaced by the result pictures' plan at the jamb.
    pictures.retain(|v| v.id != "jamb");
    let schedule_at = pictures.iter().position(|v| v.id == "schedule").unwrap_or(pictures.len());
    for (k, v) in result_views(&input, result).into_iter().enumerate() {
        pictures.insert(schedule_at + k, v);
    }
    pictures
}

/// The sheet's own part of the printed report, between the shared parts.
fn report_body(rep: &mut ses_report::Report, input: &SpecialWallInput, r: &SpecialWallResult) {
    rep.banner("warn", REVIEW_NOTICE);
    rep.h2("Summary");
    rep.kv(&summary_rows(r));
    rep.h2("Load combinations");
    let (head, rows) = combo_rows(r);
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    rep.table(&head, &rows, None);
    if !r.segments.is_empty() {
        rep.h2("Piers and lintels");
        let (head, rows) = segment_rows(r);
        let head: Vec<&str> = head.iter().map(String::as_str).collect();
        rep.table(&head, &rows, None);
    }
    if !r.point_loads.is_empty() {
        rep.h2("Point loads");
        rep.table(&POINT_HEAD, &point_rows(r), None);
    }
    rep.h2("Drawings");
    for v in wall_pictures(input, r) {
        rep.raw(&view_html(&v));
    }
    rep.h2("Bar schedule");
    rep.table(&SCHEDULE_HEAD, &schedule_rows(&input.with_design(&r.design)), None);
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
fn WallPictures(input: SpecialWallInput, result: SpecialWallResult) -> Element {
    let pictures = wall_pictures(&input, &result);
    let rows = schedule_rows(&input.with_design(&result.design));
    rsx! {
        for v in pictures {
            div { class: "rs-group", "{v.title}" }
            SketchView { sketch: v.sketch.clone(), on_pick: move |_: String| {} }
        }
        div { class: "rs-group", "Bar schedule" }
        ResultTable { head: strings(&SCHEDULE_HEAD), rows }
    }
}

fn wall_columns() -> Vec<LoadColumn> {
    vec![
        LoadColumn { id: "wind", label: "W", unit: "kips" },
        LoadColumn { id: "seismic", label: "E", unit: "kips" },
        LoadColumn { id: "earth", label: "H", unit: "kips" },
    ]
}

fn legacy_diaphragm(i: &SpecialWallInput) -> bool {
    i.load_source == LoadSource::Diaphragm && !i.loads.iter().any(|l| l.source == "diaphragm")
}

fn wall_refresh(i: &SpecialWallInput) -> bool {
    !legacy_diaphragm(i)
}

fn shown_wall(i: &SpecialWallInput) -> Vec<TypedLoad> {
    let mut rows: Vec<TypedLoad> = i.loads.iter().map(wall_row).collect();
    if legacy_diaphragm(i) {
        let mut t = TypedLoad::default();
        t.source = "diaphragm".into();
        t.diaphragm_id = i.diaphragm_id.clone();
        t.line = i.line_label.clone();
        t.label = if i.line_label.trim().is_empty() {
            "Diaphragm".into()
        } else {
            format!("Line {}", i.line_label.trim())
        };
        rows.insert(0, t);
    }
    rows
}

fn wall_row(l: &WallLoad) -> TypedLoad {
    let mut t = TypedLoad::default();
    t.label = l.name.clone();
    t.height_ft = l.height_ft;
    t.source = if l.source.is_empty() { "entered".into() } else { l.source.clone() };
    t.surface_id = l.surface_id.clone();
    t.diaphragm_id = l.diaphragm_id.clone();
    t.line = l.line.clone();
    t.width_ft = l.width_ft;
    t.cases = if l.cases.is_empty() {
        vec![CaseAmount::new(l.kind.id(), l.kips, "kips")]
    } else {
        l.cases.clone()
    };
    t
}

fn apply_wall(inp: &mut SpecialWallInput, loads: Vec<TypedLoad>) {
    inp.load_source = LoadSource::Point;
    inp.diaphragm_id.clear();
    inp.line_label.clear();
    inp.loads = loads.into_iter().map(typed_wall).collect();
}

fn typed_wall(t: TypedLoad) -> WallLoad {
    let kind = t
        .cases
        .iter()
        .find_map(|c| LoadKind::from_id(&c.load))
        .unwrap_or(LoadKind::Wind);
    let kips = t
        .cases
        .iter()
        .find(|c| c.load == kind.id())
        .map(|c| c.value)
        .unwrap_or(0.0);
    WallLoad {
        name: t.label,
        kind,
        kips,
        height_ft: t.height_ft,
        source: t.source,
        surface_id: t.surface_id,
        diaphragm_id: t.diaphragm_id,
        line: t.line,
        width_ft: t.width_ft,
        cases: t.cases,
    }
}
