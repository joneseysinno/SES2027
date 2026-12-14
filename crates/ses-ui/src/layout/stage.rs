use dioxus::prelude::*;

/// The area that holds one or more pages. Pages sit side by side when the
/// main column is wide enough, and stack when it is not.
#[component]
pub fn Stage(
    /// Compact type and spacing for analysis sheets: more of a calculation
    /// on screen, less scrolling.
    #[props(default)]
    dense: bool,
    children: Element,
) -> Element {
    rsx! { div { class: if dense { "stage dense" } else { "stage" }, {children} } }
}
