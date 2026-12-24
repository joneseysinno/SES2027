# 0170 A starting number follows the project until it is typed over

Status: Accepted 2026-12-24 (aj: "site and building values should be available to the whole project ... one change will change all downstream")

Context: some boxes start at a usual number: roof snow 30 psf, bearing
1,500 psf, frost 30 in, f′c, fy. A sheet made before the project had its own
value kept the usual number for good, and nothing on it said so. Footings,
connections, concrete beams, special shear walls and crane pads gave no
result another sheet could link.

Decision:

* A calc keeps the paths still at their starting number (`starts`). They come
  from the method's automatic links when a sheet is made blank and the
  project has no such value. Once the project has exactly one, the sheet is
  linked to it by the refresh that follows every save, and the box and the
  Criteria links list say where the number is from. A building choice (a
  pick) follows the same way.
* A path leaves the set when its number is changed or an expression is typed
  there, and does not come back when the old number is typed again. Unlinking
  a box by hand makes the number the engineer's. A copy keeps the set of the
  sheet it is made from.
* The Criteria links list says "Starting number" instead of "Entered on this
  calc" for such a box. With several values in the project it says to pick
  one: the store never guesses which roof.
* Dead and live loads do not follow (`LinkField::follows`): the first surface
  a project gets is not the one every joist carries.
* Until the ground snow is entered, every snow value of the project reads
  zero. Such a zero is not linked by itself, to a new sheet or an old one.
* The five calculators give their results (`Method::gives`): a footing its
  loads on the soil and its bearing, a connection its forces, ASD demands and
  capacities, a concrete beam its end reaction by case with Mu and Vu, a
  special shear wall its strength-level shears and moments and its weight, a
  crane pad its load, pressure and least square side. A lintel whose wall
  arches gives no reaction: the wall over the arch reaches the jambs beside
  it, and the beam's share alone would be too small.

Not covered: a sheet saved before this change. Its starting numbers cannot be
told from typed ones, so they stay until linked by hand.

Consequences: entering the site values after the sheets changes the sheets.
Issued sheets stay as issued and are marked out of date.
