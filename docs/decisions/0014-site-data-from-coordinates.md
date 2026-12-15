# 0014 Site values are proposed from the site's coordinates

Status: Accepted 2026-12-05
Context: aj asked for the ground elevation and the topography (Kzt) to come
from the address or coordinates instead of being looked up by hand. Free
public services cover the US: the Census geocoder (address to latitude and
longitude), the USGS Elevation Point Query Service (ground elevation, about
1 m resolution), and the USGS 3DEP bare-earth elevation image service
(terrain grids). The ASCE Hazard Tool API (pg, V, W2) needs a paid key, so
it is left out; the seismic values already come from USGS.

Decision: one button on the site sheet, "Fill from coordinates", fetches
what the services know and stores it as a **survey**. Nothing fetched is
written into the criteria. Each number is a proposal with its source; the
engineer accepts it or types another. While a criteria value still equals
the proposal, the sheet names the source and its value node has a
`value.from` edge to the evidence; typing another number removes both.

* Elevation: EPQS, in feet, rounded to the foot.
* Kzt (`ses_criteria::topo`): two terrain grids, fine (5,000 ft square,
  25 ft pixels) and coarse (34,000 ft square, 170 ft pixels). For each of
  eight wind directions a profile through the site (1.5 miles downwind,
  3 miles upwind) is read for crests; for each crest `H` is the crest less
  the lowest upwind ground within 2 miles (then within 100 H), `Lh` the
  distance upwind to half height, and the shape is an escarpment if the
  ground does not fall back by `H/2` downwind, else a 3D hill if it also
  falls across the wind, else a 2D ridge (the larger K1, so the safe
  choice). The five §26.8.1 conditions are checked and shown; a direction
  that fails any of them gets Kzt = 1.0. K1, K2, K3 and Kzt come from the
  code library (new Fig. 26.8-1 table and formulas, marked `?`), so they
  follow the adopted edition and carry its cite. K3 is evaluated at the
  tallest block's mean roof height, or at the ground (K3 = 1) before a
  building is entered. The proposal is the largest Kzt of the eight,
  rounded up to 0.01. Each profile is drawn with the crest, `H`, `Lh` and
  `x` so the engineer can see what was picked (a cut, a fill or a levee
  can fool it) before accepting.

Graph: a fill is a `site_survey` node (space 25; lat, lon, matched
address, time, problems) linked from the project by `site.survey`. What it
found are `site_observation` nodes (space 26; one fetched number with its
service and exact request URL) and `terrain_grid` nodes (space 27;
elevations as packed f32 bytes, not JSON), all joined to the survey by one
`survey.found` hyperedge. A new fill replaces the last one (the ledger
keeps it). `value.from` (value → evidence) is drawn by `sync_values` from
`WantedValue::from`; the analysis server fills it for values that equal an
accepted proposal (Kzt links to both terrain grids). Kzt is not stored: it
is worked from the grids with the criteria's exposure and building each
time, so changing the exposure or the building height changes the
proposal at once.

Consequences:
* The terrain service takes 5 to 20 s per grid, so a fill takes up to half
  a minute; it runs before the write lock.
* The 3DEP image is read by a small GeoTIFF reader (uncompressed 32-bit
  float, strips or tiles). A compressed answer is reported, not guessed.
* Utah ground snow load: read from the Utah Snow Load Study grid (ADR 0071).
* Next: exposure category from land cover (USGS NLCD) per 45° sector, and
  the ASCE Hazard Tool (pg, V, W2, ice, rain) if the office gets a key.
* Fig. 26.8-1 rows are marked `?`: aj to check against the printed tables.
