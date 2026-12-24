//! Wood connection workbench: fasteners worked out by the NDS and makers'
//! connectors, for the forces of the other sheets. Inputs come from the
//! method's schema. The Connection pod ends with every size or model that
//! could hold the joint (ADR 0131).

use calc_members::connection::{
    ConnOption, ConnectionCalc, ConnectionInput, ConnectionResult, ID, Kind, check, governing, modes,
    schema, size_options, views,
};
use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::Method;
use ses_calc::loads::TypedLoad;
use ses_calc::schema::Schema;
use ses_calc_ui::{CalcForm, SketchView};
use ses_report::svg::sketch_html;
use ses_ui::{
    Banner, KeyValue, Page, Pod, Tone, Wide, bump_generation, use_page_generation, use_principal,
    use_sheet,
};
use suite_analysis::dto::RunDto;

use super::history::HistoryRestore;
use super::load_entry::{LoadEntries, load_list};
use super::options::{OptionsPod, Ran, SizePicker, SizeRow, trade, use_picked};
use super::page_save::use_page_save;
use super::ratios::chips;
use super::report::{SheetDoc, work_steps};
use super::result_views::{
    AnalysisCommands, AnalysisTitle, RatioChips, ResultTable, ResultsPage, StepList, Verdict,
};
use super::wood_column::flow_text;

const REVIEW_NOTICE: &str = "Connector loads were read from the Simpson Strong-Tie catalog C-C-2026, and NDS clauses marked ? have not been checked against the printed book. Check both before you seal a sheet.";

#[component]
pub fn ConnectionWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Wood connection", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(ConnectionInput::default);
    let schema = use_hook(schema);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<ConnectionInput> = seed.as_ref().and_then(|r| serde_json::from_value(r.input.clone()).ok());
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
            if let Ok(parsed) = serde_json::from_value::<ConnectionInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let asce7 = super::criteria_save::use_project_asce7();
    let preview = use_sheet(generation, move || check(&ConnectionInput { asce7: asce7(), ..inp() }));
    let i = inp();
    let live: Option<ConnectionResult> = preview().ok();
    let preview_error = preview().err();
    let gov = live.as_ref().map(governing).unwrap_or_default();
    let ratio_chips = chips(gov.clone());
    let options = use_memo(move || size_options(&ConnectionInput { asce7: asce7(), ..inp() }));
    let work = live.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    let alts = super::alternates::use_alternates((save.run_id)());
    let picked = use_picked(
        &ConnectionCalc,
        alts.as_ref(),
        move || serde_json::to_value(ConnectionInput { asce7: asce7(), ..inp() }).unwrap_or_default(),
        run_connection,
    );
    let doc = {
        let input = serde_json::to_value(&i).unwrap_or_default();
        let (own, options) = picked();
        SheetDoc::new(&ConnectionCalc, &(save.title)(), input)
            .governing(gov.clone(), live.as_ref().map(|r| r.passes))
            .work_from(&ConnectionCalc, live.as_ref())
        .own(|r| {
            if let Some(result) = live.as_ref() {
                report_body(r, &i, result);
            }
        })
            .warnings(live.as_ref().map(|r| r.notes.clone()).unwrap_or_default())
            .engineer(&engineer)
            .options(own, options)
    };
    let on_commit = {
        let save = save.clone();
        move |_| save.commit()
    };
    // Every size or model that could hold the joint: picked on the input
    // page (ADR 0131).
    let sizing = {
        let use_choice = {
            let alts = alts.clone();
            move |choice: Value| {
                let before = serde_json::to_value(&*inp.peek()).unwrap_or_default();
                let Ok(next) = serde_json::from_value::<ConnectionInput>(ConnectionCalc.with_choice(&before, &choice)) else { return };
                trade(alts.as_ref(), ConnectionCalc.choice(&before), choice);
                inp.set(next);
                bump_generation(generation);
            }
        };
        let choice_of = |i: &ConnectionInput| ConnectionCalc.choice(&serde_json::to_value(i).unwrap_or_default());
        let rows: Vec<SizeRow> = options()
            .iter()
            .map(|o| SizeRow {
                group: o.family.clone(),
                label: o.label.clone(),
                cells: vec![if i.kind == Kind::Fasteners { o.detail.clone() } else { fastener_count(&o.detail) }],
                ratio: o.ratio,
                governs: o.governs.clone(),
                passes: o.passes,
                suggested: suggested(&i, o, live.as_ref()),
                choice: choice_of(&o.input),
            })
            .collect();
        rsx! {
            SizePicker {
                head: vec![if i.kind == Kind::Fasteners { "Before CD".to_string() } else { "Fasteners".to_string() }],
                rows,
                own: choice_of(&i),
                alts: alts.clone(),
                empty: "Nothing to show: no size or model fits these members.",
                on_use: use_choice,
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
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {save.calc_status()}
                {action.error()}
            },
            on_commit,
            generation,
            CalcForm {
                method: Some(ses_calc_ui::MethodRef(&ConnectionCalc)),
                schema: schema.clone(),
                locked: save.locked(),
                uses: save.uses(),
                value: serde_json::to_value(&i).unwrap_or_default(),
                governing: gov,
                views: views(&i),
                steps: work.clone(),
                extras: load_extras(&schema, inp, &i),
                after: vec![("what".to_string(), sizing)],
                on_edit: move |(path, val): (String, serde_json::Value)| {
                    let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                    ConnectionCalc.edit(&mut v, &path, val);
                    if let Ok(next) = serde_json::from_value::<ConnectionInput>(v) {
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
                        Verdict { passes: Some(result.passes), subject: result.label.clone() }
                        RatioChips { chips: ratio_chips.clone() }
                        KeyValue { rows: summary_rows(&result) }
                        for (k, note) in result.notes.iter().enumerate() {
                            Banner { key: "{k}", tone: Tone::Info, message: note.clone() }
                        }
                    }
                }
                OptionsPod { doc: doc.clone() }
                if let Some(f) = result.fastener.as_ref() {
                    Pod { collapsible: true, stack: true, title: "Yield modes",
                        Wide {
                            SketchView { sketch: modes(f).sketch }
                            p { class: "muted",
                                "The joint gives in the weakest of these ways, so the shortest bar is the design value. When the wood crushes, thicker or denser wood helps. When the fastener bends twice, only a larger fastener does."
                            }
                        }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Load combinations (ASD)",
                    Wide { ComboTable { result: result.clone(), kind: i.kind } }
                }
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.clone() } }
                }
            }
        }
    }
}

