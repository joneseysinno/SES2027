# 0011 Seismic building sheet and load combinations read from the code library

Status: Accepted 2026-12-05
Context: Load combinations were Rust constants labelled ASCE 7-22 but
holding 7-16 snow factors (finding F2), and 7-22 changed snow to a
strength-level load (1.0S principal, 0.3S companion, 0.7S in ASD, 0.15S
with seismic). The building also needed seismic forces from its own
weight. aj chose ELF (12.8) plus the simplified method (12.14) on
2026-12-05.

Decision:
* `ses_criteria::combinations::combinations_in(frame, set, opts)` builds
  every combination from the adopted edition's tables (2.3.1 and 2.3.6, or
  2.4.1 and 2.4.5), one combination per row, cited `2.3.1 (3)`. f1 replaces
  the library's 1.0 on L in strength combinations 3, 4 and 6; Ev = 0.2 SDS D
  folds into the dead factor. `strength_combinations` and
  `asd_combinations` are the same in the default adoption.
* `ses_criteria::seismic_building` (sheet `seismic_building`) builds levels
  from the blocks (stories split the eave height, walls half up and half
  down, roof snow by 12.7.2) and the surfaces' dead loads, then Ta, Cs with
  its limits, V and Fx (12.8), and F SDS W / R with Fx = wx/W V (12.14),
  and uses 12.14 only when chosen and the checked limits allow it. Every
  coefficient and equation comes from the library (`Frame::eval_at`,
  `Frame::lookup_at`, Table 12.2-1, 12.8-2). The engineer's choices
  (system, period structure, ρ, procedure, weight surfaces) are stored on
  the criteria record.
* The weight table lists every building part as pounds per square foot
  times its area (floors, each wall half, roofs, snow, and foundations /
  footings / beams / posts left out of W), and engineer-added components
  (`SeismicBuildingCriteria.components`: name, psf, area, level) that join
  that level's `wx` and `W`.
* Utah IBC §1613.1.1 (15A-3-107) for snow in W lives in the code library
  (`utah-ibc-2024` / `utah-ibc-2021`). The stored adoption is the IBC year
  only; when the site is in Utah, `Frame::for_site` appends the Utah
  amendment edition to the IBC bundle. `Frame::eval_output("pws")` takes
  the last definition so Utah overrides ASCE 12.7.2. `A` is site elevation
  in thousands of feet. Site criteria flags that Utah amendments apply;
  Utah is not a separate code pick. Utah load-combination snow factors
  (`f2`) are not in this change.

Consequences:
* F2 is fixed: combinations follow the project's edition.
* New `?` encodings: 7-22 combination snow factors, 12.7.2 snow in W
  (7-22: 15 percent over 45 psf), k, 12.14.8.1 V and F, Utah 1613.1.1.
* Not covered yet: Cu Ta, 12.14 limits the sheet cannot see (regularity,
  diaphragms), story drift, torsion, and per-direction systems; walls
  shared by two blocks count twice; Utah seismic/snow load-combination
  factors.
