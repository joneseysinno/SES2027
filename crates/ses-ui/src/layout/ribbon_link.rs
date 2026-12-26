use dioxus::prelude::*;

use crate::Icon;

/// One entry in a ribbon. Highlighted when `active`.
#[component]
pub fn RibbonLink(
    to: String,
    label: String,
    /// Shown before the name, and on its own in a rail (`Suite { rail }`).
    #[props(default, into)]
    icon: Option<String>,
    #[props(default)] active: bool,
) -> Element {
    let nav = navigator();
    let class = if active {
        "ribbon-link active"
    } else {
        "ribbon-link"
    };
    let dest = to.clone();
    rsx! {
        button {
            r#type: "button",
            class: "{class}",
            onclick: move |_| {
                nav.push(dest.clone());
            },
            if let Some(icon) = icon {
                Icon { name: icon, size: 16 }
            }
            span { class: "ribbon-name", "{label}" }
        }
    }
}
