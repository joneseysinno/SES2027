use dioxus::prelude::*;

use crate::{Button, Commands};

/// A button that asks "are you sure?" in place before it acts.
#[component]
pub fn ConfirmButton(
    label: String,
    confirm_label: String,
    prompt: Option<String>,
    #[props(default = "Cancel".to_string())] cancel_label: String,
    #[props(default)] danger: bool,
    #[props(default)] small: bool,
    #[props(default)] busy: bool,
    #[props(default)] icon: Option<String>,
    on_confirm: EventHandler<()>,
) -> Element {
    let mut open = use_signal(|| false);
    if open() {
        rsx! {
            Commands {
                if let Some(prompt) = prompt {
                    span { class: "muted", "{prompt}" }
                }
                Button { primary: true, danger, small: true, busy,
                    onclick: move |_| { open.set(false); on_confirm.call(()); },
                    "{confirm_label}"
                }
                Button { small: true, onclick: move |_| open.set(false), "{cancel_label}" }
            }
        }
    } else {
        rsx! {
            Button { danger, small, icon, onclick: move |_| open.set(true), "{label}" }
        }
    }
}
