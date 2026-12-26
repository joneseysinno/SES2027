use dioxus::prelude::*;

use crate::{Icon, use_route_path};

/// The outer frame for a suite: an optional ribbon and a stage.
///
/// `rail` gives it the layout of the 3D window: the ribbon becomes icons down
/// the left edge, and the sidebar slides over the page from the menu button.
/// The left edge and the dock along the bottom of a page are the suite's own;
/// the right edge is what the open item is and what it is connected to
/// (`ses_graph_ui::Beside`, ADR 0228).
#[component]
pub fn Suite(
    #[props(default)] ribbon: Option<Element>,
    #[props(default)] rail: bool,
    /// With `rail`: leave the sidebar beside the page. For a home page, where
    /// the tree is what a person came for.
    #[props(default)] docked: bool,
    children: Element,
) -> Element {
    // The page the menu was opened on, so going to another one closes it at
    // once, before that page is drawn.
    let mut opened_on = use_signal(|| None::<String>);
    let path = use_route_path();
    let menu = rail && !docked && opened_on.read().as_deref() == Some(path.as_str());
    let mut class = String::from("suite");
    for (on, name) in [(rail, " rail"), (menu, " menu"), (rail && docked, " docked")] {
        if on {
            class.push_str(name);
        }
    }
    rsx! {
        div { class: "{class}",
            if rail {
                div { class: "rail-side",
                    if !docked {
                        button {
                            r#type: "button",
                            class: "rail-menu",
                            "aria-label": "Menu",
                            "aria-expanded": "{menu}",
                            title: "This project's other screens",
                            onclick: move |_| opened_on.set((!menu).then(|| path.clone())),
                            Icon { name: "menu", size: 22 }
                        }
                    }
                    if let Some(ribbon) = ribbon {
                        {ribbon}
                    }
                }
                if menu {
                    button { r#type: "button", class: "rail-veil", "aria-label": "Close the menu", onclick: move |_| opened_on.set(None) }
                }
            } else if let Some(ribbon) = ribbon {
                {ribbon}
            }
            {children}
        }
    }
}
