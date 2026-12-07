# 0021 Retaining wall: what-if reinforcement, free body and bar schedule

Status: Accepted 2026-12-07 (for testing).
Context: aj (2026-12-07): "how does the retaining wall analysis module do the
reinforcement of the wall. i need to be able to override for what if
scenarios. the one page summary needs to show the free body diagram and since
it is concrete, the reinforcement schedule." `solve` redesigned every bar on
every input change, so a bar typed into the form was thrown away.

Decision:
- `DesignBrief.overrides: BarOverrides` holds what the engineer fixes, layer by
  layer (stem soil face, stem front face, horizontal, footing bottom, footing
  top, longitudinal size and count). Each layer is a `LayerOverride` with an
  optional size and an optional spacing, so "use #6, find the spacing" works.
  Empty parts are left out of the stored input, so existing calcs and goldens
  are unchanged (no version bump).
- The search treats a fixed part as the only candidate, even past the largest
  bar allowed or the spacing limits; the checks decide. Everything else is
  still designed around it (a heavier stem bar can thicken the footing for its
  hook).
- When nothing passes with the overrides, `solve` returns a what-if: the
  design it would choose without them, with the fixed bars put in, `ok =
  false`, and a message naming the failing checks and the bars the designer
  would have used. The full sheet shows by how much.
- `fbd` builds the free body from the same model as the checks (cantilever:
  the D + H overturning/sliding case, moments about the toe reproduce ΣM_R
  and ΣM_O; propped: the bearing service case with diaphragm and slab
  reactions). `schedule` lists marks D1/V1/V2/H1/F1/F2/F3 with lengths from
  ℓ_dh, the Class B lap and the geometry, and steel weight per ft of wall.
  Both go on the one-page summary (screen and print) and the detail results.

Consequences: the generated form's bar fields now edit the overrides
("Designer" = not fixed); the classic screen has a "Reinforcement what-if"
pod. Steel lb/ft makes what-ifs comparable. Not done: bar cutoffs up the stem,
separate dowel size, footing size overrides.
