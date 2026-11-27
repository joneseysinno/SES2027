use dioxus::prelude::*;

use super::Field;

/// A one-line text input. `kind` is the HTML input type (`text`, `date`,
/// `email`, `password`).
#[component]
pub fn TextInput(
    label: String,
    mut value: Signal<String>,
    placeholder: Option<String>,
    #[props(default = "text".to_string())] kind: String,
    autocomplete: Option<String>,
) -> Element {
    rsx! {
        Field { label,
            input { r#type: "{kind}", value: "{value}", placeholder, autocomplete,
                oninput: move |e| value.set(e.value()) }
        }
    }
}
