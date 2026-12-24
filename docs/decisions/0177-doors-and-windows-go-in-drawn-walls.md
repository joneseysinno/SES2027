# 0177 Doors and windows go in drawn walls

Status: Accepted 2026-12-23 (aj: "go", to placing a door or window in a wall,
framing round it, and sending its size to the shear wall sheet). Follows
ADR 0099, 0143, 0162 and 0165.

Context: the drawing had no way to put an opening in a wall, so the shear wall
sheet's openings were typed by hand and the corner straps went where the
sheet said an opening was.

## Decision

* **An opening is a thing in its wall.** Its parent is the wall and its place is
  on the wall's front face, along from the wall's start. Its values are the
  truth: `width`, `height`, `sill`, `header`, `kings`, `trimmers`. Move the wall
  and it goes along; stretch the wall from either end and it stays where it was.
* **One click puts it there** (`draw-by opening`). The window's opening tool
  shows it on the wall under the cursor with its distance to each end, holds
  at the middle, and takes a typed distance from the nearer end. The wall
  counts as solid, so a click between studs is on it.
* **The wall is framed round it each time and nothing of that is saved**
  (`drawn::openings`): full studs in the way go, and it gets a header, kings,
  trimmers, a sill, and cripples on the wall's own spacing.
* **What does not fit is said:** no room for kings at the end of the wall, two
  openings whose framing meets, a header deeper than the room above it.
  An opening over another, or past the wall, is refused.
* **The shear wall sheet reads the wall's openings** as it reads the length and
  height, through `ThingReader::supply` (`ses_ports::OPENINGS`). A sheet started
  from a drawn wall does so from the start. One made by hand says that it
  differs, and "Use the drawing's openings" makes it read all three.
* **The sheets run again after each edit**, undo and redo, so holdowns and corner
  straps follow a moved window. One who may not run analyses leaves them stale.
* A wall keeps its openings as text too, so its own record changes with them
  and a sheet that read it knows it is stale.

## Consequences

* Walls that share one sheet must have the same openings; if not, the sheet says
  to give each its own.

## Not yet

* The header, kings and trimmers are starting sizes. Nothing checks them.
* A wall with no studs (concrete, ICF) is cut, with no lintel or added bars.
* The sole plate runs through a door in the members; the picture cuts it.
