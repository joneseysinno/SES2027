# Programs: sheets people build

A **program** is a calculation written as data instead of Rust. It is the one
record behind the visual programming language: the nodes in the 3D window, the
blocks inside a node and the printed sheet will each show it, and none keeps a
copy. Why: [ADR 0232](../decisions/0232-a-sheet-people-build-is-a-program-kept-as-data.md).
There is no screen yet; everything here is reached through `/api/programs`.

Code: `crates/ses-program` (`program.rs` the record, `check.rs` what is wrong
with it, `method.rs` it as a calculator, `server.rs` storage and routes).

## The record

`Program { name, about, groups, inputs, steps }`. An input is a number the
engineer types (unit, starting value, limits). A step is one formula making
one value. Inputs and steps share one set of names, and a formula reads a
value by its name, so the wires are never stored: they are the names in the
formulas. Steps are kept in any order and run once what they read is known.

A step with `role: check` is demand over capacity. The sheet passes when every
check is at most 1; a sheet with no check has no pass or fail.

## Units

| Formula | Says | Use it for |
| --- | --- | --- |
| `units` | Units go through it. `M/S` with M in lb-ft and S in in³ is shown in psi with no 12 written. Its result must measure what the step does; a plain number is refused. | Everything else |
| `stated` | Each value with a unit is converted to the unit named in `reads`, the equation runs on plain numbers, and the result is in `makes`. | Equations printed for certain units, such as `7.5*sqrt(fc)` in psi |

Every unit of `ses_formula::units::measure` works. That is more than a number
box reads (`units::unit`): a box in in² has always read plain numbers, and
saved expressions rely on it.

Units do not catch a conversion left in by habit: `M*12/S` is still a stress,
twelve times too high. `Program::problems` points at 12, 144, 1000, 1728 and
12000 in a `units` formula as something to look at. It does not stop the sheet,
because `12*E*I/L^3` is right.

## What is wrong with it

`Program::problems()` answers a list of `{ level, at, text }`. `wrong` stops a
version from being kept; `look` runs but is probably a mistake. Units are
checked without running (`Expr::dims`), so the side of an `if` today's numbers
never take is checked too. An unfinished program can always be saved.

## Running

`Program::page` makes a `ses_calc::page::Page`, and the page engine runs it.
Each compute node says how it treats units (`Compute::units`,
`FormulaUnits`); a shipped calculator's nodes are `Plain` and unchanged. The
printed step puts in the numbers with their units, or the converted numbers
with a note naming the units.

`ProgramMethod` is a program as a `Method`, id `program.<node>`, so its sheets
are saved, go stale, upgrade, print and keep history like any other. Version
`n` of the program is `n.0.0` of the method: a sheet never moves by itself, and
the upgrade converts a typed number when an input changed its unit. An old
sheet opens with the version that made it. Sheets of a program cannot be issued
until there is a way to check one (plan phase 5).

## Storage

| Space | Holds | Id |
| --- | --- | --- |
| 97 `program` | the program as it is now, how many versions were kept | allocated |
| 98 `program_version` | one kept version; never written again | content address of (program, number) |

Edges: `program.by`, `program.last` (program, person), `program.version_of`
(version, program; `number`), `program.kept_by` (version, person),
`program.cites` (version, provision; `step`). So "which built sheets cite this
equation" is a walk from the provision.

Any engineer may read a program and make sheets with a kept version. Its maker
or an administrator changes it. One with a kept version is never deleted.

## Routes

`GET, POST /api/programs`; `POST /try` (runs one without saving);
`GET, PUT (?version=N), DELETE /{id}`; `GET, POST (?version=N) /{id}/versions`.
