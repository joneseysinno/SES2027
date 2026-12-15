//! Wood column / post workbench. Inputs come from the method's schema. The
//! results page puts your column and the optimizer's side by side (with
//! "Use optimized"), then the capacity curve, every combination, the
//! worked steps, and the sizing table.

use calc_members::wood_column::{
    ColumnOption, ColumnPick, ID, WoodColumnCalc, WoodColumnInput, WoodColumnResult, capacity,
    check_and_optimize, check_column, governing, schema, size_options, views,
};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc::loads::TypedLoad;
use ses_calc_ui::{CalcForm, SketchView};
use ses_report::svg::sketch_html;
use ses_ui::{
    Banner, KeyValue, Page, Pod, Tone, Wide, bump_generation, use_page_generation, use_principal,
    use_sheet,
};
use suite_analysis::dto::RunDto;

use super::history::HistoryRestore;
use super::load_entry::{LoadColumn, LoadEntries};
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::chips;
use super::report::{SheetDoc, work_steps};
use super::result_views::{
    ResultsPage, AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultTable, StepList, Verdict,
};

const REVIEW_NOTICE: &str = "Lumber, timber and SCL values come from the code library (NDS Supplement Tables 4A to 4D, Weyerhaeuser TJ-9020 and Boise Cascade ESR-1040). Rows still marked ? there are listed on Analysis › Codes; check those against your printed copy and the maker's current literature.";

#[component]
pub fn WoodColumnWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Wood column / post", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(WoodColumnInput::default);
    let schema = use_hook(schema);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<WoodColumnInput> = seed.as_ref().and_then(|r| serde_json::from_value(r.input.clone()).ok());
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
            if let Ok(parsed) = serde_json::from_value::<WoodColumnInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let asce7 = super::criteria_save::use_project_asce7();
    let preview = use_sheet(generation, move || check_and_optimize(&WoodColumnInput { asce7: asce7(), ..inp() }));
    let i = inp();
    let live: Option<WoodColumnResult> = preview().ok();
    let preview_error = preview().err();
    let gov = live.as_ref().map(governing).unwrap_or_default();
    let ratio_chips = chips(gov.clone());
    let options = use_memo(move || size_options(&WoodColumnInput { asce7: asce7(), ..inp() }));
    let work = live.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    let doc = {
        let input = serde_json::to_value(&i).unwrap_or_default();
        SheetDoc::new(&WoodColumnCalc, &(save.title)(), input)
            .governing(gov.clone(), live.as_ref().map(|r| r.passes))
            .steps(work.clone())
            .warnings(live.as_ref().map(|r| r.notes.clone()).unwrap_or_default())
            .linked(save.locked())
            .engineer(&engineer)
    };
    let optimized: Option<(ColumnOption, WoodColumnResult)> = live
        .as_ref()
        .and_then(|r| r.optimized.clone())
        .and_then(|o| check_column(&WoodColumnInput { asce7: asce7(), ..i.with_pick(&o.pick) }).ok().map(|r| (o, r)));

    let on_commit = {
        let save = save.clone();
        move |_| save.commit()
    };
    let mut use_pick = move |p: ColumnPick| {
        let next = inp.peek().with_pick(&p);
        inp.set(next);
        bump_generation(generation);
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
                extras: load_extras(inp, &i),
                on_edit: move |(path, val): (String, serde_json::Value)| {
                    let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                    WoodColumnCalc.edit(&mut v, &path, val);
                    if let Ok(next) = serde_json::from_value::<WoodColumnInput>(v) {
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
                        let live = live.clone();
                        let doc = doc.clone();
                        let i = i.clone();
                        move |_| {
                            if let Some(result) = live.clone() {
                                print_html(&doc.report(|r| report_body(r, &i, &result)));
                            }
                        }
                    },
                    audit: Some(doc.clone()),
                }
            },
            if let Some(e) = preview_error.clone() {
                Banner { tone: Tone::Bad, message: e }
            }
            if let Some(result) = live.clone() {
                Pod { collapsible: true, stack: true, title: "Result",
                    Wide {
                        Verdict { passes: Some(result.passes), subject: result.section.label.clone() }
                        RatioChips { chips: ratio_chips.clone() }
                        KeyValue { rows: summary_rows(&result) }
                        for (k, note) in result.notes.iter().enumerate() {
                            Banner { key: "{k}", tone: Tone::Info, message: note.clone() }
                        }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Your design and the optimized design",
                    Wide {
                        Compare { yours: result.clone(), optimized: optimized.clone() }
                        if let Some((o, _)) = optimized.clone() {
                            if o.pick != i.pick() {
                                button {
                                    class: "btn",
                                    r#type: "button",
                                    onclick: move |_| use_pick(o.pick.clone()),
                                    "Use optimized: {o.label}"
                                }
                            } else {
                                p { class: "muted", "Your column is already the smallest of its kind that passes." }
                            }
                        }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Allowable load against height",
                    Wide {
                        SketchView { sketch: capacity(&i, Some(&result)), on_pick: move |_: String| {} }
                        p { class: "muted",
                            "P′ is Fc′·A for D + L (CD = 1.0). Left of the knee the column crushes; to the right it buckles, and capacity falls with the square of the slenderness. The tallest height that still carries these loads is {result.max_height_ft:.2} ft."
                        }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Load combinations (ASD)",
                    Wide { ComboTable { result: result.clone() } }
                }
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.clone() } }
                }
            }
            Pod { collapsible: true, stack: true, title: "Sizing table",
                Wide {
                    p { class: "muted",
                        "The same height, loads and conditions on common posts: the smallest that pass in each family, or the strongest if none passes. Set the widest size on the Member pod to keep to a wall. Use puts the section on the sheet."
                    }
                    SizingTable { options: options(), current: i.pick(), on_use: move |o: ColumnOption| use_pick(o.pick) }
                }
            }
        }
    }
}

