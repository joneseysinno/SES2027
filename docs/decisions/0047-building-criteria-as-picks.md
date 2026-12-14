# 0047 Building criteria are project-wide picks; geometry belongs to Drafting

Status: Proposed 2026-12-14 (aj asked: "change the building geometry to a
building criteria page ... diaphragm type, wall type from the seismic
MFRS table, number of stories, etc. All geometry will be linked from the
drafting suite.")

## Context

The engineering side had a *Building geometry* page: the building as
connected parts or plan blocks, entered on a criteria screen. Meanwhile
the decisions a structural engineer makes once for a whole project were
scattered or missing: the seismic system was a free string on the seismic
sheet (5 rows of Table 12.2-1 in the library), diaphragm flexibility was a
per-calc choice in the wood diaphragm, stories were a per-block field,
and occupancy, construction type and framing were nowhere. Drafting
already draws and edits the building (ADR 0018-0020), so geometry had two
front doors.

The project's rules: the app knows no domain (ADR 0037), relationships are
links and not payload fields, nothing is stored as JSON (ADR 0036), code
numbers come from the code library (ADR 0007), and calculators link to
shared values instead of copying them (ADR 0005).

## Decision

1. **Building criteria replaces Building geometry** in the engineering
   tree and ribbon (`ses_criteria::BUILDING_CRITERIA_ID`,
   `building_criteria`). The parts editor moves under Drafting
   (`/projects/:id/drafting/parts`, "Building parts" in the Drafting
   tree). The old `building_geometry` id still opens it, so links keep
   working. Building criteria shows the geometry it reads (structural
   height, stories drawn, plan extent, the drawings) read-only, with
   buttons into Drafting.

2. **Criteria are data.** `crates/ses-criteria/criteria/building.criteria`
   lists each decision: a `pick` (options in the file, or `from-table` a
   code-library table), a `count`, or a `number`, with its group, help,
   default and cites. `ses_criteria::definitions` parses it and has no
   building words. The screen is generated from it. Shipped criteria:
   stories, occupancy group, construction type, roof diaphragm, floor
   diaphragms, seismic force-resisting system, roof framing, floor
   framing, foundation. Risk Category stays the site's value and is shown
   (and editable) here too: one value, two views.

3. **The whole of ASCE 7 Table 12.2-1 is in the code library** (7-16 and
   7-22): R, Ω0, Cd and the height limit for SDC B to F (`hB`..`hF`,
   quantity `seismic.height_limit`; `-` is NL, `0` is NP). 7-22 adds the
   CLT rows A.19/A.20. Rows recalled from memory where a cell is uncertain
   carry `?` and show on the verify screen. Labels for the rows live in
   the criteria file, so the table keeps one copy of the numbers.

4. **A pick is an edge, not a field.** Space 49 `criteria_library` holds
   one content-addressed node per criterion and per option, tied by
   `criterion.option`; an option `value.cites` the provision that defines
   it (12.3.1.1 for flexible). Space 50 `criteria_pick` holds one
   content-addressed node per (project, criterion): `pick.of` to the
   project, `pick.is` to the chosen option. Its record is only the option
   label and whether it was the library default, rewritten when the
   choice moves, so its version is the pick's version
   (`ses_codes::picks`). Every pick criterion has a pick node, chosen or
   default, so calculators always have something to link to. Counts and
   numbers ride on the criteria record (`building_numbers`) and are
   published as shared values (`building/stories`, concept
   `building.stories`), like every other criteria number.

5. **What the picks imply is computed, once.** The Building criteria
   sheet publishes R, Ω0, Cd (keys `seismic_building/r|omega0|cd`, the
   same nodes calcs already linked) and the height limit for the
   project's SDC, and checks the structural height against it. A system
   not permitted in the SDC, or a building over the limit, is a problem
   on the sheet. Table 12.2-1 footnote g is applied: where every
   diaphragm is flexible (roof, and floors when there is more than one
   story) and Ω0 is 2-1/2 or more, Ω0 is reduced by 1/2 (wood shear
   walls: 3 -> 2.5). The seismic building sheet reads the system, R, Ω0,
   Cd and stories from here and only shows them.

6. **Calculators follow picks.** `LinkField::pick(path, label, criterion,
   choices)` maps a criterion's options to a choice input; the calc store
   links to the pick node, writes the mapped choice, records the pick's
   version and goes stale when it moves. Wood diaphragm: `/distribution`
   follows `roof_diaphragm` (flexible, rigid; semi-rigid designs for the
   envelope), `/cd` links `seismic.cd`, `/omega0` offers `seismic.omega0`
   manually (the light-frame collector exception often makes it 1.0).

## Consequences

* A new project-wide decision is a paragraph in a data file: no code, no
  store change, no new screen. A crane-mat or turbine project can ship its
  own criteria file the same way.
* The pick nodes make the dependency visible to the graph reader: "which
  calcs depend on the roof diaphragm being flexible" is a walk from the
  option node through `pick.is` and `calc.link`.
* `DesignCriteria::VERSION` is 5: the default wood system now reports
  Ω0 = 2.5 (footnote g) where it said 3. Base shear is unchanged.
* Older projects: the seismic sheet's saved system becomes the
  seismic_system pick on the next save; until then the sheets read the old
  field. The criteria history panel shows today's picks for older
  revisions (as it already does for surfaces).
* Not done: per-direction systems (12.2.2), combinations of systems in
  the same direction (12.2.3), the 12.2.5.4 increased height limits, wind
  MWFRS choice, linking the shear wall or seismic sheets' own inputs to
  stories, and moving the parts editor into the Drafting crate itself (it
  is hosted on the Drafting route but still lives in analysis-ui).
