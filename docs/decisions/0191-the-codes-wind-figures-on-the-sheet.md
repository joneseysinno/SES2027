# 0191 The code's wind figures and tables on the sheet

Status: Proposed 2026-12-25 (aj: "we should use pictures and diagrams that match ASCE7 diagrams and tables. 27.3-1 figures and tables for directional(2016) and 28.3-1 for envelop. in the criteria, i don't mind do multiple pages of our calc package one page summary"; "ASCE7 chapter 26 mostly covers the site criteria for wind. Chap 27,28, 30 cover the building criteria for wind"; "there is some building at the end of 26, so be judicious").

## Decision

* **Each wind sheet draws the figure it reads.** Fig. 28.3-1 for a block on the envelope procedure: the building seen over its reference corner, surfaces 1 to 6 and 1E to 6E, load case A or B, the strip 2a. Fig. 27.3-1 for the directional procedure: plan and elevation. Fig. 30.3-1 and the roof zones for C&C. They are our own drawings, to the building's proportions, with the code's numbering (`ses_criteria::wind_figures`).
* **Under each figure is its table**, the code's rows first and this building's row after them, then the pressures. Numbers come from the code library and the sheet's own lines.
* **The summary may be longer than a page on a criteria sheet.** Page one stays as it was. `Work::sections` holds figures with their tables, which follow on pages of their own and stand with their pod on the screen. Member sheets leave it empty and stay on one page.
* **Inputs are grouped by chapter.** Site: 26.5 to 26.9 (speed, exposure, topography, elevation), one list shown on Site criteria and on both wind sheets. Building: the end of 26 (directionality by structure type, gust effect, enclosure, internal pressure), then Ch. 27 and 28, or 30.
* **Steep roofs in the directional procedure.** The rows of Fig. 27.3-1 for wind across a ridge at 10° or more are in the library. The pushing windward value joins the shear and the lifting one the uplift. A typed Cp still wins. Both wind methods go to version 10.

## Source of the steep-roof rows

Read from BNBC 2012 Fig. 2.4.6, a public reprint of the older ASCE 7 table, not from memory (ADR 0074). They agree with a worked ASCE 7-22 example at 26.6°, h/L 0.69 (−0.33, +0.15, −0.6). They keep the `?` until an engineer has laid them beside the printed 7-16 and 7-22 pages.

## Left

* A single slope at 10° or more: all windward or all leeward, still typed by the engineer.
* The area reduction of −1.3 is not taken (conservative).
