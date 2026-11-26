//! A small set of inline SVG icons (24x24, stroke based, drawn in the current
//! text colour). No icon font or extra dependency.

use dioxus::prelude::*;

/// SVG path data for a named icon, or a plain dot for an unknown name.
pub fn icon_paths(name: &str) -> &'static str {
    match name {
        // Four tiles: the project's own page.
        "overview" => "M4 4h7v7H4z M13 4h7v7h-7z M4 13h7v7H4z M13 13h7v7h-7z",
        // A ruler-and-pencil style set square: engineering.
        "engineering" => "M3 20L20 3 M3 20h9 M3 20v-9 M9 17l-3-3 M13 13l-2-2 M17 9l-2-2",
        // A drafting compass.
        "drafting" => "M12 3v4 M12 7l-6 14 M12 7l6 14 M8 16h8",
        // A calculator.
        "accounting" => "M6 3h12v18H6z M9 7h6 M9 12h2 M13 12h2 M9 16h2 M13 16h2",
        // A banknote.
        "billing" => "M3 7h18v10H3z M12 9.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z M6 10v4 M18 10v4",
        "home" => "M4 11l8-7 8 7 M6 10v10h12V10",
        "folder" => "M3 6h7l2 2h9v11H3z",
        "file" => "M6 3h8l4 4v14H6z M14 3v4h4",
        _ => "M12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4z",
    }
}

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

#[cfg(test)]
mod tests {
    use super::icon_paths;

    #[test]
    fn every_department_has_its_own_icon() {
        let names = [
            "overview",
            "engineering",
            "drafting",
            "accounting",
            "billing",
        ];
        let fallback = icon_paths("nope");
        for n in names {
            assert_ne!(icon_paths(n), fallback, "{n} falls back to the dot");
        }
    }
}
