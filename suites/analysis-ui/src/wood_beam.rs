//! Wood beam and header workbench. Inputs come from the method's schema;
//! the results page shows the verdict, the shear/moment/deflection
//! diagrams, every combination, reactions by case for the post or footing
//! below, the worked steps, and a sizing table whose rows can be put back
//! on the sheet.

use calc_members::wood_beam::{
    ID, SizeOption, WoodBeamCalc, WoodBeamInput, WoodBeamResult, check_beam, choice_of, diagrams,
    governing, schema, size_options, views, work_steps,
};
use ses_calc_store::dto::AlternatesState;
use ses_ui::Doc;
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc::loads::{CaseAmount, TypedLoad};
use ses_wood::beam::{LineLoad, PointLoad};
use ses_calc::work::WorkStep;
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
use super::ratios::{RatioChip, chips};
use super::report::SheetDoc;
use super::result_views::{
    ResultsPage, AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultTable, StepList, Verdict,
};

const REVIEW_NOTICE: &str = "Lumber, timber and SCL values come from the code library (NDS Supplement Tables 4A to 4D, Weyerhaeuser TJ-9020 and Boise Cascade ESR-1040). Rows still marked ? there are listed on Analysis › Codes; check those against your printed copy and the maker's current literature.";

#[component]
pub fn WoodBeamWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Wood beam / header", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(WoodBeamInput::default);
    let schema = use_hook(schema);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<WoodBeamInput> = seed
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
            if let Ok(parsed) = serde_json::from_value::<WoodBeamInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let asce7 = super::criteria_save::use_project_asce7();
    let preview = use_sheet(generation, move || check_beam(&WoodBeamInput { asce7: asce7(), ..inp() }));
    let i = inp();
    let live_result: Option<WoodBeamResult> = preview().ok();
    let preview_error = preview().err();
    let gov = live_result.as_ref().map(governing).unwrap_or_default();
    let ratio_chips = chips(gov.clone());
    let options = use_memo(move || size_options(&WoodBeamInput { asce7: asce7(), ..inp() }));
    let work: Vec<WorkStep> = live_result.as_ref().map(work_steps).unwrap_or_default();
    let engineer = use_principal().name;
    let alts = super::alternates::use_alternates((save.run_id)());
    let own_choice = choice_of(&i, &i.pick());
    let offer: Vec<(String, bool, f64)> = alts
        .as_ref()
        .and_then(|d| d.get())
        .map(|s| s.alternates.iter().filter(|a| a.choice != own_choice).map(|a| (a.label.clone(), a.passes, a.ratio)).collect())
        .unwrap_or_default();
    let doc = {
        let input = serde_json::to_value(&i).unwrap_or_default();
        let g = live_result.as_ref().map(governing).unwrap_or_default();
        let mut d = SheetDoc::new(&WoodBeamCalc, &(save.title)(), input)
            .governing(g, live_result.as_ref().map(|r| r.passes))
            .steps(work.clone())
            .work_from(&WoodBeamCalc, &live_result.as_ref().map(|r| serde_json::to_value(r).unwrap_or_default()).unwrap_or_default())
            .warnings(live_result.as_ref().map(|r| r.notes.clone()).unwrap_or_default())
            .linked(save.locked())
            .engineer(&engineer);
        for (k, (label, passes, ratio)) in offer.iter().enumerate() {
            let flag = if *passes { String::new() } else { ", no longer works".into() };
            d.work.key.insert((k + 1).min(d.work.key.len()), (format!("or (alternate {})", k + 1), format!("{label} ({}{flag})", pct(*ratio))));
        }
        d
    };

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
            CalcForm {
                schema: schema.clone(),
                locked: save.locked(),
                uses: save.uses(),
                value: serde_json::to_value(&i).unwrap_or_default(),
                governing: gov,
                views: views(&i),
                steps: work.clone(),
                extras: beam_load_extras(inp, &i),
                on_edit: move |(path, val): (String, serde_json::Value)| {
                    let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                    WoodBeamCalc.edit(&mut v, &path, val);
                    if let Ok(next) = serde_json::from_value::<WoodBeamInput>(v) {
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
                        let live = live_result.clone();
                        let doc = doc.clone();
                        let i = i.clone();
                        move |_| {
                            if let Some(result) = live.clone() {
                                let offer = offer.clone();
                                print_html(&doc.report(|r| report_body(r, &i, &result, &offer)));
                            }
                        }
                    },
                    audit: Some(doc.clone()),
                }
            },
            if let Some(e) = preview_error.clone() {
                Banner { tone: Tone::Bad, message: e }
            }
            if let Some(result) = live_result.clone() {
                Pod { collapsible: true, stack: true, title: "Result",
                    Wide {
                        BeamVerdict { result: result.clone(), chips: ratio_chips.clone() }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Contractor options",
                    note: "Other sections the contractor may use instead of this one. Each is checked again with this sheet's loads whenever it is read, and all of them show on the project's Schedules page under this mark.".to_string(),
                    Wide {
                        match alts.clone() {
                            Some(d) => rsx! { super::alternates::AlternatesList { doc: d, own: own_choice.clone() } },
                            None => rsx! { p { class: "muted", "Save the sheet in a project to offer alternates." } },
                        }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Shear, moment, and deflection",
                    Wide {
                        SketchView { sketch: diagrams(&i, Some(&result)), on_pick: move |_: String| {} }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Load combinations (ASD)",
                    Wide { ComboTable { result: result.clone() } }
                }
                Pod { collapsible: true, stack: true, title: "Reactions by case",
                    Wide { ReactionTable { result: result.clone() } }
                }
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.clone() } }
                }
            }
            Pod { collapsible: true, stack: true, title: "Sizing table",
                Wide {
                    p { class: "muted",
                        "Common sections for the same span, loads, and conditions: the lightest that pass in each family, or the strongest if none passes. Set a maximum width on the Member pod to keep only sections that fit the wall. Use puts the section on the sheet; Offer gives a passing section to the contractor as an alternate (tick several)."
                    }
                    SizingTable {
                        options: options(),
                        input: i.clone(),
                        alts: alts.clone(),
                        on_use: {
                            let alts = alts.clone();
                            move |o: SizeOption| {
                                let before = inp.peek().clone();
                                let next = before.with_pick(&o.pick);
                                // Using an offered section swaps it with the sheet's own,
                                // so the contractor keeps the same set of options.
                                if let Some(d) = &alts {
                                    let chosen = choice_of(&before, &o.pick);
                                    if super::alternates::offered(Some(d), &chosen) {
                                        super::alternates::toggle(d, chosen, String::new(), false);
                                        let old = choice_of(&before, &before.pick());
                                        super::alternates::toggle(d, old, String::new(), true);
                                    }
                                }
                                inp.set(next);
                                bump_generation(generation);
                            }
                        },
                    }
                }
            }
        }
    }
}

