use dioxus::prelude::*;

use crate::{Icon, use_route_path};

/// The outer frame for a suite: an optional ribbon and a stage.
///
/// `drawn` gives it the colors of the 3D window, and `rail` its layout: the
/// ribbon becomes icons down the left edge and the sidebar slides over the
/// page from the menu button (`ses.css`, "the look of SES-Draw").
#[component]
pub fn Suite(
    #[props(default)] ribbon: Option<Element>,
    #[props(default)] drawn: bool,
    #[props(default)] rail: bool,
    /// With `rail`: leave the sidebar beside the page. For a home page, where
    /// the tree is what a person came for.
    #[props(default)] docked: bool,
    children: Element,
) -> Element {
    let mut menu = use_signal(|| false);
    // Going to another page closes the tree that led there.
    let path = use_route_path();
    use_effect(use_reactive!(|path| {
        let _ = path;
        menu.set(false);
    }));
    let mut class = String::from("suite");
    for (on, name) in [(drawn, " drawn"), (rail, " rail"), (rail && !docked && menu(), " menu"), (rail && docked, " docked")] {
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
                            onclick: move |_| menu.toggle(),
                            Icon { name: "menu", size: 22 }
                        }
                    }
                    if let Some(ribbon) = ribbon {
                        {ribbon}
                    }
                }
                if menu() && !docked {
                    button { r#type: "button", class: "rail-veil", "aria-label": "Close the menu", onclick: move |_| menu.set(false) }
                }
            } else if let Some(ribbon) = ribbon {
                {ribbon}
            }
            {children}
        }
    }
}
