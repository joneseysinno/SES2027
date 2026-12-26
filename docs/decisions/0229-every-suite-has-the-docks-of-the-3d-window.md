# 0229 Every suite has the docks of the 3D window, light or dark

Status: Proposed 2026-12-26 (aj: "lets go thru each suite and modify the look and feel to match that", "we should be able to switch between a light and dark mode", the command circle "come on all suites", "keep left dock and bottom for that specific suite while the right dock would be for properties, how that item is connected to the other suites")

Context: [0187](0187-one-window-for-drafting.md) made Drafting one window with docks at its edges and a wheel of commands at the pointer. [0216](0216-the-sheets-look-like-the-3d-window.md) gave the analysis sheets its colors and its left edge, and left the bottom, the wheel and every other suite for later. This is later.

## Decision

* **Each edge has one job, on every page.** Left: the suite's own screens, as icons (`Suite { rail: true }`), and the menu button that slides the navigation over. Bottom: what the page can do. Right: the open item, never the suite.
* **The bottom dock is `Page { commands }`.** It was the row of buttons in the header. Each button names an `icon`. A choice of what the page shows (a filter, "Show archived") and how it is saved go in `status`, which stays in the header.
* **The wheel and the search are `ses_ui::Deck`, once, in the shell.** Right click opens the wheel, Ctrl+K the search. They read the dock's buttons off the page and press the one that is chosen, so a command is written once and the wheel never offers what the dock does not. Places left on the wheel are filled with the suite's other screens. The 3D window, a marked-up sheet, a box being typed in and picked words keep the right click they had.
* **The right edge is `ses_graph_ui::Beside`, once, around every page of a project.** *Properties* is what the item is; *Connections* is what it is linked to, under the suite at the other end, each a click away. The item is what the page says is picked (`ses_ui::use_beside`: a task on the plan, a file in the list), else the one in the address, else the project. It asks `GET /api/graph/projects/{id}/around/{node}`, the question the 3D window's right click asks, and knows no suite.
* **Projects, files and invoices describe their nodes for it** (`GraphSource`), through `GraphHub::with_beside`: told by `around`, not drawn in the node editor, where a job's files would bury its building. Links to the project itself (`GraphSource::on_project`) are told there too. A person who may not see invoices is told of none.
* **Light and dark are two sets of the same names** at the top of `ses.css`. Dark is what a new person gets. The button in the title bar changes it; Account also has "Same as this computer". It is one of the person's prefs, so it follows them to another computer, and the 3D window hears it (`ses-look`). Print is always the light set, and a picture is always white paper (`.paper`).
* Gold is two names: `--hot` is a gold fill with `--on-hot` on it; `--accent` is gold as words and lines, darker on a light page so it can be read.

## Consequences

* A new page gets the wheel, the search and the right edge by being a `Page` in the shell. It owes its commands an icon each.
* `Suite { drawn }` is gone: there is no other look to choose.
* A page's last line scrolls clear of the dock (`.page:has(> .page-dock)`).
* A suite whose items should be told on the right implements `GraphSource`.

## Not done

* Pages outside a project (a contact, the invoice list, templates) have no right edge: `around` is asked of one project.
* Two-letter commands stay in the 3D window. Pages have the search.
* The node editor's own window stays dark: its picture has no light set yet.