fn pct(r: f64) -> String {
    if r.is_finite() { format!("{:.0}%", r * 100.0) } else { "—".into() }
}

fn n0(x: f64) -> String {
    let r = x.round() as i64;
    let s = r.abs().to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if r < 0 { format!("-{out}") } else { out }
}

fn summary_rows(r: &WoodColumnResult) -> Vec<(String, String)> {
    let f = &r.factors;
    let mut rows = vec![
        ("Section".into(), r.section.label.clone()),
        ("b × d".into(), format!("{:.3} × {:.3} in, A = {:.2} in²", r.section.b, r.section.d, r.section.area)),
        ("Values from".into(), f.source.clone()),
        (
            "Loads (service)".into(),
            format!("D {} · L {} · S {} · Lr {} · W {} · E {} lb", n0(r.by_case[0]), n0(r.by_case[1]), n0(r.by_case[2]), n0(r.by_case[3]), n0(r.by_case[4]), n0(r.by_case[5])),
        ),
        ("Slenderness".into(), format!("ℓe/d strong {:.1}, weak {:.1}: the {} axis buckles (Ke = {:.2})", f.slender_strong, f.slender_weak, f.buckles, f.ke)),
        ("P′ (D + L)".into(), format!("{} lb", n0(r.p_allow_lb))),
        ("Tallest that passes".into(), format!("{:.2} ft", r.max_height_ft)),
    ];
    for it in &r.items {
        let text = match it.unit.as_str() {
            "psi" => format!("{} / {} psi = {} ({})", n0(it.demand), n0(it.capacity), pct(it.ratio), it.combo),
            _ => format!("{:.2} / {:.2} = {} ({})", it.demand, it.capacity, pct(it.ratio), it.combo),
        };
        rows.push((it.name.clone(), text));
    }
    rows
}

/// Your column and the optimizer's, line by line.
#[component]
fn Compare(yours: WoodColumnResult, optimized: Option<(ColumnOption, WoodColumnResult)>) -> Element {
    let Some((_, o)) = optimized else {
        return rsx! { p { class: "muted", "No section in the sizing families carries these loads: shorten the column, brace it, or split the load." } };
    };
    let item = |r: &WoodColumnResult, name: &str| r.items.iter().find(|x| x.name == name).map(|x| pct(x.ratio)).unwrap_or("—".into());
    let mut rows = vec![
        vec!["Section".into(), yours.section.label.clone(), o.section.label.clone()],
        vec!["Area, in²".into(), format!("{:.2}", yours.section.area), format!("{:.2}", o.section.area)],
        vec!["P′ (D + L), lb".into(), n0(yours.p_allow_lb), n0(o.p_allow_lb)],
        vec!["Tallest that passes, ft".into(), format!("{:.2}", yours.max_height_ft), format!("{:.2}", o.max_height_ft)],
    ];
    for name in calc_members::wood_column::GOVERNING {
        rows.push(vec![name.to_string(), item(&yours, name), item(&o, name)]);
    }
    rows.push(vec!["Governing".into(), pct(yours.ratio), pct(o.ratio)]);
    rsx! {
        ResultTable { head: vec!["".to_string(), "Your design".to_string(), "Optimized".to_string()], rows }
        p { class: "muted",
            "The optimizer keeps your species, grade, height, loads and conditions, tries every size in the sizing families, and picks the smallest area that passes, of your kind first."
        }
    }
}

fn combo_rows(r: &WoodColumnResult) -> (Vec<String>, Vec<Vec<String>>, Option<usize>) {
    let head = ["Combination", "CD", "P, lb", "M, in·lb", "CP", "fc / Fc′", "Ratio"].iter().map(|s| s.to_string()).collect();
    let rows = r
        .combos
        .iter()
        .map(|c| vec![c.name.clone(), format!("{:.2}", c.cd), n0(c.p), n0(c.m), format!("{:.3}", c.cp), format!("{} / {}", n0(c.fc), n0(c.fc_adj)), pct(c.ratio)])
        .collect();
    let strong = r.combos.iter().enumerate().max_by(|a, b| a.1.ratio.total_cmp(&b.1.ratio)).map(|x| x.0);
    (head, rows, strong)
}

