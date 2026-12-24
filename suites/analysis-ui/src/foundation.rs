//! Footing workbench: spot footings under posts and continuous footings
//! under walls (ACI 318-19, IBC). Inputs come from the method's schema; the
//! load tables sit on their pods, and the Optimizer pod ends with the sizing
//! table and your footing beside the optimizer's (ADR 0131). The print's
//! steps, tables and pictures come from the method (ADR 0148).

use calc_members::foundation::{
    FootingInput, FootingOption, FootingPick, FootingResult, FoundationCalc, ID, NO_CAPACITY,
    check_and_optimize, check_footing, governing, pressure_view, schema, section_view,
    service_table, size_options, strength_table, views,
};
use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::Method;
use ses_calc::loads::TypedLoad;
use ses_calc::schema::Schema;
use ses_calc::work::StepTable;
use ses_calc_ui::{CalcForm, SketchView};
use ses_ui::{
    Banner, KeyValue, Page, Pod, Tone, Wide, bump_generation, use_page_generation, use_principal,
    use_sheet,
};
use suite_analysis::dto::RunDto;

use super::history::HistoryRestore;
use super::load_entry::{LoadEntries, load_list};
use super::options::{FollowNote, OptionsPod, Ran, SizePicker, SizeRow, trade, use_picked};
use super::page_save::use_page_save;
use super::ratios::chips;
use super::report::{SheetDoc, work_steps};
use super::result_views::{
    ResultsPage, AnalysisCommands, AnalysisTitle, RatioChips, ResultTable, StepList, Verdict,
};
use super::wood_column::{area_and_point_tables, flow_text};

