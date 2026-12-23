//! A yes/no input with the same info and graph buttons as every other input.

use dioxus::prelude::*;

use super::cite::{Citation, EngineerInfoBody, InfoMore};
use super::usage::{InputUse, UsageButton, UsagePanel};

#[component]
pub fn CheckEntry(
    label: String,
    checked: bool,
    on_check: EventHandler<bool>,
    #[props(default)] locked: Option<String>,
    #[props(default)] summary: String,
    #[props(default)] refs: Vec<Citation>,
    #[props(default)] more: InfoMore,
    /// Where the value is used on this sheet.
    #[props(default)]
    usage: Option<InputUse>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut graph = use_signal(|| false);
    rsx! {
        div { class: "eng",
            div { class: "eng-head",
                span { class: "eng-label", "{label}" }
                div { class: "eng-tail",
                    label { class: "eng-check", title: locked.clone().unwrap_or_default(),
                        input {
                            r#type: "checkbox",
                            aria_label: "{label}",
                            checked,
                            disabled: locked.is_some(),
                            onchange: move |e| on_check.call(e.checked()),
                        }
                        span { if checked { "Yes" } else { "No" } }
                    }
                    button {
                        class: if open() { "eng-info on" } else { "eng-info" },
                        r#type: "button",
                        title: "About this input",
                        onclick: move |_| open.toggle(),
                        "i"
                    }
                    if usage.is_some() {
                        UsageButton { on: graph(), onclick: move |_| graph.toggle() }
                    }
                }
            }
            if open() {
                div { class: "eng-body",
                    if let Some(l) = &locked {
                        p { class: "eng-locked", "{l}" }
                    }
                    EngineerInfoBody { summary, restrictions: String::new(), refs, more }
                }
            }
            if let (true, Some(u)) = (graph(), usage) {
                UsagePanel { usage: u }
            }
        }
    }
}
