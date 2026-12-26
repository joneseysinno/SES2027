# 0233 A sheet people build is a program kept as data, and runs as a calculator

Status: Accepted 2026-12-26 (aj: build phase 1 of the visual programming plan)

Context: every calculator is Rust, so an engineer cannot make one. aj wants a
visual programming language for SES: node wiring as in Blender, blocks as in
Blockly. Both, and the printed sheet, need one thing to show. The page graph
(ADR 0100, 0105) already runs formulas without Rust, but on plain numbers, so
each formula writes its own conversions, and nobody but its author can see one
is missing.

Decision:

* **One record.** A program is inputs and steps, each step one formula making
  one value (`crates/ses-program`). Nodes and blocks will be views of it. Wires
  are the names in the formulas, so they cannot disagree with them.
* **Units go through a formula by default.** An equation that is only right in
  certain units says them for each value it reads and for its result. The unit
  is never assumed from how a value is shown now, since that can change.
* **A leftover conversion is pointed out, not refused.** Units cannot tell
  `M*12/S` from a stress, and `12*E*I/L^3` is right.
* **It runs as a `Method`.** The registry also asks a `MethodSource`, so
  saving, staleness, upgrades, history and print are the ones every sheet has.
  The lists of built-in methods do not change.
* **A kept version never changes** and is a major version, so a project's
  numbers move only when an engineer accepts the upgrade. An input that changed
  its unit is converted on the way.
* **Its sheets cannot be issued yet.** Nobody has checked the program. This is
  the safe side of a question aj has still to answer, and one line to change.

Consequences: the concrete beam's 52 formulas, as data, give its five recorded
cases within 0.1%. Later phases add tables, repeats and calculators inside
programs, and need new kinds of step. `Method::id`, `name` and `description`
now borrow from the method; no calculator had to change.
