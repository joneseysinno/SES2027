# 0161 The corner timer

Status: Proposed 2026-12-23 (aj: "is it possible to put the timer as always visible in the corner and have it smart enough to guess the task i'm working on. give prompt of what task it thinks we are doing, so i can quick time without going into the planner").

Context: the sidebar's timer is out of sight behind AutoCAD or a PDF, and starting on anything but the next step meant opening a plan.

## Decision

* **A small window on top of other programs**, opened from "Corner timer" beside Sign out. It can be dragged anywhere. Whether it is shown, and where, is remembered on that computer (`corner.txt`), because it belongs to its screens. Off until someone turns it on.
* **It asks, with its reason:** "Working on this? ... You have WCS251 open." One press starts it; "Something else" lists every task that can start, likeliest first, with a box to find one. It never starts by itself, because the time can be billed.
* **The guess** (`suite_plan::next::guesses`): the task about the record that is open; then the newer of the project open in SES and the task last left; then today's work; then the card the sidebar offers. Tasks assigned to nobody on the open project are included, after the person's own.
* **While one project is timed and another is opened,** it asks "Moved on to this?".
* **Only SES is looked at.** Not other programs, their window titles, files or the keyboard.
* **No pay in this window.** It sits over screens that get shared.
* The app's windows follow each other's timer within a second, and only one of them rings.

## Consequences

* It closes with the main window. Minimize SES to keep it.
* A program in true full screen can still cover it.
* The guess knows nothing of work done outside SES until a project is opened in SES or a task is timed.

## Not yet

* Guessing from the drawing or file open in another program.
* A keyboard shortcut.
