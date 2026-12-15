# 0080 Wood beam sizing first: opening and bearing per end, one load list, families tried as edges

Status: Proposed 2026-12-15 (aj approved the plan: "i like the rest of the recommendations. lets build it")

## Context

aj on the wood beam and header sheet (2026-12-15): the load picture looked
preloaded (it drew legacy floor, roof and wall fields while the check read
the strips), there were three load tables, the member had to be chosen
before anything could be checked, and the span asked for was centre to
centre of bearing while the drawings give the opening. aj wanted to enter
the opening, the supports and the loads, tick the lumber to size, and let
the program size the beam, with the rarely changed defaults collapsed in
their own pods. Plan: <https://claude.ai/artifact/F7D9ahnn2ianiEDEozFdPx>.

## Decision

`wood.beam` 5.0.0:

* **Opening and bearing per end.** The input is the clear opening and, per
  end (the right copies the left unless "Both ends the same" is off), what
  it bears on: jack studs (a count, or 0 = Auto), a post (its depth), a wood
  plate, concrete/masonry/steel (a length) or a hanger (a seat). ℓb = 1.5 in
  per stud. Beam length = opening + ℓb,A + ℓb,B (a hanger adds none). The
  design span is centre to centre of the bearing provided (opening + ℓb/2
  each end); NDS 3.2.1 (half the bearing *required*) is offered under More.
  Bearing is checked at each end. An Auto end gets the studs its reaction
  needs; the check runs again until the count settles (more studs, longer
  span, larger reaction: monotone, at most eight passes).
* **One load list** (`loads: Vec<TypedLoad>`): a row with x is a point load
  (lb); any other row is distributed (psf × load width, or plf) over the
  span or from–to. x, from and to are measured from the left reaction.
  The floor, roof and wall fields, the strips and the partial and point
  tables are gone. New sheets start with no loads. `Method::links` for the
  old psf fields is dropped: a building surface row follows the project.
* **The load picture** is drawn like a beam program's: one equal-height
  labelled band per distributed load over its extent (name, LW, entered
  amounts, plf it makes), self-weight at the bottom, point loads as arrows
  whose length grows with the load, a ruler of distance from the left
  reaction, the supports at true width (studs drawn 1.5 in each), and the
  opening, span and beam-length dimensions. Wind and seismic rows are drawn
  and marked "not in gravity combinations".
* **Sizing first.** The families to try are graph edges, not input:
  a per-sheet `calc_tries` node (space 71, content-addressed by the sheet)
  with `tries.of` to the sheet and `size.tries` (attr `rank`) to shared
  `size_family` nodes (space 72, content-addressed by method and value),
  through `GET/PUT /api/calc/nodes/{id}/tries` and the `calc/tries/{id}` doc.
  The store does not read a family's value; the method does
  (`ses_wood::beam::SizeTry`: built-up 2x of a stock up to n plies, a timber
  grade, a glulam combination, a maker's SCL product). A sheet never given
  any uses the defaults (DF-L No.2 2x, the first library LVL, 24F-V4).
* **Suggested before Use.** `kept: false` (new sheets): the page writes the
  lightest passing section of the first family that has one onto the sheet
  and follows it as loads change. Use sets `kept: true`; "Follow Suggested
  again" clears it. A kept section shows red if it stops passing.
* **Fit limits**: widest and deepest section (`max_width_in`,
  `max_depth_in`).
* **More, per pod.** `CalcForm` puts each group's advanced inputs in a
  "More" pod inside that group, collapsed (`Pod { closed: true }`), instead
  of one "More inputs" button at the bottom of the form.

Building types feed the drawn span to `/opening_ft`.

## Migration

`migrate::to_v5`: opening = span − bearing; studs = bearing / 1.5 when
whole, else a plate of the old length and species; "beam" support becomes
concrete/masonry/steel of the old length; legacy floor/roof/wall become rows
only when the sheet had no strips; partial and point loads become rows with
from–to or x; `kept = true`. All seven 4.0.0 goldens migrate to identical
numbers (items, combinations, bearing, deflection, reactions, factors).

## Consequences

* Saved sheets need the usual reviewed upgrade to 5.0.0.
* A member sheet built before this change feeds `/span_ft`; regrouping
  (Member sheets, Apply) writes the new feed.
* Not done: remembering a person's usual families (PERSON_PREFS), a width
  limit taken from the wall automatically when on studs, cantilevers and
  continuous spans.
