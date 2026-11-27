use dioxus::prelude::*;

use super::Field;

#[component]
pub fn TextArea(label: String, mut value: Signal<String>) -> Element {
    rsx! {
        Field { label,
            textarea { value: "{value}", oninput: move |e| value.set(e.value()) }
        }
    }
}
