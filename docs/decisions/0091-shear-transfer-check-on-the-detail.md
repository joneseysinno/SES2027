# 0091 The floor-to-wall detail is checked: shear transfer, played by the connection

Status: Proposed 2026-12-16 (Phase 1e of the plan "Build systems and
details in the graph"; follows ADR 0083, 0089, 0090).
Context: a connection made at a junction (ADR 0089) had parts, values
and a section, but nothing checked it. Prototype roles were saved as
types (`proto:<id>`), yet no drawn thing ever played one, so no check
slot appeared for anything drawn.

## Decision

**A new calculator, `wood.shear_transfer`** (`ses_wood::shear_transfer`,
`calc_members::ShearTransferCalc`): one wall line under a diaphragm edge.
* Unit shear v = k_W W / L and k_E E / L, k the largest factor on W and E
  in the ASD rows (2.4.1, 2.4.5) of the project's ASCE 7 edition (never
  typed, ADR 0070); the larger governs.
* Sheathing to blocking: one nail by NDS 2024 Table 12.3.1A (six yield
  modes, Rd = 2.2 for D ≤ 0.17 in., Fe = 16,600 G^1.84, Fyb by diameter),
  Z′ = Z CD with CD = 1.6; Cdi not taken (conservative). Nails per foot.
  Penetration under 6D is refused.
* Blocking to plate: framing clip at the maker's 160-column allowable,
  the smaller in-plane direction until the detail says which (A35 650 /
  560 lb DF/SP / SPF, LTP4 525 / 450 lb, Simpson C-C-2026; values to be
  confirmed by an engineer). Unknown clips are refused, not guessed.
* Three result levels (ADR 0078): steps with equations and numbers, free
  bodies of the blocking line and of one nail and one clip; key results.
  Book `shear-transfer.book`; goldens `a35_24ft`, `ltp4_16ft_seismic`.
* Library: NDS 2024 Table 12.3.1B, Table 12.3.3B and 12.5.3 added to the
  outline, marked `?` until checked against the printed code.

**Prototypes' own roles are played.** `protos::play_own_role`: a thing
made from a prototype plays the first role (in the prototype, then its
parents) whose kind its own kind is or descends from, through
`types::apply`. The server calls it after `draw` (each drawn thing) and
`connect` (the connection). `connection/floor-to-wall-top` gains
`role $joint connection` checked by `wood.shear_transfer`, so every joined
junction has a check slot; drawn walls get their `wood_shearwall` slot.

## Consequences

* Joining a junction puts a check in the analysis suite's slots without
  anything typed.
* The check's inputs are typed on its sheet for now: feeds read geometry
  (`size.*`, `span`), not prototype values or the diaphragm's line force.
  Feeding the clip, spacing and line force along the load path is the
  next step of the load path work.
