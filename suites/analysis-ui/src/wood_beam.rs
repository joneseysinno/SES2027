//! Wood beam and header workbench, sizing first (ADR 0080). Inputs: the
//! table of supports (ADR 0127), one list of loads, and the families
//! to size. Results: the verdict, the sizing table (the sheet follows its
//! Suggested section until one is kept with Use), contractor options, the
//! diagrams, every combination, reactions by case and the worked steps.

use calc_members::wood_beam::{
    ID, SizeOption, SizeTry, WoodBeamCalc, WoodBeamInput, WoodBeamResult, check_beam, choice_of, diagrams,
    governing, lengths_text, page_steps, schema, size_options, suggested, views,
};
use ses_calc_store::dto::{AlternatesState, SetTries, TriesState};
use ses_ui::{Doc, DocSpec, Stored, use_doc};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc::loads::TypedLoad;
use ses_calc::schema::Schema;
use ses_calc::work::WorkStep;
use ses_calc_ui::{CalcForm, SketchView};
use ses_report::svg::sketch_html;
use ses_ui::{
    Banner, Button, EngineerInput, KeyValue, Page, Pod, Tone, Wide, bump_generation, use_page_generation,
    use_principal, use_sheet,
};
use suite_analysis::dto::RunDto;

use super::history::HistoryRestore;
use super::load_entry::{LoadEntries, load_list};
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

    // What the sizing table tries: graph edges once the sheet is saved
    // (ADR 0080), this page's own list before that.
    let tries_doc = use_tries((save.run_id)());
    let mut local_tries = use_signal(SizeTry::defaults);
    let tries: Vec<SizeTry> = tries_doc
        .as_ref()
        .and_then(|d| d.get())
        .filter(|t| t.set)
        .map(|t| t.tries.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
        .unwrap_or_else(|| local_tries());
    let mut tries_sig = use_signal(|| tries.clone());
    if *tries_sig.peek() != tries {
        tries_sig.set(tries.clone());
    }
    let set_tries = {
        let tries_doc = tries_doc.clone();
        move |next: Vec<SizeTry>| match &tries_doc {
            Some(d) if d.get().is_some() => d.edit(|t| {
                t.tries = next.iter().filter_map(|x| serde_json::to_value(x).ok()).collect();
                t.set = true;
            }),
            _ => local_tries.set(next),
        }
    };
    let options = use_memo(move || size_options(&WoodBeamInput { asce7: asce7(), ..inp() }, &tries_sig()));
    let suggestion: Option<SizeOption> = suggested(&options()).cloned();
    // Until a section is kept, the sheet follows Suggested.
    use_effect(move || {
        let rows = options();
        let Some(best) = suggested(&rows) else { return };
        let now = inp.peek().clone();
        if !now.kept && !now.is_on_sheet(best) {
            inp.set(now.with_option(best));
        }
    });

    // The worked steps are drawn from the page graph (ADR 0107).
    let work: Vec<WorkStep> = live_result.as_ref().map(|r| page_steps(&i, r)).unwrap_or_default();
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
                locked: at_support(save.locked(), "/supports/1/x_ft"),
                uses: at_support(save.uses(), "/supports"),
                value: serde_json::to_value(&i).unwrap_or_default(),
                governing: gov,
                views: views(&i),
                steps: work.clone(),
                extras: beam_extras(&schema, inp, &i, live_result.as_ref(), tries.clone(), set_tries),
                row_tags: vec![("/supports".to_string(), i.support_tags())],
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
                        if i.kept {
                            div { class: "muted",
                                "Section kept with Use. "
                                if suggestion.as_ref().is_some_and(|o| !i.is_on_sheet(o)) {
                                    Button {
                                        small: true,
                                        onclick: move |_| {
                                            inp.write().kept = false;
                                            bump_generation(generation);
                                        },
                                        "Follow Suggested again"
                                    }
                                }
                            }
                        } else if suggestion.is_some() {
                            p { class: "muted", "Suggested: the lightest section that passes in the first family tried. It follows the loads until you click Use on a row." }
                        } else {
                            Banner { tone: Tone::Bad, message: "No section in the families tried passes. Add a family under Size these, raise the fit limits, or add jack studs.".to_string() }
                        }
                    }
                }
            }
            Pod { collapsible: true, stack: true, title: "Sizing table",
                Wide {
                    SizingTable {
                        options: options(),
                        input: i.clone(),
                        suggested: suggestion.clone(),
                        alts: alts.clone(),
                        on_use: {
                            let alts = alts.clone();
                            move |o: SizeOption| {
                                let before = inp.peek().clone();
                                let mut next = before.with_option(&o);
                                next.kept = true;
                                // Using an offered section swaps it with the sheet's own,
                                // so the contractor keeps the same set of options.
                                if let Some(d) = &alts {
                                    let chosen = choice_of(&next, &o.pick);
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
            if let Some(result) = live_result.clone() {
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
                        SketchView { sketch: diagrams(&i, Some(&result)) }
                    }
                }
                Pod { collapsible: true, stack: true, title: "Load combinations (ASD)",
                    Wide { ComboTable { result: result.clone() } }
                }
                Pod { collapsible: true, stack: true, title: "Reactions by case",
                    Wide { ReactionTable { result: result.clone() } }
                }
                if result.geometry.is_continuous() {
                    Pod { collapsible: true, stack: true, title: "Deflection by span",
                        Wide { DeflectionTable { result: result.clone() } }
                    }
                }
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.clone() } }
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
                n0(c.r_max.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
            ]
        })
        .collect();
    let strong = r.combos.iter().position(|c| c.name == r.governing_combo);
    (head, rows, strong)
}

