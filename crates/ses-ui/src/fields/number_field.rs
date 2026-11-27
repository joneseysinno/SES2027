use dioxus::prelude::*;

use super::Field;

/// A number typed as text, with the decimal keypad on touch screens.
#[component]
pub fn NumberField(
    label: String,
    mut value: Signal<String>,
    placeholder: Option<String>,
) -> Element {
    rsx! {
        Field { label,
            input { inputmode: "decimal", value: "{value}", placeholder,
                oninput: move |e| value.set(e.value()) }
        }
    }
}
