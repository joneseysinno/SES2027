# 0135 Holdowns and straps are picked from the maker's table

Status: Accepted 2026-12-23 (aj: "a good place for details is from the manufacturers. let's start with simpson strong-tie holddown and floor to floor wall straps ... it would be neat to be able to select the holddown from a table in the detail?? make it easy and accurate per detail").

Context: a detail named its holdown in free text (`HDU5-SDS2.5 with SSTB anchor`). Nothing knew what it holds, whether it fits, or where it goes, and it was not drawn.

## Decision

* **One crate holds the makers' tables**, `ses_hardware`: HDUE and HDU holdowns, LSTHD/STHD and their rim joist (RJ) models, and floor-to-floor straps (MSTC, MST, CS, CMST, CMSTC). The numbers are CSV files with the document each came from, a second source where one was found, and what to look at when checking (`data/README.md`). An unknown product is refused, never guessed (as ADR 0091).
* **A product is rated where it is** (`Product::rate(&Site)`): by post, wood, concrete, place on the wall, loads and clear span. Nothing is interpolated. A place between two rows takes the row that asks more; a place past the table has no value and says why. What a detail does not say is taken as the choice that holds least.
* **A value's name says which table it is picked from**: `holdown`, `cast_strap`, `rim_strap`, `floor_strap` (`Table::param`). Any detail with one of these gets the picker, so a new maker's detail is a prototype and rows, not a screen. All straps across a floor are one table and one rule.
* **The picker is in the detail** (`HardwarePicker`). In the library a pick changes every place the detail joins in this project; on a picked detail in the model it is for that place only. Type the uplift and each row says how much is used, and the smallest that holds is marked, never one the maker has discontinued.
* **Where it sits is worked out, not stored** (`drawn::hardware::lay`): one at each end of the wall, on its end post, from the wall and what is under it. A strap goes on the side of the wall the floor does not run past. The clear span is measured (floor, sole plate, top plates). It is drawn at the table's size as the connection's own steel, so a click on it picks the detail.
* **What does not fit is said**: no wall or concrete below, concrete too shallow or too thin, faces out of line, a floor in the way on both sides, a floor too deep for the strap, a post too thin, less load than asked. A place that does not fit shows no load.
* New details: `connection/wall-on-footing-straps`, `connection/wall-on-floor-rim-straps`, `connection/wall-on-floor-straps`; new system `footing/stem-8`, an 8" stem wall to cast them in. A detail kept from before is given the missing values when one is set.

## Not yet

* **No engineer has checked the values against the printed pages.** The clear span table for MSTC and MST is from the 2019 catalog; no newer one could be read.
* The uplift is typed. It should come from the shear wall's own check.
* The anchor bolt's grade, embedment and the concrete around it are not checked, nor the end post itself, nor a strap's deflection. The bolt is drawn 8" into the concrete whatever it will need.
* Both ends of a wall get the same product; openings in the wall and holdowns at them are not looked at.
* The printed section (ADR 0090) does not show them yet.
