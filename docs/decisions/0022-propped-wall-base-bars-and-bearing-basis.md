# 0022 Propped wall: soil-face base bars cut off, bearing basis by wall type

Status: Accepted 2026-12-07 (for testing). Follows 0021.
Context: aj (2026-12-07): P–Δ did not seem to respond to loads on top of the
wall; the footing went to 3 ft thick with a pinned base and 10 in. with a
fixed base; "with the fixed, we should be able to have the tension
reinforcement just be the development length past where needed for the
minimum required reinforcement for the soil face."

Findings:
- P–Δ (11.8.3.1) works, but for an 18 ft, 12 in. wall the magnifier is
  1.005-1.02. Top loads are concentric, so the first-order moment shown does
  not change; more axial load also adds A_se,w capacity, so 0.9D + 1.6H
  governs. The magnified M_u and δ are now reported.
- The 3 ft footing came from a gross bearing basis (carried over when the wall
  type was switched from the cantilever example) with γHₛ + q above qₐ: any
  soil-side projection only adds pressure, so the least-area search widens
  the interior side and uses footing weight to centre the resultant. With
  a fixed base the wall moment moves the resultant toward the interior, which
  is why that case looked smaller.

Decision:
- `Inputs::set_kind` switches the bearing basis with the wall type (propped:
  net; cantilever: gross), on both screens. The sheet warns when the basis is
  gross and the overburden reaches qₐ.
- Fixed base: `Wall.base_bars` (optional) are extra soil-face bars added to
  the full-height `vert_outside` at the base. The designer keeps the lightest
  full-height layer that meets the wall limits and picks, per bar size, the
  lightest base layer that passes, sizes a footing for each (the hook must fit)
  and keeps the cheapest wall plus footing. The cutoff step finds where the
  full-height bars alone carry the factored envelope (with the base
  magnifier), adds max(d, 12d_b) (7.7.3.3), takes at least ℓ_d (25.4.2.4),
  and runs past the inflection point if V_u > ⅔φV_c at the cutoff (7.7.3.5).
  The hook of the base bars into the footing is now checked (it was not
  before, which made fixed-base footings unconservatively thin).
- Method version 5.

Consequences: fixed-base footings can be thicker (the hook governs), and the
schedule shows V3 base bars with their length. Open: an eccentric load on top
of a propped wall, and partial fixity from the footing's rotational stiffness.

## Addendum (VERSION 6): pinned walls centred, interior dowels

- A pinned propped wall now sits centred on its footing (heel = toe). The footing
  carries no base moment, so there is no reason to offset the stem; centring gives
  uniform bearing. A fixed base still searches heel positions.
- The rebar schedule shows D1, hooked dowels from the footing into the interior face
  of the wall, same size and spacing as the interior verticals, with a Class B lap
  (1.3 ℓd, ACI 25.5.2) above the footing. The drawing note gives the lap length.
  For a pinned base this is conservative: the dowels carry shear friction at the
  joint, not moment.
