# Units and lengths

Use `ses_units::Length` for any stored or compared length. It is an exact
integer (1 quantum = 1/640 mm), so it holds millimetres and fractions of an
inch without rounding. Why: [ADR 0023](../decisions/0023-exact-lengths-and-units.md).

| Need | Use |
| --- | --- |
| Make a length | `Length::mm(1250)`, `Length::ft_in(3, 4, 5, 16)`, `Length::inch_fraction(5, 8)`; from a float, `Length::from_in_f64` (rounds once) |
| Print it | `Format::default_for(System::Imperial).format(len)` gives `3'-4 5/16"`; styles: feet-inches, inches, decimal feet, mm, m; precision is user defined |
| A cursor readout | `format.approx(len)` adds `≈`; `System::readout_precision(per_px, user)` keeps it honest at the zoom |
| Read typed text | `ses_units::parse("3'4-5/16", System::Imperial)`; either system, sums allowed; spaces round `-` mean minus |
| Grid levels | `System::grid_levels(per_px, 8.0)` gives three nesting steps; `ladder::level_alpha` fades them (8 to 32 px) |
| Tape reading | `pos.between(step)`: the line below, how far past it, how far short of the next |
| Same or not | `Tolerance::same(a, b)`; presets by kind of work, set by the user |
| Roof pitch | `Slope::parse("6:12")`, kept as a reduced ratio |

Rules:

* Never store a length as `f64` inches or feet in new code. Convert at the
  edge (`from_in_f64`) and keep `Length` inside.
* Printing never changes a stored value. A project's default format and a
  person's override are settings, not data.
* The GPU gets small f32 offsets relative to the camera, never `Length`
  values far from it.
