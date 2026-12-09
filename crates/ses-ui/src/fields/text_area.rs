use dioxus::prelude::*;

use super::EngineerInput;

/// A multi-line text box writing into a form signal ([`EngineerInput`]).
#[component]
pub fn TextArea(label: String, mut value: Signal<String>) -> Element {
    rsx! {
        EngineerInput {
            label,
            text: value(),
            on_text: move |t: String| value.set(t),
            multiline: true,
        }
    }
}
