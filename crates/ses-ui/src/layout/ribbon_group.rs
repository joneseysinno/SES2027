use dioxus::prelude::*;

/// A labelled cluster of ribbon links.
#[component]
pub fn RibbonGroup(label: String, children: Element) -> Element {
    rsx! {
        div { class: "ribbon-group",
            span { class: "ribbon-label", "{label}" }
            div { class: "ribbon-links", {children} }
        }
    }
}
