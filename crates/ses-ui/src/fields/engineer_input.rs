//! The one input box in SES. Every typed entry (numbers, text, table cells)
//! goes through [`EngineerInput`], so they all behave the same way.
//!
//! # The rules that keep typed values from "snapping back"
//!
//! 1. **The box is never rewritten while you type in it.** On the desktop the
//!    web view and Rust talk asynchronously. If each keystroke re-rendered the
//!    box's `value`, a render built from keystroke *n* can land after you have
//!    already typed keystroke *n+1*, and wipe it (type `4000` fast on a slow
//!    page and `400` is stored). Dioxus marks an input's `value` attribute
//!    *volatile*: it is written into the box on every render, even when it
//!    did not change. So the box has no `value` attribute at all. It gets its
//!    first text from `initial_value`, and later text by a small script that
//!    only writes while the box is NOT focused (`show_in_box`). While you
//!    type, the box itself holds what you type.
//! 2. **Nothing is dropped silently.** Text that cannot be read as a number
//!    (`30 ftt`) stays in the box, red, with the reason, instead of quietly
//!    turning back into the old value. Escape puts the stored value back.
//! 3. **Outside changes show when you are not typing.** A save that came back,
//!    a linked value, someone else's edit: the idle box always shows the value
//!    it was given.
//! 4. **Units and arithmetic everywhere**: `25'`, `25 ft`, `300 in`,
//!    `12ft*15psf` are read in the field's unit.
//!
//! Numbers: pass `value` + `on_value`. Text: pass `text` + `on_text`.
//! A dropdown: pass `choice` + `choices` + `on_choice`; what each option
//! means goes in the option's `about`, and shows in the info part, not
//! beside the box. Inside a table: `compact: true` (no label, no info
//! button).
//!
//! **Expressions are kept** (EngineerInput plan, 2026-12-21): pass `expr`
//! + `on_expr` and a typed expression (`L/2 + 3"`, `12ft*15psf`) is
//! handed over as the stored truth, with its number. A plain number clears
//! it. The box then shows the number, marked ƒ; focus shows the
//! expression again. `names` are the sheet's other numbers the expression
//! may use (Tab completes them). While typing, a solver bubble shows the
//! answer. Where the page gives [`super::ProjectNames`], a box also takes
//! the project's values by name and has a chain button to pick one
//! (ADR 0163). `invalid` is the sheet's word that the stored expression cannot
//! be worked: the box is marked and the sheet does not run.
//!
//! **Where is it used?** `usage` (what this sheet does with it) and `uses`
//! (an address that answers the graph tree of what reads it across the
//! project) share one graph button beside the info button (ADR 0062).

use dioxus::prelude::*;

use super::cite::{Citation, EngineerInfoBody, InfoChoices, InfoMore, InfoTable, InfoTables};
use super::project_names::{self, LinkButton, LinkPicker, ProjectNames};
use super::unread::{Unread, UnreadInputs};
use super::usage::{InputUse, UsageButton, UsagePanel, UsedByPanel};
use crate::expr::{evaluate_with, explain, format_number};

/// A number on the sheet that an expression may name.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NameValue {
    /// What an expression writes (`L`, `opening_ft`).
    pub name: String,
    /// What the sheet calls it (`Opening`).
    pub label: String,
    pub value: f64,
    /// The unit `value` is in.
    pub unit: String,
}

/// A usual entry offered as a button under a number box: what the button
/// says, and what it types (empty: clear the box).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuickEntry {
    pub label: String,
    pub expr: String,
}

/// The names that are a quantity the box `unit` takes: a length for a box in
/// feet, whatever unit the length itself is in.
fn fitting<'a>(names: &'a [NameValue], unit: &str) -> Vec<&'a NameValue> {
    names.iter().filter(|n| read_with(&n.name, unit, false, names).is_ok()).collect()
}

/// Read `text` as a number in `unit`: units and arithmetic allowed.
/// A unit the parser does not know falls back to a plain number. `integer`
/// refuses fractions (counts, days).
pub fn read_number(text: &str, unit: &str, integer: bool) -> Result<f64, String> {
    read_with(text, unit, integer, &[])
}

/// [`read_number`] with the sheet's `names`.
pub fn read_with(text: &str, unit: &str, integer: bool, names: &[NameValue]) -> Result<f64, String> {
    let list: Vec<(&str, f64, &str)> = names
        .iter()
        .map(|n| (n.name.as_str(), n.value, n.unit.as_str()))
        .collect();
    let v = match evaluate_with(text, unit, &list) {
        Err(e) if e.starts_with("Unknown field unit") => evaluate_with(text, "", &list),
        other => other,
    }?;
    if !v.is_finite() {
        return Err("That is not a finite number".into());
    }
    if integer && (v - v.round()).abs() > 1e-9 {
        return Err("Whole numbers only".into());
    }
    Ok(if integer { v.round() } else { v })
}

/// One option of a dropdown [`EngineerInput`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Choice {
    /// Stored id.
    pub id: String,
    /// What the dropdown shows.
    pub label: String,
    /// What choosing it means, for the info part.
    pub about: String,
    /// Options with the same group sit under one heading.
    pub group: String,
}

impl Choice {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            ..Self::default()
        }
    }

    /// The option's id is also its label (`B`, `C`, `D`).
    pub fn plain(id: impl Into<String>) -> Self {
        let id = id.into();
        Self::new(id.clone(), id)
    }

    pub fn about(mut self, about: impl Into<String>) -> Self {
        self.about = about.into();
        self
    }

    pub fn group(mut self, group: impl Into<String>) -> Self {
        self.group = group.into();
        self
    }
}

