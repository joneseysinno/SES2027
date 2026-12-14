# 0056 Point loads on a special concrete wall

Status: Accepted 2026-12-14

## Context

The special shear wall sheet (`concrete.special_shearwall`) took gravity as
one strength-level Pu at the middle of the wall, and it never reached the
piers beside an opening. A residential ICF wall usually carries a girder or a
post at a point: over a window, or near an end. That load matters to the
piers and the lintel under it, to the in-plane moment, and to the concrete
right under the bearing.

## Decision

* `point_loads` on the input: name, x from the left end, bearing length (and
  optional depth across the core), and service D, L, Lr and S in kips. The
  sheet factors them (ASCE 7 strength, 0.5L by the 2.3.6 exception for
  L₀ ≤ 100 psf, Ev not added):
  * with seismic: 1.2D + 0.5L + 0.2S, and 0.9D;
  * with wind: 1.2D + 0.5L + 0.5(Lr or S), and 0.9D;
  * with earth: 1.2D + 1.6L + 0.5(Lr or S), and 0.9D;
  * alone: the largest of 1.4D, 1.2D + 1.6L + 0.5(Lr or S), 1.2D + 1.6(Lr or S) + 0.5L.
* Wall section: each lateral case becomes two combinations, most and least
  gravity. Their in-plane moment about the middle of the wall is added (as a
  magnitude) to the lateral moment.
* Piers: a pier takes the loads above it; a load over an opening splits to
  the piers beside it by the lever rule. The entered Pu is now shared by pier
  length too. Each pier is checked at gravity (most and least) plus and
  minus the overturning couple, and the 18.10.6.3 edge stress includes it.
* Lintels: a load over an opening (with no other opening between it and the
  top) adds its larger end reaction to the strut-and-tie shear: the model
  takes the larger of lateral + gravity and gravity alone. For a load at
  midspan the double-curvature chord force equals the simple-span one.
* Under each load: 11.2.3.1 effective length (bearing + 4 tw, not over the
  spacing to the next load, cut at the wall ends), 11.5.3.1 simplified axial
  strength with k from Table 11.5.3.2 (`wall_ends`, default braced and free to
  rotate, k = 1.0) and ℓc = hu (or hw), and 22.8.3.2 bearing with a 1:2
  frustum inside the wall. Both count toward the Axial governing ratio.
* The load is taken centred on the core. A pocket at one face puts it outside
  the middle third, which is an out-of-plane design, not this sheet.
* Method 6.0.0 (major: entered Pu now reaches the piers). No migration: the
  new fields default to empty and pinned.

## Not done

Point loads are typed. Linking a beam or girder calc's reaction as a port is
the next step.