#[component]
fn BeamVerdict(result: WoodBeamResult, chips: Vec<RatioChip>) -> Element {
    rsx! {
        Verdict { passes: Some(result.passes), subject: result.section.label.clone() }
        RatioChips { chips }
        KeyValue { rows: summary_rows(&result) }
        for (k, note) in result.notes.iter().enumerate() {
            Banner { key: "{k}", tone: Tone::Info, message: note.clone() }
        }
    }
}

#[component]
fn ComboTable(result: WoodBeamResult) -> Element {
    let (head, rows, strong) = combo_rows(&result);
    rsx! {
        ResultTable { head, rows, strong }
        p { class: "muted",
            "Each combination uses the load duration factor of its shortest load (NDS Table 2.3.2): a dead-only check at 0.9 can govern a heavily dead-loaded beam even though its load is smaller."
        }
    }
}

fn combo_rows(r: &WoodBeamResult) -> (Vec<String>, Vec<Vec<String>>, Option<usize>) {
    let head = ["Combination", "CD", "CL", "M, ft·lb", "fb / Fb′", "V at d, lb", "fv / Fv′", "R max, lb"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let rows = r
        .combos
        .iter()
        .map(|c| {
            vec![
                c.name.clone(),
                format!("{:.2}", c.cd),
                format!("{:.3}", c.cl),
                n0(c.m),
                pct(c.bending_ratio),
                n0(c.v_design),
                pct(c.shear_ratio),
                n0(c.r_left.max(c.r_right)),
            ]
        })
        .collect();
    let strong = r.combos.iter().position(|c| c.name == r.governing_combo);
    (head, rows, strong)
}

fn reaction_rows(r: &WoodBeamResult) -> Vec<Vec<String>> {
    r.reactions.iter().map(|x| vec![x.case.clone(), n0(x.left), n0(x.right)]).collect()
}

#[component]
fn ReactionTable(result: WoodBeamResult) -> Element {
    rsx! {
        ResultTable {
            head: vec!["Case".to_string(), "Left, lb".to_string(), "Right, lb".to_string()],
            rows: reaction_rows(&result),
        }
        p { class: "muted",
            "Unfactored, by case, for the post, king/trimmer, or footing below: each check below applies its own combinations."
        }
    }
}

#[component]
fn SizingTable(
    options: Vec<SizeOption>,
    input: WoodBeamInput,
    alts: Option<Doc<AlternatesState>>,
    on_use: EventHandler<SizeOption>,
) -> Element {
    let current = input.pick();
    rsx! {
        table { class: "rs-table",
            thead { tr { th { "Family" } th { class: "l", "Section" } th { "Ratio" } th { "Governs" } th { "Weight, plf" } th { "" } th { "Offer" } } }
            tbody {
                for (k, o) in options.iter().enumerate() {
                    tr { key: "{k}",
                        td { "{o.family}" }
                        td { class: "l", "{o.label}" }
                        td { class: if o.ratio > 1.0 { "bad" } else { "ok" }, {pct(o.ratio)} }
                        td { "{o.governs}" }
                        td { "{o.weight_plf:.1}" }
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
                        td {
                            if o.pick != current {
                                {
                                    let choice = choice_of(&input, &o.pick);
                                    let on = super::alternates::offered(alts.as_ref(), &choice);
                                    let usable = alts.is_some() && (o.passes || on);
                                    let why = if alts.is_none() {
                                        "Save the sheet in a project to offer alternates"
                                    } else if !o.passes {
                                        "Only a passing section can be offered"
                                    } else {
                                        "Offer this section to the contractor as an alternate"
                                    };
                                    let alts = alts.clone();
                                    let label = o.label.clone();
                                    rsx! {
                                        input {
                                            r#type: "checkbox",
                                            title: why,
                                            checked: on,
                                            disabled: !usable,
                                            onchange: move |e: Event<FormData>| {
                                                if let Some(d) = &alts {
                                                    super::alternates::toggle(d, choice.clone(), label.clone(), e.checked());
                                                }
                                            },
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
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

fn pct(r: f64) -> String {
    if r.is_finite() { format!("{:.0}%", r * 100.0) } else { "—".into() }
}

fn summary_rows(r: &WoodBeamResult) -> Vec<(String, String)> {
    let gov = r.combos.iter().find(|c| c.name == r.governing_combo);
    let mut rows = vec![
        ("Section".into(), r.section.label.clone()),
        ("b × d".into(), format!("{:.3} × {:.3} in", r.section.b, r.section.d)),
        ("S / I".into(), format!("{:.1} in³ / {:.1} in⁴", r.section.s, r.section.i)),
        ("Self-weight".into(), format!("{:.1} plf", r.section.weight_plf)),
        (
            "Uniform loads".into(),
            format!("D {} · L {} · S {} · Lr {} plf", n0(r.uniform[0]), n0(r.uniform[1]), n0(r.uniform[2]), n0(r.uniform[3])),
        ),
    ];
    if let Some(c) = gov {
        rows.push(("Governing combination".into(), format!("{} (CD = {:.2})", c.name, c.cd)));
        rows.push(("M max".into(), format!("{} ft·lb at {:.2} ft", n0(c.m), c.x_m)));
    }
    for it in &r.items {
        let (a, b) = match it.unit.as_str() {
            "psi" => (n0(it.demand), n0(it.capacity)),
            "in" if it.name == "Bearing" => (format!("{:.2}", it.demand), format!("{:.2}", it.capacity)),
            _ => (format!("{:.3}", it.demand), format!("{:.3}", it.capacity)),
        };
        let what = match it.name.as_str() {
            "Bending" => "fb / Fb′",
            "Shear" => "fv / Fv′",
            "Bearing" => "ℓb needed / provided",
            _ => "Δ / limit",
        };
        rows.push((it.name.clone(), format!("{what}: {a} / {b} {} = {} ({})", it.unit, pct(it.ratio), it.combo)));
    }
    rows.push(("Bearing reaction".into(), format!("{} lb", n0(r.bearing.reaction))));
    rows.push(("Fc⊥′ governing".into(), format!("{} psi", n0(r.bearing.fc_perp))));
    if r.bearing.jacks > 0 {
        rows.push(("Jack studs each end".into(), format!("{} (1.5 in each)", r.bearing.jacks)));
    }
    rows
}

/// The sheet's own part of the report: the summary, the diagrams, every
/// combination and the reactions. Inputs and steps are added by `SheetDoc`.
fn report_body(rep: &mut ses_report::Report, i: &WoodBeamInput, r: &WoodBeamResult, offer: &[(String, bool, f64)]) {
    rep.h2("Summary");
    rep.kv(&summary_rows(r));
    if !offer.is_empty() {
        rep.h2("Contractor options (alternates)");
        let rows: Vec<Vec<String>> = std::iter::once(vec![r.section.label.clone(), pct(r.ratio), "on sheet".into()])
            .chain(offer.iter().map(|(l, ok, ratio)| vec![format!("or {l}"), pct(*ratio), if *ok { "works".into() } else { "no longer works".into() }]))
            .collect();
        rep.table(&["Section", "Ratio", ""], &rows, Some(0));
    }
    rep.h2("Shear, moment, and deflection");
    rep.raw(&format!(r#"<div class="fig">{}</div>"#, sketch_html(&diagrams(i, Some(r)))));
    rep.h2("Load combinations (ASD)");
    let (head, rows, strong) = combo_rows(r);
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    rep.table(&head, &rows, strong);
    rep.h2("Reactions by case (unfactored)");
    rep.table(&["Case", "Left, lb", "Right, lb"], &reaction_rows(r), None);
}

fn plf_columns() -> Vec<LoadColumn> {
    vec![
        LoadColumn { id: "dead", label: "D", unit: "plf" },
        LoadColumn { id: "live", label: "L", unit: "plf" },
        LoadColumn { id: "snow", label: "S", unit: "plf" },
        LoadColumn { id: "roof_live", label: "Lr", unit: "plf" },
        LoadColumn { id: "wind", label: "W", unit: "plf" },
        LoadColumn { id: "seismic", label: "E", unit: "plf" },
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

fn shown_strips(i: &WoodBeamInput) -> Vec<TypedLoad> {
    if let Some(strips) = &i.strips {
        return strips.clone();
    }
    let mut out = Vec::new();
    if i.floor_trib_ft != 0.0 || i.floor_dead_psf != 0.0 || i.floor_live_psf != 0.0 {
        let mut t = TypedLoad::entered("Floor");
        t.width_ft = i.floor_trib_ft;
        t.cases = vec![
            CaseAmount::new("dead", i.floor_dead_psf, "psf"),
            CaseAmount::new("live", i.floor_live_psf, "psf"),
        ];
        out.push(t);
    }
    if i.roof_trib_ft != 0.0 || i.roof_dead_psf != 0.0 || i.roof_snow_psf != 0.0 || i.roof_live_psf != 0.0 {
        let mut t = TypedLoad::entered("Roof");
        t.width_ft = i.roof_trib_ft;
        t.cases = vec![
            CaseAmount::new("dead", i.roof_dead_psf, "psf"),
            CaseAmount::new("snow", i.roof_snow_psf, "psf"),
            CaseAmount::new("roof_live", i.roof_live_psf, "psf"),
        ];
        out.push(t);
    }
    if i.wall_plf != 0.0 {
        let mut t = TypedLoad::entered("Wall");
        t.cases = vec![CaseAmount::new("dead", i.wall_plf, "plf")];
        out.push(t);
    }
    out
}

fn shown_points(loads: &[PointLoad]) -> Vec<TypedLoad> {
    loads.iter().map(|p| {
        let mut t = TypedLoad::default();
        t.label = p.label.clone();
        t.x_ft = Some(p.x_ft);
        t.source = p.source.clone();
        t.surface_id = p.surface_id.clone();
        t.diaphragm_id = p.diaphragm_id.clone();
        t.line = p.line.clone();
        t.width_ft = p.width_ft;
        t.cases = if p.cases.is_empty() {
            vec![
                CaseAmount::new("dead", p.dead, "lb"),
                CaseAmount::new("live", p.live, "lb"),
                CaseAmount::new("snow", p.snow, "lb"),
                CaseAmount::new("roof_live", p.roof_live, "lb"),
            ]
        } else {
            p.cases.clone()
        };
        t
    }).collect()
}

fn store_points(loads: Vec<TypedLoad>) -> Vec<PointLoad> {
    loads.into_iter().map(|t| PointLoad {
        label: t.label,
        x_ft: t.x_ft.unwrap_or(0.0),
        source: t.source,
        surface_id: t.surface_id,
        diaphragm_id: t.diaphragm_id,
        line: t.line,
        width_ft: t.width_ft,
        cases: t.cases,
        ..PointLoad::default()
    }).collect()
}

fn shown_lines(loads: &[LineLoad]) -> Vec<TypedLoad> {
    loads.iter().map(|p| {
        let mut t = TypedLoad::default();
        t.label = p.label.clone();
        t.from_ft = Some(p.from_ft);
        t.to_ft = Some(p.to_ft);
        t.source = p.source.clone();
        t.surface_id = p.surface_id.clone();
        t.diaphragm_id = p.diaphragm_id.clone();
        t.line = p.line.clone();
        t.width_ft = p.width_ft;
        t.cases = if p.cases.is_empty() {
            vec![
                CaseAmount::new("dead", p.dead, "plf"),
                CaseAmount::new("live", p.live, "plf"),
                CaseAmount::new("snow", p.snow, "plf"),
                CaseAmount::new("roof_live", p.roof_live, "plf"),
            ]
        } else {
            p.cases.clone()
        };
        t
    }).collect()
}

fn store_lines(loads: Vec<TypedLoad>) -> Vec<LineLoad> {
    loads.into_iter().map(|t| LineLoad {
        label: t.label,
        from_ft: t.from_ft.unwrap_or(0.0),
        to_ft: t.to_ft.unwrap_or(0.0),
        source: t.source,
        surface_id: t.surface_id,
        diaphragm_id: t.diaphragm_id,
        line: t.line,
        width_ft: t.width_ft,
        cases: t.cases,
        ..LineLoad::default()
    }).collect()
}

fn beam_load_extras(mut inp: Signal<WoodBeamInput>, i: &WoodBeamInput) -> Vec<(String, Element)> {
    let span = i.span_ft;
    let strips = shown_strips(i);
    let points = shown_points(&i.point_loads);
    let lines = shown_lines(&i.line_loads);
    vec![
        (
            "loads".into(),
            rsx! {
                LoadEntries {
                    loads: strips,
                    columns: plf_columns(),
                    span_ft: span,
                    show_width: true,
                    on_change: move |loads: Vec<TypedLoad>| { inp.write().strips = Some(loads); },
                }
            },
        ),
        (
            "points".into(),
            rsx! {
                p { "Point loads" }
                LoadEntries {
                    loads: points,
                    columns: lb_columns(),
                    span_ft: span,
                    show_x: true,
                    on_change: move |loads: Vec<TypedLoad>| { inp.write().point_loads = store_points(loads); },
                }
                p { "Partial line loads" }
                LoadEntries {
                    loads: lines,
                    columns: plf_columns(),
                    span_ft: span,
                    show_ends: true,
                    on_change: move |loads: Vec<TypedLoad>| { inp.write().line_loads = store_lines(loads); },
                }
            },
        ),
    ]
}
