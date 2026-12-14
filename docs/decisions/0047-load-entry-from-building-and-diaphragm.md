# 0047 — A load is a name and a table of types

**Status:** Accepted 2026-12-14

The loads pod on an analysis sheet used to ask for one number per load type:
dead on one line, live on the next, wind on its own. A diaphragm reaction
could be linked only on the special concrete wall, and only as the one
governing combination.

A load is now one row. It has a label and a magnitude for each type that
sheet checks (dead, live, roof live, snow, wind, seismic, earth, as the
sheet uses them). The engineer adds it in one of three ways:

* Pick a surface from the project's building loads. The surface's dead,
  live, and resolved extras are copied on in psf. A width turns that
  pressure into the sheet's line load or force. The row stays linked:
  changing the surface changes the row, and the calc is stale when criteria
  change.
* Link a wall line on a wood-diaphragm run in the project. The line's
  strength-level wind, seismic, and earth reactions are copied on. The calc
  is stale when that diaphragm changes. Any loads pod can take a line, not
  only the special wall.
* Label the load and type the table. This is the whole sheet when the
  project has no building loads and no diaphragm runs (a quick calc).

Wind and seismic on a gravity beam or retaining wall are shown and are not
added into the gravity combinations. The wood diaphragm's own wind, seismic,
and earth tables are unchanged: that sheet is the source.

An old save keeps its numbers. The new list is absent until the engineer
edits it, and the previous fields still run the check. A special wall that
is still on the old single diaphragm link keeps dividing the governing
ASD reaction. Editing that row, or adding a load, switches it to one row
per type at strength level. The method versions move a minor step
(`concrete.special_shearwall` 5.1.0, `wood.beam` 1.1.0, `concrete.beam`
1.2.0, `wood_shearwall` 1.1.0, `retaining_wall` 9.1.0) because the new
fields are optional and the old inputs evaluate the same.
