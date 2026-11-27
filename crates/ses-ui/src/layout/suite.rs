use dioxus::prelude::*;

/// The outer frame for a suite: an optional ribbon and a stage.
#[component]
pub fn Suite(#[props(default)] ribbon: Option<Element>, children: Element) -> Element {
    rsx! {
        div { class: "suite",
            if let Some(ribbon) = ribbon {
                {ribbon}
            }
            {children}
        }
    }
}
