use dioxus::prelude::*;

use super::EngineerInput;

/// A number typed as text into a form signal (the form parses it on submit,
/// e.g. money). An [`EngineerInput`] in text mode with the decimal keypad.
#[component]
pub fn NumberField(
    label: String,
    mut value: Signal<String>,
    placeholder: Option<String>,
) -> Element {
    rsx! {
        EngineerInput {
            label,
            text: value(),
            on_text: move |t: String| value.set(t),
            placeholder: placeholder.unwrap_or_default(),
        }
    }
}
