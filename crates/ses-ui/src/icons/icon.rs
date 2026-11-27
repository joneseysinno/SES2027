use dioxus::prelude::*;

use super::icon_paths;

/// `size` is in pixels and defaults to 20.
#[component]
pub fn Icon(name: String, size: Option<u32>) -> Element {
    let size = size.unwrap_or(20);
    rsx! {
        svg {
            class: "icon",
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.8",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            path { d: icon_paths(&name) }
        }
    }
}
