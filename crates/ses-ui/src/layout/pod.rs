use dioxus::prelude::*;

/// A white panel with an optional heading, note, and command row.
#[component]
pub fn Pod(
    #[props(default)] title: Option<String>,
    #[props(default)] note: Option<String>,
    #[props(default)] style: Option<String>,
    #[props(default)] commands: Option<Element>,
    children: Element,
) -> Element {
    let show_header = title.is_some() || commands.is_some();
    rsx! {
        div { class: "pod", style,
            if show_header {
                div { class: "pod-header",
                    if let Some(title) = title {
                        h2 { "{title}" }
                    }
                    if let Some(commands) = commands {
                        {commands}
                    }
                }
            }
            if let Some(note) = note {
                div { class: "pod-note", "{note}" }
            }
            {children}
        }
    }
}
