# Relationship words: what SES says today vs what the industry says

Status: **Meanings accepted (aj, 2026-12-10).** The table is
`ses_system::vocab` (one id, the screen word, the synonyms). The three
older models map onto it. Renaming the labels on screen (step 2 below)
is still waiting.
Goal (aj): someone coming from SolidWorks, Onshape, Solid Edge, Creo,
Inventor or Revit should not have to learn a new vocabulary.

## 1. The finding in one paragraph

SES has **three relationship vocabularies** (criteria parts, the building
tree, the drafting window), and most of their words are plain English we
made up: *sits on, along, held, beside, repeats, centred*. The industry
has two vocabularies, and SES needs both:

1. **Geometry words** from mechanical CAD (MCAD): how one piece is placed
   against another. These are close to universal: *coincident, flush,
   offset/distance, parallel, perpendicular, angle, tangent, concentric,
   centered/width, lock/fix, pattern, group, up to*.
2. **Building words** from IFC and Revit: how building things relate in
   the structure. *Bears on / supported by, attached, hosted, voids /
   fills, joins (at start, at end, along), part of, contained in (level),
   type*.

SES mixes the two and uses neither set's words. Fix: **use the industry
word for each relationship, keep one meaning per word, and accept every
program's synonym when you type or search.**

## 2. What each program calls them

| Meaning | SolidWorks | Onshape | Solid Edge | Creo | Inventor | Revit / IFC |
| --- | --- | --- | --- | --- | --- | --- |
| Umbrella word | Mate | Mate | **Relationship** | Constraint | Constraint (+ Joint) | Constraint / **IfcRel…** |
| Faces touch, facing each other | Coincident (anti-aligned) | Fastened / Planar | **Mate** | Coincident ("Mate") | **Mate** | Attach top/base |
| Faces in one plane, same way | Coincident (aligned) | Planar | **Planar Align** | Coincident ("Align") | **Flush** | Align + lock |
| A gap between faces | Distance | Offset | Mate / Align with offset | Distance | Mate/Flush with offset | Offset |
| Centered between two faces | **Width** / Symmetric | **Width** | Center-Plane | **Centered** | Symmetry | Centered (EQ dims) |
| Axes line up | Concentric | Cylindrical / Revolute | Axial Align | Coincident (axis) | Mate (axis) / Insert | |
| Parallel, perpendicular, angle | Parallel, Perpendicular, Angle | Parallel | Parallel, Angle | Parallel, Normal, Angle Offset | Angle | |
| Can't move | **Lock** | Fix / Fastened | Ground | Fix / Default | Ground | **Lock** (pin) |
| Several parts move as one | (sub-assembly) | **Group** | Rigid Set | | | Group |
| Copies at a spacing | **Pattern** | **Pattern** | **Pattern** | **Pattern** | **Pattern** | **Array**; beam system spacing |
| Drop one copy | Instances to skip | Skip instance | | | Suppress | Ungroup / make unique |
| Runs to a face (length set by it) | Up to surface (extrude end condition) | Up to face | Up to | Up to | To | Attach top/base |
| An opening in a host | | | | | | Hosted; IFC **IfcRelVoidsElement** + **IfcRelFillsElement** |
| One thing carries another | | | | | | IFC **IfcRelConnectsStructuralMember**; "bears on", "supported by" (drawing notes) |
| Walls joining | | | | | | Wall join; IFC **IfcRelConnectsPathElements** (AtStart, AtEnd, AtPath) |
| Is a piece of a bigger thing | (component of assembly) | | | | | IFC **IfcRelAggregates** ("part of") |
| Is on a level / storey | | | | | | IFC **IfcRelContainedInSpatialStructure** |
| Built from a library item | (design table / configuration) | (configuration) | (family of parts) | (family table) | (iPart) | Revit **Type**; IFC **IfcRelDefinesByType** |
| Which face is the reference line | | | | | | Revit **Location line** (walls), **Justification** (beams) |

Warning about two traps:
* **"Mate" means different things.** In SolidWorks and Onshape *mate* is
  the umbrella. In Inventor, Solid Edge and Creo it is one relationship:
  faces touching, facing each other. Inventor's **Mate** and **Flush** are
  opposites (facing vs same direction). SolidWorks says both with one word,
  Coincident, and a flip button.
* **US spelling.** Every US program writes *centered* and *centerline*.
  SES writes *centred* and *centre line*.

## 3. What SES says today, and the proposed word

