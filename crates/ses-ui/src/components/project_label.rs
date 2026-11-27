use dioxus::prelude::*;

/// `2027-014 Crane pad, Plant 3` with the code in the mono face.
#[component]
pub fn ProjectLabel(code: String, name: String) -> Element {
    rsx! { span { class: "mono", "{code}" } " {name}" }
}
