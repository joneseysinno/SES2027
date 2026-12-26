//! One ribbon button that opens a menu of pages.
//!
//! A category (Design criteria, Gravity, …) is a single pill: an icon, the
//! category name, and a chevron. The sheets sit in the menu, so the ribbon
//! stays the same width as sheets are added (ADR 0068).

use dioxus::document;
use dioxus::prelude::*;

use super::ribbon::OpenRibbonMenu;
use crate::Icon;

fn next_menu_id() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A category button. `active` when the open sheet belongs to this category.
/// The rows are [`RibbonMenuItem`]s.
#[component]
pub fn RibbonMenu(
    label: String,
    icon: String,
    #[props(default)] active: bool,
    children: Element,
) -> Element {
    let id = use_hook(next_menu_id);
    let local = use_signal(|| 0u32);
    // Menus in one ribbon share a signal, so opening this one closes the rest.
    // A menu rendered outside a ribbon uses its own signal.
    let mut which = try_use_context::<OpenRibbonMenu>()
        .map(|gate| gate.0)
        .unwrap_or(local);
    use_context_provider(|| OpenRibbonMenu(which));

    let open = which() == id;
    let dom_id = format!("ribbon-menu-{id}");
    // Hang the panel off the right edge of the button when the left edge
    // would run past the window.
    let align_end = use_signal(|| false);
    let dom_id_for_effect = dom_id.clone();
    use_effect(move || {
        if which() != id {
            return;
        }
        let dom_id = dom_id_for_effect.clone();
        let mut align_end = align_end;
        spawn(async move {
            let js = format!(
                r#"const b = document.getElementById({id});
                if (!b) {{ dioxus.send(false); }}
                else {{
                    const r = b.getBoundingClientRect();
                    dioxus.send(r.left + 280 > window.innerWidth - 12);
                }}"#,
                id = serde_json::to_string(&dom_id).unwrap_or_else(|_| "\"\"".into()),
            );
            let mut eval = document::eval(&js);
            if let Ok(end) = eval.recv::<bool>().await {
                align_end.set(end);
            }
        });
    });

    let toggle = move |_| {
        if which() == id {
            which.set(0);
        } else {
            which.set(id);
        }
    };
    let on_key = move |e: KeyboardEvent| {
        if e.key() == Key::Escape {
            which.set(0);
        }
    };
    let menu_class = if open {
        "ribbon-menu open"
    } else {
        "ribbon-menu"
    };
    let button_class = if active {
        "ribbon-link active"
    } else {
        "ribbon-link"
    };
    let panel_class = if align_end() {
        "ribbon-menu-panel end"
    } else {
        "ribbon-menu-panel"
    };

    rsx! {
        div { class: menu_class, onkeydown: on_key,
            button {
                id: "{dom_id}",
                r#type: "button",
                class: button_class,
                aria_haspopup: "menu",
                aria_expanded: "{open}",
                onclick: toggle,
                Icon { name: icon, size: 16 }
                span { class: "ribbon-name", "{label}" }
                span { class: "ribbon-chevron", aria_hidden: "true", "▾" }
            }
            if open {
                div {
                    class: "ribbon-menu-backdrop",
                    onclick: move |_| which.set(0),
                }
                div { class: panel_class, role: "menu",
                    span { class: "ribbon-menu-title", "{label}" }
                    {children}
                }
            }
        }
    }
}

/// One sheet in a [`RibbonMenu`]. Choosing it closes the menu, then runs
/// `onclick`.
#[component]
pub fn RibbonMenuItem(
    label: String,
    onclick: EventHandler<()>,
    #[props(default)] active: bool,
    #[props(default)] disabled: bool,
) -> Element {
    let gate = try_use_context::<OpenRibbonMenu>();
    let class = if active {
        "ribbon-menu-item active"
    } else {
        "ribbon-menu-item"
    };
    let on_key = move |e: KeyboardEvent| {
        if e.key() == Key::Escape {
            if let Some(mut gate) = gate {
                gate.0.set(0);
            }
        }
    };
    rsx! {
        button {
            r#type: "button",
            class: class,
            role: "menuitem",
            disabled,
            onkeydown: on_key,
            onclick: move |_| {
                if let Some(mut gate) = gate {
                    gate.0.set(0);
                }
                onclick.call(());
            },
            "{label}"
        }
    }
}
