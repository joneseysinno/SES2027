//! The main window's own title bar (ADR 0185): SES on the left, the open
//! project in the center, minimize, maximize and close on the right.
//!
//! The system's title bar cannot center a name, so the main window has no
//! frame and this draws one. The page under it is `--view-h` tall
//! (`ses.css`), which screens use in place of `100vh`.

use dioxus::desktop::tao::event::{Event, WindowEvent};
use dioxus::desktop::tao::window::ResizeDirection;
use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;

/// The project the person has open, as the bar shows it.
#[derive(Clone, PartialEq)]
pub struct Open {
    pub id: String,
    pub title: String,
}

/// What the pages under the bar tell it.
#[derive(Clone, Copy)]
pub struct Bar {
    pub open: Signal<Option<Open>>,
    /// Closing that sends unsaved edits first, while someone is signed in.
    pub close: Signal<Option<Callback<()>>>,
    /// Changing between light and dark, while someone is signed in.
    pub flip: Signal<Option<Callback<()>>>,
}

/// Called once by the app's root, above sign-in.
pub fn provide() -> Bar {
    let open = use_signal(|| None);
    let close = use_signal(|| None);
    let flip = use_signal(|| None);
    use_context_provider(|| Bar { open, close, flip })
}

#[component]
pub fn TitleBar() -> Element {
    let bar = use_context::<Bar>();
    let window = dioxus::desktop::use_window();
    let mut maximized = use_signal(|| window.is_maximized());
    let mut pressed = use_signal(|| false);

    // The person can also maximize by dragging to the top or with the keyboard.
    dioxus::desktop::use_wry_event_handler({
        let window = window.clone();
        move |event, _| {
            if let Event::WindowEvent { event: WindowEvent::Resized(_), window_id, .. } = event
                && *window_id == window.id()
                && window.is_maximized() != *maximized.peek()
            {
                maximized.set(window.is_maximized());
            }
        }
    });

    // The move starts when the mouse does, not on the press: the system takes
    // the mouse for a move, and the page would never hear of a double-click.
    let follow = {
        let window = window.clone();
        use_callback(move |e: MouseEvent| {
            if !*pressed.peek() {
                return;
            }
            pressed.set(false);
            if e.held_buttons().contains(MouseButton::Primary) {
                window.drag();
            }
        })
    };
    let edges = [
        ("nw", ResizeDirection::NorthWest),
        ("n", ResizeDirection::North),
        ("ne", ResizeDirection::NorthEast),
    ];
    let title = (bar.open)().map(|o| o.title);
    let (size_label, size_mark) = if maximized() {
        ("Restore", "M.5 2.5h7v7h-7z M2.5 2.5v-2h7v7h-2")
    } else {
        ("Maximize", "M.5.5h9v9h-9z")
    };

    rsx! {
        div { class: "title-bar",
            onmousedown: move |e| pressed.set(e.trigger_button() == Some(MouseButton::Primary)),
            onmouseup: move |_| pressed.set(false),
            onmousemove: follow,
            onmouseleave: follow,
            ondoubleclick: { let w = window.clone(); move |_| w.toggle_maximized() },
            div { class: "title-app", "SES" }
            div { class: "title-project",
                if let Some(title) = title {
                    span { title: "{title}", "{title}" }
                }
            }
            div { class: "title-buttons",
                onmousedown: move |e| e.stop_propagation(),
                ondoubleclick: move |e| e.stop_propagation(),
                if let Some(flip) = (bar.flip)() {
                    // `ses.css` shows the one of the two there is to go to.
                    button { class: "title-look", title: "Light or dark", aria_label: "Light or dark",
                        onclick: move |_| flip.call(()),
                        span { class: "to-light", ses_ui::Icon { name: "sun", size: 16 } }
                        span { class: "to-dark", ses_ui::Icon { name: "moon", size: 16 } }
                    }
                }
                button { title: "Minimize", aria_label: "Minimize",
                    onclick: { let w = window.clone(); move |_| w.set_minimized(true) },
                    Mark { d: "M0 5.5h10" }
                }
                button {
                    title: size_label, aria_label: size_label,
                    onclick: { let w = window.clone(); move |_| w.toggle_maximized() },
                    Mark { d: size_mark }
                }
                button { class: "title-close", title: "Close", aria_label: "Close",
                    onclick: {
                        let w = window.clone();
                        move |_| {
                            let saving = *bar.close.peek();
                            match saving {
                                Some(close) => close.call(()),
                                None => w.close(),
                            }
                        }
                    },
                    Mark { d: "M0 0l10 10 M10 0L0 10" }
                }
            }
            // The system still resizes by the other edges; the page covers this one.
            if !maximized() {
                for (name, direction) in edges {
                    div {
                        key: "{name}",
                        class: "title-edge {name}",
                        onmousedown: {
                            let w = window.clone();
                            move |e: MouseEvent| {
                                e.stop_propagation();
                                let _ = w.drag_resize_window(direction);
                            }
                        },
                    }
                }
            }
        }
    }
}

#[component]
fn Mark(d: &'static str) -> Element {
    rsx! {
        svg { width: "10", height: "10", view_box: "0 0 10 10", fill: "none", stroke: "currentColor",
            path { d }
        }
    }
}