fn pct(r: f64) -> String {
    if r.is_finite() { format!("{:.0}%", r * 100.0) } else { "—".into() }
}

fn n0(x: f64) -> String {
    ses_calc::fbd::num(x.round())
}

/// "(6) 0.148 x 3 face, (4) 0.148 x 3 joist" is 10 fasteners: the list has
/// no room for their sizes, which the results give.
fn fastener_count(listed: &str) -> String {
    let n: u32 = listed.split('(').skip(1).filter_map(|p| p.split(')').next()?.trim().parse::<u32>().ok()).sum();
    if n > 0 { n.to_string() } else { listed.to_string() }
}

/// Of the connectors that fit, the one the sheet would pick: it holds and
/// has the least to spare. Fasteners have no one best size, so none is
/// marked.
fn suggested(i: &ConnectionInput, o: &ConnOption, live: Option<&ConnectionResult>) -> bool {
    i.kind != Kind::Fasteners
        && o.passes
        && i.model.trim().is_empty()
        && live.and_then(|r| r.hardware.as_ref()).is_some_and(|h| h.model == o.input.model)
}

fn summary_rows(r: &ConnectionResult) -> Vec<(String, String)> {
    let mut rows = vec![("Connection".to_string(), r.label.clone())];
    if let Some(f) = &r.fastener {
        rows.push(("One fastener".into(), format!("Z = {} lb (mode {}), {} lb with every factor but CD", n0(f.z), f.governs, n0(f.z_all))));
    }
    if let Some(h) = &r.hardware {
        rows.push(("Fasteners".into(), h.fasteners.clone()));
        rows.push(("Loads from".into(), h.source.clone()));
    }
    for x in &r.items {
        let text = match x.unit.as_str() {
            "lb" => format!("{} / {} lb = {} ({})", n0(x.demand), n0(x.capacity), pct(x.ratio), x.combo),
            "in" => format!("{:.2} in needed, {:.2} in there ({})", x.demand, x.capacity, x.combo),
            _ => format!("{} ({})", pct(x.ratio), x.combo),
        };
        rows.push((x.name.clone(), text));
    }
    rows
}

