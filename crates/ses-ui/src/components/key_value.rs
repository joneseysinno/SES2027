use dioxus::prelude::*;

/// Labels on the left, values on the right.
#[component]
pub fn KeyValue(rows: Vec<(String, String)>) -> Element {
    rsx! {
        div { class: "kv",
            for (k, v) in rows.iter() {
                div { class: "k", "{k}" }
                div { "{v}" }
            }
        }
    }
}
