use dioxus::prelude::*;

use super::Tone;

/// A message across the page.
#[component]
pub fn Banner(tone: Tone, message: String) -> Element {
    rsx! { div { class: "banner {tone.class()}", "{message}" } }
}
