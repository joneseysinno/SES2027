use dioxus::prelude::*;

use super::Tone;

/// A coloured pill.
#[component]
pub fn Badge(text: String, #[props(default)] tone: Tone) -> Element {
    rsx! { span { class: "badge {tone.class()}", "{text}" } }
}
