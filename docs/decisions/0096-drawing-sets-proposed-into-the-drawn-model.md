# 0096 A drawing set is proposed into the drawn model; checked there

Status: Proposed 2026-12-16 (Phase 3 of the plan "Build systems and
details in the graph"; follows ADR 0051-0082 for reading and 0086-0095
for the drawn model).
Context: a read drawing set was built into its own takeoff things
(ADR 0051 Build), separate from the drawn model where systems are made
from prototypes, joined by details, checked and printed. Two models of
one building, and the read one could not be edited like the drawn one.

## Decision

* **Propose** (`POST .../drawn/propose {revision, scan}`,
  `DraftService::propose_scan`, planned by `scan::propose::plan`):
  * each plan storey with something to draw becomes a level, matched to
    an existing level by elevation; elevations from the set's finish
    floors, else a storey's usual height (said in the notes);
  * each find nobody rejected becomes a thing made from the **nearest
    prototype**: one whose kind the find's kind is (kind library is-a),
    drawn the way the find is shaped (a line by a path, an area by an
    outline), closest in thickness; more than 2" off any of them is
    "something else" (a 10" concrete wall is not a 2x6 wall) and is named
    in the notes, never forced. Slanted lines are named too (runs are
    square). A path is laid so the drawn thing is centred on the line
    read;
  * drawn with the same `protos::draw` a person's drawing uses, so
    members, junctions, check slots, handles and sheets all follow;
  * each thing carries `proposed` (`unchecked` / `checked`) and
    `proposed.from` (set and key), and a `scan.drawn` edge from its find
    (attrs: kind, thickness read, nearest prototype);
  * proposing again keeps every thing already proposed (and a person's
    edits to it), takes out things whose finds were rejected since, and
    draws only what is new. The whole proposal is one undo step
    (ADR 0094).
* **Checked in the model** (`POST .../drawn/things/{thing}/check
  {revision, right}`): ✓ keeps it (status `checked`), ✗ takes it out with
  its connections; either way the find's status in the set's review says
  the same, so the review and the model never disagree.
* **Unchecked things are pale** in the window (`Tone::Finish`, label
  "(proposed)"); the model panel lists the sets with "Propose into the
  model", the notes, and ✓ / ✗ on each proposed thing.
* **The plan under the level**: the level keeps `underlay =
  scan|views|shift`; `GET .../drawn/underlay` answers the views' lines on
  the level's top (inches, model frame); the window draws them faint
  (`set_underlay`, `ses_view::underlay`). The plan's own line work, not
  a picture: exact, light, and the same lines the reader read.
* **It learns which prototype**: every checked find whose thing is still
  there is a lesson (`ses_learn`): its kind and thickness read, the
  nearest prototype as the guess, the prototype the thing is made from
  now as the answer, grouped by the set's office profile (ADR 0059).
  When the learner is sure (>= 0.6, after 3 lessons) of another fitting
  prototype, the proposal uses it and says so ("W3 is a
  wall/wood-2x4-16 as before").

## Consequences

* Only kinds with prototypes are proposed: today wood walls (2x6, 2x4)
  and the wood floor diaphragm. Openings, footings, stem walls, roofs,
  beams and posts are listed as not proposed until Phase 4 adds their
  prototypes; nothing in this decision changes then.
* The old Build (takeoff things) stays until Phase 7 retires the old
  models; both can exist side by side.
* A PDF picture under the level (for scans with no line work) is not
  done: a scanned set's lines are the reader's strokes, which the
  underlay shows.