/// Options in runs of one group: (heading, options). One run with an empty
/// heading when nothing is grouped.
fn grouped(choices: &[Choice]) -> Vec<(String, Vec<Choice>)> {
    let mut out: Vec<(String, Vec<Choice>)> = Vec::new();
    for c in choices {
        match out.last_mut() {
            Some((g, list)) if *g == c.group => list.push(c.clone()),
            _ => out.push((c.group.clone(), vec![c.clone()])),
        }
    }
    out
}

/// Read a non-engineering number (a count, money, a page number): digits
/// only, no units and no math. Thousands commas and a leading `$` are fine.
pub fn read_plain(text: &str, integer: bool) -> Result<f64, String> {
    let t: String = text.trim().trim_start_matches('$').chars().filter(|c| *c != ',').collect();
    let v: f64 = t.trim().parse().map_err(|_| "Enter a number".to_string())?;
    if !v.is_finite() {
        return Err("That is not a finite number".into());
    }
    if integer && (v - v.round()).abs() > 1e-9 {
        return Err("Whole numbers only".into());
    }
    Ok(if integer { v.round() } else { v })
}

/// A plain number (`12`, `-3.5`): nothing to keep but the number.
fn plain_number(t: &str) -> bool {
    t.trim().parse::<f64>().is_ok()
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The name being typed at the end of `t`, and the names it may become
/// (at most 5). Nothing when the end of `t` is not a name.
fn completions<'a>(t: &str, names: &'a [NameValue]) -> (String, Vec<&'a NameValue>) {
    let start = t
        .char_indices()
        .rev()
        .take_while(|(_, c)| name_char(*c))
        .last()
        .map(|(i, _)| i)
        .unwrap_or(t.len());
    let word = &t[start..];
    if word.is_empty() || !word.chars().next().is_some_and(char::is_alphabetic) {
        return (String::new(), Vec::new());
    }
    // Same case first (`l` offers `load`, not `L`); any case when nothing
    // matches as typed.
    let mut list: Vec<&NameValue> = names
        .iter()
        .filter(|n| n.name != word && n.name.starts_with(word))
        .take(5)
        .collect();
    if list.is_empty() {
        let low = word.to_lowercase();
        list = names
            .iter()
            .filter(|n| n.name != word && n.name.to_lowercase().starts_with(&low))
            .take(5)
            .collect();
    }
    (word.to_string(), list)
}

/// [`completions`] among the sheet's names, then the project's values the
/// box `unit` takes.
fn offers(t: &str, unit: &str, names: &[NameValue], project: Option<ProjectNames>) -> (String, Vec<NameValue>) {
    let (word, own) = completions(t, names);
    let mut list: Vec<NameValue> = own.into_iter().cloned().collect();
    if let Some(p) = project
        && !names.iter().any(|n| n.name == word)
    {
        list.extend(project_names::begins(&word, unit, &p.0.peek(), 5 - list.len().min(5)));
    }
    (word, list)
}

/// `expr` with each name swapped for its number and unit (`L/2` ->
/// `12 ft/2`), and the names it used. `None` when it names nothing.
fn substituted(expr: &str, names: &[NameValue]) -> Option<(String, Vec<NameValue>)> {
    let mut out = String::new();
    let mut used: Vec<NameValue> = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String, used: &mut Vec<NameValue>| {
        if word.is_empty() {
            return;
        }
        match names.iter().find(|n| n.name == *word) {
            Some(n) if word.chars().next().is_some_and(char::is_alphabetic) => {
                out.push_str(&format_number(n.value));
                if !n.unit.is_empty() {
                    out.push(' ');
                    out.push_str(&n.unit);
                }
                if !used.iter().any(|u| u.name == n.name) {
                    used.push(n.clone());
                }
            }
            _ => out.push_str(word),
        }
        word.clear();
    };
    for c in expr.chars() {
        if name_char(c) {
            word.push(c);
        } else {
            flush(&mut word, &mut out, &mut used);
            out.push(c);
        }
    }
    flush(&mut word, &mut out, &mut used);
    (!used.is_empty()).then_some((out, used))
}

/// What a number box shows when nobody is typing in it.
fn idle_number(value: Option<f64>) -> String {
    value.map(format_number).unwrap_or_default()
}

/// A typed entry that could not be read, kept with the value it was typed
/// over (so loading another copy or undoing clears it).
#[derive(Clone, PartialEq)]
struct Bad {
    typed: String,
    why: String,
    over: Option<f64>,
}

