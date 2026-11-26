//! Layout containers every screen is built from.
//!
//! A suite owns a ribbon of its pages and a stage that holds one or more
//! pages. A page holds pods; a pod holds fields, a table, or commands.

use dioxus::prelude::*;

use crate::{EmptyState, TotalLine};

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

/// The suite's page switcher. Fill it with [`RibbonGroup`]s.
#[component]
pub fn Ribbon(children: Element) -> Element {
    rsx! { div { class: "ribbon", {children} } }
}

/// A labelled cluster of ribbon links.
#[component]
pub fn RibbonGroup(label: String, children: Element) -> Element {
    rsx! {
        div { class: "ribbon-group",
            span { class: "ribbon-label", "{label}" }
            div { class: "ribbon-links", {children} }
        }
    }
}

/// One entry in a ribbon. Highlighted when `active`.
#[component]
pub fn RibbonLink(to: String, label: String, #[props(default)] active: bool) -> Element {
    let nav = navigator();
    let class = if active {
        "ribbon-link active"
    } else {
        "ribbon-link"
    };
    let dest = to.clone();
    rsx! {
        button {
            r#type: "button",
            class: "{class}",
            onclick: move |_| {
                nav.push(dest.clone());
            },
            "{label}"
        }
    }
}

/// The area that holds one or more pages. Pages sit side by side when the
/// main column is wide enough, and stack when it is not.
#[component]
pub fn Stage(children: Element) -> Element {
    rsx! { div { class: "stage", {children} } }
}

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

/// Side-by-side pods inside a page.
#[component]
pub fn Row(children: Element) -> Element {
    rsx! { div { class: "row", {children} } }
}

/// A line of form fields inside a pod.
#[component]
pub fn Fields(children: Element) -> Element {
    rsx! { div { class: "fields", {children} } }
}

/// A row of actions on a page or a pod.
#[component]
pub fn Commands(children: Element) -> Element {
    rsx! { div { class: "commands", {children} } }
}

/// A button with the shared styles. Prefer this over writing `class: "btn"`.
#[component]
pub fn Button(
    #[props(default)] primary: bool,
    #[props(default)] danger: bool,
    #[props(default)] small: bool,
    #[props(default)] ghost: bool,
    #[props(default)] busy: bool,
    #[props(default)] disabled: bool,
    #[props(default)] r#type: Option<String>,
    #[props(default)] onclick: Option<EventHandler<MouseEvent>>,
    children: Element,
) -> Element {
    let class = button_class(primary, danger, small, ghost);
    let disabled = busy || disabled;
    rsx! {
        button {
            class: "{class}",
            r#type: r#type.as_deref().unwrap_or("button"),
            disabled,
            onclick: move |e| {
                if let Some(handler) = onclick {
                    handler.call(e);
                }
            },
            {children}
        }
    }
}

/// CSS classes for a button. Used by [`Button`], [`crate::ConfirmButton`], and
/// [`crate::InputButton`].
pub fn button_class(primary: bool, danger: bool, small: bool, ghost: bool) -> String {
    let mut class = String::from("btn");
    if small {
        class.push_str(" small");
    }
    if ghost {
        class.push_str(" ghost");
    } else if danger {
        class.push_str(" danger");
    } else if primary {
        class.push_str(" primary");
    }
    class
}

/// A table with an empty state and an optional total line.
#[component]
pub fn Table(
    head: Element,
    body: Element,
    #[props(default)] empty: bool,
    #[props(default = "Nothing here.".to_string())] empty_message: String,
    #[props(default)] total: Option<String>,
) -> Element {
    if empty {
        return rsx! { EmptyState { message: empty_message } };
    }
    rsx! {
        table {
            thead { {head} }
            tbody { {body} }
        }
        if let Some(text) = total {
            TotalLine { text }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::button_class;

    #[test]
    fn button_classes() {
        assert_eq!(button_class(false, true, true, false), "btn small danger");
        assert_eq!(button_class(true, false, false, false), "btn primary");
        assert_eq!(button_class(false, false, false, false), "btn");
        assert_eq!(button_class(false, false, true, true), "btn small ghost");
    }
}
