use dioxus::prelude::*;

/// The area that holds one or more pages. Pages sit side by side when the
/// main column is wide enough, and stack when it is not.
#[component]
pub fn Stage(children: Element) -> Element {
    rsx! { div { class: "stage", {children} } }
}
