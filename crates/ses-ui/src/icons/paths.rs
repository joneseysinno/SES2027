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
        // A plus sign.
        "plus" => "M12 5v14 M5 12h14",
        "check" => "M5 13l4 4L19 7",
        "close" => "M6 6l12 12 M18 6L6 18",
        "back" => "M19 12H5 M11 6l-6 6 6 6",
        // An arrow into a tray, and one out of it.
        "import" => "M12 3v11 M8 10l4 4 4-4 M4 15v5h16v-5",
        "export" => "M12 14V3 M8 7l4-4 4 4 M4 15v5h16v-5",
        "print" => "M7 8V3h10v5 M7 17H4V8h16v9h-3 M7 14h10v7H7z",
        "clock" => "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16z M12 8v4l3 2",
        "calendar" => "M4 6h16v14H4z M4 10h16 M8 3v5 M16 3v5",
        "person" => "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8z M5 20c0-4 3-6 7-6s7 2 7 6",
        "people" => "M9 5a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7z M3 20c0-4 2.500-6 6-6s6 2 6 6 M16 5.500a3.500 3.500 0 0 1 0 6.500 M18 14.500c2 .8 3 2.700 3 5.500",
        // A card with a face and lines: a contact.
        "contact" => "M3 5h18v14H3z M8.500 8.500a2 2 0 1 0 0 4 2 2 0 0 0 0-4z M5.500 16c.3-1.500 1.500-2 3-2s2.700.5 3 2 M14 10h4 M14 14h4",
        "tasks" => "M4 4h16v16H4z M8 12l3 3 5-6",
        // A pulse along a line.
        "activity" => "M3 12h4l3-7 4 14 3-7h4",
        // A page with a dashed frame: something to start from.
        "template" => "M4 4h4 M10 4h4 M16 4h4v4 M20 10v4 M20 16v4h-4 M14 20h-4 M8 20H4v-4 M4 14v-4 M4 8V4 M9 9h6v6H9z",
        // A page under a lens.
        "review" => "M17 9V4H5v16h6 M8 8h6 M8 12h3 M15.500 12a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7z M18 18l3 3",
        // A bill with a torn foot.
        "invoice" => "M6 3h12v18l-2-1.500-2 1.500-2-1.500-2 1.500-2-1.500L6 21z M9 8h6 M9 12h6",
        // A price tag.
        "rate" => "M4 4h8l8 8-8 8-8-8z M8 8h.1",
        "archive" => "M3 5h18v4H3z M5 9v11h14V9 M10 13h4",
        "graph" => "M6 4a2 2 0 1 0 0 4 2 2 0 0 0 0-4z M18 8a2 2 0 1 0 0 4 2 2 0 0 0 0-4z M8 16a2 2 0 1 0 0 4 2 2 0 0 0 0-4z M8 6.500l8 3 M16.500 11.500l-7 5 M6.500 8l1 8",
        // A page with a mark in the corner: what the open item is.
        "properties" => "M4 5h16v14H4z M8 9h.1 M11 9h6 M8 12h.1 M11 12h6 M8 15h.1 M11 15h6",
        "sun" => "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z M12 2v2 M12 20v2 M2 12h2 M20 12h2 M5 5l1.400 1.400 M17.600 17.600L19 19 M19 5l-1.400 1.400 M6.400 17.600L5 19",
        "moon" => "M20 14A8.500 8.500 0 0 1 10 4a8.500 8.500 0 1 0 10 10z",
        // A ruler sample and a swatch: the shared components.
        "parts" => "M4 4h7v7H4z M16.500 4l4 7h-8z M7.500 13a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7z M13 14h7v6h-7z",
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
        for n in [
            "link", "copy", "trash", "menu", "codes", "book", "plus", "check", "close", "back", "import", "export",
            "print", "clock", "calendar", "person", "people", "contact", "tasks", "activity", "template", "review",
            "invoice", "rate", "archive", "graph", "properties", "sun", "moon", "parts", "home", "file", "history",
        ] {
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
