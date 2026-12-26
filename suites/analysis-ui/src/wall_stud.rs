//! Stud wall workbench. Inputs come from the method's schema. The Stud pod
//! ends with the sizing table (ADR 0131). The results page shows the verdict,
//! the studs beside each opening, every ticked option in full, every
//! combination and the steps.

use calc_members::stud::{
    ID, StudCheck, StudInput, StudPick, WallStudCalc, check_stud, governing, optimize, schema, size_options, views,
};
use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::Method;
use ses_calc::loads::TypedLoad;
use ses_calc::schema::Schema;
use ses_calc_ui::CalcForm;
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

const REVIEW_NOTICE: &str = "Lumber values come from the code library (NDS Supplement Tables 4A to 4C). Rows still marked ? there are listed on Analysis › Codes; check those against your printed copy.";

#[component]
pub fn WallStudWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Stud wall", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(StudInput::default);
    let schema = use_hook(schema);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<StudInput> = seed.as_ref().and_then(|r| serde_json::from_value(r.input.clone()).ok());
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
            if let Ok(parsed) = serde_json::from_value::<StudInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let asce7 = super::criteria_save::use_project_asce7();
    super::criteria_save::use_project_wood(inp, generation, StudInput::with_stock);
    let scope = ses_ui::use_project_scope().map(|s| s()).unwrap_or_default();
    let criteria = super::criteria_save::use_criteria_doc((!scope.is_empty()).then_some(scope));
    // The wind sheet's line is kept with the inputs, so a saved sheet says
    // what it was worked with.
    use_effect(move || {
        let line = ready(inp(), String::new(), criteria).wind_line;
        if inp.peek().wind_line != line {
            inp.write().wind_line = line;
        }
    });
    let preview = use_sheet(generation, move || check_stud(&ready(inp(), asce7(), criteria)));
    let i = inp();
    let schema = with_blocks(schema.clone(), criteria.and_then(|d| d.get()).as_ref(), &i.wind_block);
    let live: Option<StudCheck> = preview().ok();
    let preview_error = preview().err();
    let gov = live.as_ref().map(governing).unwrap_or_default();
    let ratio_chips = chips(gov.clone());
    let options = use_memo(move || size_options(&ready(inp(), asce7(), criteria)));
    let best = use_memo(move || optimize(&ready(inp(), asce7(), criteria)));
    // A sheet that follows takes the smallest that works (ADR 0180).
    {
        let save = save.clone();
        use_effect(move || {
            let Some(o) = best() else { return };
            let now = inp.peek().clone();
            if now.follow && save.locked().is_empty() && now.pick() != o.pick {
                inp.set(now.with_pick(&o.pick));
            }
        });
    }
    let work = live.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    let alts = super::alternates::use_alternates((save.run_id)());
    let picked = use_picked(
        &WallStudCalc,
        alts.as_ref(),
        move || serde_json::to_value(ready(inp(), asce7(), criteria)).unwrap_or_default(),
        run_studs,
    );
    let doc = {
        let input = serde_json::to_value(&i).unwrap_or_default();
        let (own, options) = picked();
        SheetDoc::new(&WallStudCalc, &(save.title)(), input)
            .governing(gov.clone(), live.as_ref().map(|r| r.passes))
            .work_from(&WallStudCalc, live.as_ref())
        .own(|r| {
            if let Some(result) = live.as_ref() {
                report_body(r, result);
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
    // The sizing table: picked on the input page (ADR 0131).
    let sizing = {
        let mut use_choice = {
            let alts = alts.clone();
            move |choice: Value| {
                let before = serde_json::to_value(&*inp.peek()).unwrap_or_default();
                let Ok(mut next) = serde_json::from_value::<StudInput>(WallStudCalc.with_choice(&before, &choice)) else { return };
                trade(alts.as_ref(), WallStudCalc.choice(&before), choice);
                next.follow = false;
                inp.set(next);
                bump_generation(generation);
            }
        };
        let best = best().map(|o| choice_of(&i, &o.pick));
        let own = choice_of(&i, &i.pick());
        let rows: Vec<SizeRow> = options()
            .iter()
            .map(|o| {
                let choice = choice_of(&i, &o.pick);
                SizeRow {
                    group: o.pick.nominal.label().to_string(),
                    label: o.label.clone(),
                    cells: vec![format!("{:.2}", o.area_per_ft), format!("{:.1}", o.max_height_ft)],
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
                head: ["Area, in² per ft", "Tallest, ft"].map(String::from).to_vec(),
                rows,
                own: own.clone(),
                alts: alts.clone(),
                empty: "Nothing to show: fix the inputs first.",
                on_use: move |c: Value| use_choice(c),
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
                method: Some(ses_calc_ui::MethodRef(&WallStudCalc)),
                schema: schema.clone(),
                locked: save.locked(),
                uses: save.uses(),
                value: serde_json::to_value(&i).unwrap_or_default(),
                governing: gov,
                views: views(&i),
                steps: work.clone(),
                extras: load_extras(&schema, inp, &i),
                after: vec![("stud".to_string(), sizing)],
                on_edit: move |(path, val): (String, serde_json::Value)| {
                    let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                    WallStudCalc.edit(&mut v, &path, val);
                    if let Ok(next) = serde_json::from_value::<StudInput>(v) {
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
                        Verdict { passes: Some(result.passes), missing: result.missing.clone(), subject: result.section.label.clone() }
                        RatioChips { chips: ratio_chips.clone() }
                        KeyValue { rows: summary_rows(&result) }
                        for (k, note) in result.notes.iter().enumerate() {
                            Banner { key: "{k}", tone: Tone::Info, message: note.clone() }
                        }
                    }
                }
                OptionsPod { doc: doc.clone() }
                if !result.openings.is_empty() {
                    Pod { collapsible: true, stack: true, title: "Studs beside each opening",
                        Wide { OpeningTable { result: result.clone() } }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Load combinations on one stud (ASD)",
                    Wide { ComboTable { result: result.clone() } }
                }
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.clone() } }
                }
            }
        }
    }
}

type Criteria = Option<ses_ui::Doc<ses_criteria::DesignCriteria>>;

/// The inputs with what the project's design criteria give them.
fn ready(mut i: StudInput, asce7: String, criteria: Criteria) -> StudInput {
    if !asce7.is_empty() {
        i.asce7 = asce7;
    }
    if let Some(c) = criteria.and_then(|d| d.get())
        && calc_members::stud::follow_wind(&mut i, &c).is_err()
    {
        i.wind_line = None;
    }
    i
}

/// The wind sheet box as a list of the project's blocks. Without a project
/// there is no wind sheet, so there is no box.
fn with_blocks(mut schema: Schema, c: Option<&ses_criteria::DesignCriteria>, now: &str) -> Schema {
    let blocks: Vec<(&str, &str)> = c.into_iter().flat_map(|c| &c.building.blocks).filter(|b| !b.porch).map(|b| (b.id.as_str(), b.name.as_str())).collect();
    if blocks.is_empty() {
        schema.inputs.retain(|s| s.path != "/wind_block" || !now.is_empty());
    } else if let Some(s) = schema.inputs.iter_mut().find(|s| s.path == "/wind_block") {
        let worst = (calc_members::stud::WORST_BLOCK, "The part with the most wind");
        let all: Vec<(&str, &str)> = [("", "Typed below"), worst].into_iter().chain(blocks).collect();
        s.kind = ses_calc::schema::Kind::choice(&all);
    }
    schema
}

fn pct(r: f64) -> String {
    if r.is_finite() { format!("{:.0}%", r * 100.0) } else { "—".into() }
}

fn n0(x: f64) -> String {
    ses_calc::fbd::num(x.round())
}

fn summary_rows(r: &StudCheck) -> Vec<(String, String)> {
    let f = &r.factors;
    let [d, l, s, lr] = r.loads.axial.map(n0);
    let mut rows = vec![
        ("Studs".into(), r.section.label.clone()),
        ("Values from".into(), f.source.clone()),
        ("Load on one stud (service)".into(), format!("D {d} · L {l} · S {s} · Lr {lr} lb")),
        ("On its face (strength)".into(), format!("W {:.1} · E {:.1} plf", r.loads.wind_plf, r.loads.seismic_plf)),
        ("Tallest that passes".into(), format!("{:.2} ft", r.max_height_ft)),
    ];
    for it in &r.items {
        let text = match it.unit.as_str() {
            _ if it.demand <= 0.0 => it.combo.clone(),
            "psi" => format!("{} / {} psi = {} ({})", n0(it.demand), n0(it.capacity), pct(it.ratio), it.combo),
            "in" => format!("{:.2} / {:.2} in = {} ({})", it.demand, it.capacity, pct(it.ratio), it.combo),
            _ => format!("{} ({})", pct(it.ratio), it.combo),
        };
        rows.push((it.name.clone(), text));
    }
    rows
}

fn table_head(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

fn opening_rows(r: &StudCheck) -> (Vec<String>, Vec<Vec<String>>, Option<usize>) {
    let head = table_head(&["Opening", "Width, ft", "Kings, each side", "Kings use", "King bow, in", "Trimmers, each side", "Trimmers use", "Header reaction D / L / S / Lr, lb"]);
    let rows = r
        .openings
        .iter()
        .map(|o| {
            vec![
                o.label.clone(),
                format!("{:.2}", o.width_ft),
                format!("({}){}", o.kings, if o.kings_auto { " auto" } else { "" }),
                format!("{} {}", pct(o.king_ratio), o.king_governs),
                format!("{:.2} of {:.2}", o.king_defl_in, o.king_defl_limit_in),
                format!("({}){}", o.trimmers, if o.trimmers_auto { " auto" } else { "" }),
                format!("{} {}", pct(o.trimmer_ratio), o.trimmer_governs),
                o.reaction.map(n0).join(" / "),
            ]
        })
        .collect();
    let worst = |o: &calc_members::stud::OpeningCheck| o.king_ratio.max(o.trimmer_ratio);
    let strong = r.openings.iter().enumerate().max_by(|a, b| worst(a.1).total_cmp(&worst(b.1))).map(|x| x.0);
    (head, rows, strong)
}

#[component]
fn OpeningTable(result: StudCheck) -> Element {
    let (head, rows, strong) = opening_rows(&result);
    rsx! {
        ResultTable { head, rows, strong }
        p { class: "muted",
            "Kings hold the wind that an opening gathers, so a wide door needs more of them. Trimmers hold up the header. The header itself is a beam sheet: give it the reactions shown here."
        }
    }
}

fn combo_rows(r: &StudCheck) -> (Vec<String>, Vec<Vec<String>>, Option<usize>) {
    let head = table_head(&["Combination", "CD", "P, lb", "M, in·lb", "CP", "fc / Fc′", "fb / Fb′", "Ratio"]);
    let rows = r
        .combos
        .iter()
        .map(|c| {
            vec![
                c.name.clone(),
                format!("{:.2}", c.cd),
                n0(c.p_lb),
                n0(c.m_in_lb),
                format!("{:.3}", c.cp),
                format!("{} / {}", n0(c.fc), n0(c.fc_adj)),
                if c.m_in_lb > 0.0 { format!("{} / {}", n0(c.fb), n0(c.fb_adj)) } else { "—".into() },
                pct(c.ratio),
            ]
        })
        .collect();
    let strong = r.combos.iter().enumerate().max_by(|a, b| a.1.ratio.total_cmp(&b.1.ratio)).map(|x| x.0);
    (head, rows, strong)
}

#[component]
fn ComboTable(result: StudCheck) -> Element {
    let (head, rows, strong) = combo_rows(&result);
    rsx! {
        ResultTable { head, rows, strong }
        p { class: "muted",
            "CP changes by combination because Fc* carries the combination's CD: a gust (CD 1.6) raises Fc* and so lowers CP."
        }
    }
}

/// What `pick` on this sheet is, as an option.
fn choice_of(i: &StudInput, pick: &StudPick) -> Value {
    WallStudCalc.choice(&serde_json::to_value(i.with_pick(pick)).unwrap_or_default())
}

/// The sheet's whole check for one ticked option.
fn run_studs(input: &Value) -> Result<Ran, String> {
    let i: StudInput = serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
    let r = check_stud(&i)?;
    Ok(Ran { governing: governing(&r), passes: r.passes, rows: summary_rows(&r), result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
}

fn report_body(rep: &mut ses_report::Report, r: &StudCheck) {
    let mut table = |title: &str, (head, rows, strong): (Vec<String>, Vec<Vec<String>>, Option<usize>)| {
        rep.h2(title);
        let head: Vec<&str> = head.iter().map(String::as_str).collect();
        rep.table(&head, &rows, strong);
    };
    if !r.openings.is_empty() {
        table("Studs beside each opening", opening_rows(r));
    }
    table("Load combinations on one stud (ASD)", combo_rows(r));
}

fn load_extras(schema: &Schema, mut inp: Signal<StudInput>, i: &StudInput) -> Vec<(String, Element)> {
    vec![(
        "loads".into(),
        rsx! {
            p { "Floors and roofs" }
            LoadEntries {
                loads: i.areas.clone(),
                list: load_list(schema, "/areas"),
                show_width: true,
                on_change: move |l: Vec<TypedLoad>| inp.write().areas = l,
            }
            p { "Line loads" }
            LoadEntries {
                loads: i.lines.clone(),
                list: load_list(schema, "/lines"),
                on_change: move |l: Vec<TypedLoad>| inp.write().lines = l,
            }
        },
    )]
}
