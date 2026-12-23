use dioxus::prelude::*;

/// A white panel with an optional heading, note, and command row.
///
/// Analysis sheets pass [`Pod`] `collapsible` and `stack` (see AGENTS.md).
/// Other screens leave both off and keep the plain header and flow.
#[component]
pub fn Pod(
    #[props(default)] title: Option<String>,
    #[props(default)] note: Option<String>,
    #[props(default)] style: Option<String>,
    #[props(default)] commands: Option<Element>,
    /// Header toggles the body. Starts open. The choice is not saved.
    #[props(default)]
    collapsible: bool,
    /// Lay the body out as one vertical stack that grows with its content.
    #[props(default)]
    stack: bool,
    /// Start collapsed (a "More" pod of rarely changed inputs).
    #[props(default)]
    closed: bool,
    /// Each new number here opens a closed pod: something in it is to be
    /// shown.
    #[props(default)]
    reveal: usize,
    children: Element,
) -> Element {
    let mut open = use_signal(|| !closed);
    use_effect(use_reactive!(|reveal| {
        if reveal > 0 {
            open.set(true);
        }
    }));
    let show_header = collapsible || title.is_some() || commands.is_some();
    let collapsed = collapsible && !open();
    let class = if collapsed { "pod is-collapsed" } else { "pod" };

    // Wrap only when asked, so a plain pod's children stay direct descendants
    // (`.pod > .commands` and the same).
    let stacked = if stack {
        rsx! { div { class: "pod-stack", {children} } }
    } else {
        children
    };
    let note_el = note.map(|note| rsx! { div { class: "pod-note", "{note}" } });
    let body = if collapsible || stack {
        rsx! {
            div { class: "pod-body",
                {note_el}
                {stacked}
            }
        }
    } else {
        rsx! {
            {note_el}
            {stacked}
        }
    };

    rsx! {
        div { class: "{class}", style,
            if show_header {
                div { class: "pod-header",
                    if collapsible {
                        button {
                            class: "pod-toggle",
                            r#type: "button",
                            aria_expanded: "{!collapsed}",
                            onclick: move |_| open.toggle(),
                            span { class: "pod-chevron", aria_hidden: "true",
                                if collapsed { "▸" } else { "▾" }
                            }
                            if let Some(title) = title {
                                h2 { "{title}" }
                            }
                        }
                    } else if let Some(title) = title {
                        h2 { "{title}" }
                    }
                    if let Some(commands) = commands {
                        {commands}
                    }
                }
            }
            {body}
        }
    }
}

/// A drawing, graph, or table that spans a stacked pod.
#[component]
pub fn Wide(children: Element) -> Element {
    rsx! { div { class: "pod-wide", {children} } }
}

/// One centered column of inputs inside a stacked pod, one field per row.
#[component]
pub fn Inputs(children: Element) -> Element {
    rsx! { div { class: "pod-inputs", {children} } }
}
