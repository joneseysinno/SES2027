# 0074 Wind C&C on its own sheet; every wind pressure acts on its parts

Status: Proposed 2026-12-15
Context: aj, 2026-12-15: "C&C needs its separate sheet as it is quite
different from the MWFRS. Both are still in the design criteria for the
structure. We need these forces to link to the roof, walls, etc." The
Wind (building) sheet (ADR 0012) mixed MWFRS shear with C&C pressures at
one effective area, and its values named no part: a stud or truss check
could not find the wind on its own wall or roof.

Decision:
* Two criteria sheets under Design criteria. **Wind (MWFRS)**
  (`wind_building_criteria`, `ses_criteria::wind_building`) keeps qh,
  the method and the shear, and now gives the external pressure on each
  face per wind direction (envelope zones 1 to 6 and 1E to 6E for the
  case the block takes; directional windward, leeward, side walls and
  low-slope roof zones) and the internal pressure as its own value.
  **Wind (C&C)** (`wind_cc_criteria`, `ses_criteria::wind_cc`) gives wall
  zones 4 and 5 and low-slope roof zones 1′ to 3 for four element groups,
  each at its own effective wind area: wall framing (stud span × max(16 in,
  span/3) from the tallest story), roof framing (truss or rafter span from
  the Roof framing pick, × max(24 in, span/3)), and wall and roof cladding
  (entered, 10 ft² default). Either area can be typed instead. Enclosure
  is one answer shared by both sheets.
* New quantity concepts make the kinds of wind value distinct types:
  `wind.mwfrs_pressure`, `wind.internal_pressure`, `wind.cc_pressure`. A
  calculator link expects one of them, never a mix.
* **`value.on`**: one hyperedge from a shared value to every building part
  it acts on (role `value`, role `part` many). A sheet line names part ids
  (`SheetLine::on`); `Structure::faces` finds the walls under a roof by
  walking `part.on` down every story. The analysis server draws the edges
  inside `save_building`, once new parts have nodes (`ses_codes::on_ops`;
  `sync_values_keyed` answers each value's node). Readers:
  `ses_codes::on_of(value)` and `ses_codes::values_on(part)` (what a member
  check on that part will read). Face pressures act on the walls facing
  that way, roof zones on the roof, the shear on the roof (diaphragm) and
  the walls running with the wind, internal pressure on every wall and the
  roof, overhang uplift on the roof.
* Two audit textbooks: `wind_building_criteria` (qz, faces, shear) and
  `wind_cc_criteria` (why C&C differs, effective area, zones).

Consequences:
* C&C value keys moved from `wind_building/{block}/cc_*` (concept
  `wind.p`) to `wind_cc/{block}/{group}/{zone}`; no calculator linked the
  old ones. The MWFRS shear numbers are unchanged (golden diff only adds
  lines).
* Still not covered: sloped-roof C&C (over 7°, Fig. 30.3-2B on; aj's
  8:12 roofs show none and the sheet says so), C&C over 60 ft, overhang
  C&C zones, directional roof Cp at 10° or more, torsional cases. These
  numbers should be added from the printed figures, not from memory.
* Member calculators do not read `value.on` yet; the next step is a
  stud or truss check that links to `values_on(its part)`.
