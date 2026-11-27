use dioxus::prelude::*;

/// Side-by-side pods inside a page.
#[component]
pub fn Row(children: Element) -> Element {
    rsx! { div { class: "row", {children} } }
}