/// Every combination, with a column pair for each force the joint has.
fn combo_rows(r: &ConnectionResult, kind: Kind) -> (Vec<String>, Vec<Vec<String>>, Option<usize>) {
    let slots = kind.slots();
    let shown: Vec<usize> = (0..slots.len()).filter(|k| *k == 0 || r.combos.iter().any(|c| c.demand[*k] > 0.0)).collect();
    let mut head = vec!["Combination".to_string(), "CD".into()];
    for k in &shown {
        head.push(format!("{}, lb", slots[*k]));
        head.push("Allowed, lb".into());
    }
    head.push("Ratio".into());
    let rows = r
        .combos
        .iter()
        .map(|c| {
            let mut row = vec![c.name.clone(), format!("{:.2}", c.cd)];
            for k in &shown {
                row.push(n0(c.demand[*k]));
                row.push(n0(c.capacity[*k]));
            }
            row.push(pct(c.ratio));
            row
        })
        .collect();
    let strong = r.combos.iter().enumerate().max_by(|a, b| a.1.ratio.total_cmp(&b.1.ratio)).map(|x| x.0);
    (head, rows, strong)
}

#[component]
fn ComboTable(result: ConnectionResult, kind: Kind) -> Element {
    let (head, rows, strong) = combo_rows(&result, kind);
    rsx! {
        ResultTable { head, rows, strong }
        p { class: "muted",
            "The largest force does not always govern: wood and nails hold a short load better than a long one, so each combination is set against its own strength."
        }
    }
}

/// The sheet's whole check for one ticked option.
fn run_connection(input: &Value) -> Result<Ran, String> {
    let i: ConnectionInput = serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
    let r = check(&i)?;
    Ok(Ran { governing: governing(&r), passes: r.passes, rows: summary_rows(&r), result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
}

fn report_body(rep: &mut ses_report::Report, i: &ConnectionInput, r: &ConnectionResult) {
    rep.h2("Summary");
    rep.kv(&summary_rows(r));
    if let Some(f) = &r.fastener {
        rep.h2("Yield modes");
        rep.raw(&format!(r#"<div class="fig">{}</div>"#, sketch_html(&modes(f).sketch)));
    }
    rep.h2("Load combinations (ASD)");
    let (head, rows, strong) = combo_rows(r, i.kind);
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    rep.table(&head, &rows, strong);
}

/// The forces and the pull, by case, and the reaction handed down the flow.
fn load_extras(schema: &Schema, mut inp: Signal<ConnectionInput>, i: &ConnectionInput) -> Vec<(String, Element)> {
    let flow = flow_text(&i.loads);
    let pulls = !matches!(i.kind, Kind::Strap | Kind::Angle);
    let (forces, pull) = (load_list(schema, "/forces"), load_list(schema, "/pull"));
    let main = match i.kind {
        Kind::Fasteners | Kind::Angle => "Shear",
        Kind::Strap => "Tension",
        _ => "Download",
    };
    vec![(
        "forces".into(),
        rsx! {
            if let Some(flow) = flow {
                p { class: "muted", "From the members above (force flow): {flow}" }
            }
            p { "{main}" }
            LoadEntries {
                loads: i.forces.clone(),
                list: forces,
                on_change: move |l: Vec<TypedLoad>| inp.write().forces = l,
            }
            if pulls {
                p { if i.kind == Kind::Fasteners { "Pull along the fasteners" } else { "Uplift" } }
                LoadEntries {
                    loads: i.pull.clone(),
                    list: pull,
                    on_change: move |l: Vec<TypedLoad>| inp.write().pull = l,
                }
            }
        },
    )]
}
