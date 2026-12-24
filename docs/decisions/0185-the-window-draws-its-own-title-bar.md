# 0185 The window draws its own title bar

Status: Proposed 2026-12-24 (aj: "when a project is selected, its name should appear in the top bar in the center").

Context: the bar at the top of the window belonged to Windows. It shows one line of text at the left and cannot center a project's name.

## Decision

* The main window has no system frame. `ses-desktop/src/title_bar.rs` draws the bar: SES on the left, the open project's code and name in the center, minimize, maximize and close on the right.
* The project is there while its tree is in the sidebar, and gone on pages outside a project. Both read the same record.
* The close button closes the way the system's did: unsaved edits are sent first (`save_before_closing`).
* The bar holds no commands and no navigation. Those stay in the ribbon and the tree ([0097](0097-project-tree-navigates-ribbon-commands.md)).
* A screen that fills the window uses `var(--view-h, 100vh)`, never `100vh`: the bar takes 32 px of the page.
* The other windows (the node editor) keep the system's bar.

## Consequences

* Dragging, double-click to maximize, and resizing by every edge are ours to keep working.
* Windows 11 does not offer its snap layouts when the pointer rests on our maximize button. Dragging to a screen edge and Win + arrow keys are the system's own.
