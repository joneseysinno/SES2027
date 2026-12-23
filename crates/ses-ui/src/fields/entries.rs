//! The plain inputs beside [`EngineerInput`] (aj, 2026-12-21): text, a
//! choice, and a non-engineering number (a count, money, a page number).
//!
//! Every engineering number is an [`EngineerInput`], because the engineer
//! may want math there and the expression is the paper trail. Entries that
//! are not engineering quantities skip the expression parser. They still
//! share the box's typing protection (no `value` attribute, AGENTS.md rule
//! 13), its info part, its locked state and its look, because they are the
//! same box underneath.

use dioxus::prelude::*;

use super::{Choice, Citation, EngineerInput, InfoMore, InputUse};

/// A text entry: a name, a note, an address.
#[component]
pub fn TextEntry(
    #[props(default)] label: String,
    text: String,
    on_text: EventHandler<String>,
    #[props(default)] placeholder: String,
    /// A multi-line box.
    #[props(default)]
    multiline: bool,
    /// `false`: hand over only when the box is left (each change is a request).
    #[props(default = true)]
    live: bool,
    /// In a table cell.
    #[props(default)]
    compact: bool,
    #[props(default)] locked: Option<String>,
    #[props(default)] disabled: bool,
    #[props(default)] summary: String,
    #[props(default)] refs: Vec<Citation>,
    /// Example, notes and basis for the info part.
    #[props(default)]
    more: InfoMore,
    /// Where the value is used on this sheet.
    #[props(default)]
    usage: Option<InputUse>,
    /// Where it is used across the project (a graph tree address).
    #[props(default)]
    uses: Option<String>,
    #[props(default)] on_commit: Option<EventHandler<()>>,
) -> Element {
    rsx! {
        EngineerInput {
            label,
            text: Some(text),
            on_text,
            placeholder,
            multiline,
            live,
            compact,
            locked,
            disabled,
            summary,
            refs,
            more,
            usage,
            uses,
            on_commit,
        }
    }
}

/// A choice from a list. What each option means goes in its `about` and
/// shows in the info part.
#[component]
pub fn ChoiceEntry(
    #[props(default)] label: String,
    choice: String,
    choices: Vec<Choice>,
    on_choice: EventHandler<String>,
    #[props(default)] placeholder: String,
    #[props(default)] compact: bool,
    #[props(default)] locked: Option<String>,
    #[props(default)] disabled: bool,
    #[props(default)] summary: String,
    #[props(default)] refs: Vec<Citation>,
    /// Example, notes and basis for the info part.
    #[props(default)]
    more: InfoMore,
    /// Where the value is used on this sheet.
    #[props(default)]
    usage: Option<InputUse>,
    /// Where it is used across the project (a graph tree address).
    #[props(default)]
    uses: Option<String>,
    #[props(default)] on_commit: Option<EventHandler<()>>,
) -> Element {
    rsx! {
        EngineerInput {
            label,
            choice: Some(choice),
            choices,
            on_choice,
            placeholder,
            compact,
            locked,
            disabled,
            summary,
            refs,
            more,
            usage,
            uses,
            on_commit,
        }
    }
}

/// A number that is not an engineering quantity: a count, money, a page
/// number. Digits only (thousands commas and `$` are fine): no units, no
/// math, no expressions.
#[component]
pub fn NumberEntry(
    #[props(default)] label: String,
    value: Option<f64>,
    on_value: EventHandler<Option<f64>>,
    /// Shown after the box (`$`, `pages`); never read.
    #[props(default)]
    unit: String,
    #[props(default)] integer: bool,
    #[props(default)] optional: bool,
    #[props(default)] placeholder: String,
    #[props(default)] compact: bool,
    #[props(default)] locked: Option<String>,
    #[props(default)] disabled: bool,
    #[props(default = true)] live: bool,
    #[props(default)] summary: String,
    #[props(default)] refs: Vec<Citation>,
    /// Example, notes and basis for the info part.
    #[props(default)]
    more: InfoMore,
    /// Where the value is used on this sheet.
    #[props(default)]
    usage: Option<InputUse>,
    /// Where it is used across the project (a graph tree address).
    #[props(default)]
    uses: Option<String>,
    #[props(default)] on_commit: Option<EventHandler<()>>,
) -> Element {
    rsx! {
        EngineerInput {
            label,
            value,
            on_value,
            unit,
            integer,
            optional,
            placeholder,
            compact,
            locked,
            disabled,
            live,
            plain: true,
            summary,
            refs,
            more,
            usage,
            uses,
            on_commit,
        }
    }
}