#[component]
pub fn FootingWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Footing", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(FootingInput::default);
    let schema = use_hook(schema);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<FootingInput> = seed.as_ref().and_then(|r| serde_json::from_value(r.input.clone()).ok());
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
            if let Ok(parsed) = serde_json::from_value::<FootingInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let asce7 = super::criteria_save::use_project_asce7();
    let preview = use_sheet(generation, move || check_and_optimize(&FootingInput { asce7: asce7(), ..inp() }));
    // A sheet that follows takes the smallest that works (ADR 0180).
    {
        let save = save.clone();
        use_effect(move || {
            let Some(o) = preview().ok().and_then(|r| r.optimized) else { return };
            let now = inp.peek().clone();
            if now.follow && save.locked().is_empty() && now.pick() != o.pick {
                inp.set(now.with_pick(&o.pick));
            }
        });
    }
    let i = inp();
    let live: Option<FootingResult> = preview().ok();
    let preview_error = preview().err();
    let gov = live.as_ref().map(governing).unwrap_or_default();
    let ratio_chips = chips(gov.clone());
    let options = use_memo(move || size_options(&FootingInput { asce7: asce7(), ..inp() }, 6));
    let work = live.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    let alts = super::alternates::use_alternates((save.run_id)());
    let picked = use_picked(
        &FoundationCalc,
        alts.as_ref(),
        move || serde_json::to_value(FootingInput { asce7: asce7(), ..inp() }).unwrap_or_default(),
        run_footing,
    );
    let doc = {
        let input = serde_json::to_value(&i).unwrap_or_default();
        let (own, options) = picked();
        SheetDoc::new(&FoundationCalc, &(save.title)(), input)
            .governing(gov.clone(), live.as_ref().map(|r| r.passes))
            .work_from(&FoundationCalc, live.as_ref())
            .warnings(live.as_ref().map(|r| r.notes.clone()).unwrap_or_default())
            .engineer(&engineer)
            .options(own, options)
    };
    let optimized: Option<(FootingOption, FootingResult)> = live
        .as_ref()
        .and_then(|r| r.optimized.clone())
        .and_then(|o| check_footing(&FootingInput { asce7: asce7(), ..i.with_pick(&o.pick) }).ok().map(|r| (o, r)));

    let on_commit = {
        let save = save.clone();
        move |_| save.commit()
    };
    // The sizing table and the optimizer's footing: picked on the input page
    // (ADR 0131).
    let sizing = {
        let mut use_choice = {
            let alts = alts.clone();
            move |choice: Value| {
                let before = serde_json::to_value(&*inp.peek()).unwrap_or_default();
                let Ok(mut next) = serde_json::from_value::<FootingInput>(FoundationCalc.with_choice(&before, &choice)) else { return };
                trade(alts.as_ref(), FoundationCalc.choice(&before), choice);
                next.follow = false;
                inp.set(next);
                bump_generation(generation);
            }
        };
        let best = live.as_ref().and_then(|r| r.optimized.as_ref()).map(|o| choice_of(&i, &o.pick));
        let own = choice_of(&i, &i.pick());
        let rows: Vec<SizeRow> = options()
            .iter()
            .map(|o| {
                let choice = choice_of(&i, &o.pick);
                SizeRow {
                    group: String::new(),
                    label: o.label.clone(),
                    cells: vec![format!("{:.2}", o.volume_cf)],
                    ratio: o.ratio,
                    governs: o.governs.clone(),
                    passes: o.passes,
                    suggested: best.as_ref() == Some(&choice),
                    choice,
                }
            })
            .collect();
        rsx! {
            FollowNote {
                following: i.follow,
                on_follow: move |_| {
                    inp.write().follow = true;
                    bump_generation(generation);
                },
            }
            SizePicker {
                head: ["Concrete, ft³"].map(String::from).to_vec(),
                rows,
                own: own.clone(),
                alts: alts.clone(),
                empty: "No size in the range could be checked.",
                on_use: {
                    let mut use_choice = use_choice.clone();
                    move |c: Value| use_choice(c)
                },
            }
            if let Some(yours) = live.clone() {
                Pod { collapsible: true, stack: true, closed: true, title: "Your design and the optimized design",
                    Wide {
                        Compare { yours, optimized: optimized.clone() }
                        if let Some(best) = best {
                            if best != own {
                                button {
                                    class: "btn",
                                    r#type: "button",
                                    onclick: move |_| use_choice(best.clone()),
                                    "Use optimized"
                                }
                            } else {
                                p { class: "muted", "Your footing is already the least that passes." }
                            }
                        }
                    }
                }
            }
        }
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
                {save.calc_status()}
                {action.error()}
            },
            on_commit,
            generation,
            CalcForm {
                method: Some(ses_calc_ui::MethodRef(&FoundationCalc)),
                schema: schema.clone(),
                locked: save.locked(),
                uses: save.uses(),
                value: serde_json::to_value(&i).unwrap_or_default(),
                governing: gov,
                views: views(&i),
                steps: work.clone(),
                extras: extras(&schema, inp, &i),
                after: vec![("optimizer".to_string(), sizing)],
                on_edit: move |(path, val): (String, serde_json::Value)| {
                    let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                    FoundationCalc.edit(&mut v, &path, val);
                    if let Ok(next) = serde_json::from_value::<FootingInput>(v) {
                        inp.set(next);
                    }
                },
            }
            if let Some(e) = preview_error.clone() {
                Banner { tone: Tone::Bad, message: e }
            }
        }
        ResultsPage {
            doc: doc.clone(),
            sheet: (save.run_id)(),
            title: "Results",
            if let Some(e) = preview_error.clone() {
                Banner { tone: Tone::Bad, message: e }
            }
            if let Some(result) = live.clone() {
                Pod { collapsible: true, stack: true, title: "Result",
                    Wide {
                        Verdict { passes: Some(result.passes), missing: result.missing.clone(), subject: result.label.clone() }
                        RatioChips { chips: ratio_chips.clone() }
                        KeyValue { rows: summary_rows(&result) }
                        for (k, note) in result.notes.iter().enumerate() {
                            Banner { key: "{k}", tone: Tone::Info, message: note.clone() }
                        }
                    }
                }
                OptionsPod { doc: doc.clone() }
                Pod { collapsible: true, stack: true, title: "Soil pressure",
                    Wide {
                        SketchView { sketch: pressure_view(&i, result.service_row("Bearing")) }
                        p { class: "muted",
                            "While the load stays in the middle third the whole footing presses on the soil. Past that the far edge lifts, the pressure becomes a triangle, and its peak climbs fast."
                        }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Section",
                    Wide { SketchView { sketch: section_view(&i) } }
                }
                Pod { collapsible: true, stack: true, title: "Load combinations",
                    Wide {
                        WorkTable { table: service_table(&result, "") }
                        WorkTable { table: strength_table(&i, &result, "") }
                    }
                }
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.clone() } }
                }
            }
        }
    }
}

