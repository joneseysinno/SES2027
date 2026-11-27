use dioxus::prelude::*;

/// Any control under the standard label.
#[component]
pub fn Field(label: String, style: Option<String>, children: Element) -> Element {
    rsx! {
        label { class: "field", style,
            span { "{label}" }
            {children}
        }
    }
}
