use dioxus::prelude::*;

/// A ribbon command that runs an action instead of navigating.
#[component]
pub fn RibbonButton(
    label: String,
    onclick: EventHandler<()>,
    #[props(default)] active: bool,
    #[props(default)] disabled: bool,
) -> Element {
    let class = if active {
        "ribbon-link active"
    } else {
        "ribbon-link"
    };
    rsx! {
        button {
            r#type: "button",
            class: "{class}",
            disabled,
            onclick: move |_| onclick.call(()),
            "{label}"
        }
    }
}
