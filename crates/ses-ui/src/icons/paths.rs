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
        // A checklist: the project's plan.
        "plan" => "M9 6h11 M9 12h11 M9 18h11 M4 5l1 1 2-2 M4 11l1 1 2-2 M4 17l1 1 2-2",
        // A folder with a tag: the project's files.
        "files" => "M3 6h7l2 2h9v11H3z M8 14h5 M14 12l2 2-2 2",
        // Three lines: opens the project tree over the page.
        "menu" => "M4 6h16 M4 12h16 M4 18h16",
        // A section sign's page: the code library.
        "codes" => "M6 3h12v18H6z M14 8.5c0-2-4-2-4 0 0 1.700 4 1.700 4 3.500s-4 1.800-4 3.500 4 2 4 0",
        // An open book.
        "book" => "M12 6c-2-2-5-2-9-2v14c4 0 7 0 9 2 2-2 5-2 9-2V4c-4 0-7 0-9 2z M12 6v14",
        "home" => "M4 11l8-7 8 7 M6 10v10h12V10",
        "folder" => "M3 6h7l2 2h9v11H3z",
        "file" => "M6 3h8l4 4v14H6z M14 3v4h4",
        // A clock face: prior saves of the open sheet.
        "history" => "M12 4a8 8 0 1 0 8 8 M12 8v5l3 2 M16 3v4h4",
        // A clipboard with a short list: design criteria.
        "criteria" => "M8 3h8v3H8z M6 6h12v15H6z M9 10h6 M9 14h6 M9 18h4",
        // A beam with a downward arrow.
        "gravity" => "M3 7h18v3H3z M12 10v7 M8 14l4 4 4-4",
        // Opposing horizontal arrows.
        "lateral" => "M3 8h13 M12 5l4 3-4 3 M21 16H8 M12 13l-4 3 4 3",
        // A wall stem on a footing.
        "foundation" => "M9 3h6v11H9z M3 14h18v4H3z",
        // Two links of a chain.
        "link" => "M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1 M14 10a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1",
        // Two sheets, one behind the other.
        "copy" => "M9 9h11v11H9z M5 15H4V4h11v1",
        "trash" => "M4 7h16 M9 7V4h6v3 M6 7l1 13h10l1-13 M10 11v5 M14 11v5",
        _ => "M12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4z",
    }
}

#[cfg(test)]
mod tests {
    use super::icon_paths;

    #[test]
    fn every_department_has_its_own_icon() {
        let names = [
            "overview",
            "files",
            "plan",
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

    #[test]
    fn row_actions_have_their_own_icons() {
        for n in ["link", "copy", "trash", "menu", "codes", "book"] {
            assert_ne!(icon_paths(n), icon_paths("nope"), "{n} falls back to the dot");
        }
    }

    #[test]
    fn analysis_categories_have_their_own_icons() {
        let names = ["criteria", "gravity", "lateral", "foundation"];
        let fallback = icon_paths("nope");
        for n in names {
            assert_ne!(icon_paths(n), fallback, "{n} falls back to the dot");
        }
    }
}
