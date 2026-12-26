//! Floor joist workbench, sizing first (ADR 0080, 0152): the floor load and
//! spacing, the supports, the families to size and the sizing table they
//! give. The sheet follows its Suggested joist until one is kept with Use.
//! Results: the verdict, every ticked option in full, the load on what holds
//! the joists, the longest spans, the diagrams and the worked steps.

use calc_members::joist::{
    FloorJoistCalc, FloorJoistInput, FloorJoistResult, ID, JoistOption, JoistTry, check_floor_joist, choice_of, governing,
    joist_options, schema, suggested, summary, views, work_of,
};
use calc_members::wood_beam::diagrams;
use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::Method;
use ses_calc::loads::TypedLoad;
use ses_calc::schema::Schema;
use ses_calc::work::WorkStep;
use ses_calc_ui::{CalcForm, SketchView};
use ses_report::svg::sketch_html;
use ses_ui::{Banner, Button, KeyValue, Page, Pod, Tone, Wide, bump_generation, use_page_generation, use_principal, use_sheet};
use suite_analysis::dto::RunDto;

use super::history::HistoryRestore;
use super::load_entry::{LoadEntries, load_list};
use super::options::{OptionsPod, Ran, SizePicker, SizeRow, trade, use_picked};
use super::page_save::use_page_save;
use super::ratios::chips;
use super::report::SheetDoc;
use super::result_views::{AnalysisCommands, AnalysisTitle, RatioChips, ResultTable, ResultsPage, StepList, Verdict};
use super::wood_beam::{ComboTable, DeflectionTable, at_support, combo_rows, deflection_rows, load_tags, n0, pct, use_tries};

const REVIEW_NOTICE: &str = "Lumber, LVL and LSL values come from the code library (NDS Supplement and the makers' reports); TJI values from ICC-ES ESR-1153. Rows still marked ? there are listed on Analysis › Codes; check those against your own copies.";

/// The sheet under the project's ASCE 7 edition.
fn with_edition(mut i: FloorJoistInput, asce7: &str) -> FloorJoistInput {
    i.beam.asce7 = asce7.into();
    i
}

/// The sheet with the joist `choice` on it.
fn with_choice(i: &FloorJoistInput, choice: &Value) -> Option<FloorJoistInput> {
    serde_json::from_value(FloorJoistCalc.with_choice(&serde_json::to_value(i).ok()?, choice)).ok()
}

