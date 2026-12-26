use dioxus::prelude::*;

use crate::{Button, Commands, EngineerInput};

/// A button that opens a one-line input (a reason, a new password) and hands
/// the text to `on_submit`.
#[component]
pub fn InputButton(
    label: String,
    confirm_label: String,
    placeholder: Option<String>,
    #[props(default = "text".to_string())] input_type: String,
    #[props(default)] danger: bool,
    #[props(default)] small: bool,
    #[props(default)] busy: bool,
    #[props(default)] icon: Option<String>,
    on_submit: EventHandler<String>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut text = use_signal(String::new);
    if open() {
        rsx! {
            Commands {
                EngineerInput { compact: true, kind: input_type.clone(), text: text(),
                    placeholder: placeholder.clone().unwrap_or_default(),
                    on_text: move |t: String| text.set(t) }
                Button { primary: true, danger, small, busy,
                    onclick: move |_| {
                        let value = text();
                        open.set(false);
                        text.set(String::new());
                        on_submit.call(value);
                    },
                    "{confirm_label}"
                }
                Button { small, onclick: move |_| open.set(false), "Cancel" }
            }
        }
    } else {
        rsx! {
            Button { danger, small, icon, onclick: move |_| open.set(true), "{label}" }
        }
    }
}
