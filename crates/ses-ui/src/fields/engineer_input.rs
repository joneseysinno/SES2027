//! Collapsible engineer input: expression while focused, stored number when idle,
//! info body for summary, restrictions, and citations.

use dioxus::prelude::*;

use super::cite::{Citation, EngineerInfoBody};
use crate::expr::{evaluate, format_number};

/// An editable engineering quantity. The box shows the typed expression while
/// focused and the stored number when blurred. Expressions may include units
/// (`12ft*15psf`, `10'+6"`); the result is converted into `unit`.
#[component]
pub fn EngineerInput(
    label: String,
    #[props(default)] unit: String,
    value: Option<f64>,
    on_value: EventHandler<Option<f64>>,
    #[props(default)] optional: bool,
    #[props(default)] placeholder: String,
    #[props(default)] summary: String,
    #[props(default)] restrictions: String,
    #[props(default)] refs: Vec<Citation>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut focused = use_signal(|| false);
    let mut hovered = use_signal(|| false);
    let mut expression = use_signal(|| value.map(format_number).unwrap_or_default());
    let mut synced = use_signal(|| value);
    let mut emitted = use_signal(|| false);

    // Outside updates replace the expression while idle. A clamp right after we
    // emit keeps the typed string so hover can still show it.
    if synced() != value {
        if focused() {
            // Keep typing; parent will catch up on the next valid parse.
        } else if emitted() {
            emitted.set(false);
            synced.set(value);
        } else {
            expression.set(value.map(format_number).unwrap_or_default());
            synced.set(value);
        }
    } else if emitted() {
        emitted.set(false);
    }

    let expr = expression();
    let field_unit = unit.clone();
    let eval = evaluate(&expr, &field_unit);
    let shown = if focused() {
        expr.clone()
    } else {
        value.map(format_number).unwrap_or_default()
    };
    let size = shown.chars().count().max(1).min(40) as i64;

    let popup = if focused() {
        match &eval {
            Ok(v) => {
                let mut text = format_number(*v);
                if !unit.is_empty() {
                    text.push(' ');
                    text.push_str(&unit);
                }
                Some((text, false))
            }
            Err(e) => Some((e.clone(), true)),
        }
    } else if hovered() {
        let idle = value.map(format_number).unwrap_or_default();
        if !expr.is_empty() && expr != idle {
            Some((expr.clone(), false))
        } else {
            None
        }
    } else {
        None
    };

    let unit_shown = unit.clone();
    let placeholder_shown = placeholder.clone();
    let unit_for_input = unit.clone();

    rsx! {
        div { class: "eng",
            div { class: "eng-head",
                span { class: "eng-label", "{label}" }
                div {
                    class: "eng-slot",
                    onmouseenter: move |_| hovered.set(true),
                    onmouseleave: move |_| hovered.set(false),
                    input {
                        class: "eng-box",
                        inputmode: "decimal",
                        size: size,
                        value: "{shown}",
                        placeholder: "{placeholder_shown}",
                        onfocus: move |_| focused.set(true),
                        onblur: move |_| focused.set(false),
                        oninput: move |e| {
                            let t = e.value();
                            expression.set(t.clone());
                            let trimmed = t.trim();
                            if trimmed.is_empty() {
                                if optional {
                                    on_value.call(None);
                                    synced.set(None);
                                    emitted.set(true);
                                }
                                return;
                            }
                            if let Ok(v) = evaluate(trimmed, &unit_for_input) {
                                on_value.call(Some(v));
                                synced.set(Some(v));
                                emitted.set(true);
                            }
                        },
                    }
                    if !unit_shown.is_empty() {
                        em { class: "eng-unit", "{unit_shown}" }
                    }
                    if let Some((text, bad)) = popup {
                        div { class: if bad { "eng-pop bad" } else { "eng-pop" }, "{text}" }
                    }
                }
                button {
                    class: if open() { "eng-info on" } else { "eng-info" },
                    r#type: "button",
                    title: "About this input",
                    onclick: move |_| open.toggle(),
                    "i"
                }
            }
            if open() {
                div { class: "eng-body",
                    EngineerInfoBody { summary, restrictions, refs }
                }
            }
        }
    }
}