pub(super) fn next_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!("ei{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Put `text` into the box with element id `id`, unless it has focus, once
/// the render that changed it has landed. This is the only way the idle box
/// is updated after it first appears (see rule 1 in the module docs): after
/// leaving the box (`24in` typed in a ft box now reads `2`) and whenever the
/// page hands the box a new value.
fn show_in_box(id: String, text: Signal<String>) {
    spawn(async move {
        crate::time::sleep(std::time::Duration::from_millis(40)).await;
        let shown = text.peek().clone();
        let js = format!(
            "const b = document.getElementById({}); if (b && document.activeElement !== b && b.value !== {}) b.value = {};",
            serde_json::to_string(&id).unwrap_or_default(),
            serde_json::to_string(&shown).unwrap_or_default(),
            serde_json::to_string(&shown).unwrap_or_default(),
        );
        let _ = document::eval(&js).await;
    });
}

/// Put `text` into the box now (the page replaced the text while the box
/// has focus, e.g. cleared it after Enter).
fn write_box(id: String, text: String) {
    spawn(async move {
        let js = format!(
            "const b = document.getElementById({}); if (b) b.value = {};",
            serde_json::to_string(&id).unwrap_or_default(),
            serde_json::to_string(&text).unwrap_or_default(),
        );
        let _ = document::eval(&js).await;
    });
}

/// An editable entry: an engineering quantity (`value`/`on_value`) or text
/// (`text`/`on_text`). See the module docs for how typing is protected.
#[component]
pub fn EngineerInput(
    /// Label on the left. Empty in tables.
    #[props(default)]
    label: String,
    #[props(default)] unit: String,
    /// Number mode: the stored value.
    #[props(default)]
    value: Option<f64>,
    /// Number mode: called with each readable entry (`None` = cleared, only
    /// when `optional`).
    #[props(default)]
    on_value: Option<EventHandler<Option<f64>>>,
    /// Text mode: the stored text. Setting this makes the box a text box.
    #[props(default)]
    text: Option<String>,
    #[props(default)] on_text: Option<EventHandler<String>>,
    /// Dropdown mode: the chosen option's id. Setting this makes the box a
    /// dropdown of `choices`.
    #[props(default)]
    choice: Option<String>,
    #[props(default)] choices: Vec<Choice>,
    #[props(default)] on_choice: Option<EventHandler<String>>,
    #[props(default)] optional: bool,
    /// Whole numbers only (counts, days, hours that are counted whole).
    #[props(default)]
    integer: bool,
    /// `true` (default): hand each readable keystroke over, so results move
    /// while you type. `false`: hand over only when you leave the box or press
    /// Enter (use it when every change is a server request).
    #[props(default = true)]
    live: bool,
    /// Text mode: HTML input type (`text`, `email`, `password`, `date`, `search`).
    #[props(default = "text".to_string())]
    kind: String,
    /// Text mode: a multi-line box.
    #[props(default)]
    multiline: bool,
    #[props(default)] placeholder: String,
    #[props(default)] autocomplete: Option<String>,
    /// In a table cell: no label, no card, no info button.
    #[props(default)]
    compact: bool,
    #[props(default)] disabled: bool,
    /// Id of a `datalist` offering suggestions.
    #[props(default)]
    list: Option<String>,
    #[props(default)] autofocus: bool,
    /// Called on Enter (after a live box has handed its text over).
    #[props(default)]
    on_enter: Option<EventHandler<()>>,
    /// Called when you leave the box (or press Enter) after a change, after
    /// the value was handed over: "save this now".
    #[props(default)]
    on_commit: Option<EventHandler<()>>,
    /// Called on Escape (cancel an inline edit). The box also puts the
    /// stored value back.
    #[props(default)]
    on_escape: Option<EventHandler<()>>,
    /// Inline style on the box (a fixed width in a toolbar).
    #[props(default)]
    style: String,
    /// Hover hint on the box (shown unless the box has a problem or is locked).
    #[props(default)]
    title: String,
    /// Extra class on the box itself (a page title, a monospace cell).
    #[props(default)]
    class: String,
    /// Read only, with the reason (a value linked to the project criteria).
    #[props(default)]
    locked: Option<String>,
    #[props(default)] summary: String,
    #[props(default)] restrictions: String,
    #[props(default)] refs: Vec<Citation>,
    /// Example, notes, basis and what a blank box means, for the info part.
    #[props(default)]
    more: InfoMore,
    /// Number mode: usual entries, one click each.
    #[props(default)]
    picks: Vec<QuickEntry>,
    /// Code tables printed in the info part, after the citations.
    #[props(default)]
    tables: Vec<InfoTable>,
    /// Where the value is used (steps, checks, clauses, pictures). When
    /// given, a graph button beside the info button shows it.
    #[props(default)]
    usage: Option<InputUse>,
    /// An address answering where this value goes across the project, as a
    /// graph tree (`ses_ports::describe::UseNode`). When given, the graph
    /// button shows it too.
    #[props(default)]
    uses: Option<String>,
    /// Number mode: the stored expression this value was worked from.
    #[props(default)]
    expr: Option<String>,
    /// Number mode: keep expressions. Called with the expression on commit
    /// (`None` when a plain number replaced it).
    #[props(default)]
    on_expr: Option<EventHandler<Option<String>>>,
    /// The sheet's other numbers an expression may name.
    #[props(default)]
    names: Vec<NameValue>,
    /// The sheet cannot work the stored expression, and says why.
    #[props(default)]
    invalid: Option<String>,
    /// The name this number goes by in expressions on the sheet (`L`,
    /// `opening`), shown beside the label.
    #[props(default)]
    name: Option<String>,
    /// Number mode: a non-engineering number (count, money, page): no
    /// units, no math, no solver bubble. Use [`super::NumberEntry`].
    #[props(default)]
    plain: bool,
) -> Element {
    let id = use_hook(next_id);
    let mut open = use_signal(|| false);
    let mut graph = use_signal(|| false);
    let mut hovered = use_signal(|| false);
    // While focused: the text being typed (never rendered back into the box).
    let mut typing = use_signal(|| None::<String>);
    let mut bad = use_signal(|| None::<Bad>);
    // A formula typed earlier and what it gave (`12ft*15psf` → 180), shown on hover.
    let mut formula = use_signal(|| None::<(String, f64)>);
    // What the idle box shows, for `show_in_box` after leaving the box.
    let mut idle_text = use_signal(String::new);
    // Text mode: the last text handed over. If the text we are given while
    // typing is neither, the page changed it on purpose (cleared the box after
    // Enter added the item): put that into the box.
    let mut sent = use_signal(|| None::<String>);

    // The project's values, where the page keeps expressions (ADR 0163).
    let project = use_hook(try_consume_context::<ProjectNames>);
    let mut picking = use_signal(|| false);

    // Escape was pressed: the change event that leaving the box fires is
    // not an entry.
    let mut dropped = use_signal(|| false);

    let choice_mode = choice.is_some();
    let text_mode = text.is_some() || choice_mode;
    let focused = typing().is_some();
    let is_locked = locked.is_some();
    let read_only = disabled || is_locked;

    // What the box shows when idle.
    let shown_bad = bad().filter(|b| !text_mode && b.over == value);
    let idle = if choice_mode {
        choice.clone().unwrap_or_default()
    } else if text_mode {
        text.clone().unwrap_or_default()
    } else if let Some(b) = &shown_bad {
        b.typed.clone()
    } else if let (Some(e), Some(_)) = (&expr, &invalid) {
        // An expression the sheet cannot work shows as typed, not as a
        // number it never gave.
        e.clone()
    } else {
        idle_number(value)
    };
    let expr_mode = on_expr.is_some() && !text_mode;
    let stored_expr = expr.clone().filter(|e| expr_mode && !e.trim().is_empty());
    let project = project.filter(|_| expr_mode && !plain);
    // The sheet's names, and those of the project's values in play: there
    // are hundreds, and one box names a few.
    let own_names = names;
    let names = {
        let mut all = own_names.clone();
        if let Some(p) = project {
            let list = p.0.read();
            for t in [stored_expr.clone(), typing()].into_iter().flatten() {
                for n in project_names::resolve(&t, &own_names, &list).1 {
                    if !all.iter().any(|a| a.name == n.name) {
                        all.push(n);
                    }
                }
            }
        }
        all
    };
    let link = match (&stored_expr, project) {
        (Some(e), Some(p)) => project_names::linked(e, &own_names, &p.0.read()).cloned(),
        _ => None,
    };
    let first_render = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(true)));
    if *idle_text.peek() != idle {
        idle_text.set(idle.clone());
        // The page changed what the box should show (a save came back, a
        // coupling rule filled it in). Put it in the box, unless it is
        // being typed in: then it shows when the box is left.
        // (`initial_value` already covers the first render.)
        if !first_render.get() {
            show_in_box(id.clone(), idle_text);
        }
    }
    first_render.set(false);
    if text_mode && !choice_mode && focused {
        let given = text.clone().unwrap_or_default();
        if sent.peek().as_ref() != Some(&given) {
            sent.set(Some(given.clone()));
            typing.set(Some(given.clone()));
            write_box(id.clone(), given);
        }
    }
    // The box gets its first text from `initial_value` and later text only
    // through `show_in_box`/`write_box`, never from a `value` attribute:
    // Dioxus marks `value` volatile and writes it into the box on EVERY
    // render, so a render made from an older keystroke would overwrite
    // characters typed after it (4000 stored as 400).
    let box_value = idle.clone();
    // And that first text never changes: a box nobody has typed in shows
    // its initial value, so a new one would appear in it even while it has
    // the cursor (a table row filling in its other cells as you Tab on),
    // and the next key would be typed after it.
    let first_text = use_hook(|| idle.clone());

    // Number mode: hand a readable entry over. Answers the error, if any.
    let unit_c = unit.clone();
    let names_c = own_names.clone();
    let mut take_number = move |t: &str, commit: bool| -> Result<(), String> {
        let trimmed = t.trim();
        if trimmed.is_empty() {
            if optional {
                if commit && let Some(h) = on_expr {
                    h.call(None);
                }
                if let Some(h) = on_value {
                    h.call(None);
                }
                return Ok(());
            }
            return Err("Enter a value".into());
        }
        // A project value is kept by its full name, however it was typed.
        let (full, used) = match project {
            Some(p) => project_names::resolve(trimmed, &names_c, &p.0.peek()),
            None => (trimmed.to_string(), Vec::new()),
        };
        let trimmed = full.as_str();
        let v = if plain {
            read_plain(trimmed, integer)?
        } else if used.is_empty() {
            read_with(trimmed, &unit_c, integer, &names_c)?
        } else {
            let all: Vec<NameValue> = names_c.iter().chain(&used).cloned().collect();
            read_with(trimmed, &unit_c, integer, &all)?
        };
        // Half a name may be another value's name (`wind_building_g` on the
        // way to `wind_building_garage_v_ns`): hand it over when it is done.
        if !commit && !used.is_empty() {
            return Ok(());
        }
        if commit && !plain_number(trimmed) {
            formula.set(Some((trimmed.to_string(), v)));
        }
        if commit && let Some(h) = on_expr {
            // The expression is the truth; a plain number needs none.
            h.call((!plain_number(trimmed)).then(|| trimmed.to_string()));
        }
        if let Some(h) = on_value {
            h.call(Some(v));
        }
        Ok(())
    };

    let on_input = {
        let mut take_number = take_number.clone();
        move |e: FormEvent| {
            let t = e.value();
            typing.set(Some(t.clone()));
            if !live {
                return;
            }
            if text_mode {
                sent.set(Some(t.clone()));
                if let Some(h) = on_text {
                    h.call(t);
                }
            } else {
                // Unreadable halfway text (`12 f`) is fine while typing.
                let _ = take_number(&t, false);
            }
        }
    };
    let take_key = take_number.clone();
    let take_entry = take_number.clone();
    let on_change = move |e: FormEvent| {
        if *dropped.peek() {
            dropped.set(false);
            return;
        }
        let t = e.value();
        if text_mode {
            if !live {
                sent.set(Some(t.clone()));
                if let Some(h) = on_text {
                    h.call(t);
                }
            }
            if let Some(h) = on_commit {
                h.call(());
            }
            return;
        }
        match take_number(&t, true) {
            Ok(()) => {
                bad.set(None);
                if let Some(h) = on_commit {
                    h.call(());
                }
            }
            Err(why) => bad.set(Some(Bad {
                typed: t,
                why,
                over: value,
            })),
        }
    };
    let on_focus = {
        let idle = idle.clone();
        let id = id.clone();
        let stored_expr = stored_expr.clone();
        let bad_typed = shown_bad.as_ref().map(|b| b.typed.clone());
        move |_| {
            dropped.set(false);
            // Focus brings the stored expression back to edit.
            let start = match (&stored_expr, &bad_typed) {
                (_, Some(t)) => t.clone(),
                (Some(e), None) => {
                    write_box(id.clone(), e.clone());
                    e.clone()
                }
                (None, None) => idle.clone(),
            };
            typing.set(Some(start.clone()));
            sent.set(Some(start));
        }
    };
    // A usual entry or a name picked: typed for the engineer, and kept.
    let enter = {
        let mut take_number = take_entry;
        move |t: String| {
            if take_number(&t, true).is_ok() {
                bad.set(None);
                if let Some(h) = on_commit {
                    h.call(());
                }
            }
        }
    };
    let on_blur = {
        let id = id.clone();
        move |_| {
            typing.set(None);
            show_in_box(id.clone(), idle_text);
        }
    };
    let on_key = {
        let id = id.clone();
        let names = own_names.clone();
        let unit = unit.clone();
        let mut take_number = take_key;
        move |e: KeyboardEvent| {
            if e.key() == Key::Tab && !text_mode && !e.modifiers().shift() {
                let now = typing.peek().clone();
                if let Some(t) = now {
                    let (word, list) = offers(&t, &unit, &names, project);
                    if let Some(first) = list.first() {
                        e.prevent_default();
                        let done = format!("{}{}", &t[..t.len() - word.len()], first.name);
                        typing.set(Some(done.clone()));
                        write_box(id.clone(), done.clone());
                        if live {
                            let _ = take_number(&done, false);
                        }
                    }
                }
            }
            if e.key() == Key::F1 && !compact {
                e.prevent_default();
                open.toggle();
            }
            if e.key() == Key::Enter {
                if let Some(h) = on_enter {
                    h.call(());
                }
                // A number is done on Enter: leave the box, which commits
                // it (the change event runs first) (aj, 2026-12-22).
                if !text_mode {
                    let js = format!(
                        "const b = document.getElementById({}); if (b) b.blur();",
                        serde_json::to_string(&id).unwrap_or_default()
                    );
                    spawn(async move {
                        let _ = document::eval(&js).await;
                    });
                }
            }
            if e.key() == Key::Escape {
                if let Some(h) = on_escape {
                    h.call(());
                }
                // Put the stored value back and leave the box.
                bad.set(None);
                // A box that hands over on leaving must not hand over what
                // Escape threw away.
                dropped.set(!live);
                let js = format!(
                    "const b = document.getElementById({}); if (b) b.blur();",
                    serde_json::to_string(&id).unwrap_or_default()
                );
                spawn(async move {
                    let _ = document::eval(&js).await;
                });
            }
        }
    };

    // Popup under the box: the reading while typing, the problem when idle.
    let popup: Option<(String, bool)> = if is_locked && hovered() {
        locked.clone().map(|l| (l, false))
    } else if text_mode {
        None
    } else if let Some(t) = typing().filter(|_| plain) {
        // A plain number only speaks up when it cannot be read.
        read_plain(&t, integer).err().filter(|_| !t.trim().is_empty()).map(|e| (e, true))
    } else if let Some(t) = typing() {
        if t.trim().is_empty() {
            None
        } else {
            // The solver bubble: how the text was read and its answer,
            // live, with the value it will replace.
            let (_, near) = offers(&t, &unit, &own_names, project);
            let hint = if near.is_empty() {
                String::new()
            } else {
                let list: Vec<String> = near
                    .iter()
                    .map(|n| format!("{} ({} {})", n.name, format_number(n.value), n.unit).replace(" )", ")"))
                    .collect();
                format!("   Tab: {}", list.join(", "))
            };
            let t = match project {
                Some(p) => project_names::resolve(&t, &own_names, &p.0.read()).0,
                None => t,
            };
            match read_with(&t, &unit, integer, &names) {
                Ok(v) => {
                    let mut s = format_number(v);
                    if !unit.is_empty() {
                        s.push(' ');
                        s.push_str(&unit);
                    }
                    if !plain_number(&t) {
                        let read = explain(&t).unwrap_or_else(|| t.trim().to_string());
                        s = format!("{read} = {s}");
                    }
                    if let Some(was) = value.filter(|w| (w - v).abs() > 1e-9) {
                        s.push_str(&format!("   (was {})", format_number(was)));
                    }
                    s.push_str(&hint);
                    Some((s, false))
                }
                Err(e) => Some((format!("{e}{hint}"), true)),
            }
        }
    } else if let Some(b) = &shown_bad {
        Some((
            format!("Not saved: {}. Esc puts back the stored value.", b.why),
            true,
        ))
    } else if let (Some(why), true) = (&invalid, expr_mode) {
        hovered().then(|| (why.clone(), true))
    } else if hovered() {
        match &stored_expr {
            Some(e) => value.map(|v| {
                let e = link.as_ref().map_or_else(|| e.clone(), |l| format!("Linked to {}", l.title()));
                let mut s = format!("{e} = {}", format_number(v));
                if !unit.is_empty() {
                    s.push(' ');
                    s.push_str(&unit);
                }
                (s, false)
            }),
            None => formula()
                .filter(|(_, v)| Some(*v) == value)
                .map(|(f, _)| (f, false)),
        }
    } else {
        None
    };
    let is_invalid = expr_mode && invalid.is_some();

    // An entry that cannot be read stops the sheet it is on.
    let unread = use_hook(try_consume_context::<UnreadInputs>);
    let entry = shown_bad.as_ref().map(|b| Unread {
        label: if label.is_empty() { title.clone() } else { label.clone() },
        typed: b.typed.trim().to_string(),
        why: b.why.clone(),
    });
    {
        let id = id.clone();
        use_effect(use_reactive!(|entry| {
            if let Some(u) = unread {
                u.put(&id, entry);
            }
        }));
    }
    {
        let id = id.clone();
        use_drop(move || {
            if let Some(u) = unread {
                u.put(&id, None);
            }
        });
    }

    // Width follows what is in the box (the typed text while typing); the
    // size attribute never touches the value, so it may change freely.
    let width_of = typing().unwrap_or_else(|| box_value.clone());
    let size = width_of
        .chars()
        .count()
        .max(placeholder.chars().count())
        // Never a one-character box (aj, 2026-12-22).
        .clamp(if plain || text_mode { 3 } else { 8 }, 40) as i64
        + 1;
    let mut box_class = String::from("eng-box");
    if text_mode {
        box_class.push_str(" text");
    }
    if shown_bad.is_some() && !focused {
        box_class.push_str(" bad");
    }
    if is_invalid {
        box_class.push_str(" bad invalid");
    }
    if is_locked {
        box_class.push_str(" locked");
    }
    if !class.is_empty() {
        box_class.push(' ');
        box_class.push_str(&class);
    }
    let title = shown_bad
        .as_ref()
        .map(|b| b.why.clone())
        .or(locked.clone())
        .unwrap_or(title);
    let inputmode = if text_mode { None } else { Some("decimal") };
    let input_type = if text_mode {
        kind.clone()
    } else {
        "text".to_string()
    };

    let on_pick = move |e: FormEvent| {
        let v = e.value();
        sent.set(Some(v.clone()));
        if let Some(h) = on_choice {
            h.call(v);
        }
        if let Some(h) = on_commit {
            h.call(());
        }
    };
    let control = if choice_mode {
        let now = choice.clone().unwrap_or_default();
        // A stored id the list no longer offers still shows, so nothing
        // changes silently.
        let missing = !now.is_empty() && !choices.iter().any(|c| c.id == now);
        let blank = now.is_empty() && !choices.iter().any(|c| c.id.is_empty());
        let runs = grouped(&choices);
        let mut select_class = box_class.replace(" text", "");
        select_class.push_str(" choice");
        rsx! {
            select {
                id: "{id}",
                class: "{select_class}",
                style: "{style}",
                disabled: read_only,
                title: "{title}",
                onfocus: on_focus,
                onblur: on_blur,
                onchange: on_pick,
                onkeydown: on_key,
                if missing {
                    option { value: "{now}", initial_selected: true, "{now} (not offered now)" }
                }
                // Nothing chosen: a blank first line, so the first real
                // option is not shown as if it were chosen, and picking it
                // is a change that reaches the page.
                if blank {
                    option { value: "", initial_selected: true, disabled: true,
                        if placeholder.is_empty() { "Choose…" } else { "{placeholder}" }
                    }
                }
                for (gi , (heading , list)) in runs.into_iter().enumerate() {
                    if heading.is_empty() {
                        for c in list {
                            option {
                                key: "{c.id}",
                                value: "{c.id}",
                                initial_selected: c.id == now,
                                "{c.label}"
                            }
                        }
                    } else {
                        optgroup { key: "g{gi}", label: "{heading}",
                            for c in list {
                                option {
                                    key: "{c.id}",
                                    value: "{c.id}",
                                    initial_selected: c.id == now,
                                    "{c.label}"
                                }
                            }
                        }
                    }
                }
            }
        }
    } else if multiline {
        rsx! {
            textarea {
                id: "{id}",
                class: "{box_class}",
                initial_value: "{first_text}",
                placeholder: "{placeholder}",
                disabled,
                readonly: is_locked,
                title: "{title}",
                onfocus: on_focus,
                onblur: on_blur,
                oninput: on_input,
                onchange: on_change,
                onkeydown: on_key,
            }
        }
    } else {
        rsx! {
            input {
                id: "{id}",
                class: "{box_class}",
                r#type: "{input_type}",
                inputmode,
                size: if text_mode { None } else { Some(size) },
                initial_value: "{first_text}",
                placeholder: "{placeholder}",
                autocomplete,
                list,
                autofocus,
                style: "{style}",
                disabled,
                readonly: is_locked,
                title: "{title}",
                onfocus: on_focus,
                onblur: on_blur,
                oninput: on_input,
                onchange: on_change,
                onkeydown: on_key,
            }
        }
    };
    let _ = read_only;

    let linkable = project.is_some_and(|p| !p.0.read().is_empty()) && !read_only;
    let link_title = link.as_ref().map(|l| l.title());
    let slot_class = if choice_mode {
        "eng-slot text choice"
    } else if text_mode {
        "eng-slot text"
    } else {
        "eng-slot"
    };
    let slot = rsx! {
        div {
            class: "{slot_class}",
            onmouseenter: move |_| hovered.set(true),
            onmouseleave: move |_| hovered.set(false),
            {control}
            if is_locked {
                em { class: "eng-link", title: "{title}", "linked" }
            }
            // One fixed spot for the mark, so units and buttons line up
            // down a stack of inputs whether or not a box has one.
            if expr_mode && !compact {
                span { class: "eng-mark",
                    if is_invalid {
                        em { class: "eng-invalid", title: "The sheet will not run until this is fixed", "!" }
                    } else if let Some(e) = stored_expr.clone().filter(|_| link.is_none()) {
                        em { class: "eng-fx", title: "Worked from {e}", "ƒ" }
                    }
                }
            } else if is_invalid {
                em { class: "eng-invalid", title: "The sheet will not run until this is fixed", "!" }
            } else if let Some(e) = stored_expr.clone().filter(|_| link.is_none()) {
                em { class: "eng-fx", title: "Worked from {e}", "ƒ" }
            }
            if compact && linkable {
                LinkButton { to: link_title.clone(), compact, onclick: move |_| picking.set(true) }
            }
            if !unit.is_empty() {
                em { class: "eng-unit", "{unit}" }
            }
            if let Some((t, is_bad)) = popup {
                div { class: if is_bad { "eng-pop bad" } else { "eng-pop" }, "{t}" }
            }
        }
    };

    let picker = {
        let enter = enter.clone();
        let label = if label.is_empty() { title.clone() } else { label.clone() };
        let unit = unit.clone();
        let now = link.as_ref().map(|l| l.name.clone());
        let own = name.clone();
        let box_id = id.clone();
        rsx! {
            if picking() {
                LinkPicker {
                    label,
                    unit,
                    own,
                    now,
                    on_start: move |n: String| {
                        picking.set(false);
                        // As if typed: the engineer goes on from here.
                        let js = format!(
                            "const b = document.getElementById({}); if (b) {{ b.focus(); \
                             await new Promise((r) => setTimeout(r, 120)); b.value = {}; \
                             b.setSelectionRange(b.value.length, b.value.length); \
                             b.dispatchEvent(new Event('input', {{ bubbles: true }})); }}",
                            serde_json::to_string(&box_id).unwrap_or_default(),
                            serde_json::to_string(&format!("{n} / ")).unwrap_or_default(),
                        );
                        spawn(async move {
                            let _ = document::eval(&js).await;
                        });
                    },
                    on_pick: move |n: String| {
                        picking.set(false);
                        enter.clone()(n);
                    },
                    on_unlink: move |_| {
                        picking.set(false);
                        // The number stays.
                        if let Some(h) = on_expr {
                            h.call(None);
                        }
                        if let Some(h) = on_commit {
                            h.call(());
                        }
                    },
                    on_close: move |_| picking.set(false),
                }
            }
        }
    };

    if compact {
        return rsx! {
            div { class: "eng-cell", {slot} {picker} }
        };
    }

    let has_about = choices.iter().any(|c| !c.about.is_empty());
    // The paper trail: expression, numbers in, answer, names used.
    let worked: Option<(String, Option<String>, String, Vec<NameValue>)> = stored_expr.clone().map(|e| {
        let (nums, used) = match substituted(&e, &names) {
            Some((n, u)) => (Some(n), u),
            None => (None, Vec::new()),
        };
        let answer = match (&invalid, value) {
            (Some(why), _) => format!("invalid: {why}"),
            (None, Some(v)) if unit.is_empty() => format_number(v),
            (None, Some(v)) => format!("{} {unit}", format_number(v)),
            (None, None) => "—".into(),
        };
        (explain(&e).unwrap_or(e), nums, answer, used)
    });
    let has_info = worked.is_some()
        || !more.is_empty()
        || !summary.is_empty()
        || !restrictions.is_empty()
        || !refs.is_empty()
        || !tables.is_empty()
        || is_locked
        || has_about;
    let has_graph = usage.is_some() || uses.is_some();
    let chosen = choice.clone().unwrap_or_default();
    let about_list: Vec<Choice> = if has_about {
        choices.clone()
    } else {
        Vec::new()
    };
    // A dropdown whose only information is what its options mean shows
    // just that list (no "no additional information" line above it).
    let only_choices = has_about
        && summary.is_empty()
        && restrictions.is_empty()
        && refs.is_empty()
        && more.is_empty()
        && tables.is_empty();
    // The sheet's names this box can take, to pick from (aj, 2026-12-23:
    // "I can't easily put L in beam bracing length").
    let offered: Vec<NameValue> = if expr_mode && !read_only { fitting(&own_names, &unit).into_iter().cloned().collect() } else { Vec::new() };
    let now_typed = stored_expr.clone().unwrap_or_else(|| idle_number(value));
    let picks: Vec<QuickEntry> = if read_only || text_mode { Vec::new() } else { picks };
    rsx! {
        div { class: if multiline { "eng multiline" } else { "eng" },
            // Label and box meet in the middle of the row, so stacked
            // inputs line up and each label sits beside its box.
            div { class: if label.is_empty() { "eng-head bare" } else { "eng-head" },
                if !label.is_empty() {
                    span { class: "eng-label",
                        "{label}"
                        if let Some(n) = name.clone() {
                            code { class: "eng-name", title: "Use {n} in other inputs' expressions", "{n}" }
                        }
                    }
                }
                div { class: "eng-tail",
                    {slot}
                    if has_info || !text_mode {
                        button {
                            class: if open() { "eng-info on" } else { "eng-info" },
                            r#type: "button",
                            title: "About this input (F1 in the box)",
                            // Tab goes from box to box; F1 opens this.
                            tabindex: "-1",
                            onclick: move |_| open.toggle(),
                            "i"
                        }
                    }
                    if linkable {
                        LinkButton { to: link_title, compact, onclick: move |_| picking.set(true) }
                    }
                    {picker}
                    if !offered.is_empty() {
                        {
                            let mut enter = enter.clone();
                            let names_id = format!("{id}-names");
                            rsx! {
                                select {
                                    id: "{names_id}",
                                    class: "eng-names",
                                    title: "Use another value of this sheet: L, a support position",
                                    aria_label: "Use another value in {label}",
                                    onchange: move |e: FormEvent| {
                                        let v = e.value();
                                        if !v.is_empty() {
                                            enter(v);
                                        }
                                        // Back to its mark, ready for the next.
                                        let js = format!("const s = document.getElementById({}); if (s) s.value = '';", serde_json::to_string(&names_id).unwrap_or_default());
                                        spawn(async move {
                                            let _ = document::eval(&js).await;
                                        });
                                    },
                                    option { value: "", initial_selected: true, "x =" }
                                    for n in offered {
                                        option { key: "{n.name}", value: "{n.name}", "{n.name} = {format_number(n.value)} {n.unit}  ·  {n.label}" }
                                    }
                                }
                            }
                        }
                    }
                    if has_graph {
                        UsageButton { on: graph(), onclick: move |_| graph.toggle() }
                    }
                }
            }
            if !picks.is_empty() {
                div { class: "eng-picks",
                    for p in picks {
                        {
                            let mut enter = enter.clone();
                            let t = p.expr.clone();
                            rsx! {
                                button {
                                    key: "{p.label}",
                                    r#type: "button",
                                    class: if now_typed == p.expr { "on" } else { "" },
                                    title: if p.expr.is_empty() { "Clear the box and use the calculator's value".to_string() } else { format!("Enter {}", p.expr) },
                                    onclick: move |_| enter(t.clone()),
                                    "{p.label}"
                                }
                            }
                        }
                    }
                }
            }
            if let Some(b) = shown_bad.as_ref().filter(|_| !focused) {
                div { class: "eng-why", "Not saved: {b.why}. Esc puts back the stored value." }
            }
            if let Some(why) = invalid.clone().filter(|_| is_invalid && !focused) {
                div { class: "eng-why", "Invalid: {why}. The sheet will not run until this is fixed." }
            }
            if open() {
                div { class: "eng-body",
                    if let Some(l) = locked.clone() {
                        p { class: "eng-locked", "{l}" }
                    }
                    if let Some(w) = worked.clone() {
                        div { class: "eng-block eng-worked",
                            h5 { "Worked" }
                            p { class: "eng-eq", "{w.0}" }
                            if let Some(n) = w.1.clone() {
                                p { class: "eng-eq", "= {n}" }
                            }
                            p { class: "eng-eq ans", "= {w.2}" }
                            if !w.3.is_empty() {
                                p { class: "eng-uses",
                                    "Uses: "
                                    for (i , n) in w.3.iter().enumerate() {
                                        span { key: "{n.name}",
                                            if i > 0 { ", " }
                                            b { "{n.name}" }
                                            " ({n.label})"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if !only_choices {
                        EngineerInfoBody { summary, restrictions, refs, more }
                    }
                    if !tables.is_empty() {
                        InfoTables { tables }
                    }
                    if !about_list.is_empty() {
                        InfoChoices { choices: about_list, chosen }
                    }
                }
            }
            if graph() {
                if let Some(u) = usage {
                    UsagePanel { usage: u }
                }
                if let Some(url) = uses {
                    div { class: "use-across",
                        h5 { "Across the project" }
                        UsedByPanel { url }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_in_the_field_unit() {
        assert_eq!(read_number("25'", "ft", false).unwrap(), 25.0);
        assert_eq!(read_number("25 ft", "ft", false).unwrap(), 25.0);
        assert_eq!(read_number("300 in", "ft", false).unwrap(), 25.0);
        assert_eq!(read_number("12.5", "psf", false).unwrap(), 12.5);
        assert_eq!(read_number("12 psf", "psf", false).unwrap(), 12.0);
    }

    #[test]
    fn a_box_offers_the_names_it_can_take() {
        let n = |name: &str, unit: &str| NameValue { name: name.into(), label: name.into(), value: 8.0, unit: unit.into() };
        let all = [n("L", "ft"), n("d", "in"), n("pg", "psf"), n("CF", "")];
        let names = |unit: &str| fitting(&all, unit).into_iter().map(|n| n.name.as_str()).collect::<Vec<_>>();
        assert!(names("ft").starts_with(&["L", "d"]), "{:?}", names("ft"));
        assert!(!names("ft").contains(&"pg"));
        assert!(names("psf").contains(&"pg") && !names("psf").contains(&"L"));
    }

    #[test]
    fn an_unknown_unit_still_takes_a_plain_number() {
        assert_eq!(read_number("4", "bars", false).unwrap(), 4.0);
    }

    #[test]
    fn counts_refuse_fractions_instead_of_turning_them_into_zero() {
        assert_eq!(read_number("3", "", true).unwrap(), 3.0);
        assert!(read_number("2.5", "", true).is_err());
    }

    #[test]
    fn dropdown_options_sit_in_runs_of_one_heading() {
        let list = vec![
            Choice::new("a", "A").group("Walls"),
            Choice::new("b", "B").group("Walls"),
            Choice::new("c", "C").group("Frames"),
            Choice::new("d", "D"),
        ];
        let runs = grouped(&list);
        let heads: Vec<&str> = runs.iter().map(|(h, _)| h.as_str()).collect();
        assert_eq!(heads, vec!["Walls", "Frames", ""]);
        assert_eq!(runs[0].1.len(), 2);
        assert_eq!(Choice::plain("B"), Choice::new("B", "B"));
    }

    #[test]
    fn plain_numbers_skip_units_and_math() {
        assert_eq!(read_plain("1,250", false).unwrap(), 1250.0);
        assert_eq!(read_plain("$1,250.50", false).unwrap(), 1250.5);
        assert!(read_plain("2+3", false).is_err());
        assert!(read_plain("12 ft", false).is_err());
        assert!(read_plain("2.5", true).is_err());
    }

    #[test]
    fn names_complete_and_substitute() {
        let names = vec![
            NameValue { name: "L".into(), label: "Span".into(), value: 12.0, unit: "ft".into() },
            NameValue { name: "load".into(), label: "Load".into(), value: 15.0, unit: "psf".into() },
            NameValue { name: "lift".into(), label: "Lift".into(), value: 2.0, unit: "ft".into() },
        ];
        assert_eq!(read_with("L/2", "ft", false, &names).unwrap(), 6.0);
        assert!((read_with("L*load", "plf", false, &names).unwrap() - 180.0).abs() < 1e-9);
        assert!((read_with("L/2 + 6\"", "ft", false, &names).unwrap() - 6.5).abs() < 1e-9);
        assert!(read_with("Lspan", "ft", false, &names).is_err());
        let (word, near) = completions("L*l", &names);
        assert_eq!(word, "l");
        assert_eq!(near.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), vec!["load", "lift"]);
        assert!(completions("12", &names).1.is_empty());
        assert!(completions("12 ", &names).1.is_empty());
        let (text, used) = substituted("L*load", &names).unwrap();
        assert_eq!(text, "12 ft*15 psf");
        assert_eq!(used.len(), 2);
        assert!(substituted("12ft*15psf", &names).is_none());
        assert!(plain_number(" -3.5 "));
        assert!(!plain_number("3'"));
    }

    #[test]
    fn unreadable_text_is_an_error_not_a_zero() {
        assert!(read_number("30 ftt", "ft", false).is_err());
        assert!(read_number("abc", "", false).is_err());
    }
}
