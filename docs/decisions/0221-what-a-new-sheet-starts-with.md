# 0221 What a new sheet starts with

Status: Proposed 2026-12-26 (aj, on what else the office's preference should hold: "Everything that makes sense.")

## Decision

* **The office's record (ADR 0220) also holds** the code edition; deflection limits of floors and beams, rafters and exterior walls; stud, joist, and truss or rafter spacing; the usual roof, floor, deck and exterior wall dead loads; and the kind of hold-down (`ses_wood::SheetStarts`).
* **They are written once, on a sheet that begins blank** (`Method::starts_in_project`), and on the beam and stud sheets SES makes from the plan or the 3D model. From then on they are the sheet's. This differs from the wood, which a sheet follows: one species for a house is a decision about the house, while a limit or a spacing is a decision about a member, and changing it behind a finished sheet would change its answer.
* **The project has its own copy**, on Building criteria. It changes what later sheets start with, and moves none that exists.
* **The edition is set when the project starts.** "Take the office's values" on a project under way leaves its edition alone, because that moves every load it has.
* **Dead loads begin blank.** SES does not know what an office builds, so "Residential surfaces" goes on asking (0 psf, with the warning) until the office types them.
* **Never looser than the code.** The office's page refuses limits below the loosest row of IBC Table 1604.3 for the member. A project's page says so, and until it is corrected new sheets start with what SES ships with. The finish decides which row applies (plaster, brittle, flexible), so the engineer still picks it.
* A sheet that differs from its blank only in these fields is still marked as the example, until an engineer types over one of them.

## Left

* Connection and footing sheets start as before.
