use dioxus::prelude::*;

/// The note shown where a list has nothing in it.
#[component]
pub fn EmptyState(message: String) -> Element {
    rsx! { div { class: "empty", "{message}" } }
}
