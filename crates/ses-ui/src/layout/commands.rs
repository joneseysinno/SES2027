use dioxus::prelude::*;

/// A row of actions on a page or a pod.
#[component]
pub fn Commands(children: Element) -> Element {
    rsx! { div { class: "commands", {children} } }
}