/// Reactions by case, a column per support. On a beam of several spans the
/// largest, and the smallest where it differs (live load on other spans).
fn reaction_rows(r: &WoodBeamResult) -> (Vec<String>, Vec<Vec<String>>) {
    let head = std::iter::once("Case".to_string()).chain(r.geometry.names.iter().map(|n| format!("{n}, lb"))).collect();
    let rows = r
        .reactions
        .iter()
        .map(|x| {
            let at = x.max.iter().zip(&x.min).map(|(hi, lo)| if (hi - lo).abs() < 0.5 { n0(*hi) } else { format!("{} ({})", n0(*hi), n0(*lo)) });
            std::iter::once(x.case.clone()).chain(at).collect()
        })
        .collect();
    (head, rows)
}

#[component]
fn ReactionTable(result: WoodBeamResult) -> Element {
    let (head, rows) = reaction_rows(&result);
    rsx! {
        ResultTable { head, rows }
        p { class: "muted",
            "Unfactored, by case, for the post, king/trimmer, or footing below: each check below applies its own combinations."
            if result.geometry.is_continuous() {
                " Each is the largest, with the load on the spans that make it so; the smallest is in brackets where it differs, and a minus sign means the beam lifts there."
            }
        }
    }
}

/// Deflection of every span and overhang against its own limits.
fn deflection_rows(r: &WoodBeamResult) -> (Vec<String>, Vec<Vec<String>>) {
    let head = ["Length", "L for limit, ft", "Δ transient, in", "Limit, in", "Δ total, in", "Limit, in"].map(String::from).to_vec();
    let rows = r
        .deflection
        .spans
        .iter()
        .map(|s| {
            vec![s.name.clone(), format!("{:.2}", s.limit_ft), format!("{:.3}", s.live_in), format!("{:.3}", s.live_limit_in), format!("{:.3}", s.total_in), format!("{:.3}", s.total_limit_in)]
        })
        .collect();
    (head, rows)
}

#[component]
fn DeflectionTable(result: WoodBeamResult) -> Element {
    let (head, rows) = deflection_rows(&result);
    rsx! {
        ResultTable { head, rows }
        p { class: "muted", "Each with the live and snow load placed for that length. An overhang's limit is taken over twice its length (IBC Table 1604.3)." }
    }
}