#[component]
pub fn FloorJoistWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Floor joist", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(FloorJoistInput::default);
    let schema = use_hook(schema);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<FloorJoistInput> = seed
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
            if let Ok(parsed) = serde_json::from_value::<FloorJoistInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let asce7 = super::criteria_save::use_project_asce7();
    super::criteria_save::use_project_wood(inp, generation, FloorJoistInput::with_stock);
    let preview = use_sheet(generation, move || check_floor_joist(&with_edition(inp(), &asce7())));
    let i = inp();
    let live_result: Option<FloorJoistResult> = preview().ok();
    let preview_error = preview().err();
    let gov = live_result.as_ref().map(governing).unwrap_or_default();
    let ratio_chips = chips(gov.clone());

    // What the sizing table tries: graph edges once the sheet is saved
    // (ADR 0080), this page's own list before that.
    let tries_doc = use_tries((save.run_id)());
    let mut local_tries = use_signal(|| None::<Vec<JoistTry>>);
    let ticked: Option<Vec<JoistTry>> = tries_doc
        .as_ref()
        .and_then(|d| d.get())
        .filter(|t| t.set)
        .map(|t| t.tries.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
        .or_else(|| local_tries());
    let mut ticked_sig = use_signal(|| ticked.clone());
    if *ticked_sig.peek() != ticked {
        ticked_sig.set(ticked.clone());
    }
    // Families nobody ticked are those of the wood on the sheet at that
    // moment. Kept apart from it, they lag while the sheet loads, and it
    // would take the old wood for a pick of the engineer's.
    let tries: Vec<JoistTry> = ticked.unwrap_or_else(|| inp().usual_tries());
    let set_tries = {
        let tries_doc = tries_doc.clone();
        move |next: Vec<JoistTry>| match &tries_doc {
            Some(d) if d.get().is_some() => d.edit(|t| {
                t.tries = next.iter().filter_map(|x| serde_json::to_value(x).ok()).collect();
                t.set = true;
            }),
            _ => local_tries.set(Some(next)),
        }
    };
    let options = use_memo(move || {
        let i = with_edition(inp(), &asce7());
        let tries = ticked_sig().unwrap_or_else(|| i.usual_tries());
        joist_options(&i, &tries)
    });
    let suggestion: Option<JoistOption> = suggested(&options()).cloned();
    // Until a joist is kept, the sheet follows Suggested.
    use_effect(move || {
        let rows = options();
        let Some(best) = suggested(&rows) else { return };
        let now = inp.peek().clone();
        let choice = choice_of(&best.input);
        if !now.beam.kept && choice_of(&now) != choice && let Some(next) = with_choice(&now, &choice) {
            inp.set(next);
        }
    });

    let work: Vec<WorkStep> = live_result.as_ref().map(|r| work_of(&i, r).steps).unwrap_or_default();
    let engineer = use_principal().name;
    let alts = super::alternates::use_alternates((save.run_id)());
    let own_choice = choice_of(&i);
    let picked = use_picked(&FloorJoistCalc, alts.as_ref(), move || serde_json::to_value(with_edition(inp(), &asce7())).unwrap_or_default(), run_joist);
    let doc = {
        let input = serde_json::to_value(&i).unwrap_or_default();
        let (own, options) = picked();
        SheetDoc::new(&FloorJoistCalc, &(save.title)(), input)
            .governing(gov.clone(), live_result.as_ref().map(|r| r.passes))
            .work_from(&FloorJoistCalc, live_result.as_ref())
            .own(|rep| {
                if let Some(r) = live_result.as_ref() {
                    report_body(rep, &i, r);
                }
            })
            .warnings(live_result.as_ref().map(|r| r.notes.clone()).unwrap_or_default())
            .engineer(&engineer)
            .options(own, options)
    };
    let kept = i.beam.kept;
    let sizing = {
        let on_sheet = suggestion.as_ref().is_some_and(|o| choice_of(&o.input) == own_choice);
        let rows: Vec<SizeRow> = options().iter().map(|o| size_row(o, suggestion.as_ref() == Some(o))).collect();
        let alts = alts.clone();
        rsx! {
            Wide {
                if kept {
                    div { class: "muted",
                        "Joist kept, by Use or by a value typed for it. "
                        if suggestion.is_some() && !on_sheet {
                            Button {
                                small: true,
                                onclick: move |_| {
                                    inp.write().beam.kept = false;
                                    bump_generation(generation);
                                },
                                "Follow Suggested again"
                            }
                        }
                    }
                } else if suggestion.is_some() {
                    p { class: "muted", "The sheet follows Suggested, the lightest joist that passes in the first family ticked, until you click Use on a row." }
                } else {
                    Banner { tone: Tone::Bad, message: "No joist in the families ticked passes. Add a family, close the spacing, raise the depth limit, or add a support.".to_string() }
                }
            }
            SizePicker {
                head: vec!["Weight, plf".to_string(), "Longest clear span".to_string()],
                rows,
                own: own_choice.clone(),
                alts: alts.clone(),
                own_note: if kept { "On sheet (kept)" } else if on_sheet { "Suggested, on sheet" } else { "On sheet" },
                few: Some(4),
                empty: "Nothing to show: tick a family above, or loosen the deepest joist that fits. I-joists are sized for one simple span under the floor load alone.",
                on_use: move |choice: Value| {
                    let before = inp.peek().clone();
                    let Some(mut next) = with_choice(&before, &choice) else { return };
                    next.beam.kept = true;
                    trade(alts.as_ref(), choice_of(&before), choice);
                    inp.set(next);
                    bump_generation(generation);
                },
            }
        }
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
                method: Some(ses_calc_ui::MethodRef(&FloorJoistCalc)),
                schema: schema.clone(),
                locked: at_support(save.locked(), "/supports/1/x_ft"),
                uses: at_support(save.uses(), "/supports"),
                value: serde_json::to_value(&i).unwrap_or_default(),
                governing: gov,
                views: views(&i),
                steps: work.clone(),
                extras: extras(&schema, inp, &i, live_result.as_ref(), tries.clone(), set_tries),
                after: vec![("size".to_string(), sizing)],
                row_tags: vec![("/supports".to_string(), i.beam.support_tags())],
                on_edit: move |(path, val): (String, serde_json::Value)| {
                    let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                    FloorJoistCalc.edit(&mut v, &path, val);
                    if let Ok(next) = serde_json::from_value::<FloorJoistInput>(v) {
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
            if let Some(result) = live_result.clone() {
                Pod { collapsible: true, stack: true, title: "Result",
                    Wide {
                        Verdict { passes: Some(result.passes), subject: result.section.clone() }
                        RatioChips { chips: ratio_chips.clone() }
                        KeyValue { rows: summary(&i, &result) }
                        for (k, note) in result.notes.iter().enumerate() {
                            Banner { key: "{k}", tone: Tone::Info, message: note.clone() }
                        }
                    }
                }
                OptionsPod { doc: doc.clone() }
                Pod { collapsible: true, stack: true, title: "Load on what holds the joists",
                    Wide {
                        Table { table: line_rows(&result) }
                        p { class: "muted", "Unfactored, by case, as a line load on the wall or beam below. Enter it there by case; that sheet applies its own combinations." }
                    }
                }
                if !result.spans.is_empty() {
                    Pod { collapsible: true, stack: true, title: "Longest clear span of this joist",
                        Wide {
                            Table { table: span_rows(&result) }
                            p { class: "muted", "With the loads, bearing and limits of this sheet." }
                        }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Shear, moment, and deflection",
                    Wide {
                        if let Ok(b) = i.to_beam() {
                            SketchView { sketch: diagrams(&b, Some(&result.beam)) }
                        }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Load combinations (ASD)",
                    Wide {
                        if result.ijoist.is_some() {
                            Table { table: maker_rows(&result) }
                        } else {
                            ComboTable { result: result.beam.clone() }
                        }
                    }
                }
                if result.beam.geometry.is_continuous() {
                    Pod { collapsible: true, stack: true, title: "Deflection by span",
                        Wide { DeflectionTable { result: result.beam.clone() } }
                    }
                }
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.clone() } }
                }
            }
        }
    }
}

