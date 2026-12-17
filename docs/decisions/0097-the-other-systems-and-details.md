# 0097 The other systems and their details, as prototypes

Status: Proposed 2026-12-17 (Phase 4 of the plan "Build systems and
details in the graph"; follows ADR 0083-0096).
Context: the drawn model had one wall family, one floor and one detail
(ADR 0083-0093). The plan's starter list also names a 6" ICF special
wall, a deck with beam and posts, roof and floor beams and a concrete
diaphragm, and the details that join them. The old framing details were
a Rust const (`ses_framing::detail::DETAILS`) and the building types a
separate file of roles. Nothing may be hard-coded: every system and
detail is a node a person can duplicate and change.

## Decision

* **Generator words** (`ses_system::layout::generate`, domain-free):
  * `at` may be given once per axis (`at across foam` then `at up 8`),
    stored joined by `;`;
  * `section <width> by <depth>`: a member's own cross-section from
    values or formulas, for a member no catalog size names (a wall's
    concrete core, a slab);
  * formulas may use the host's own sizes, `host_length`, `host_width`,
    `host_height` (a deck's beam line is `host_width - cantilever`);
  * a row that starts outside its host (a negative `at`) ends as far
    outside its far end, so footings wider than their posts stay centred
    under them.
* **Sizes the drawing reads** (`drawn::section_size`): bars (`#4`),
  sizes typed both ways (`1 3/4" x 11 7/8" LVL`, `5 1/8" x 12" GLB`) and
  rounds (`18" round`, drawn as their square).
* **New systems** (`kinds/building.protos`): `wall/icf-6` (6" core
  between 2 5/8" foam forms, #4 @ 16" each way, lintels at openings,
  checked by `concrete.special_shearwall`, lintels by `concrete.beam`),
  `footing/strip-20x10` (+ 24x12), `beam/lvl-2-1.75x11.875` (+ glulam
  and sawn variations, `wood.beam`), `floor/concrete-slab-6` (bars each
  way, chord bars; its check is Phase 5), `deck/wood-2x10-16` (ledger,
  joists, rim, dropped beam, posts and footings laid out from
  `elevation`, with post caps, post bases, joist clips and ledger
  hangers held inside as connections; joists, beam, posts and footings
  each have their check).
* **Ports by material.** New port kinds `port/wood-top`, `wood-bottom`,
  `wood-face`, `wood-edge`, `concrete-top`, `concrete-base`,
  `concrete-face`, `slab-edge`, `plane-top`, `member-top`, `member-end`,
  `deck-ledger` (each is-a the general one), so a wood-to-wood detail is
  not offered where wood meets concrete. The wood wall gains face ports,
  the wood floor a top port.
* **A port `at` ending `(any contact)`** meets whatever touches it,
  however small (a beam's seat on a wall is as long as the wall is
  thick). Where several faces touch, the section is cut across the
  longest touch, not the first found (a floor's side grazing a wall at
  its corner is not the meeting).
* **Twelve new details** (`connection/*`, `draw-by ports`): wood floor to
  ICF wall (ledger, anchors, straps), wood floor on ICF top (sill,
  anchors, clips), wood wall on wood floor, wood wall on footing (sill
  anchorage) and its hold-down variation, post cap, post base, joists on
  beam, deck ledger to house wall and its lateral-tie variation (IRC
  R507.9.2), beam on wood wall, beam in an ICF pocket, slab on ICF wall,
  ICF wall on footing. Two general inner connections join them:
  `connection/anchors` and `connection/straps`. Details with no check
  yet say so on the sheet; their checks are Phase 5. Rafter or truss to
  top plate waits for a roof system.
* **The old detail list is library data** (`kinds/framing.protos`,
  `connection/framing/<key>`): each joins two `port/part`s (pieces inside
  an assembly), so none is offered where systems meet. The const stays
  for the old floors until Phase 7; a test keeps the two word for word.
  The old building types that a drawn system now covers (wood wall,
  masonry wall, engineered beam, post line, continuous footing) are
  tested to have their checked roles in that prototype; roofs, CFS
  walls, concrete columns and basement walls wait for systems.
* **Where only the general details fit** two things (a wall corner,
  now that walls have face ports), one junction names it, not one per
  port pair.
* **Library reads** load the kind library once for all prototypes
  (it was read once per prototype; a drawn edit took 2-6 s with the
  bigger library, now under 1 s in a debug build).

## Consequences

* Every new system and detail starts unchecked; product picks (PA51,
  HDU5, DTT2Z, BC6, ABU66Z, H2.5A, LSTA24) and ledger spacing need an
  engineer's confirmation.
* Openings are not drawn in the model yet, so lintels and headers are
  not laid out; joists and slab bars fill an outline's bounding box.
* The new details' checks (ledger, anchorage, dowels, concrete
  diaphragm) are Phase 5.