#[component]
fn SizingTable(
    options: Vec<SizeOption>,
    input: WoodBeamInput,
    suggested: Option<SizeOption>,
    alts: Option<Doc<AlternatesState>>,
    on_use: EventHandler<SizeOption>,
) -> Element {
    let mut show_all = use_signal(|| false);
    let mut families: Vec<(usize, String)> = Vec::new();
    for o in &options {
        if !families.iter().any(|(k, _)| *k == o.try_index) {
            families.push((o.try_index, o.family.clone()));
        }
    }
    let studs = |o: &SizeOption| -> String {
        match o.studs.first() {
            None | Some(0) if o.studs.iter().all(|s| *s == 0) => "—".into(),
            Some(a) if o.studs.iter().all(|s| s == a) => format!("{a}"),
            _ => o.studs.iter().map(|n| if *n == 0 { "—".to_string() } else { n.to_string() }).collect::<Vec<_>>().join(" / "),
        }
    };
    rsx! {
        p { class: "muted",
            "Every section of each family ticked under Size these, checked with this sheet's supports and loads, lightest first. Use puts a section on the sheet and keeps it; Offer gives a passing section to the contractor as an alternate (tick several)."
        }
        if options.is_empty() {
            p { class: "muted", "Nothing to show: tick a family under Size these, or loosen the widest and deepest section that fit." }
        }
        table { class: "rs-table",
            thead { tr { th { class: "l", "Section" } th { "Weight, plf" } th { "Worst" } th { "Governs" } th { "Jack studs" } th { "" } th { "Offer" } } }
            tbody {
                for (k, family) in families.iter() {
                    tr { key: "fam-{k}", td { class: "l", colspan: "7", strong { "{family}" } } }
                    for (n, o) in options.iter().filter(|o| o.try_index == *k).enumerate().filter(|(n, o)| show_all() || (*n < 3 && o.passes) || (*n == 0)) {
                        {
                            let on_sheet = input.is_on_sheet(o);
                            let is_suggested = suggested.as_ref() == Some(o);
                            let choice = choice_of(&input.with_option(o), &o.pick);
                            let on = super::alternates::offered(alts.as_ref(), &choice);
                            let usable = alts.is_some() && (o.passes || on) && !on_sheet;
                            let why = if alts.is_none() {
                                "Save the sheet in a project to offer alternates"
                            } else if !o.passes {
                                "Only a passing section can be offered"
                            } else {
                                "Offer this section to the contractor as an alternate"
                            };
                            let alts = alts.clone();
                            let label = o.label.clone();
                            let row_class = if on_sheet && !o.passes { "bad" } else if on_sheet { "strong" } else { "" };
                            rsx! {
                                tr { key: "{k}-{n}", class: row_class,
                                    td { class: "l", "{o.label}" }
                                    td { "{o.weight_plf:.1}" }
                                    td { class: if o.ratio > 1.0 { "bad" } else { "ok" }, {pct(o.ratio)} }
                                    td { "{o.governs}" }
                                    td { {studs(o)} }
                                    td {
                                        if on_sheet && !input.kept && is_suggested {
                                            span { class: "ok", "Suggested, on sheet" }
                                        } else if on_sheet {
                                            span { class: if o.passes { "muted" } else { "bad" }, "On sheet (kept)" }
                                        } else {
                                            if is_suggested {
                                                span { class: "muted", "Suggested " }
                                            }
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
        Button { small: true, onclick: move |_| show_all.toggle(), if show_all() { "Show the three lightest" } else { "Show all sizes" } }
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
    let g = &r.geometry;
    let mut rows = vec![
        ("Section".into(), r.section.label.clone()),
        ("Lengths".into(), lengths_text(g)),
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
        if g.is_continuous() {
            for b in &c.bends {
                let what = if b.hogging { "M over supports" } else { "M in spans" };
                rows.push((what.into(), format!("{} ft·lb at {:.2} ft, {}", n0(b.m), b.x, pct(b.ratio))));
            }
        } else {
            rows.push(("M max".into(), format!("{} ft·lb at {:.2} ft", n0(c.m), c.x_m)));
        }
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
    for b in &r.bearings {
        let need = if b.jacks > 0 { format!(", {} jack stud(s) needed", b.jacks) } else { String::new() };
        rows.push((
            format!("{} {} on {}", if g.is_continuous() { "Support" } else { "End" }, b.end, b.on),
            format!("R = {} lb; ℓb {:.2} of {:.2} in (Fc⊥′ {} psi){need}", n0(b.reaction), b.required_in, b.provided_in, n0(b.fc_perp)),
        ));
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
    let (head, rows) = reaction_rows(r);
    rep.table(&head.iter().map(String::as_str).collect::<Vec<_>>(), &rows, None);
    if r.geometry.is_continuous() {
        rep.h2("Deflection by span");
        let (head, rows) = deflection_rows(r);
        rep.table(&head.iter().map(String::as_str).collect::<Vec<_>>(), &rows, None);
    }
}

/// A drawn member feeds its span as `/opening_ft` (ADR 0127): on this form
/// that is the second support's position, in the table of supports.
fn at_support(paths: Vec<(String, String)>, to: &str) -> Vec<(String, String)> {
    paths.into_iter().map(|(p, v)| (if p == "/opening_ft" { to.to_string() } else { p }, v)).collect()
}

/// What the picture calls each load, in row order.
fn load_tags(i: &WoodBeamInput, line: &ses_calc::continuous::Line) -> Vec<String> {
    let drawn = ses_wood::beam::entered_loads(i, line);
    let mut tags = vec![String::new(); i.loads.len()];
    let named = drawn.points.into_iter().map(|p| (p.row, p.label)).chain(drawn.bands.into_iter().map(|b| (b.row, b.label)));
    for (row, label) in named {
        tags[row] = label;
    }
    tags
}

fn beam_extras(
    schema: &Schema,
    mut inp: Signal<WoodBeamInput>,
    i: &WoodBeamInput,
    result: Option<&WoodBeamResult>,
    tries: Vec<SizeTry>,
    set_tries: impl FnMut(Vec<SizeTry>) + Clone + 'static,
) -> Vec<(String, Element)> {
    let line = result.map(|r| r.geometry.line.clone()).unwrap_or_else(|| ses_wood::beam::first_layout(i).line);
    let list = load_list(schema, "/loads");
    vec![
        (
            "loads".into(),
            rsx! {
                LoadEntries {
                    loads: i.loads.clone(),
                    list,
                    tags: load_tags(i, &line),
                    span_ft: line.length(),
                    on_change: move |loads: Vec<TypedLoad>| { inp.write().loads = loads; },
                }
            },
        ),
        ("size".into(), rsx! { SizeThese { tries, on_change: set_tries } }),
    ]
}

/// Every family the sizing table can add, for the "Add a family…" list.
fn family_menu() -> Vec<(String, SizeTry)> {
    use ses_wood::lumber::{Grade, Grading, Species};
    let mut out = Vec::new();
    for sp in Species::ALL {
        for g in [Grade::No2, Grade::No1, Grade::SelectStructural] {
            let t = SizeTry::Sawn { species: sp, grading: Grading::Visual, grade: g, msr: "2100f-1.8E".into(), max_plies: 3.0 };
            out.push((format!("Built-up 2x {} {}", sp.short(), g.label()), t));
        }
    }
    for msr in ses_wood::lumber::msr_choices() {
        let t = SizeTry::Sawn { species: Species::DougFirLarch, grading: Grading::Msr, grade: Grade::No2, msr: msr.0.into(), max_plies: 3.0 };
        out.push((format!("Built-up 2x MSR {}", msr.0), t));
    }
    for sp in [Species::DougFirLarch, Species::HemFir, Species::SouthernPine] {
        for g in [Grade::No2, Grade::No1, Grade::SelectStructural] {
            out.push((format!("Timber {} {}", sp.short(), g.label()), SizeTry::Timber { species: sp, grade: g }));
        }
    }
    for p in ses_wood::beam::products::glulams() {
        out.push((format!("Glulam {}", p.label), SizeTry::Glulam { glulam: p.key.clone() }));
    }
    for p in ses_wood::beam::products::beam_scl() {
        out.push((format!("{} {}", p.family, p.label), SizeTry::Scl { scl: p.key.clone() }));
    }
    out
}

/// The families the sizing table tries, in order (the first gives the
/// Suggested section), each untickable, with an "Add a family…" list.
#[component]
fn SizeThese(tries: Vec<SizeTry>, on_change: EventHandler<Vec<SizeTry>>) -> Element {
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
                                if let SizeTry::Sawn { max_plies, .. } = t {
                                    EngineerInput {
                                        compact: true,
                                        unit: "plies max",
                                        value: Some(*max_plies),
                                        on_value: {
                                            let tries = tries.clone();
                                            move |v: Option<f64>| {
                                                let mut next = tries.clone();
                                                if let Some(SizeTry::Sawn { max_plies, .. }) = next.get_mut(k) {
                                                    *max_plies = v.unwrap_or(3.0).round().clamp(2.0, 5.0);
                                                }
                                                on_change.call(next);
                                            }
                                        },
                                    }
                                }
                            }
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
                            let Ok(n) = e.value().parse::<usize>() else { return };
                            let Some((_, t)) = menu_add.get(n) else { return };
                            if tries.contains(t) {
                                return;
                            }
                            let mut next = tries.clone();
                            next.push(t.clone());
                            on_change.call(next);
                        }
                    },
                    option { value: "", "Add a family to size…" }
                    for (n, (label, t)) in menu.iter().enumerate() {
                        if !tries.contains(t) {
                            option { value: "{n}", "{label}" }
                        }
                    }
                }
            }
        }
    }
}

fn tries_spec(run: String) -> DocSpec<TriesState> {
    let r2 = run.clone();
    DocSpec::new(
        move |api| {
            let run = run.clone();
            async move {
                let s: TriesState = api.get(&ses_calc_store::client::tries(&run)).await?;
                let revision = s.revision;
                Ok(Stored { doc: s, revision })
            }
        },
        move |api, draft: TriesState, revision| {
            let run = r2.clone();
            async move {
                let s = ses_calc_store::client::set_tries(&api, &run, revision, &SetTries { tries: draft.tries }).await?;
                let revision = s.revision;
                Ok(Stored { doc: s, revision })
            }
        },
    )
}

/// The families the saved run `run` tries (None until the sheet is saved).
fn use_tries(run: Option<String>) -> Option<Doc<TriesState>> {
    let key = run.as_ref().map(ses_calc_store::keys::tries);
    use_doc(key, move || tries_spec(run.unwrap_or_default()))
}
