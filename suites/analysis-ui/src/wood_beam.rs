//! Wood beam and header workbench. Inputs come from the method's schema;
//! the results page shows the verdict, the shear/moment/deflection
//! diagrams, every combination, reactions by case for the post or footing
//! below, the worked steps, and a sizing table whose rows can be put back
//! on the sheet.

use calc_members::wood_beam::{
    ID, SizeOption, WoodBeamCalc, WoodBeamInput, WoodBeamResult, check_beam, diagrams, governing,
    schema, size_options, views,
};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc_ui::{CalcForm, SketchView};
use ses_ui::{
    Banner, KeyValue, Page, Pod, Tone, Wide, bump_generation, use_page_generation, use_sheet,
};
use suite_analysis::dto::RunDto;

use super::history::HistoryRestore;
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::{RatioChip, chips};
use super::result_views::{AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips};

const REVIEW_NOTICE: &str = "Sawn lumber and glulam reference values are typed from the NDS Supplement, and SCL values are generic grades from maker literature. Check them against the printed tables and the evaluation report of the product specified.";

const STYLE: &str = r#"
.wb-table { border-collapse: collapse; width: 100%; font-size: 13px; }
.wb-table th, .wb-table td { padding: 4px 8px; border-bottom: 1px solid var(--line, #ddd); text-align: right; }
.wb-table th:first-child, .wb-table td:first-child, .wb-table .wb-left { text-align: left; }
.wb-table tr.wb-gov td { font-weight: 600; }
.wb-step { padding: 8px 0; border-bottom: 1px solid var(--line, #eee); }
.wb-step h4 { margin: 0 0 4px 0; font-size: 14px; }
.wb-step .wb-formula { font-family: var(--mono, monospace); font-size: 13px; }
.wb-step .wb-subst { font-size: 13px; opacity: 0.85; }
.wb-step .wb-result { font-size: 13px; font-weight: 600; }
.wb-step .wb-cites { font-size: 12px; opacity: 0.7; }
"#;

fn ratio_class(r: f64) -> &'static str {
    if r > 1.0 { "ff-bad" } else { "ff-ok" }
}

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

    let preview = use_sheet(generation, move || check_beam(&inp()));
    let i = inp();
    let live_result: Option<WoodBeamResult> = preview().ok();
    let preview_error = preview().err();
    let gov = live_result.as_ref().map(governing).unwrap_or_default();
    let ratio_chips = chips(gov.clone());
    let options = use_memo(move || size_options(&inp()));

    let on_commit = {
        let save = save.clone();
        move |_| save.commit()
    };

    rsx! {
        style { {STYLE} }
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
                value: serde_json::to_value(&i).unwrap_or_default(),
                governing: gov,
                views: views(&i),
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
        Page {
            title: "Results",
            commands: rsx! {
                PrintCommand {
                    on_print: {
                        let live = live_result.clone();
                        let chips = ratio_chips.clone();
                        let title = (save.title)();
                        move |_| {
                            if let Some(result) = live.clone() {
                                print_html(&report_html(&title, &result, &chips));
                            }
                        }
                    },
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
                    Wide { StepList { result: result.clone() } }
                }
            }
            Pod { collapsible: true, stack: true, title: "Sizing table",
                Wide {
                    p { class: "muted",
                        "Common sections for the same span, loads, and conditions: the lightest that pass in each family, or the strongest if none passes. Set a maximum width on the Member pod to keep only sections that fit the wall. Use puts the section on the sheet."
                    }
                    SizingTable {
                        options: options(),
                        current: i.pick(),
                        on_use: move |o: SizeOption| {
                            let next = inp.peek().with_pick(&o.pick);
                            inp.set(next);
                            bump_generation(generation);
                        },
                    }
                }
            }
        }
    }
}

#[component]
fn BeamVerdict(result: WoodBeamResult, chips: Vec<RatioChip>) -> Element {
    let passes = result.passes;
    rsx! {
        div { class: "verdict",
            span { class: if passes { "result-pass" } else { "result-fail" },
                if passes { "PASSES" } else { "FAILS" }
            }
            span { " {result.section.label}" }
        }
        RatioChips { chips }
        KeyValue { rows: summary_rows(&result) }
        for (k, note) in result.notes.iter().enumerate() {
            Banner { key: "{k}", tone: Tone::Info, message: note.clone() }
        }
    }
}

#[component]
fn ComboTable(result: WoodBeamResult) -> Element {
    rsx! {
        table { class: "wb-table",
            thead { tr {
                th { "Combination" } th { "CD" } th { "CL" } th { "M, ft·lb" } th { "Bending" }
                th { "V at d, lb" } th { "Shear" } th { "R max, lb" }
            } }
            tbody {
                for c in result.combos.iter() {
                    tr { key: "{c.name}", class: if c.name == result.governing_combo { "wb-gov" } else { "" },
                        td { "{c.name}" }
                        td { "{c.cd:.2}" }
                        td { "{c.cl:.3}" }
                        td { {n0(c.m)} }
                        td { class: ratio_class(c.bending_ratio), title: format!("fb {} / Fb′ {} psi", n0(c.fb_actual), n0(c.fb_adj)), {pct(c.bending_ratio)} }
                        td { {n0(c.v_design)} }
                        td { class: ratio_class(c.shear_ratio), title: format!("fv {} / Fv′ {} psi", n0(c.fv_actual), n0(c.fv_adj)), {pct(c.shear_ratio)} }
                        td { {n0(c.r_left.max(c.r_right))} }
                    }
                }
            }
        }
        p { class: "muted",
            "Each combination uses the load duration factor of its shortest load (NDS Table 2.3.2): a dead-only check at 0.9 can govern a heavily dead-loaded beam even though its load is smaller."
        }
    }
}

#[component]
fn ReactionTable(result: WoodBeamResult) -> Element {
    rsx! {
        table { class: "wb-table",
            thead { tr { th { "Case" } th { "Left, lb" } th { "Right, lb" } } }
            tbody {
                for r in result.reactions.iter() {
                    tr { key: "{r.case}",
                        td { "{r.case}" }
                        td { {n0(r.left)} }
                        td { {n0(r.right)} }
                    }
                }
            }
        }
        p { class: "muted",
            "Unfactored, by case, for the post, king/trimmer, or footing below: each check below applies its own combinations."
        }
    }
}

#[component]
fn StepList(result: WoodBeamResult) -> Element {
    rsx! {
        for (k, s) in result.steps.iter().enumerate() {
            div { key: "{k}", class: "wb-step",
                h4 { "{k + 1}. {s.title}" }
                div { class: "wb-formula", "{s.formula}" }
                div { class: "wb-subst", "{s.subst}" }
                div { class: "wb-result", "{s.result}" }
                if !s.cites.is_empty() {
                    div { class: "wb-cites",
                        {s.cites.iter().map(|c| format!("NDS {} {}", c.loc, c.title)).collect::<Vec<_>>().join(" · ")}
                    }
                }
            }
        }
    }
}

#[component]
fn SizingTable(
    options: Vec<SizeOption>,
    current: calc_members::wood_beam::SectionPick,
    on_use: EventHandler<SizeOption>,
) -> Element {
    rsx! {
        table { class: "wb-table",
            thead { tr { th { "Family" } th { class: "wb-left", "Section" } th { "Ratio" } th { "Governs" } th { "Weight, plf" } th { "" } } }
            tbody {
                for (k, o) in options.iter().enumerate() {
                    tr { key: "{k}",
                        td { "{o.family}" }
                        td { class: "wb-left", "{o.label}" }
                        td { class: ratio_class(o.ratio), {pct(o.ratio)} }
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

fn report_html(title: &str, r: &WoodBeamResult, chips: &[RatioChip]) -> String {
    let rows = summary_rows(r)
        .into_iter()
        .map(|(k, v)| format!("<tr><td>{}</td><td>{}</td></tr>", escape(&k), escape(&v)))
        .collect::<String>();
    let combos = r
        .combos
        .iter()
        .map(|c| {
            format!(
                "<tr><td>{}</td><td>{:.2}</td><td>{:.3}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(&c.name), c.cd, c.cl, n0(c.m), pct(c.bending_ratio), n0(c.v_design), pct(c.shear_ratio)
            )
        })
        .collect::<String>();
    let reactions = r
        .reactions
        .iter()
        .map(|x| format!("<tr><td>{}</td><td>{}</td><td>{}</td></tr>", escape(&x.case), n0(x.left), n0(x.right)))
        .collect::<String>();
    let steps = r
        .steps
        .iter()
        .enumerate()
        .map(|(k, s)| {
            format!(
                "<h3>{}. {}</h3><p><code>{}</code><br>{}<br><b>{}</b></p>",
                k + 1, escape(&s.title), escape(&s.formula), escape(&s.subst), escape(&s.result)
            )
        })
        .collect::<String>();
    let notes = r.notes.iter().map(|n| format!("<li>{}</li>", escape(n))).collect::<String>();
    let chips = chips
        .iter()
        .map(|c| format!("<li>{} {}</li>", escape(&c.label), c.percent()))
        .collect::<String>();
    format!(
        "<html><head><meta charset=\"utf-8\"><title>{t}</title></head><body><h1>{t}</h1><h2>{v}</h2><ul>{chips}</ul>\
         <table>{rows}</table><h2>Load combinations (ASD)</h2><table><tr><th>Combination</th><th>CD</th><th>CL</th><th>M, ft·lb</th><th>Bending</th><th>V at d, lb</th><th>Shear</th></tr>{combos}</table>\
         <h2>Reactions by case</h2><table><tr><th>Case</th><th>Left, lb</th><th>Right, lb</th></tr>{reactions}</table>\
         <h2>Calculation</h2>{steps}<ul>{notes}</ul></body></html>",
        t = escape(title),
        v = if r.passes { format!("{}: PASSES", escape(&r.section.label)) } else { format!("{}: FAILS", escape(&r.section.label)) },
    )
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
