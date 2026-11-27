use dioxus::prelude::*;

/// One screen inside a stage: header, optional status and commands, notices,
/// then the body.
#[component]
pub fn Page(
    title: String,
    #[props(default)] subtitle: Option<String>,
    #[props(default)] status: Option<Element>,
    #[props(default)] commands: Option<Element>,
    #[props(default)] notices: Option<Element>,
    children: Element,
) -> Element {
    rsx! {
        div { class: "page",
            div { class: "page-header",
                div { class: "page-title",
                    h1 { "{title}" }
                    if let Some(sub) = subtitle {
                        div { class: "sub", "{sub}" }
                    }
                }
                div { class: "page-meta",
                    if let Some(status) = status {
                        {status}
                    }
                    if let Some(commands) = commands {
                        {commands}
                    }
                }
            }
            if let Some(notices) = notices {
                {notices}
            }
            div { class: "page-body", {children} }
        }
    }
}
