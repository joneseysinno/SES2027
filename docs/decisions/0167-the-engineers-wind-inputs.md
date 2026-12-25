# 0167 The engineer's wind inputs, and doors and windows

Status: Proposed 2026-12-24
Context: aj opened the wind sheets in a new project: "the MWFRS is lacking
engineer input options. C&C has nothing." With no building drawn both
sheets were empty and pointed to another page. MWFRS had three inputs, and
C&C answered only for studs, trusses and sheathing.

## Decision

* **The building can be typed on the wind sheets**, as a table of its
  blocks. It is the same building every sheet and Drafting read (ADR 0013).
  One with details only Drafting holds is shown read only.
* **The two sheets share their inputs.** Site wind is the Site criteria
  record itself. Exposure by direction, a hill, enclosure, typed values and
  each part's own values are one `wind_building` record.
* **Exposure by direction** acts per direction in the directional
  procedure; the envelope procedure and C&C take the worst (26.7.4).
* **A hill by its sizes** replaces the site's Kzt for these sheets.
* **Any factor may be typed over, with a reason.** The reason prints beside
  the value. A value with none is used, and the sheet asks for one.
* **Parapets** add 2.5 qp Kd on their own height. **Torsion** is worked when
  the building does not meet the exemption, or when asked for.
* **Where the library has no figure the engineer types the coefficient**
  (roof Cp across a ridge at 10° or more, GCp of a single slope over 7°). A
  number recalled from memory is not put in the library (ADR 0074).
* **Components**: doors, windows, mullions, each with its area, inward and
  outward pressure at strength and ASD level, and force. Keys are
  `wind_cc/component/{id}/{ae,in,out,in_asd,out_asd,force}`. The id stays
  when the component is renamed, so links hold.
* **The 10% wall reduction** is a choice, off by default as before.

Everything is blank by default. A blank project stores none of it.

## Entry, changed 2026-12-25

aj found the sheets clunky to type in. Both now open with one list of every
wind value. A factor the code gives shows grey in its own box and is typed
straight over; the reason box opens under it. A house with one roof height is
a list of boxes, with mean roof height among them, and joins the project only
once length, width and eave height are typed: no size is assumed. A part added
after it starts at sizes shown in its row, to be typed over. Several
roof heights are the table as before. Rare inputs start folded. On every
sheet Tab now goes from box to box, and F1 opens a box's info.

## Consequences

* No recorded pressure or force of an existing case moves; a building with
  parapets gets more shear than before, so both methods go up a version.
* New clauses keep their `?` until read against the printed code: 26.13.1,
  27.3.4, 28.3.2, Fig. 27.3-8, and the 0.25 of the envelope torsional cases.
* Still not covered: overhang curves at 7° or less, roofs over 45°, roof
  figures for h over 60 ft, special wind regions and tornado loads.
