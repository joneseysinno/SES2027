# 0132 Results are slices of one graph

Status: Proposed 2026-12-23 (aj: "give the user options to make a view they want to show in the results ... since everything is graph based, it should just be a matter of presentation of different slices of the graphs"; "this is for every page in the analysis"; and, on the audit, "the calculator once with a random audit check until the calculator is marked as proven").

Replaces the three print levels of ADR 0078 and the print buttons of ADR 0046. The rules of ADR 0078 for what a method supplies (`Method::work`) stay.

Context: each print level was its own function, only calculators had them, nobody could see one before printing it, and an engineer could not make another. On seven of nine calculator sheets the summary had no key results and the detailed print had no pictures, because the sheet had to remember a call (`work_from`). The criteria sheets had no worked steps. One tick marked an audit point verified, and a second engineer's tick replaced the first one's.

## Decision

* **One result graph per sheet** (`ses_report::ResultGraph`): verdict, checks, key results, schedules, contractor options, inputs, tables, pictures, steps, textbook topics, sources and notes are nodes. Links say a step *shows* a picture, *cites* a source and *decides* a check, and a topic *explains* a step. It is built from the run each time and never stored.
* **A view is a slice** (`ses_report::Slice`): which kinds to show, how much of each, and which parts to leave out. It holds no results. `slice::page` draws any slice; the screen and the printer get the same page. A picture or a source follows the steps kept, and steps keep their numbers when others are left out.
* **Three views ship**: *One page* (the calc package: scaled to one sheet of paper, never under 0.6), *Detailed* (all the work) and *Audit* (with theory, sources and worked examples). The old *Report* is gone: Detailed has all it had.
* **Engineers make their own** from any open view (`+ New view`). A made view is one node (space 80), one document, shared by the office, with no project data, so it works on every sheet.
* **Every analysis page has them**, criteria sheets too. The criteria sheets' steps are read off the code frame as it evaluates (`Frame::traced`): the provision, its formula, the numbers put in and the answer. Nothing is typed twice.
* **The audit is on screen**: the textbook around the sheet's own steps, with a mark kept for each engineer. A point is checked when **two different engineers** agree (`ses_book::AUDITORS`). One "does not agree" makes it disputed, whoever agreed.
* **Random checks until proven** (`ses_book::audit`). One sheet in five (`ONE_IN`) is picked, from its own random id, so nobody chooses and asking twice answers the same. An engineer other than the author agrees, or does not with a note. The check is for the numbers as they were: change an input and it asks again. A criteria sheet is checked for its own values, so a change to snow does not reopen seismic.
* **Proven** can be marked by any engineer once two agree on every point, and taken back with a reason. It is for the calculator's major version and textbook text; a change to either ends it and the picking starts again. All records are kept (space 81).

## Chosen without aj

One in five; any engineer may mark proven; a change ends proven; made views are shared by the office. Each is one constant or one check to change.

## Left

* The criteria sheets' steps have no picture beside each one, so they stay on the `levels.rs` list. Building criteria, building parts and building loads list picked and drawn values with their sources and have no equations to work.
* `levels.rs` checks what a method supplies, not that a sheet hands it over. `SheetDoc` now takes the steps only from the method, so a sheet cannot leave them out unseen.
