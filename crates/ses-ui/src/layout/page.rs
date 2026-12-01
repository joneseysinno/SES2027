use dioxus::prelude::*;

/// One screen inside a stage: a fixed header, optional notices, then a
/// scrolling body of pods.
///
/// Pass `title` for the usual heading, or `leading` when the left side needs
/// an input or other control. Optional `center` sits between leading and the
/// right-hand `status` / `commands`.
#[component]
pub fn Page(
    #[props(default)] title: Option<String>,
    #[props(default)] subtitle: Option<String>,
    #[props(default)] leading: Option<Element>,
    #[props(default)] center: Option<Element>,
    #[props(default)] status: Option<Element>,
    #[props(default)] commands: Option<Element>,
    #[props(default)] notices: Option<Element>,
    children: Element,
) -> Element {
    let has_meta = status.is_some() || commands.is_some();
    rsx! {
        div { class: "page",
            div { class: "page-header",
                div { class: "page-leading",
                    if let Some(leading) = leading {
                        {leading}
                    } else if let Some(title) = title {
                        div { class: "page-title",
                            h1 { "{title}" }
                            if let Some(sub) = subtitle {
                                div { class: "sub", "{sub}" }
                            }
                        }
                    }
                }
                if let Some(center) = center {
                    div { class: "page-center", {center} }
                }
                if has_meta {
                    div { class: "page-meta",
                        if let Some(status) = status {
                            {status}
                        }
                        if let Some(commands) = commands {
                            {commands}
                        }
                    }
                }
            }
            if let Some(notices) = notices {
                div { class: "page-notices", {notices} }
            }
            div { class: "page-body", {children} }
        }
    }
}