fn pct(r: f64) -> String {
    if r.is_finite() && r < NO_CAPACITY { format!("{:.0}%", r * 100.0) } else { "—".into() }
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

/// A check's two numbers and unit: "1,714 / 1,500 psf".
fn over(demand: f64, capacity: f64, unit: &str) -> String {
    let n = |x: f64| if x.abs() < 100.0 { format!("{x:.2}") } else { n0(x) };
    format!("{} / {} {unit}", n(demand), if capacity.is_finite() { n(capacity) } else { "no limit".into() }).trim_end().to_string()
}

fn summary_rows(r: &FootingResult) -> Vec<(String, String)> {
    let mut rows = vec![("Footing".to_string(), r.label.clone())];
    for it in r.items.iter().filter(|x| x.demand.abs() > 1e-6) {
        let at = if it.combo.is_empty() { String::new() } else { format!(" ({})", it.combo) };
        rows.push((it.name.clone(), format!("{} = {}{at}", over(it.demand, it.capacity, &it.unit), pct(it.ratio))));
    }
    rows
}

#[component]
fn Compare(yours: FootingResult, optimized: Option<(FootingOption, FootingResult)>) -> Element {
    let Some((_, o)) = optimized else {
        return rsx! { p { class: "muted", "No size in the optimizer's range carries these loads. Let it try wider, or bring less load to this footing." } };
    };
    let item = |r: &FootingResult, name: &str| r.item(name).map(|x| pct(x.ratio)).unwrap_or("—".into());
    let mut rows = vec![vec!["Footing".to_string(), yours.label.clone(), o.label.clone()]];
    for it in yours.items.iter().filter(|x| x.demand.abs() > 1e-6) {
        rows.push(vec![it.name.clone(), item(&yours, &it.name), item(&o, &it.name)]);
    }
    rows.push(vec!["Governing".into(), pct(yours.ratio), pct(o.ratio)]);
    rsx! {
        ResultTable { head: vec!["".to_string(), "Your design".to_string(), "Optimized".to_string()], rows }
        p { class: "muted",
            "The optimizer keeps your loads, soil, support, depth, concrete and bar size. It widens the footing until the soil carries it, then finds the least thickness and steel at that width."
        }
    }
}

#[component]
fn WorkTable(table: StepTable) -> Element {
    rsx! {
        p { "{table.title}" }
        ResultTable { head: table.head, rows: table.rows }
    }
}

/// What `pick` on this sheet is, as an option.
fn choice_of(i: &FootingInput, pick: &FootingPick) -> Value {
    FoundationCalc.choice(&serde_json::to_value(i.with_pick(pick)).unwrap_or_default())
}

/// The sheet's whole check for one ticked option.
fn run_footing(input: &Value) -> Result<Ran, String> {
    let i: FootingInput = serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
    let r = check_footing(&i)?;
    Ok(Ran { governing: governing(&r), passes: r.passes, rows: summary_rows(&r), result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
}

fn extras(schema: &Schema, mut inp: Signal<FootingInput>, i: &FootingInput) -> Vec<(String, Element)> {
    let (lines, shears, moments) = (i.lines.clone(), i.shears.clone(), i.moments.clone());
    vec![
        (
            "loads".into(),
            rsx! {
                {area_and_point_tables(
                    schema,
                    i.areas.clone(),
                    i.axial.clone(),
                    flow_text(&i.loads),
                    EventHandler::new(move |l: Vec<TypedLoad>| inp.write().areas = l),
                    EventHandler::new(move |l: Vec<TypedLoad>| inp.write().axial = l),
                )}
                p { "Line loads" }
                LoadEntries {
                    loads: lines,
                    list: load_list(schema, "/lines"),
                    on_change: move |l: Vec<TypedLoad>| inp.write().lines = l,
                }
            },
        ),
        (
            "moments".into(),
            rsx! {
                p { "Shears" }
                LoadEntries {
                    loads: shears,
                    list: load_list(schema, "/shears"),
                    on_change: move |l: Vec<TypedLoad>| inp.write().shears = l,
                }
                p { "Moments" }
                LoadEntries {
                    loads: moments,
                    list: load_list(schema, "/moments"),
                    on_change: move |l: Vec<TypedLoad>| inp.write().moments = l,
                }
            },
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_capacity_is_a_number() {
        assert_eq!(over(861.3, 1500.0, "psf"), "861 / 1,500 psf");
    }
}
