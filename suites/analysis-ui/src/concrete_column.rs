//! Concrete column workbench (ACI 318-19). Inputs come from the method's
//! schema; the axial and end-moment tables sit on their pods. The results
//! page puts your column and the optimizer's side by side (with "Use
//! optimized"), then the interaction diagram, every combination, the worked
//! steps and the sizing table.

use calc_members::concrete_column::{
    ConcreteColumnCalc, ConcreteColumnInput, ConcreteColumnOption, ConcreteColumnPick,
    ConcreteColumnResult, ID, check_and_optimize, check_column, governing, interaction_view, schema,
    section_view, size_options, views,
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
use super::wood_column::{area_and_point_tables, flow_text};

#[component]
pub fn ConcreteColumnWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Concrete column", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(ConcreteColumnInput::default);
    let schema = use_hook(schema);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<ConcreteColumnInput> = seed.as_ref().and_then(|r| serde_json::from_value(r.input.clone()).ok());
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
            if let Ok(parsed) = serde_json::from_value::<ConcreteColumnInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let asce7 = super::criteria_save::use_project_asce7();
    let preview = use_sheet(generation, move || check_and_optimize(&ConcreteColumnInput { asce7: asce7(), ..inp() }));
    let i = inp();
    let live: Option<ConcreteColumnResult> = preview().ok();
    let preview_error = preview().err();
    let gov = live.as_ref().map(governing).unwrap_or_default();
    let ratio_chips = chips(gov.clone());
    let options = use_memo(move || size_options(&inp(), 6));
    let work = live.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    let doc = {
        let input = serde_json::to_value(&i).unwrap_or_default();
        SheetDoc::new(&ConcreteColumnCalc, &(save.title)(), input)
            .governing(gov.clone(), live.as_ref().map(|r| r.passes))
            .steps(work.clone())
            .warnings(live.as_ref().map(|r| r.notes.clone()).unwrap_or_default())
            .linked(save.locked())
            .engineer(&engineer)
    };
    let optimized: Option<(ConcreteColumnOption, ConcreteColumnResult)> = live
        .as_ref()
        .and_then(|r| r.optimized.clone())
        .and_then(|o| check_column(&ConcreteColumnInput { asce7: asce7(), ..i.with_pick(&o.pick) }).ok().map(|r| (o, r)));

    let on_commit = {
        let save = save.clone();
        move |_| save.commit()
    };
    let mut use_pick = move |p: ConcreteColumnPick| {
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
                extras: extras(inp, &i),
                on_edit: move |(path, val): (String, serde_json::Value)| {
                    let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                    ConcreteColumnCalc.edit(&mut v, &path, val);
                    if let Ok(next) = serde_json::from_value::<ConcreteColumnInput>(v) {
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
                                p { class: "muted", "Your column is already the smallest that passes." }
                            }
                        }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Interaction diagram",
                    Wide {
                        SketchView { sketch: interaction_view(Some(&result)), on_pick: move |_: String| {} }
                        p { class: "muted",
                            "The outer curve is the nominal strength (Pn, Mn); the inner is the design strength φPn, φMn, flat on top at φPn,max. Each dot is one combination after slenderness: inside the curve passes. Above the balanced point the column fails by crushing, below it by the bars yielding, which is why φ rises from 0.65 to 0.90 down the curve."
                        }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Section",
                    Wide { SketchView { sketch: section_view(&i, Some(&result)), on_pick: move |_: String| {} } }
                }
                Pod { collapsible: true, stack: true, title: "Load combinations (ACI 5.3.1) and slenderness",
                    Wide { ComboTable { result: result.clone() } }
                }
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.clone() } }
                }
            }
            Pod { collapsible: true, stack: true, title: "Sizing table",
                Wide {
                    p { class: "muted",
                        "Square (or round) sections from the smallest side up, each with the least steel that passes. Keep b on the Optimizer pod holds a wall's thickness. Use puts the section, bars and ties on the sheet."
                    }
                    SizingTable { options: options(), current: i.pick(), on_use: move |o: ConcreteColumnOption| use_pick(o.pick) }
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

fn summary_rows(r: &ConcreteColumnResult) -> Vec<(String, String)> {
    let s = &r.section;
    let mut rows = vec![
        ("Section".into(), s.label.clone()),
        ("Ag, Ast, ρg".into(), format!("{:.0} in², {:.2} in², {:.2}%", s.ag, s.ast, s.rho * 100.0)),
        ("Ec, β1".into(), format!("{} psi, {:.3}", n0(r.ec), r.beta1)),
        ("Axial (service)".into(), format!(
            "D {} · L {} · S {} · Lr {} · W {} · E {} lb",
            n0(r.axial[0]), n0(r.axial[1]), n0(r.axial[2]), n0(r.axial[3]), n0(r.axial[4]), n0(r.axial[5])
        )),
        ("Po, φPn,max".into(), format!("{:.0} k, {:.0} k", r.strong.po_kip, r.strong.phi_pn_max_kip)),
        ("Governing combination".into(), r.governing.clone()),
        ("φVn".into(), format!("{:.1} k", r.phi_vn_kip)),
    ];
    for it in &r.items {
        let text = match it.unit.as_str() {
            "" => format!("{:.2} / {:.2} = {} ({})", it.demand, it.capacity, pct(it.ratio), it.combo),
            u => format!("{:.2} / {:.2} {u} = {} ({})", it.demand, it.capacity, pct(it.ratio), it.combo),
        };
        rows.push((it.name.clone(), text));
    }
    rows
}

#[component]
fn Compare(yours: ConcreteColumnResult, optimized: Option<(ConcreteColumnOption, ConcreteColumnResult)>) -> Element {
    let Some((_, o)) = optimized else {
        return rsx! { p { class: "muted", "No section in the optimizer's range carries these loads: raise f′c, brace the frame, or shorten the column." } };
    };
    let item = |r: &ConcreteColumnResult, name: &str| r.items.iter().find(|x| x.name == name).map(|x| pct(x.ratio)).unwrap_or("—".into());
    let mut rows = vec![
        vec!["Section".into(), yours.section.label.clone(), o.section.label.clone()],
        vec!["Ag, in²".into(), format!("{:.0}", yours.section.ag), format!("{:.0}", o.section.ag)],
        vec!["Ast, in² (ρg)".into(), format!("{:.2} ({:.2}%)", yours.section.ast, yours.section.rho * 100.0), format!("{:.2} ({:.2}%)", o.section.ast, o.section.rho * 100.0)],
        vec!["φPn,max, kips".into(), format!("{:.0}", yours.strong.phi_pn_max_kip), format!("{:.0}", o.strong.phi_pn_max_kip)],
    ];
    for name in calc_members::concrete_column::GOVERNING {
        rows.push(vec![name.to_string(), item(&yours, name), item(&o, name)]);
    }
    rows.push(vec!["Governing".into(), pct(yours.ratio), pct(o.ratio)]);
    rsx! {
        ResultTable { head: vec!["".to_string(), "Your design".to_string(), "Optimized".to_string()], rows }
        p { class: "muted",
            "The optimizer keeps your height, frame, loads, f′c, fy, cover and shape, steps the size up from the smallest side, and for each size tries the least steel (and ties or spiral that detail) before going bigger. Concrete is cheaper than steel, so a slightly bigger column with fewer bars usually wins."
        }
    }
}

fn combo_rows(r: &ConcreteColumnResult) -> (Vec<String>, Vec<Vec<String>>, Option<usize>) {
    let head = ["Combination", "Pu, k", "M1 / M2, k·ft", "kℓu/r (limit)", "δ", "Mc, k·ft", "P–M ratio", "Weak axis"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let rows = r
        .combos
        .iter()
        .map(|c| {
            vec![
                c.name.clone(),
                format!("{:.1}", c.pu),
                format!("{:.1} / {:.1}", c.m1, c.m2),
                format!("{:.0} ({:.0}){}", c.klu_r, c.limit, if c.slender { " slender" } else { "" }),
                format!("{:.3}", c.delta),
                format!("{:.1}", c.mc),
                pct(c.ratio),
                pct(c.ratio_weak),
            ]
        })
        .collect();
    let strong = r.combos.iter().enumerate().max_by(|a, b| a.1.ratio.max(a.1.ratio_weak).total_cmp(&b.1.ratio.max(b.1.ratio_weak))).map(|x| x.0);
    (head, rows, strong)
}

#[component]
fn ComboTable(result: ConcreteColumnResult) -> Element {
    let (head, rows, strong) = combo_rows(&result);
    rsx! {
        ResultTable { head, rows, strong }
        p { class: "muted",
            "When kℓu/r is under the limit (34 + 12 M1/M2, at most 40, braced; 22 sway) slenderness is neglected and δ = 1. Otherwise the moment is magnified: δ = Cm / (1 − Pu / 0.75Pc), and never below the minimum moment Pu(0.6 + 0.03h)."
        }
    }
}

#[component]
fn SizingTable(options: Vec<ConcreteColumnOption>, current: ConcreteColumnPick, on_use: EventHandler<ConcreteColumnOption>) -> Element {
    rsx! {
        table { class: "rs-table",
            thead { tr { th { class: "l", "Section" } th { "Ratio" } th { "Governs" } th { "Ag, in²" } th { "Ast, in²" } th { "" } } }
            tbody {
                for (k, o) in options.iter().enumerate() {
                    tr { key: "{k}",
                        td { class: "l", "{o.label}" }
                        td { class: if o.ratio > 1.0 { "bad" } else { "ok" }, {pct(o.ratio)} }
                        td { "{o.governs}" }
                        td { "{o.ag:.0}" }
                        td { "{o.ast:.2}" }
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

fn report_body(rep: &mut ses_report::Report, i: &ConcreteColumnInput, r: &ConcreteColumnResult) {
    rep.h2("Summary");
    rep.kv(&summary_rows(r));
    rep.h2("Section");
    rep.raw(&format!(r#"<div class="fig">{}</div>"#, sketch_html(&section_view(i, Some(r)))));
    rep.h2("Interaction diagram");
    rep.raw(&format!(r#"<div class="fig">{}</div>"#, sketch_html(&interaction_view(Some(r)))));
    rep.h2("Load combinations and slenderness");
    let (head, rows, strong) = combo_rows(r);
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    rep.table(&head, &rows, strong);
    if let Some(o) = &r.optimized {
        rep.h2("Optimized");
        rep.kv(&[("Smallest that passes".into(), format!("{} ({}, governs {})", o.label, pct(o.ratio), o.governs))]);
    }
}

fn moment_columns() -> Vec<LoadColumn> {
    vec![
        LoadColumn { id: "dead", label: "D", unit: "ft·lb" },
        LoadColumn { id: "live", label: "L", unit: "ft·lb" },
        LoadColumn { id: "snow", label: "S", unit: "ft·lb" },
        LoadColumn { id: "roof_live", label: "Lr", unit: "ft·lb" },
        LoadColumn { id: "wind", label: "W", unit: "ft·lb" },
        LoadColumn { id: "seismic", label: "E", unit: "ft·lb" },
    ]
}

fn extras(mut inp: Signal<ConcreteColumnInput>, i: &ConcreteColumnInput) -> Vec<(String, Element)> {
    let moments = i.moments.clone();
    vec![
        (
            "loads".into(),
            area_and_point_tables(
                i.areas.clone(),
                i.axial.clone(),
                flow_text(&i.loads),
                EventHandler::new(move |l: Vec<TypedLoad>| inp.write().areas = l),
                EventHandler::new(move |l: Vec<TypedLoad>| inp.write().axial = l),
            ),
        ),
        (
            "moments".into(),
            rsx! {
                p { class: "muted", "x = 0 is the bottom of the column; any other x is the top." }
                LoadEntries {
                    loads: moments,
                    columns: moment_columns(),
                    show_x: true,
                    on_change: move |l: Vec<TypedLoad>| inp.write().moments = l,
                }
            },
        ),
    ]
}
