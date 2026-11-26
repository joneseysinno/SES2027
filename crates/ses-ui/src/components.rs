//! Small building blocks every screen uses.

use dioxus::prelude::*;

/// The colour of a badge or banner. One vocabulary for both, so a typo such
/// as `"banner bad"` vs `"banner error"` cannot happen.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Ok,
    Info,
    Warn,
    Bad,
}

impl Tone {
    /// The CSS modifier class (`.badge.ok`, `.banner.bad`, ...).
    pub fn class(self) -> &'static str {
        match self {
            Tone::Neutral => "",
            Tone::Ok => "ok",
            Tone::Info => "info",
            Tone::Warn => "warn",
            Tone::Bad => "bad",
        }
    }
}

/// A status that knows how to show itself as a badge. The implementing type
/// has to live in the same crate as the impl, so a suite UI crate wraps its
/// DTO enum rather than implementing this on the DTO itself.
pub trait Status: Copy {
    fn label(self) -> &'static str;
    fn tone(self) -> Tone;
}

/// The badge for a [`Status`].
pub fn status_badge(status: impl Status) -> Element {
    rsx! { Badge { text: status.label(), tone: status.tone() } }
}

/// A message across the page.
#[component]
pub fn Banner(tone: Tone, message: String) -> Element {
    rsx! { div { class: "banner {tone.class()}", "{message}" } }
}

/// A coloured pill.
#[component]
pub fn Badge(text: String, #[props(default)] tone: Tone) -> Element {
    rsx! { span { class: "badge {tone.class()}", "{text}" } }
}

#[component]
pub fn PageHeader(title: String, subtitle: Option<String>, children: Element) -> Element {
    rsx! {
        div { class: "page-header",
            div {
                h1 { "{title}" }
                if let Some(sub) = subtitle {
                    div { class: "sub", "{sub}" }
                }
            }
            div { class: "actions", {children} }
        }
    }
}

/// A white panel with an optional heading and a muted note under it.
#[component]
pub fn Card(
    title: Option<String>,
    note: Option<String>,
    style: Option<String>,
    children: Element,
) -> Element {
    rsx! {
        div { class: "card", style,
            if let Some(title) = title {
                h2 { "{title}" }
            }
            if let Some(note) = note {
                div { class: "card-note", "{note}" }
            }
            {children}
        }
    }
}

/// A row of [`Stat`] tiles.
#[component]
pub fn Stats(children: Element) -> Element {
    rsx! { div { class: "stats", {children} } }
}

/// One figure with a label.
#[component]
pub fn Stat(label: String, value: String, #[props(default)] small: bool) -> Element {
    rsx! {
        div { class: "stat",
            div { class: "label", "{label}" }
            div { class: if small { "value small" } else { "value" }, "{value}" }
        }
    }
}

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

/// `2027-014 Crane pad, Plant 3` with the code in the mono face.
#[component]
pub fn ProjectLabel(code: String, name: String) -> Element {
    rsx! { span { class: "mono", "{code}" } " {name}" }
}

/// The note shown where a list has nothing in it.
#[component]
pub fn EmptyState(message: String) -> Element {
    rsx! { div { class: "empty", "{message}" } }
}

/// A right-aligned total under a table.
#[component]
pub fn TotalLine(text: String) -> Element {
    rsx! { div { class: "total-line", "{text}" } }
}

/// A table row that opens `to` when clicked. Give it `td` children.
#[component]
pub fn ClickableRow(to: String, children: Element) -> Element {
    let nav = navigator();
    rsx! {
        tr { class: "clickable", onclick: move |_| { nav.push(to.clone()); }, {children} }
    }
}

/// Show `children` only when `allowed`; otherwise an error banner. Use it at
/// the top of a page instead of an early `return`, so the page's hooks always
/// run in the same order.
#[component]
pub fn RequireRole(allowed: bool, message: String, children: Element) -> Element {
    if allowed {
        children
    } else {
        rsx! { Banner { tone: Tone::Bad, message } }
    }
}

fn button_class(base: &str, small: bool, danger: bool, primary: bool) -> String {
    let mut class = base.to_string();
    if small {
        class.push_str(" small");
    }
    if danger {
        class.push_str(" danger");
    } else if primary {
        class.push_str(" primary");
    }
    class
}

/// A button that asks "are you sure?" in place before it acts.
#[component]
pub fn ConfirmButton(
    label: String,
    confirm_label: String,
    prompt: Option<String>,
    #[props(default = "Cancel".to_string())] cancel_label: String,
    #[props(default)] danger: bool,
    #[props(default)] small: bool,
    #[props(default)] busy: bool,
    on_confirm: EventHandler<()>,
) -> Element {
    let mut open = use_signal(|| false);
    if open() {
        rsx! {
            span { class: "actions",
                if let Some(prompt) = prompt {
                    span { class: "muted", "{prompt}" }
                }
                button { class: button_class("btn", true, danger, true), disabled: busy,
                    onclick: move |_| { open.set(false); on_confirm.call(()); },
                    "{confirm_label}"
                }
                button { class: "btn small", onclick: move |_| open.set(false), "{cancel_label}" }
            }
        }
    } else {
        rsx! {
            button { class: button_class("btn", small, danger, false), onclick: move |_| open.set(true), "{label}" }
        }
    }
}

/// A button that opens a one-line input (a reason, a new password) and hands
/// the text to `on_submit`.
#[component]
pub fn InputButton(
    label: String,
    confirm_label: String,
    placeholder: Option<String>,
    #[props(default = "text".to_string())] input_type: String,
    #[props(default)] danger: bool,
    #[props(default)] small: bool,
    #[props(default)] busy: bool,
    on_submit: EventHandler<String>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut text = use_signal(String::new);
    if open() {
        rsx! {
            span { class: "actions",
                input { class: "inline-input", r#type: "{input_type}", value: "{text}", placeholder,
                    oninput: move |e| text.set(e.value()) }
                button { class: button_class("btn", small, danger, true), disabled: busy,
                    onclick: move |_| {
                        let value = text();
                        open.set(false);
                        text.set(String::new());
                        on_submit.call(value);
                    },
                    "{confirm_label}"
                }
                button { class: button_class("btn", small, false, false), onclick: move |_| open.set(false), "Cancel" }
            }
        }
    } else {
        rsx! {
            button { class: button_class("btn", small, danger, false), onclick: move |_| open.set(true), "{label}" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_match_the_stylesheet() {
        let css = crate::CSS;
        for tone in [Tone::Ok, Tone::Info, Tone::Warn, Tone::Bad] {
            let class = tone.class();
            assert!(
                css.contains(&format!(".badge.{class}")),
                "no .badge.{class}"
            );
            assert!(
                css.contains(&format!(".banner.{class}")),
                "no .banner.{class}"
            );
        }
    }

    #[test]
    fn button_classes() {
        assert_eq!(button_class("btn", true, true, true), "btn small danger");
        assert_eq!(button_class("btn", false, false, true), "btn primary");
        assert_eq!(button_class("btn", false, false, false), "btn");
    }
}
