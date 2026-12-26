use dioxus::prelude::*;

use crate::Icon;

/// A button with the shared styles. Prefer this over writing `class: "btn"`.
///
/// `icon` is shown in the dock along the bottom of a page and on the command
/// wheel; anywhere else a button is its words. Give one to every command of a
/// page.
#[component]
pub fn Button(
    #[props(default)] primary: bool,
    #[props(default)] danger: bool,
    #[props(default)] small: bool,
    #[props(default)] ghost: bool,
    #[props(default)] busy: bool,
    #[props(default)] disabled: bool,
    #[props(default)] icon: Option<String>,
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
            if let Some(icon) = icon {
                Icon { name: icon }
            }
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
