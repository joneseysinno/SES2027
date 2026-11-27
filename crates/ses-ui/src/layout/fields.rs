use dioxus::prelude::*;

/// A line of form fields inside a pod.
#[component]
pub fn Fields(children: Element) -> Element {
    rsx! { div { class: "fields", {children} } }
}
