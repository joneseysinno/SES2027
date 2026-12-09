use dioxus::prelude::*;

use super::EngineerInput;

/// A one-line text box writing into a form signal. It is an
/// [`EngineerInput`] in text mode, so it behaves like every other box in SES.
/// `kind` is the HTML input type (`text`, `date`, `email`, `password`).
#[component]
pub fn TextInput(
    label: String,
    mut value: Signal<String>,
    placeholder: Option<String>,
    #[props(default = "text".to_string())] kind: String,
    autocomplete: Option<String>,
) -> Element {
    rsx! {
        EngineerInput {
            label,
            text: value(),
            on_text: move |t: String| value.set(t),
            kind,
            placeholder: placeholder.unwrap_or_default(),
            autocomplete,
        }
    }
}
