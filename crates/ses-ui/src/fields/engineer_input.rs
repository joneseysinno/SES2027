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
//! **Where is it used?** `usage` (what this sheet does with it) and `uses`
//! (an address that answers the graph tree of what reads it across the
//! project) share one graph button beside the info button (ADR 0062).

use dioxus::prelude::*;

use super::cite::{Citation, EngineerInfoBody, InfoTable, InfoTables};
use super::usage::{InputUse, UsageButton, UsagePanel, UsedByPanel};
use crate::expr::{evaluate, format_number};

/// Read `text` as a number in `unit`: units and arithmetic allowed.
/// A unit the parser does not know falls back to a plain number. `integer`
/// refuses fractions (counts, days).
pub fn read_number(text: &str, unit: &str, integer: bool) -> Result<f64, String> {
    let v = match evaluate(text, unit) {
        Err(e) if e.starts_with("Unknown field unit") => evaluate(text, ""),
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

fn next_id() -> String {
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
    } else {
        idle_number(value)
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

    // Number mode: hand a readable entry over. Answers the error, if any.
    let unit_c = unit.clone();
    let mut take_number = move |t: &str, commit: bool| -> Result<(), String> {
        let trimmed = t.trim();
        if trimmed.is_empty() {
            if optional {
                if let Some(h) = on_value {
                    h.call(None);
                }
                return Ok(());
            }
            return Err("Enter a value".into());
        }
        let v = read_number(trimmed, &unit_c, integer)?;
        if commit && trimmed.parse::<f64>().is_err() {
            formula.set(Some((trimmed.to_string(), v)));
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
    let on_change = move |e: FormEvent| {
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
        move |_| {
            typing.set(Some(idle.clone()));
            sent.set(Some(idle.clone()));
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
        move |e: KeyboardEvent| {
            if e.key() == Key::Enter {
                if let Some(h) = on_enter {
                    h.call(());
                }
            }
            if e.key() == Key::Escape {
                if let Some(h) = on_escape {
                    h.call(());
                }
                // Put the stored value back and leave the box.
                bad.set(None);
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
    } else if let Some(t) = typing() {
        if t.trim().is_empty() {
            None
        } else {
            match read_number(&t, &unit, integer) {
                Ok(v) => {
                    let mut s = format_number(v);
                    if !unit.is_empty() {
                        s.push(' ');
                        s.push_str(&unit);
                    }
                    Some((s, false))
                }
                Err(e) => Some((e, true)),
            }
        }
    } else if let Some(b) = &shown_bad {
        Some((
            format!("Not saved: {}. Esc puts back the stored value.", b.why),
            true,
        ))
    } else if hovered() {
        formula()
            .filter(|(_, v)| Some(*v) == value)
            .map(|(f, _)| (f, false))
    } else {
        None
    };

    // Width follows what is in the box (the typed text while typing); the
    // size attribute never touches the value, so it may change freely.
    let width_of = typing().unwrap_or_else(|| box_value.clone());
    let size = width_of
        .chars()
        .count()
        .max(placeholder.chars().count())
        .clamp(3, 40) as i64
        + 1;
    let mut box_class = String::from("eng-box");
    if text_mode {
        box_class.push_str(" text");
    }
    if shown_bad.is_some() && !focused {
        box_class.push_str(" bad");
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
                initial_value: "{box_value}",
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
                initial_value: "{box_value}",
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
            if !unit.is_empty() {
                em { class: "eng-unit", "{unit}" }
            }
            if let Some((t, is_bad)) = popup {
                div { class: if is_bad { "eng-pop bad" } else { "eng-pop" }, "{t}" }
            }
        }
    };

    if compact {
        return rsx! {
            div { class: "eng-cell", {slot} }
        };
    }

    let has_about = choices.iter().any(|c| !c.about.is_empty());
    let has_info = !summary.is_empty()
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
        && tables.is_empty();
    rsx! {
        div { class: if multiline { "eng multiline" } else { "eng" },
            div { class: "eng-head",
                if !label.is_empty() {
                    span { class: "eng-label", "{label}" }
                }
                {slot}
                if has_info || !text_mode {
                    button {
                        class: if open() { "eng-info on" } else { "eng-info" },
                        r#type: "button",
                        title: "About this input",
                        onclick: move |_| open.toggle(),
                        "i"
                    }
                }
                if has_graph {
                    UsageButton { on: graph(), onclick: move |_| graph.toggle() }
                }
            }
            if let Some(b) = shown_bad.as_ref().filter(|_| !focused) {
                div { class: "eng-why", "Not saved: {b.why}. Esc puts back the stored value." }
            }
            if open() {
                div { class: "eng-body",
                    if let Some(l) = locked.clone() {
                        p { class: "eng-locked", "{l}" }
                    }
                    if !only_choices {
                        EngineerInfoBody { summary, restrictions, refs }
                    }
                    if !tables.is_empty() {
                        InfoTables { tables }
                    }
                    if !about_list.is_empty() {
                        div { class: "eng-block",
                            h5 { "Choices" }
                            dl { class: "eng-choices",
                                for c in about_list {
                                    div { key: "{c.id}", class: if c.id == chosen { "on" } else { "" },
                                        dt {
                                            "{c.label}"
                                            if c.id == chosen { em { " (chosen)" } }
                                        }
                                        dd { if c.about.is_empty() { "—" } else { "{c.about}" } }
                                    }
                                }
                            }
                        }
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
    fn unreadable_text_is_an_error_not_a_zero() {
        assert!(read_number("30 ftt", "ft", false).is_err());
        assert!(read_number("abc", "", false).is_err());
    }
}
