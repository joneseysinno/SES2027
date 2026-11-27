use dioxus::prelude::*;

/// A row of [`super::Stat`] tiles.
#[component]
pub fn Stats(children: Element) -> Element {
    rsx! { div { class: "stats", {children} } }
}
