//! Wood shear wall workbench. Inputs: the wall, its loads, and the schedule
//! of wall types worked on it, each with its hold-down and bolts (ADR 0131).
//! Results: the verdict, every ticked type in full, the four ways past the
//! openings, the hold-downs that could be used, and the worked steps.

use calc_wood_lateral::shearwall::{
    ID, WoodShearwall, WoodShearwallInput, WoodShearwallResult, evaluate_wood_shearwall,
    governing, schema as shearwall_schema, sizing::{WallType, Way, wall_types, ways}, views,
};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc::loads::{CaseAmount, TypedLoad};
use ses_calc_ui::CalcForm;
use serde_json::Value;
use ses_ui::{
    Banner, Button, Commands, KeyValue, Page, Pod, Tone, Wide, bump_generation,
    use_page_generation, use_principal, use_sheet,
};
use suite_analysis::dto::*;

use super::history::HistoryRestore;
use super::load_entry::{LoadEntries, load_list};
use super::options::{OptionsPod, Ran, SizePicker, SizeRow, trade, use_picked};
use super::page_save::use_page_save;
use super::ratios::wood_shearwall_ratios;
use super::report::{SheetDoc, work_steps};
use super::result_views::{
    ResultsPage, AnalysisCommands, AnalysisTitle, RatioChips, ResultTable, StepList, Verdict,
};

