use dioxus::prelude::*;

/// A checkbox with its label beside it.
#[component]
pub fn Checkbox(label: String, mut checked: Signal<bool>) -> Element {
    rsx! {
        label { class: "inline-check",
            input { r#type: "checkbox", checked: checked(), onchange: move |e| checked.set(e.checked()) }
            "{label}"
        }
    }
}
