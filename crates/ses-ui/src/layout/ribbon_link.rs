use dioxus::prelude::*;

/// One entry in a ribbon. Highlighted when `active`.
#[component]
pub fn RibbonLink(to: String, label: String, #[props(default)] active: bool) -> Element {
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
            "{label}"
        }
    }
}
