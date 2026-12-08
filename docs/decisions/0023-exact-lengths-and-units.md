# 0023 Lengths are exact integers of 1/640 mm; units only change printing

Status: Accepted 2026-12-08. First build step of the 3D drafting window
(ses-wgpu plan, "ses-wgpu: the 3D drafting window", 2026-12-08).
Context: SES has no origin; positions come from relationships, and chains
of relationships add lengths. Floats drift in those sums (a 1/16" can print
as 0.0624999"), and "do these faces coincide?" becomes a near miss. Offices
work in feet-inches with fractions and in millimetres, and switch between
them. aj (2026-12-08) chose exact integers, asked for a user-set tolerance
(woodwork 1/16" to 1/64", machining to 0.0001"), lengths under a foot
printed as inches only (4 1/2"), and user-defined precision.

Decision:
- `ses_units::Length` is an i64 count of quanta, 1 quantum = 1/640 mm.
  1 mm = 640, 1 in = 16 256 (25.4 mm exactly), 1/128 in = 127. Range about
  14 billion km. Sums are exact; division and trigonometry round to a
  quantum in one named place (`from_mm_f64`, `from_in_f64`, `round_to`).
- Switching units changes only printing (`Format`: style + precision).
  Typing (`parse`) accepts either system whatever is displayed, plus sums.
- Step ladders where every step divides the next, so grid levels nest:
  imperial 1/64" .. 1", 3", 6", 1'-0", 5', 10', 50', 100'; metric
  0.1, 0.5, 1, 5, 10 ... mm to 100 m. Readouts print at the finest step
  that spans 2 px, never finer than the user's precision.
- `Tolerance` (user set, presets per kind of work) decides sameness; it is
  separate from storage, which is always finer (one quantum ≈ 0.00006").
- Slopes are stored as the reduced ratio (6:12 stays 6:12).
- The GPU never sees these integers: the window subtracts the camera in
  integers and hands small f32 offsets to the shaders.

Not decided yet: whether every existing crate (calcs, framing, the drawing
view's quarter-inch offsets in `suites/draft/src/tree/draw.rs`) moves to
`Length` now or as each is touched; and whether steel details switch to
inches only below some size.

Consequences: one small crate (`crates/ses-units`) that the server, the
calculators and the drafting window can all use; no GPU or UI code in it.
