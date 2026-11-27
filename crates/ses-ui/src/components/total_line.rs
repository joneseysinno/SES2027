use dioxus::prelude::*;

/// A right-aligned total under a table.
#[component]
pub fn TotalLine(text: String) -> Element {
    rsx! { div { class: "total-line", "{text}" } }
}