| SES now (where) | What it does | Proposed word (UI) | Accepted synonyms when typing / searching |
| --- | --- | --- | --- |
| Relationship (umbrella) | | **Relationship** (keep) | mate, constraint, relation |
| `sits on` (tree, drafting window place) | bottom on a face, takes load | split in two: **Mate** for the geometry (faces touch, facing), **Bears on** for the load path | coincident, sits on, rests on |
| `flush` (tree, window) | face in the other's face | **Flush** (keep: Inventor word, and a framing word: flush beam vs drop beam) | coincident aligned, planar align, align |
| `offset_from` (tree), offset (window) | at a distance | **Offset** | distance, gap |
| `up to` (window) | length runs to a face | **Up to** (keep) | to, extend to |
| `between` (tree) | runs up to two faces | **Between** (keep, shown as "up to both") | span between |
| `centred` (window) | middles line up | **Centered** | width, symmetric, center-plane, symmetry |
| `along` + `flush: Face` (tree) | runs along a face, one side flush | **Location line** (walls) / **Justification** (beams, joists) | along, justify, reference line |
| `repeats` (tree), `Repeat` (window) | one record, many copies | **Pattern** (with "@ 16 in o.c.") | repeat, array, spacing |
| split a repeat (window) | one copy becomes its own record | **Skip instance** / **Make unique** | split |
| `locked` (window) | relationship AI can't change | **Lock** | fix, ground, pin |
| group (window) | gathered parts | **Group** (keep) | rigid set |
| `in` (tree: opening in assembly) | opening in a host | **Hosted in** | in, opening in |
| `on` (criteria parts) | upper sits on lower, gravity | **Bears on** (reverse: **Supports**) | on, sits on, rests on |
| `attached` (criteria: porch roof on wall) | roof hung off a wall | **Attached to** (keep: Revit word) | ledgered to, attach |
| `held` / `holds` (criteria) | beam holds a roof edge | **Supported by** / **Supports** | held by, carried by |
| (new, step 8) | a wall line resists a diaphragm's lateral load at grid A | **Braces** (face on the braced thing = the grid label) | braced by, lateral support, resists |
| `beside` (criteria) | foundation against another's side | **Abuts** (IFC path join "at path") | beside, adjacent, joins |
| `adjoins` (derived roof step) | | **Adjacent** | adjoins |
| `member_of` (window groups) | in a bigger group | **Part of** (IFC aggregates) | member of, in |
| template applied (plan, ADR 0037) | system built from a library item | **Type** in the UI ("wall type W2", Revit and drafting sheets say it); "template" stays the library word | template, family, style |
| Face `Axis`, "centre line" | | **Centerline** | axis, CL |
| Face `Inside` / `Outside` | | **Interior face** / **Exterior face** (Revit) | inside, outside |

Words to keep away from: "anchor" (aj, 2026-12-01: it means holding
down, and in structural work it is a real thing, an anchor bolt).

## 4. Out of the box: one word per meaning, every program's word accepted

The words differ by program, and the same word means opposite things
(Inventor Mate vs Flush). So instead of choosing one program to copy:

1. **One meaning, one stored id** (accepted, aj 2026-12-10). The graph stores the relationship's
   meaning (`rel.flush`), never a label. Labels are data.
2. **Every relationship carries its synonyms** (accepted, aj 2026-12-10) from the table above. The
   command box and search accept any of them: type "coincident" or
   "concentric" or "mate" and SES offers the matching relationship, and
   says which one it picked ("Coincident, facing = Mate in SES").
(A per-person "I come from" tooltip profile was proposed and dropped:
too much upkeep, aj 2026-12-10. Synonyms in the command box cover it.)
3. **Exchange formats are separate systems on top** (aj, 2026-12-10).
   IFC, STEP and later others (DXF, glTF ...) are each their own exporter
   (and importer) built over the core, owning their own mapping table
   (e.g. IFC: Hosted in → `IfcRelVoidsElement` + `IfcRelFillsElement`,
   Bears on → `IfcRelConnectsStructuralMember`, Part of →
   `IfcRelAggregates`, Type → `IfcRelDefinesByType`, Abuts →
   `IfcRelConnectsPathElements`). The core vocabulary carries no format's
   names; the IFC column in §2 is research for that future exporter.

## 5. How it fits the system core plan

The [system core plan](system-core.md) stores each relationship as an
edge whose kind is its meaning id (`rel.flush`, `rel.bears_on`), never a
label. Storage names such as `check.of`, `thing.plays` and `type.applied`
are never shown; the UI shows "Checked by", "Plays", "Type". The thing
that plays a role is `thing.plays`, not *fills*, so it cannot be confused
with IFC *fills* (a window fills an opening). The vocabulary table is
data in the core, not in a domain library: relationships are the same for
a building and a turbine.

## 6. Steps (for Cursor, after aj picks)

1. `ses_system::vocab`: one table of relationship meanings: id, SES
   word, synonyms. **Done with system-core step 1.** Tests: every
   relationship in criteria parts, the tree and the drafting window maps
   to exactly one entry (exhaustive match, like `Thing`).
2. Rename UI labels only (no stored data changes: stored ids stay), US
   spelling everywhere (centered, centerline).
3. Split `sits on` into Mate (geometry) and Bears on (load path) where the
   code already treats them differently (`carries_only` on posts shows the
   need).
4. Command box and search accept synonyms.
