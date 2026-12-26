# 0209 A floor's own joists are on its framing sheet

Status: Proposed 2026-12-25 (follows ADR 0201, which left them off)

Context: the structural sheets are drawn from the 3D model (ADR 0192). A bay of joists that a drawing set shows is a thing of its own there and is drawn. The joists that a floor's assembly lays out (ADR 0201, or a floor drawn by hand) are not: the floor was one plain outline to the sheets, so it had no framing plan, and what stood under it carried none of its load.

Decision: when the model is said in the words of the sheets, a floor whose assembly lays out joists is two things: the floor, and `<floor>#joists`, a bay of joists on the walls of the storey below. The way they run is read from the members laid out, their spacing and size from the floor's values, so nothing is stored twice.

- The rule for sheets (ADR 0171) and the bay symbol do the rest: the floor gets a framing plan with each joist drawn, the callout with their size and spacing, and the walls and beams that hold them up.
- The span in the callout is the longest between the middles of what holds them up. Where more than a tenth of them lack a support at an end it says SPAN ? and CHECK: NOTHING DRAWN HOLDS UP SOME OF THESE.
- The load rules (ADR 0164) read the same bay, so beams, walls and footings of a set that are under such a floor now carry it. Joists rest on foundation walls as they do on framed ones, and a footing takes the floor on its foundation wall together with the framed wall over it, or alone where no wall stands there.
- Where joists drawn as a bay cover more than half of the floor, those are its joists and its own are left out, so the load is not counted twice. Attic trusses do not count as joists: a floor of joists over them shows both.
- A person hides or shows the joists on a sheet like any other piece; the pick is kept on the floor with `part` = `joists`.

Not done: a floor on the lowest level has nothing under it, so it has no framing plan until the level below it is drawn. Holes in a floor do not cut its joists. No sheet checks the joists' size.