const REVIEW_NOTICE: &str = "Design aid only. Check the SDPWS table values, the hold-down and strap loads and the portal frame table against your printed SDPWS, the maker's current catalog and APA TT-100 before relying on these results.";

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
    let gov = live_result.as_ref().map(governing).unwrap_or_default();
    let work = live_result.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    // The schedule on this wall (ADR 0131). It never picks for the engineer:
    // a wall type is the whole line's, not one sheet's.
    let types = use_memo(move || wall_types(&inp()));
    let four = use_memo(move || ways(&inp()));
    let alts = super::alternates::use_alternates((save.run_id)());
    let own_choice = WoodShearwall.choice(&serde_json::to_value(&i).unwrap_or_default());
    let picked = use_picked(&WoodShearwall, alts.as_ref(), move || serde_json::to_value(inp()).unwrap_or_default(), run_wall);
    let (own_sheet, option_sheets) = picked();
    let sizing = {
        let alts = alts.clone();
        rsx! {
            SizePicker {
                head: TYPE_HEAD.map(String::from).to_vec(),
                rows: types().iter().map(type_row).collect::<Vec<_>>(),
                own: own_choice.clone(),
                alts: alts.clone(),
                empty: "Nothing to show: the wall does not work out yet.",
                on_use: move |choice: Value| {
                    let Ok(before) = serde_json::to_value(&*inp.peek()) else { return };
                    let Ok(next) = serde_json::from_value(WoodShearwall.with_choice(&before, &choice)) else { return };
                    trade(alts.as_ref(), WoodShearwall.choice(&before), choice);
                    inp.set(next);
                    bump_generation(generation);
                },
            }
        }
    };
    let doc = SheetDoc::new(&WoodShearwall, &(save.title)(), serde_json::to_value(&i).unwrap_or_default())
        .governing(gov.clone(), live_result.as_ref().map(|r| r.passes))
        .work_from(&WoodShearwall, live_result.as_ref())
        .own(|rep| {
            if let Some(result) = live_result.as_ref() {
                report_body(rep, result, &four());
            }
        })
        .warnings(live_result.as_ref().map(|r| r.assumptions.clone()).unwrap_or_default().into_iter().chain([REVIEW_NOTICE.to_string()]).collect())
        .engineer(&engineer)
        .options(own_sheet, option_sheets);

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
                    after: vec![("side_a".to_string(), sizing)],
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
                        Button {
                            onclick: move |_| inp.set(WoodShearwallInput::garage_door_example()),
                            "Garage door wall"
                        }
                        Button {
                            onclick: move |_| inp.set(calc_wood_lateral::shearwall::bailey_line_1()),
                            "Bailey west side, line 1"
                        }
                        Button {
                            onclick: move |_| inp.set(calc_wood_lateral::shearwall::bailey_line_1_two_heights()),
                            "Bailey line 1, closet 11 ft"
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
            OptionsPod { doc: doc.clone() }
            if !four().is_empty() {
                Pod { collapsible: true, stack: true, title: "Four ways past the openings",
                    Wide {
                        ResultTable { head: strings(&WAY_HEAD), rows: way_rows(&four()) }
                        p { class: "muted", "The same wall, loads and sheathing by each method. A portal frame has its own sheathing and details (APA TT-100). Pick one under Method." }
                    }
                }
            }
            if let Some(result) = live_result.clone().filter(|r| !r.offers.is_empty()) {
                Pod { collapsible: true, stack: true, title: "Hold-downs that could be used",
                    Wide {
                        ResultTable { head: strings(&OFFER_HEAD), rows: offer_rows(&result) }
                        p { class: "muted", "At the end posts, concrete and place entered. Name one under Hold-downs and straps to keep it." }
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

/// Everything the wall schedule and the details take from the sheet.
fn summary_rows(r: &WoodShearwallResult) -> Vec<(String, String)> {
    let row = |k: &str, v: String| (k.to_string(), v);
    let mut rows = vec![row("Method", r.method.label().into())];
    // With a line, its table has each wall's own.
    if r.line.is_none() {
        rows.push(row("Demand/capacity", format!("{:.2}", r.demand_capacity_ratio)));
    }
    if let Some(c) = r.co {
        rows.push(row("Co", format!("{c:.3}")));
    }
    match &r.portal {
        Some(p) => rows.push(row("Portal frame, wind / seismic (ASD)", format!("{} / {} lb", n0(p.allow_wind_lb), n0(p.allow_seismic_lb)))),
        None => {
            rows.push(row("Nominal unit shear", format!("{} plf", n0(r.vn_plf))));
            rows.push(row("Wind unit shear", format!("{:.1} of {:.1} plf", r.v_wind_plf, r.v_allow_wind_plf)));
            rows.push(row("Seismic unit shear", format!("{:.1} of {:.1} plf", r.v_seismic_plf, r.v_allow_seismic_plf)));
        }
    }
    rows.push(row("Hold-down tension", format!("{} lb", n0(r.governing_tension_lb))));
    rows.push(match &r.holdown {
        Some(h) => row("Hold-down", format!("{} ({:.2}), {}", h.device.model, h.ratio, h.device.fasteners)),
        None => row("Hold-down", "none needed: the dead load holds the wall down".into()),
    });
    if let Some(s) = &r.strap {
        rows.push(row("Corner straps", format!("{} ({:.2}), {} lb each", s.model, s.ratio, n0(s.force_lb))));
        rows.push(row("Strap and blocking past the corner", format!("up to {} in ({:.2} of the room)", n0(s.reach_in), s.length_ratio)));
    }
    rows.push(row("End post compression", format!("{} lb (post {:.2}, plate {:.2})", n0(r.governing_compression_lb), r.compression_ratio, r.plate_ratio)));
    if let Some(b) = &r.bolts {
        let each = b.per_pier.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
        rows.push(row("Sill bolts", format!("{} in dia. at {} in ({:.2}); {each} in each length of plate", b.dia_in, b.spacing_in, b.ratio)));
    }
    rows.push(row("Deflection, wind / seismic", format!("{:.3} / {:.3} in", r.deflection_wind_in, r.deflection_seismic_in)));
    rows
}

fn n0(x: f64) -> String {
    format!("{x:.0}")
}

fn pier_rows(r: &WoodShearwallResult) -> Vec<Vec<String>> {
    r.piers
        .iter()
        .map(|p| {
            vec![
                format!("{}", p.index + 1),
                format!("{:.2}", p.width_ft),
                format!("{:.2}", p.aspect),
                format!("{:.3}", p.factor),
                format!("{:.1}", p.unit_shear_wind_plf),
                format!("{:.1}", p.unit_shear_seismic_plf),
                format!("{:.2}", p.arm_ft),
                format!("{} / {}", n0(p.tension_wind_lb), n0(p.tension_seismic_lb)),
                format!("{} / {}", n0(p.compression_wind_lb), n0(p.compression_seismic_lb)),
            ]
        })
        .collect()
}

/// Where the piers share the shear by stiffness: what each has of it.
fn share_rows(r: &WoodShearwallResult) -> Vec<Vec<String>> {
    if r.piers.len() < 2 || r.piers.iter().all(|p| p.share_wind + p.share_seismic <= 0.0) {
        return Vec::new();
    }
    r.piers
        .iter()
        .map(|p| {
            vec![
                format!("{}", p.index + 1),
                format!("{:.2}", p.width_ft),
                format!("{} / {}", n0(p.stiff_wind), n0(p.stiff_seismic)),
                format!("{:.1}% / {:.1}%", p.share_wind * 100.0, p.share_seismic * 100.0),
                format!("{} / {}", n0(p.takes_wind_lb), n0(p.takes_seismic_lb)),
                format!("{:.3} / {:.3}", p.move_wind_in, p.move_seismic_in),
            ]
        })
        .collect()
}

const LINE_TITLE: &str = "Every wall of the line, sharing its shear by equal deflection (wind / seismic)";
const LINE_HEAD: [&str; 7] = ["Wall", "k, lb/in", "Share", "Shear (strength), lb", "Moves, in", "Hold-down, pull (ASD)", "D/C"];

/// What each wall of the line takes and how it does.
fn line_rows(r: &WoodShearwallResult) -> Vec<Vec<String>> {
    let Some(line) = &r.line else { return Vec::new() };
    let mut first = governing(r);
    first.retain(|g| !g.label.starts_with("Wall "));
    let ratio = |k: usize, w: &WoodShearwallResult| match k {
        0 => first.iter().map(|g| g.ratio).fold(0.0, f64::max),
        _ => w.demand_capacity_ratio,
    };
    std::iter::once(r)
        .chain(&line.others)
        .zip(&line.walls)
        .enumerate()
        .map(|(k, (w, p))| {
            vec![
                format!("{}: {}", calc_wood_lateral::shearwall::wall_name(k), w.method.short()),
                format!("{} / {}", n0(p.stiff_wind), n0(p.stiff_seismic)),
                format!("{:.1}% / {:.1}%", p.share_wind * 100.0, p.share_seismic * 100.0),
                format!("{} / {}", n0(p.wind_lb), n0(p.seismic_lb)),
                format!("{:.3} / {:.3}", p.move_wind_in, p.move_seismic_in),
                w.holdown.as_ref().map_or("none needed".into(), |h| format!("{}, {} lb", h.device.model, n0(w.governing_tension_lb))),
                format!("{:.2}", ratio(k, w)),
            ]
        })
        .collect()
}

const SHARE_TITLE: &str = "Shear on each pier by stiffness: all move alike (wind / seismic)";
const SHARE_HEAD: [&str; 6] = ["Pier", "Width, ft", "Stiffness, lb/in", "Share", "Shear (ASD), lb", "Movement, in"];

/// Each corner's strap and the part of the pier that takes its force.
fn zone_rows(r: &WoodShearwallResult) -> Vec<Vec<String>> {
    r.strap_zones
        .iter()
        .map(|z| {
            vec![
                format!("{} {}", z.opening_index + 1, if z.left { "left" } else { "right" }),
                n0(z.force_lb),
                format!("{} in{}", n0(z.reach_in), if z.across { ", across" } else { "" }),
                format!("{} in", n0(z.block_in)),
                format!("{} in", n0(z.pier_ft * 12.0)),
                format!("{} of {}", n0(z.plf_at(z.reach_in.max(1.0) / 12.0)), n0(z.allow_plf)),
                z.governs.clone(),
                format!("{:.2}", z.ratio),
            ]
        })
        .collect()
}

const ZONE_TITLE: &str = "How far each corner strap and its blocking run into the pier";
const ZONE_HEAD: [&str; 8] = ["Corner", "Force, lb", "Strap", "Blocking", "Pier", "Sheathing, plf", "Governs", "D/C"];

const PIER_HEAD: [&str; 9] = ["#", "Width, ft", "h/b", "Factor", "v wind, plf", "v seis, plf", "Arm, ft", "T wind / seis, lb", "C wind / seis, lb"];

fn strap_rows(r: &WoodShearwallResult) -> Vec<Vec<String>> {
    r.straps
        .iter()
        .map(|s| vec![format!("{}", s.opening_index + 1), n0(s.force_lb), n0(s.left_lb), n0(s.right_lb)])
        .collect()
}

const STRAP_HEAD: [&str; 4] = ["Opening", "Across it, lb", "Left corners, lb", "Right corners, lb"];

const OFFER_HEAD: [&str; 6] = ["Model", "Wind, lb", "Seismic, lb", "Stretch, in", "Fasteners", "D/C"];

fn offer_rows(r: &WoodShearwallResult) -> Vec<Vec<String>> {
    r.offers
        .iter()
        .map(|o| {
            let d = &o.device;
            vec![
                if d.old { format!("{} (superseded)", d.model) } else { d.model.clone() },
                n0(d.allow_wind_lb),
                n0(d.allow_seismic_lb),
                format!("{:.3}", d.stretch_in),
                d.fasteners.clone(),
                format!("{:.2}", o.ratio),
            ]
        })
        .collect()
}

const WAY_HEAD: [&str; 6] = ["Method", "Hold-downs", "Tension, lb", "Worst", "Governs", ""];

fn way_rows(ways: &[Way]) -> Vec<Vec<String>> {
    ways.iter()
        .map(|w| match &w.error {
            Some(e) => vec![w.method.label().into(), "—".into(), "—".into(), "—".into(), e.clone(), "not here".into()],
            None => vec![
                w.method.label().into(),
                if w.holdowns == 0 { "none".into() } else { format!("{} × {}", w.holdowns, w.holdown) },
                n0(w.tension_lb),
                format!("{:.2}", w.ratio),
                w.governs.clone(),
                if w.passes { "passes" } else { "fails" }.into(),
            ],
        })
        .collect()
}

const TYPE_HEAD: [&str; 4] = ["Wind, plf", "Seismic, plf", "Hold-down", "Sill bolts"];

fn type_row(t: &WallType) -> SizeRow {
    SizeRow {
        group: String::new(),
        label: t.label.clone(),
        cells: vec![n0(t.allow_wind_plf), n0(t.allow_seismic_plf), t.holdown.clone(), t.bolts.clone()],
        ratio: t.ratio,
        governs: t.governs.clone(),
        passes: t.passes,
        suggested: t.suggested,
        choice: t.choice.clone(),
    }
}

/// The sheet's whole check for one ticked wall type.
fn run_wall(input: &Value) -> Result<Ran, String> {
    let i: WoodShearwallInput = serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
    let r = evaluate_wood_shearwall(&i).map_err(|e| e.to_string())?;
    Ok(Ran { governing: governing(&r), passes: r.passes, rows: summary_rows(&r), result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
}

fn strings(head: &[&str]) -> Vec<String> {
    head.iter().map(|s| s.to_string()).collect()
}

/// The sheet's own part of the printed report.
fn report_body(rep: &mut ses_report::Report, r: &WoodShearwallResult, ways: &[Way]) {
    let line = line_rows(r);
    if !line.is_empty() {
        rep.h2(LINE_TITLE);
        rep.table(&LINE_HEAD, &line, None);
    }
    rep.h2(if line.is_empty() { "Summary" } else { "Main wall" });
    rep.kv(&summary_rows(r));
    if !r.piers.is_empty() {
        rep.h2("Piers");
        rep.table(&PIER_HEAD, &pier_rows(r), None);
    }
    if !r.straps.is_empty() {
        rep.h2("Force-transfer straps");
        rep.table(&STRAP_HEAD, &strap_rows(r), None);
    }
    let shares = share_rows(r);
    if !shares.is_empty() {
        rep.h2(SHARE_TITLE);
        rep.table(&SHARE_HEAD, &shares, None);
    }
    if !r.strap_zones.is_empty() {
        rep.h2(ZONE_TITLE);
        rep.table(&ZONE_HEAD, &zone_rows(r), None);
    }
    if !r.offers.is_empty() {
        rep.h2("Hold-downs that could be used");
        let on = r.holdown.as_ref().and_then(|h| r.offers.iter().position(|o| o.device.model == h.device.model));
        rep.table(&OFFER_HEAD, &offer_rows(r), on);
    }
    if !ways.is_empty() {
        rep.h2("Four ways past the openings");
        rep.table(&WAY_HEAD, &way_rows(ways), ways.iter().position(|w| w.method == r.method));
    }
}

#[component]
pub fn WoodShearwallResultView(result: WoodShearwallResult) -> Element {
    rsx! {
        Verdict { passes: Some(result.passes), missing: result.missing.clone(), subject: format!("demand/capacity {:.2}", result.demand_capacity_ratio) }
        if !line_rows(&result).is_empty() {
            div { class: "rs-group", {LINE_TITLE} }
            ResultTable { head: strings(&LINE_HEAD), rows: line_rows(&result) }
            div { class: "rs-group", "Main wall" }
        }
        KeyValue { rows: summary_rows(&result) }
        if !result.piers.is_empty() {
            div { class: "rs-group", "Piers" }
            ResultTable { head: strings(&PIER_HEAD), rows: pier_rows(&result) }
        }
        if !result.straps.is_empty() {
            div { class: "rs-group", "Force-transfer straps" }
            ResultTable { head: strings(&STRAP_HEAD), rows: strap_rows(&result) }
        }
        if !share_rows(&result).is_empty() {
            div { class: "rs-group", {SHARE_TITLE} }
            ResultTable { head: strings(&SHARE_HEAD), rows: share_rows(&result) }
        }
        if !result.strap_zones.is_empty() {
            div { class: "rs-group", {ZONE_TITLE} }
            ResultTable { head: strings(&ZONE_HEAD), rows: zone_rows(&result) }
            if let Some(why) = result.strap.as_ref().and_then(|s| s.trouble.clone()) {
                Banner { tone: Tone::Bad, message: why }
            }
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
