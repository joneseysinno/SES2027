use dioxus::prelude::*;

use super::{Banner, Tone};

/// Show `children` only when `allowed`; otherwise an error banner. Use it at
/// the top of a page instead of an early `return`, so the page's hooks always
/// run in the same order.
#[component]
pub fn RequireRole(allowed: bool, message: String, children: Element) -> Element {
    if allowed {
        children
    } else {
        rsx! { Banner { tone: Tone::Bad, message } }
    }
}
