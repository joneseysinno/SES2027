use dioxus::prelude::*;

/// The suite's page switcher. Fill it with [`super::RibbonGroup`]s.
#[component]
pub fn Ribbon(children: Element) -> Element {
    rsx! { div { class: "ribbon", {children} } }
}
