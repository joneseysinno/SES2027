use dioxus::prelude::*;

/// The strip at the top of a narrow screen (ADR 0219): the side menu is
/// tucked away there, and this opens it. `ses.css` hides the strip on a wide
/// screen, where the menu stands beside the page, and on a screen that fills
/// the window and has a menu button of its own (the 3D window).
///
/// It goes first in `.app`, which has the class `menu-open` while `open`.
/// The menu closes when `path` changes: a tap in it went somewhere.
#[component]
pub fn MenuBar(open: Signal<bool>, path: String, title: String) -> Element {
    let mut at = use_signal(|| path.clone());
    if *at.peek() != path {
        at.set(path);
        if *open.peek() {
            open.set(false);
        }
    }
    let shown = open();
    rsx! {
        div { class: "menu-bar",
            button {
                r#type: "button",
                "aria-label": if shown { "Close the menu" } else { "Open the menu" },
                "aria-expanded": if shown { "true" } else { "false" },
                onclick: move |_| open.toggle(),
                svg { view_box: "0 0 24 24", width: "22", height: "22", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round",
                    path { d: if shown { "M6 6l12 12M18 6L6 18" } else { "M4 6h16M4 12h16M4 18h16" } }
                }
            }
            span { "{title}" }
        }
        if shown {
            button { class: "menu-veil", r#type: "button", "aria-label": "Close the menu", onclick: move |_| open.set(false) }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_strip_is_only_there_on_narrow_screens() {
        let css = include_str!("../../assets/ses.css");
        let (wide, narrow) = css.split_once("/* --- Narrow screens").expect("the narrow rules are the last part");
        assert!(!wide.contains(".menu-bar"));
        let (hidden, folded) = narrow.split_once("@media (max-width: 839px), (max-height: 560px) and (pointer: coarse) {").expect("the first width");
        assert!(hidden.contains(".menu-bar, .menu-veil, .history-close { display: none; }"));
        assert!(folded.contains(".menu-bar {"));
        assert!(folded.contains("@media (max-width: 599px)"));
    }
}