/// Column heads, rows and the row in bold.
type Rows = (Vec<String>, Vec<Vec<String>>, Option<usize>);

#[component]
fn Table(table: Rows) -> Element {
    let (head, rows, strong) = table;
    rsx! { ResultTable { head, rows, strong } }
}

fn heads(h: &[&str]) -> Vec<String> {
    h.iter().map(|s| s.to_string()).collect()
}

fn line_rows(r: &FloorJoistResult) -> Rows {
    let rows = r
        .line_loads
        .iter()
        .map(|l| std::iter::once(l.end.clone()).chain([l.dead_plf, l.live_plf, l.snow_plf, l.roof_live_plf].map(n0)).collect())
        .collect();
    (heads(&["Support", "D, plf", "L, plf", "S, plf", "Lr, plf"]), rows, None)
}

fn span_rows(r: &FloorJoistResult) -> Rows {
    let rows = r.spans.iter().map(|s| vec![format!("{} in", ses_calc::fbd::num(s.spacing_in)), ses_wood::beam::ft_in(s.clear_ft), s.governs.clone()]).collect();
    (heads(&["Spacing", "Longest clear span", "Governed by"]), rows, r.spans.iter().position(|s| (s.spacing_in - r.spacing_in).abs() < 1e-6))
}

/// An I-joist's combinations against the maker's values.
fn maker_rows(r: &FloorJoistResult) -> Rows {
    let rows = r.ijoist.iter().flat_map(|j| &j.combos).map(|c| vec![c.name.clone(), format!("{:.2}", c.cd), n0(c.m), pct(c.m / c.m_allow), n0(c.v), pct(c.v / c.v_allow), n0(c.r), pct(c.r / c.r_allow)]).collect();
    (heads(&["Combination", "CD", "M, ft·lb", "M / M′", "V, lb", "V / V′", "R, lb", "R / R′"]), rows, None)
}

/// A row of the sizing table.
fn size_row(o: &JoistOption, suggested: bool) -> SizeRow {
    SizeRow {
        group: o.family.clone(),
        label: o.label.clone(),
        cells: vec![format!("{:.1}", o.weight_plf), o.longest_ft.map_or("—".into(), ses_wood::beam::ft_in)],
        ratio: o.ratio,
        governs: o.governs.clone(),
        passes: o.passes,
        suggested,
        choice: choice_of(&o.input),
    }
}

