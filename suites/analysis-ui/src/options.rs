//! Sizing options (ADR 0131): the engineer picks on the input page, the
//! results page and every print show what was picked.
//!
//! [`SizePicker`] is the one sizing table. Use puts a row on the sheet;
//! Option ticks it as one more member the contractor may build (the sheet's
//! offer, `super::alternates`). [`use_picked`] runs the sheet's whole check
//! for each ticked member, live, and [`OptionsPod`] shows them with the
//! results; `SheetDoc::options` prints the same.

use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::{Governing, Method, Outcome};
use ses_calc_store::dto::{AlternatesState, MAX_ALTERNATES};
use ses_report::{OptionSheet, options_table};
use ses_ui::{Banner, Button, Doc, KeyValue, Pod, Tone, Wide};

use super::alternates::{offered, toggle};
use super::report::SheetDoc;
use super::result_views::{ResultTable, StepList, Verdict};

/// One section the sizing table lists.
#[derive(Debug, Clone, PartialEq)]
pub struct SizeRow {
    /// The family it is listed under.
    pub group: String,
    pub label: String,
    /// The table's own columns (weight, area, steel), after the section.
    pub cells: Vec<String>,
    pub ratio: f64,
    pub governs: String,
    pub passes: bool,
    /// The one the program would pick.
    pub suggested: bool,
    /// Its [`Method::choice`].
    pub choice: Value,
}

/// What a page's check answers for one member.
pub struct Ran {
    pub result: Value,
    pub governing: Vec<Governing>,
    pub passes: bool,
    pub rows: Vec<(String, String)>,
}

/// The sheet's own member and the ones ticked beside it.
pub type Picked = (OptionSheet, Vec<OptionSheet>);

/// Every ticked member, checked in full with the sheet's inputs whenever
/// they change. `input` reads the page's signals; `run` is the page's check.
pub fn use_picked(
    method: &'static dyn Method,
    alts: Option<&Doc<AlternatesState>>,
    input: impl Fn() -> Value + 'static,
    run: fn(&Value) -> Result<Ran, String>,
) -> Memo<Picked> {
    let ticked: Vec<(Value, String)> = alts
        .and_then(|d| d.get())
        .map(|s| s.alternates.into_iter().map(|a| (a.choice, a.label)).collect())
        .unwrap_or_default();
    // A signal, not a capture: the memo is made once (AGENTS.md rule 15).
    let mut wanted = use_signal(|| ticked.clone());
    if *wanted.peek() != ticked {
        wanted.set(ticked);
    }
    use_memo(move || {
        let input = input();
        let own = method.choice(&input);
        let one = |input: &Value, label: &str, steps: bool| match run(input) {
            Ok(r) => {
                let outcome = Outcome::new(r.result);
                OptionSheet {
                    label: method.chosen_label(input, &outcome).unwrap_or_else(|| label.to_string()),
                    passes: r.passes,
                    governing: r.governing,
                    rows: r.rows,
                    work: if steps { method.work(input, &outcome) } else { Default::default() },
                    error: None,
                }
            }
            Err(e) => OptionSheet { label: label.to_string(), error: Some(e), ..OptionSheet::default() },
        };
        let options = wanted()
            .iter()
            .filter(|(c, _)| *c != own)
            .map(|(c, label)| one(&method.with_choice(&input, c), label, true))
            .collect();
        (one(&input, "This sheet", false), options)
    })
}

/// Putting an option on the sheet trades places with the member that was
/// there, so the contractor keeps the same set.
pub fn trade(alts: Option<&Doc<AlternatesState>>, before: Value, after: Value) {
    if let Some(d) = alts
        && before != after
        && offered(Some(d), &after)
    {
        toggle(d, after, String::new(), false);
        toggle(d, before, String::new(), true);
    }
}

fn pct(r: f64) -> String {
    if r.is_finite() { format!("{:.0}%", r * 100.0) } else { "—".into() }
}

