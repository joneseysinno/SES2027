# 0079 Alternates on a sheet, schedules by mark, and the wood beam's pictures

Status: Proposed 2026-12-15

Context: aj (2026-12-15): "on wood beam and hdr, the picture does not
adapt to user input on loads. it would be cool also if user could select
multiple to use for beam schedule from the sizing table--as sometimes we
like giving contractors different options."

Two problems were behind the picture. Point loads entered through the load
table keep their numbers in typed cases, but the elevation drew the four
legacy fields (always zero) in its key and drew every arrow and partial
load the same size, so nothing on the picture changed with the numbers.
And it drew from the check's result, so a load placed off the span blanked
the uniform loads too.

SES had no beam schedule, and a list of sections inside the sheet's input
would be a payload field, against the graph-first rule (relationships are
links, ADR 0036, 0047).

Decision:

1. **The elevation draws the loads as entered** (`ses_wood::beam::
   entered_loads`, the same reading the check uses): line loads as tall as
   their plf, point loads as long as their pounds with their total on the
   arrow, a key of every load by case, loads off the span listed and
   flagged. The same picture, factored and added for one combination, is
   that combination's **free body** (`describe::free_body`).

2. **The wood beam has all three result levels** (ADR 0078) and leaves
   `NOT_YET`. `wood_beam/work.rs` gives each step its picture: the section;
   the tributary strips and the loads; a new **reactions** step (each
   case's reactions, factored and added, summing to the whole load) with
   the free body of the combination that governs bending; the factors;
   the compression edge and its bracing (stability); the free body and
   V/M/Δ diagrams (bending); the shear of the shear check's combination
   with every load and with the loads within d left out (shear); the end
   on its jack studs with ℓb needed and provided (bearing); the deflected
   shape (deflection). Version 4.0.0: numbers are unchanged; the steps,
   and each combination's load factors `k`, are new in the result.

3. **A sheet may offer alternates.** `Method::choice_fields` names the
   inputs that together are the sheet's choice (wood beam: member kind,
   plies, size, glulam, width, product, ply width, depth, timber, species,
   grading, grade, MSR grade); `Method::chosen_label` names a choice as a
   schedule prints it. In the graph:
   * space 70 `calc_option`: one node per (method, choice values),
     content-addressed, so a section offered on ten sheets is one node;
   * space 69 `calc_offer`: one node per sheet, content-addressed by the
     sheet, `offer.of` to it and `offer.is` (attr `rank`) to each option;
     its record is only the options' labels in order, so its version is
     the offer's revision (the document `calc/alternates/{id}` saves
     against it through `ses_ui::Doc`).
   An alternate stores no result: it is evaluated again, with the sheet's
   inputs, links and member reads, every time it is read. A load change
   that breaks an alternate shows on the sheet and the schedule at once.
   The sheet's own choice and repeats are dropped; at most 6.

4. **Sizing table: Offer.** A tick box per passing row (a failing row can
   be unticked, not ticked). Use on an offered row swaps it with the
   sheet's section, so the set of options stays the same. The results page
   lists the offer under "Contractor options"; the summary's key results
   and the report print them ("or 5-1/2 x 12 24F-V4 glulam").

5. **Engineering › Schedules** (`GET /api/calc/projects/{id}/schedule`):
   one table per method that names a choice, one row per sheet: the
   members it covers by mark (`check.of`), its section, its alternates
   with their ratios (failing ones flagged), and a link to the sheet. The
   page is domain-free; "Wood beam / header schedule" is the method's
   name.

Consequences: the textbook gains a topic on contractor options and the
reactions step; deleting a sheet removes its offer but not shared options.
Not done: a printed schedule sheet, alternates for other methods (any
method can opt in by declaring choice fields), and an alternate's own
bearing width against the wall it sits in (use the sizing table's width
filter).