#[component]
fn ComboTable(result: WoodColumnResult) -> Element {
    let (head, rows, strong) = combo_rows(&result);
    rsx! {
        ResultTable { head, rows, strong }
        p { class: "muted",
            "CP changes by combination because Fc* carries the combination's CD: a snow load (CD 1.15) raises Fc* and so lowers CP a little."
        }
    }
}

#[component]
fn SizingTable(options: Vec<ColumnOption>, current: ColumnPick, on_use: EventHandler<ColumnOption>) -> Element {
    rsx! {
        table { class: "rs-table",
            thead { tr { th { "Family" } th { class: "l", "Section" } th { "Ratio" } th { "Governs" } th { "Area, in²" } th { "" } } }
            tbody {
                for (k, o) in options.iter().enumerate() {
                    tr { key: "{k}",
                        td { "{o.family}" }
                        td { class: "l", "{o.label}" }
                        td { class: if o.ratio > 1.0 { "bad" } else { "ok" }, {pct(o.ratio)} }
                        td { "{o.governs}" }
                        td { "{o.area:.2}" }
                        td {
                            if o.pick == current {
                                span { class: "muted", "on sheet" }
                            } else {
                                button {
                                    class: "btn small",
                                    r#type: "button",
                                    onclick: {
                                        let o = o.clone();
                                        move |_| on_use.call(o.clone())
                                    },
                                    "Use"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn report_body(rep: &mut ses_report::Report, i: &WoodColumnInput, r: &WoodColumnResult) {
    rep.h2("Summary");
    rep.kv(&summary_rows(r));
    rep.h2("Allowable load against height");
    rep.raw(&format!(r#"<div class="fig">{}</div>"#, sketch_html(&capacity(i, Some(r)))));
    rep.h2("Load combinations (ASD)");
    let (head, rows, strong) = combo_rows(r);
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    rep.table(&head, &rows, strong);
    if let Some(o) = &r.optimized {
        rep.h2("Optimized");
        rep.kv(&[("Smallest that passes".into(), format!("{} ({}, governs {})", o.label, pct(o.ratio), o.governs))]);
    }
}

fn psf_columns() -> Vec<LoadColumn> {
    vec![
        LoadColumn { id: "dead", label: "D", unit: "psf" },
        LoadColumn { id: "live", label: "L", unit: "psf" },
        LoadColumn { id: "snow", label: "S", unit: "psf" },
        LoadColumn { id: "roof_live", label: "Lr", unit: "psf" },
    ]
}

fn lb_columns() -> Vec<LoadColumn> {
    vec![
        LoadColumn { id: "dead", label: "D", unit: "lb" },
        LoadColumn { id: "live", label: "L", unit: "lb" },
        LoadColumn { id: "snow", label: "S", unit: "lb" },
        LoadColumn { id: "roof_live", label: "Lr", unit: "lb" },
        LoadColumn { id: "wind", label: "W", unit: "lb" },
        LoadColumn { id: "seismic", label: "E", unit: "lb" },
    ]
}

/// The two load tables on the Axial loads pod, and the load that came
/// along the flow, read-only.
pub(crate) fn area_and_point_tables(
    areas: Vec<TypedLoad>,
    points: Vec<TypedLoad>,
    flow: Option<String>,
    on_areas: EventHandler<Vec<TypedLoad>>,
    on_points: EventHandler<Vec<TypedLoad>>,
) -> Element {
    rsx! {
        if let Some(flow) = flow {
            p { class: "muted", "From the members above (force flow): {flow}" }
        }
        p { "Tributary areas" }
        LoadEntries {
            loads: areas,
            columns: psf_columns(),
            show_width: true,
            show_height: true,
            height_label: Some("Length (ft)".to_string()),
            on_change: move |l: Vec<TypedLoad>| on_areas.call(l),
        }
        p { "Point loads" }
        LoadEntries {
            loads: points,
            columns: lb_columns(),
            on_change: move |l: Vec<TypedLoad>| on_points.call(l),
        }
    }
}

pub(crate) fn flow_text(loads: &ses_check::CaseLoads) -> Option<String> {
    if loads.loads.is_empty() {
        return None;
    }
    Some(
        loads
            .loads
            .iter()
            .map(|l| format!("{} {} lb", l.case.symbol(), n0(l.axial)))
            .collect::<Vec<_>>()
            .join(" · "),
    )
}

fn load_extras(mut inp: Signal<WoodColumnInput>, i: &WoodColumnInput) -> Vec<(String, Element)> {
    vec![(
        "loads".into(),
        area_and_point_tables(
            i.areas.clone(),
            i.axial.clone(),
            flow_text(&i.loads),
            EventHandler::new(move |l: Vec<TypedLoad>| inp.write().areas = l),
            EventHandler::new(move |l: Vec<TypedLoad>| inp.write().axial = l),
        ),
    )]
}