/// The rows shown: the first `few` of each family (its best failing row when
/// none pass), and always the one on the sheet and every ticked one.
fn shown(rows: &[SizeRow], few: Option<usize>, own: &Value, ticked: &[Value]) -> Vec<(String, Vec<SizeRow>)> {
    let mut out: Vec<(String, Vec<SizeRow>)> = Vec::new();
    let mut seen: Vec<(String, usize)> = Vec::new();
    for r in rows {
        let at = match seen.iter().position(|(g, _)| *g == r.group) {
            Some(k) => k,
            None => {
                seen.push((r.group.clone(), 0));
                out.push((r.group.clone(), Vec::new()));
                seen.len() - 1
            }
        };
        let n = seen[at].1;
        seen[at].1 += 1;
        let listed = few.is_none_or(|few| n == 0 || (n < few && r.passes));
        if listed || r.choice == *own || ticked.contains(&r.choice) {
            out[at].1.push(r.clone());
        }
    }
    out
}

/// Said over the sizing table of a sheet that picks its own size.
#[component]
pub fn FollowNote(following: bool, on_follow: EventHandler<()>) -> Element {
    rsx! {
        Wide {
            p { class: "muted",
                if following {
                    "The sheet takes the smallest size that works, and changes it when the loads do, until you click Use on a row or type a size."
                } else {
                    "You picked this size, so the sheet keeps it. "
                    Button { small: true, onclick: move |_| on_follow.call(()), "Follow the smallest that works" }
                }
            }
        }
    }
}

