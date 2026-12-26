# 0215 The office sets what projects start with

Status: Proposed 2026-12-26 (aj, on default wood grades: "DF No. 2", then "Can we build these grades and such in a preference that office sets", and on what else belongs there, "Everything that makes sense.")

## Decision

* **One record for the office** (`spaces::OFFICE_DEFAULTS`, `ses_criteria::OfficeDefaults`), on the server, shared by everyone signed in to it. An engineer edits it at `/analysis/office`; a save made over someone else's is refused, as for the rate schedule. It begins with materials: sawn species and grade (DF-L No.2), glulam (24F-V4), LVL, f′c and fy.
* **A new project keeps its own copy** (`office.start`, written with the project). `load_criteria` starts from the copy. A later change to the office's record therefore reaches projects made after it and no others. A project made before the office set anything starts with what SES ships.
* **Three levels, the nearest wins**: the office, the project (Building criteria, under Materials), the sheet. The project can take the office's present values with one button.
* **Member sheets follow the project's wood** (`wood_from`): beams, joists, rafters with their ridge beam, posts and studs. Changing it on Building criteria runs those sheets again. Picking a species, grade, combination or product on a sheet makes the wood the sheet's own. A sheet saved before this has no `wood_from` and reads as having its own, so no saved sheet changes.
* **The project's grade is one of Select Structural, No.1 and No.2**, which every size has. The same grade has other values in Table 4A (2x to 4x) and Table 4D (5x5 and larger), and each member reads its own table. Other grades are picked on the sheet.
* **Nothing that depends on the address is here**: snow, wind speed, seismic, soil bearing and frost stay on Site criteria.
* **A default is a starting value, never a limit.** Every check still runs against the code, and an office f′c under ACI 318 Table 19.2.1.1 is refused.

## Left

* Plates, and the stud or plate under a beam, keep the species picked on the sheet. LVL and LSL joists keep their joist product, and glulam and PSL posts theirs.
* The other values an office repeats: deflection limits, stud spacing, dead loads, hold-downs, code edition.