/// The sheet's whole check for one ticked option.
fn run_joist(input: &Value) -> Result<Ran, String> {
    let i: FloorJoistInput = serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
    let r = check_floor_joist(&i)?;
    Ok(Ran { governing: governing(&r), passes: r.passes, rows: summary(&i, &r), result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
}

/// The sheet's own part of the report. Inputs and steps are added by
/// `SheetDoc`.
fn report_body(rep: &mut ses_report::Report, i: &FloorJoistInput, r: &FloorJoistResult) {
    fn put(rep: &mut ses_report::Report, title: &str, (head, rows, strong): Rows) {
        rep.h2(title);
        rep.table(&head.iter().map(String::as_str).collect::<Vec<_>>(), &rows, strong);
    }
    rep.h2("Summary");
    rep.kv(&summary(i, r));
    put(rep, "Load on what holds the joists (unfactored)", line_rows(r));
    if !r.spans.is_empty() {
        put(rep, "Longest clear span of this joist", span_rows(r));
    }
    if let Ok(b) = i.to_beam() {
        rep.h2("Shear, moment, and deflection");
        rep.raw(&format!(r#"<div class="fig">{}</div>"#, sketch_html(&diagrams(&b, Some(&r.beam)))));
    }
    put(rep, "Load combinations (ASD)", if r.ijoist.is_some() { maker_rows(r) } else { combo_rows(&r.beam) });
    if r.beam.geometry.is_continuous() {
        let (head, rows) = deflection_rows(&r.beam);
        put(rep, "Deflection by span", (head, rows, None));
    }
}

fn extras(
    schema: &Schema,
    mut inp: Signal<FloorJoistInput>,
    i: &FloorJoistInput,
    result: Option<&FloorJoistResult>,
    tries: Vec<JoistTry>,
    set_tries: impl FnMut(Vec<JoistTry>) + Clone + 'static,
) -> Vec<(String, Element)> {
    let line = result.map(|r| r.beam.geometry.line.clone()).unwrap_or_else(|| ses_wood::beam::first_layout(&i.beam).line);
    let list = load_list(schema, "/loads");
    vec![
        (
            "loads".into(),
            rsx! {
                LoadEntries {
                    loads: i.beam.loads.clone(),
                    list,
                    tags: load_tags(&i.beam, &line),
                    span_ft: line.length(),
                    on_change: move |loads: Vec<TypedLoad>| { inp.write().beam.loads = loads; },
                }
            },
        ),
        ("size".into(), rsx! { SizeThese { tries, on_change: set_tries } }),
    ]
}

/// Every family the sizing table can add.
fn family_menu() -> Vec<JoistTry> {
    use ses_wood::lumber::{Grade, Grading, Species};
    let mut out = vec![JoistTry::IJoist];
    for sp in Species::ALL {
        for g in [Grade::No2, Grade::No1, Grade::SelectStructural] {
            out.push(JoistTry::sawn(sp, g));
        }
    }
    for msr in ses_wood::lumber::msr_choices() {
        out.push(JoistTry::Sawn { species: Species::DougFirLarch, grading: Grading::Msr, grade: Grade::No2, msr: msr.0.into() });
    }
    out.extend(ses_wood::beam::products::beam_scl().into_iter().filter(|p| ["LVL", "LSL"].contains(&p.family.as_str())).map(|p| JoistTry::Scl { scl: p.key.clone() }));
    out
}

/// The families the sizing table tries, in order (the first gives the
/// Suggested joist), each untickable, with an "Add a family…" list.
#[component]
fn SizeThese(tries: Vec<JoistTry>, on_change: EventHandler<Vec<JoistTry>>) -> Element {
    let menu = family_menu();
    let menu_add = menu.clone();
    rsx! {
        div { class: "le",
            table {
                tbody {
                    for (k, t) in tries.iter().enumerate() {
                        tr { key: "{k}",
                            td {
                                input {
                                    r#type: "checkbox",
                                    checked: true,
                                    title: "Untick to stop sizing this family",
                                    onchange: {
                                        let tries = tries.clone();
                                        move |_| {
                                            let mut next = tries.clone();
                                            next.remove(k);
                                            on_change.call(next);
                                        }
                                    },
                                }
                            }
                            td { class: "l", "{t.label()}" if k == 0 { span { class: "muted", "  (Suggested comes from here)" } } }
                            td {
                                if k > 0 {
                                    Button {
                                        small: true,
                                        ghost: true,
                                        onclick: {
                                            let tries = tries.clone();
                                            move |_| {
                                                let mut next = tries.clone();
                                                let t = next.remove(k);
                                                next.insert(0, t);
                                                on_change.call(next);
                                            }
                                        },
                                        "Make first"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "tools",
                select {
                    value: "",
                    onchange: {
                        let tries = tries.clone();
                        move |e: Event<FormData>| {
                            let Some(t) = e.value().parse::<usize>().ok().and_then(|n| menu_add.get(n)) else { return };
                            if !tries.contains(t) {
                                on_change.call(tries.iter().chain([t]).cloned().collect());
                            }
                        }
                    },
                    option { value: "", "Add a family to size…" }
                    for (n, t) in menu.iter().enumerate() {
                        if !tries.contains(t) {
                            option { value: "{n}", "{t.label()}" }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calc_members::joist::JoistKind;

    #[test]
    fn using_a_row_puts_that_joist_on_the_sheet() {
        let i = FloorJoistInput::default();
        let rows = joist_options(&i, &JoistTry::defaults());
        assert!(rows.len() > 20);
        for o in &rows {
            let next = with_choice(&i, &choice_of(&o.input)).unwrap();
            assert_eq!(choice_of(&next), choice_of(&o.input));
            assert_eq!(check_floor_joist(&next).unwrap().section, o.label);
        }
        assert!(rows.iter().any(|o| o.input.kind == JoistKind::IJoist));
    }
}
