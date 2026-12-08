# 0028 Assemblies and systems made from elements; copies and repeats

Status: Accepted 2026-12-08 (step 6; aj: "let's do the next step" after
step 5, parts and elements from scratch; same message: SpaceMouse rotation
"really slow").
Context: ADR 0027 let you draw parts and gather them into elements. The
vocabulary is systems > assemblies > elements > parts, and a group should
be built and placed the same way one level up. Positions are never stored;
relationships place things.

Decision:
- **One tree of groups** (`suite_draft::design::Group`): every group has a
  `level` (element, assembly, system), a name, a kind and the group it is
  in (`parent`). A part is in one group of any level (`Part::group`); a
  group only goes into a bigger one (element < assembly < system).
  `Design::group(members, level, name, kind)` gathers checked parts and
  groups; if they were all in one bigger group the new one goes in there.
  `ungroup` moves what was inside up a level. Ids: E1, A1, S1.
- **A group moves by its base part**: the one part in it related to
  something outside it (or that starts the design). Placing the group
  re-relates that part; every other part is related inside the group, so
  it follows. A group with two or more parts related outside it is flagged
  and cannot be placed until all but one are related inside it. A group
  never stores where it is either.
- **Window**: Tab climbs from the picked part to its element, assembly and
  system, then back to the part; the picked group's parts all light up. The
  Place tool moves whatever is picked (click a part, Tab, click the face it
  goes on). C copies what is picked (`Made::Copy`).
- **Copy** = new records with new ids, the same relationships inside, and
  the base part related to the same part as the original, shifted along
  that face by the original's own width, so the copy lands beside it.
- **Repeat** = one record drawn many times (`Repeat { count, spacing,
  along }`, on a part or a group): joists at 16" o.c., bolts at 3". A
  group's repeat steps along its base part's own axis; repeats multiply
  down the tree (a repeated joist in a repeated floor is a grid). Repeats
  are extra pieces in the part's own scene node, so they cost no records
  and no picking changes. At most 2000 copies per part are drawn (flagged).
- **Storage**: groups stay in space 40 (`design_element`), one node each,
  record = name, kind, level, repeat. Which group a part or group is in is
  a `draft.member_of` edge with roles `member` and `group` (designs saved
  under ADR 0027 used `part` and `element`; both are read). The server
  refuses a group inside a group that is not bigger.
- **SpaceMouse turning**: rotation 4.5 rad/s at full twist (was 1.8), a
  softer curve for turning (power 1.4) than for moving (2.0), real frame
  time instead of a fixed 1/60 s, and its own "turn" slider next to
  "speed".

Consequences:
- A floor can be drawn as one joist element, repeated, plus a rim, gathered
  into a floor assembly, gathered into a floor system, then copied for the
  next storey: the same three tools at every level.
- A repeat is not separate parts yet: you cannot move or cut one copy.
  Splitting one copy (or all) into records is a later step (ADR 0027's
  "patterns one record, split one or all").
- Not done: sloped faces, rotating a group by other than quarter turns,
  relating a group to a group (it always goes through the base part),
  AISC shapes as bodies.