/// The sizing table, on the input page.
#[component]
pub fn SizePicker(
    /// Titles of [`SizeRow::cells`].
    head: Vec<String>,
    rows: Vec<SizeRow>,
    /// The sheet's own choice.
    own: Value,
    alts: Option<Doc<AlternatesState>>,
    /// What to say beside the row on the sheet.
    #[props(default = "On sheet".to_string())]
    own_note: String,
    /// List this many of each family until asked for all.
    #[props(default)]
    few: Option<usize>,
    /// Shown when there are no rows.
    #[props(default)]
    empty: String,
    on_use: EventHandler<Value>,
) -> Element {
    let mut show_all = use_signal(|| false);
    let state = alts.as_ref().and_then(|d| d.get()).unwrap_or_default();
    let ticked: Vec<Value> = state.alternates.iter().map(|a| a.choice.clone()).filter(|c| *c != own).collect();
    let mut groups = shown(&rows, few.filter(|_| !show_all()), &own, &ticked);
    // A ticked member the table no longer lists (its family was unticked)
    // still prints, so it can still be unticked here.
    let others: Vec<SizeRow> = state
        .alternates
        .iter()
        .filter(|a| a.choice != own && !rows.iter().any(|r| r.choice == a.choice))
        .map(|a| SizeRow {
            group: "Other options ticked".into(),
            label: a.label.clone(),
            cells: vec!["—".into(); head.len()],
            ratio: a.ratio,
            governs: "—".into(),
            passes: a.passes,
            suggested: false,
            choice: a.choice.clone(),
        })
        .collect();
    if !others.is_empty() {
        groups.push(("Other options ticked".into(), others));
    }
    let full = ticked.len() >= MAX_ALTERNATES;
    let span = head.len() + 5;
    rsx! {
        Wide {
            p { class: "muted",
                "Use puts a section on the sheet. Tick Option on any others the contractor may build (up to {MAX_ALTERNATES}): each one is checked in full, shown with the results, and printed with the calculations."
            }
            if alts.is_none() {
                p { class: "muted", "Options can be ticked once the sheet is saved in a project." }
            }
            if groups.is_empty() && !empty.is_empty() {
                p { class: "muted", "{empty}" }
            }
            table { class: "rs-table",
                thead {
                    tr {
                        th { class: "l", "Section" }
                        for h in head.iter() { th { "{h}" } }
                        th { "Worst" }
                        th { "Governs" }
                        th { "" }
                        th { "Option" }
                    }
                }
                tbody {
                    for (family , list) in groups.iter() {
                        if !family.is_empty() {
                            tr { key: "fam-{family}", td { class: "l", colspan: "{span}", strong { "{family}" } } }
                        }
                        for r in list.iter() {
                            {
                                let on_sheet = r.choice == own;
                                let on = ticked.contains(&r.choice);
                                let usable = alts.is_some() && !on_sheet && (on || (r.passes && !full));
                                let why = if on_sheet {
                                    "This section is on the sheet: it is always in the results"
                                } else if alts.is_none() {
                                    "Save the sheet in a project to tick options"
                                } else if on {
                                    "Untick to take it out of the results and the print"
                                } else if !r.passes {
                                    "Only a section that passes can be an option"
                                } else if full {
                                    "Six options is the most a sheet holds: untick one first"
                                } else {
                                    "Add this section to the results and the print"
                                };
                                rsx! {
                                    tr {
                                        key: "{family}-{r.label}-{r.choice}",
                                        class: if on_sheet && !r.passes { "bad" } else if on_sheet { "strong" } else { "" },
                                        td { class: "l", "{r.label}" }
                                        for c in r.cells.iter() { td { "{c}" } }
                                        td { class: if r.passes { "ok" } else { "bad" }, {pct(r.ratio)} }
                                        td { "{r.governs}" }
                                        td {
                                            if on_sheet {
                                                span { class: if r.passes { "ok" } else { "bad" }, "{own_note}" }
                                            } else {
                                                if r.suggested {
                                                    span { class: "muted", "Suggested " }
                                                }
                                                button {
                                                    class: "btn small",
                                                    r#type: "button",
                                                    onclick: {
                                                        let choice = r.choice.clone();
                                                        move |_| on_use.call(choice.clone())
                                                    },
                                                    "Use"
                                                }
                                            }
                                        }
                                        td {
                                            input {
                                                r#type: "checkbox",
                                                title: why,
                                                checked: on || on_sheet,
                                                disabled: !usable,
                                                onchange: {
                                                    let alts = alts.clone();
                                                    let choice = r.choice.clone();
                                                    let label = r.label.clone();
                                                    move |e: Event<FormData>| {
                                                        if let Some(d) = &alts {
                                                            toggle(d, choice.clone(), label.clone(), e.checked());
                                                        }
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
            if let Some(few) = few {
                Button { small: true, onclick: move |_| show_all.toggle(),
                    if show_all() { "Show the {few} lightest" } else { "Show all sizes" }
                }
            }
            if let Some(d) = &alts {
                {d.status_bar()}
            }
        }
    }
}

/// The ticked options with the results: every check side by side, then each
/// one's own results and steps. Nothing is chosen here.
#[component]
pub fn OptionsPod(doc: SheetDoc) -> Element {
    let Some((own, options)) = doc.options.filter(|(_, o)| !o.is_empty()) else {
        return rsx! {};
    };
    let (head, rows) = options_table(&own, &options);
    rsx! {
        Pod { collapsible: true, stack: true, title: "Options",
            note: "The sections ticked as options in the sizing table on the input page. Each is checked in full with this sheet's supports, loads and conditions, and prints with the one page, the detailed results and the audit.".to_string(),
            Wide { ResultTable { head, rows, strong: Some(0) } }
            for (k , o) in options.iter().enumerate() {
                Pod { key: "{o.label}", collapsible: true, stack: true, closed: true, title: format!("Option {}: {}", k + 1, o.label),
                    Wide {
                        if let Some(e) = &o.error {
                            Banner { tone: Tone::Bad, message: e.clone() }
                        } else {
                            Verdict { passes: Some(o.passes), subject: o.label.clone() }
                            KeyValue { rows: o.rows.clone() }
                            StepList { steps: o.work.steps.clone() }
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
    use serde_json::json;

    fn row(group: &str, n: u32, passes: bool) -> SizeRow {
        SizeRow {
            group: group.into(),
            label: format!("{group}{n}"),
            cells: vec![],
            ratio: if passes { 0.5 } else { 1.5 },
            governs: String::new(),
            passes,
            suggested: false,
            choice: json!({ "s": format!("{group}{n}") }),
        }
    }

    #[test]
    fn a_short_list_still_shows_the_sheets_own_and_every_ticked_row() {
        let rows: Vec<SizeRow> = (0..6).map(|n| row("a", n, true)).chain((0..3).map(|n| row("b", n, false))).collect();
        let names = |few, own: Value, ticked: &[Value]| -> Vec<String> {
            shown(&rows, few, &own, ticked).into_iter().flat_map(|(_, r)| r).map(|r| r.label).collect()
        };
        assert_eq!(names(Some(3), json!(null), &[]), ["a0", "a1", "a2", "b0"]);
        assert_eq!(names(Some(3), json!({ "s": "a5" }), &[json!({ "s": "a4" })]), ["a0", "a1", "a2", "a4", "a5", "b0"]);
        assert_eq!(names(None, json!(null), &[]).len(), 9);
    }
}
