# 0082 The whole set is read: notes and plan labels say what things are built of

Status: Proposed 2026-12-15
Context: aj: "the whole pdf needs to be read because often in the notes it
gives what the wall and roof construction is." Step 3 of the PDF reader plan
aj approved on 2026-12-15. Step 4 (accepted assemblies become types on Build)
is part of this decision, below.

## What was wrong

The reader read plans, elevations, sections and a few framing notes
(ADR 0052). The general notes sheet (SN1 on the Anderson ADU set: 115
numbered notes) and the words drawn on the framing plans ("2x12 DF #2 @
16"OC", "18" FLOOR TRUSSES", "ICF WALL") were not used. Text comes out of a
PDF as pieces on baselines, so a column of notes read as interleaved lines.

## Decision

**Reading** (`ses_plan_read::notes`):

- `general_notes` rebuilds each sheet's note columns. Pieces on one
  baseline join into rows. Rows stack into a column when each is close
  under the last and starts near its left edge. A column's first row
  without a number is its heading. A row that starts with "4." starts
  item 4. Only numbered items are general notes; loose words on a detail
  are not.
- `read(heading, text, strict)` reads what a note is about (shear,
  exterior or interior wall; wall; header; floor; roof; deck; footing) and
  the values it gives, in the panel's keys:
  - `stud_depth_in`, `stud_spacing_in`;
  - `framing` (joists, trusses or rafters), `depth_in`, `spacing_in`;
  - `sheathing`, `header`, `material`.
- Spacings next to nails, bolts or straps ("16d @ 12" O.C.") are not
  framing spacings.
- A general note (`strict`) must name what it is about, and never gives a
  wall's material (that is said where the wall is drawn).
- `label` reads words on a plan the same way. A member and a spacing alone
  ("2x12 DF #2 @ 16"OC") is the framing there.
- "2x12 OR 11-7/8 TJI" takes the first one named.
- `ViewTakeoff.labels` keeps each label with where it sits (ft). A label is
  kept only when it gives a number or a material.

**Graph:**

- A note or label read as an assembly is a node in a new space,
  `SCAN_NOTE` (73). Its record holds the sheet, heading, number, text,
  scope, values, status, and for a label where it sits.
- `scan.note` links it to the set. A label also has `note.on` to its view.
  When views combine (ADR 0068), labels move with their view into the base
  view's frame.
- Which finds a note covers is **worked out each time it is read**, from
  the graph (`suite_draft::scan::notes::applies`). That way a find added,
  moved, combined or proposed later is covered the same way, and no stale
  edges are left behind.
  - A label covers the nearest find of its family within 4 ft. A framing
    label goes to the framing that plan's walls carry (the proposed bays),
    never to the plan's own floor.
  - A note about shear, exterior or interior walls covers those walls.
  - A note about walls, floors, roofs, headers, decks or footings covers
    them all.
- The narrower one wins, key by key: label > narrow note > general note.
  A value read on the find itself, or typed by a person, beats every note.
- Each value from a note is given with `<key>.from` ("SN1 wood framing
  note 5: ..."), so the panel says which note it came from.
- A note can be accepted or discarded on the review (`ScanReview.notes`;
  its status is on the note's record). A discarded note covers nothing.

**Use:**

- The review's right side lists "What the notes say". Each row has its
  values, how many finds it covers (click to select them), and ✓ / ✕.
- The properties panel marks a value from a note as **note**, with the
  note in its hover text. Values that are words (framing, sheathing,
  header) are listed under the numbers.
- Build puts note values under the find's own values and a person's, so
  the things carry them (with `.from`).

Anderson house plus ADU structural set: 115 general notes read; 12 notes and
labels give values.
- SN1 note 5 (2-2x8 headers where not indicated) covers the 8 proposed
  headers.
- SN1 note 9 (3/4" plywood floor sheathing) covers the floors and floor
  bays.
- The S-2, S-3 and roof framing labels each land on their bay.

**Accepted assemblies become types (step 4).** On Build, each accepted
note that covers a built thing becomes a system-core type
(`notes::assembly_type`, saved with `ses_system_store::types::save_type`).
- Its id comes from what it says ("assembly/exterior-wall/stud-depth-in-5.5-
  stud-spacing-in-16"), so the same assembly on another set or project is
  the same type.
- Its roles are fixed by scope: a wall assembly has "wall" and "stem wall",
  a floor "floor", "joists", "trusses" and "framing", and so on. Each
  role's `makes` holds the values.
- It starts unchecked, like every new type, until an engineer checks it. A
  type that already exists is left alone, so an engineer's check or edit
  stays.
- Each built thing it covers (the best accepted note for that thing) plays
  its role: `Thing::plays`, `thing.plays` to the role, and `type.applied`
  from the takeoff to the type at its version. Unaccepted notes still give
  values but make no type.

## Not done

- Wall type tags and schedules ("WALL TYPE, SEE WALL SCHEDULE SD1").
- Leaders: a label goes to the nearest find, not along its leader line.
- No OCR. Scanned sets have no text to read.
- No role names a checking method yet, so a type adds no check slots.
