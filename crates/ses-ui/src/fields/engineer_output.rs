//! Read-only engineer quantity: same header and disclosure as the input, with
//! a formatted value instead of a text box.

use dioxus::prelude::*;

use super::cite::{Citation, EngineerInfoBody};
use crate::expr::format_number;

/// A designed or computed value with optional documentation behind Info.
#[component]
pub fn EngineerOutput(
    label: String,
    #[props(default)] unit: String,
    value: f64,
    #[props(default)] summary: String,
    #[props(default)] restrictions: String,
    #[props(default)] refs: Vec<Citation>,
) -> Element {
    let mut open = use_signal(|| false);
    let shown = format_number(value);
    let unit_shown = unit.clone();
    rsx! {
        div { class: "eng",
            div { class: "eng-head",
                span { class: "eng-label", "{label}" }
                div { class: "eng-tail",
                    span { class: "eng-value", "{shown}" }
                    if !unit_shown.is_empty() {
                        em { class: "eng-unit", "{unit_shown}" }
                    }
                    button {
                        class: if open() { "eng-info on" } else { "eng-info" },
                        r#type: "button",
                        title: "About this value",
                        onclick: move |_| open.toggle(),
                        "i"
                    }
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
