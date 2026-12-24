# 0171 A structural sheet shows what holds its floor or roof up, with no cut plane

Status: Accepted 2026-12-23

Context: each generated plan had its own recipe, and it placed things from
the shapes read off the PDF. A piece moved in 3D did not move on the sheet,
the loft plan showed the whole house, and the roof plan showed partitions.
Other programs cut the building at a height, which hides a window above the
cut and draws what nobody framing it needs. aj asked for no cuts: every
member and system has one 2D drawing, a simple rule picks what to show, and
a person can show anything else ("show this island").

Decision:

- A sheet is about a floor, the roof, or the foundation. It shows every
  member and system that holds that up or braces it, down to the next floor,
  which has its own sheet (`scan/holds.rs`). The rule follows the same way
  down as the loads (`Takedown::under`, ADR 0164), so the sheets and the
  analysis agree on what carries what.
- Openings and headers show with the wall they are in, wherever they sit in
  it. Shear walls and hold-downs show because they brace. A post or wall on
  the floor above shows light where it lands on something other than a wall.
- Floors that stand on one level share a sheet, so a floor split where it
  steps is still one plan. A piece says so with `piece_of`.
- Structure the rule cannot tie to anything is drawn, and the sheet says so.
  Leaving it off would hide a mistake.
- Each kind of thing has one symbol (`scan/plan.rs`), set where the solved
  model puts the thing.
- A person's show or hide is an edge, `sheet.pick`, from the set to the
  thing, with the sheet's key. It outlives a rebuild. The architect's own
  linework is cut into the objects it draws; showing one keeps its view and
  the box round it.
- A click on a piece says why it is there and what its check says.

Consequences: a new kind of thing needs a symbol and a line in
`Takedown::under`, and then every sheet can show it. A wrong support in the
model is now seen on the sheet as well as in the loads.

Not done: things drawn in the 3D window outside the read set are not on
these sheets. Sizes and dimensions cannot be edited on the sheet yet; the
analysis sheet changes the drawing, and a sheet does not change the analysis
sheet. The stair sheet and the schedules still read the finds.
