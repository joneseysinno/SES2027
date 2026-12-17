# 0110 Draft first, pick the system after

Status: Proposed 2026-12-17 (plan "Draft first, pick the system after";
follows ADR 0093, 0099, 0101).
Context: in the 3D window a beam could not be drawn where the designer
wanted it. Drawing needed a sized system picked in the right panel
first, the drafting tools were in the Design ribbon only, a beam lay flat
on the work plane, and nothing drew a column by itself. The office asked
for drafting commands in the top toolbar, for generic walls, beams,
columns and such that get a system linked afterwards in the right panel,
and for analysis to size them. Answers from the office: a generic element
is a see-through box coloured by type, with a default size you can
change; a snap makes a link without asking; several size and material
options per element are kept for the builder (2x, LVL, glulam, steel),
one drawn and the rest printed as alternates.

## Decision

* **Generic prototypes** (`kinds/generic.protos`): `generic/wall`,
  `generic/beam`, `generic/column`, `generic/floor`, `generic/roof`,
  `generic/footing`. No members, no roles, office default sizes (9' x 6"
  wall, 3 1/2" x 11 7/8" beam, 5 1/2" post 9' tall, 12" floor/roof,
  20" x 10" footing), changed in the panel like any value. A column is
  drawn by one click (`draw by point`, `Gesture::Point`). New kind
  `system/column`; new systems `column/wood-6x6`, `column/wood-4x4`,
  `column/steel-hss4x4`, `beam/steel-w8x18` (steel unchecked: no steel
  calculator yet).
* **Draft toolbar on top** (`suites/draft-ui/src/window.rs`, `DRAFT`):
  Wall, Beam, Column, Floor, Roof, Footing set the window's tool (`line`
  ends itself after two clicks, `point` after one; `Maker::path_max`,
  `set_tool_named`). The Model panel no longer lists systems to draw.
* **See-through boxes**: generic things carry scene prop `generic`;
  `Tone::Generic*` colours (beam blue, column magenta, wall orange,
  floor/roof green, footing grey-brown) draw in the glass hull pass
  (`ses_wgpu::parts::glass_instances`).
* **Snaps become links.** The window snaps to the corners, edge and face
  middles of drawn things (`Maker::snap_to_things`). After a draw,
  `drawn::contact_links` writes what touches as constraints: a thing whose
  bottom is on another's top `BearsOn` it; a run whose far end lands in
  another thing is `UpTo` that thing's far face (it follows when that
  moves); a column reaches `UpTo` the underside of the lowest thing above
  it within 4' and that thing `BearsOn` the column. The panel lists them
  (`DrawnThingDto.links`: Bears on, Up to, Carries, Reached by).
* **System slot**: the right panel's "Made from" is now "System":
  Generic first, then the systems of the same kind drawn the same way;
  "Same system for the other N generic" links many at once. Links stay
  through a change of system.
* **Loads from links** (`drawn::loads`): span between the middles of
  what it bears on; a floor or roof bearing on it gives it psf (the
  Building criteria's surfaces, new port method
  `BuildingSource::surface_loads`) over a tributary width (half way to the
  area's next parallel support, or to its edge); a column under an area
  takes tributary x by y; a member on it gives a point load, its total
  shared by its supports; a wall or beam lengthwise on it passes its line
  loads down. Every line says why. Shown under Loads in the panel
  (`ThingPropsDto.loads`).
* **Sizing loop** (`drawn::size`): beams go to `ses_wood::beam`'s sizing
  table (default tries: built-up DF-L No.2, LVL, 24F-V4 glulam), posts to
  `ses_wood::column::size_options`; the lightest passing section of each
  family is offered (`ThingPropsDto.sizing`). Use keeps one and draws it
  (its box takes the section's width and depth); + Option keeps another
  as a builder's option. Kept options are thing props `size.option.<n>`,
  `size.drawn`, and `size.loads` (the loads they were kept for: a change
  shows "check them again"). The S1 sheet lists each thing's drawn size
  and the builder's options (`POST /drawn/things/{t}/sizes`,
  `KeepSizesRequest`).
* The S1 sheet also prints a model drafted without levels: the plan is
  cut under the highest floor or roof drawn.

## Consequences

* Drafting needs no system and no size; everything starts as a box and
  is related by what it touches, never by coordinates.
* The load rules are a first pass (tributary halves, equal sharing);
  an engineer reads the why of each line before keeping a size.
* Not yet: Opening command, roof pitch on a generic roof, a beam at an
  angle (quarter turns only), steel and concrete sizing, a wall's height
  snapping to what it carries, and full analysis sheets made from a kept
  size (the kept option is a summary, not a sheet).
