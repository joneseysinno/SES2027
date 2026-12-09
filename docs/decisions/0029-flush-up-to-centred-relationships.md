# 0029 Flush, up to and centred: relationships after a part's place

Status: Accepted 2026-12-09 (step 7; aj picked "More relationships" for the
next step of the drafting window).
Context: Until now a part's only relationship was its place: it sits on a
face of another part, at an offset along it (ADR 0027). Framing needs more:
a joist runs between two beams and follows them when a beam moves; a post
is centred on a footing; a stiffener is flush with a flange edge. Positions
are never stored.

Decision:
- A part keeps its one place (which face it sits on, which way round) and
  may add relationships after it (`Part::rels`, `Relate { kind, own, to,
  face, offset, locked, source }`), applied in order:
  - **flush**: its face lies in the other part's face, plus the offset. It
    slides; its size stays.
  - **up to**: its face runs up to the other part's face, plus the offset.
    It changes size; its opposite face stays. Flush at one end and up to at
    the other is "between".
  - **centred**: its middle across that face and the opposite one lines up
    with the other part's middle, plus the offset.
  The offset is along the other face's outward direction ("off the face":
  1/2" leaves a 1/2" gap).
- Faces must be parallel. Flush or centred along the direction it sits on
  would lift it off its face and is refused (use the place's gap); up to on
  the face it sits on is refused (relate its far face). The part the design
  starts from takes no relationships. A rod or profile only changes its
  length. All in exact integers; a part is worked out after everything it
  relates to, and circles are refused (`depends_on` follows places and
  relationships).
- **Relate tool** (key A): click a face of the part (Tab climbs to its group:
  a group relates through its base part), optionally type an offset and
  Enter, then click a face of another part. M cycles flush, up to, centred.
  One relationship per own face: a new one replaces the old. The tool's
  proposal (`Made::Relate`) is tried first; what the solver would flag is
  refused instead of stored.
- **Split a repeat**: `Design::split(key, k)` makes copy k its own record (a
  part, or a group with everything in it) where it was drawn, and the
  repeat skips it (`Repeat::skip`). Copies are now shifted by any vector:
  the base part's place takes the shift along its face's directions and gap.
- **Storage**: one `draft.relates` edge per relationship (roles `part`,
  `to`; attrs `kind`, `own`, `face`, `offset`, `order`, `locked`,
  `source`). The part record never holds them.

Consequences:
- Joists between two beams are one joist record with a repeat and two
  relationships; moving a beam re-spans them.
- Not done: relationships between groups directly (they go through the base
  part), angled faces, "up to" for a rod's diameter, a relationship to the
  nearest of a repeat's copies, and editing a single relationship from the
  window (the panel does it).
