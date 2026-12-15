# 0071 Utah ground snow load is read from the Utah Snow Load Study's grid, kept in the library

Status: Accepted 2026-12-15 (aj chose the code basis: IBC 2021 and IRC homes only)

Context: aj types the site's latitude and longitude (or address) into the
USU / SEAU Utah Ground Snow Load map (https://www.usu.edu/utahsnowload/)
for every Utah project and asked for SES to retrieve it from the project's
coordinates. The map has no server behind it: `process.php` downloads two
published JSON files (`snowloadMat.json`, 551 x 540 ground snow loads in psf;
`elevMat.json`, grid cell elevations in m; dataset of 2018-04-03, about
3,350 ft spacing) and `process.js` interpolates between four grid points in
the browser. Its longitude step pairs the nearest column with the column on
its far side, so it extrapolates east-west; on 4,000 random Utah sites the
printed value was at least 1 psf below plain bilinear interpolation at one
site in five, by up to 50 psf in the mountains (checked 2026-12-15).

Utah adopted IBC 2024 / ASCE 7-22 on 2026-07-01. H.B. 65 (2026) struck the
Utah IBC ground snow section (1608.2.1, Table 7.2-9); the Utah IRC amendment
(15A-3-202, R301.6 and Table R301.2(3)) still sends Utah sites to the study.
W2 and the ASCE 7-22 pg come from the ASCE Hazard Tool, whose data service
needs a paid key; neither USGS nor USU publishes them.

Decision:

* `ses_criteria::utah_snow::SnowGrid` reads the published files and gives
  two readings per site: the USU page's arithmetic step for step (matches
  the page at eight sites, pg and elevation) and plain bilinear. The
  proposal is the larger, rounded to the psf, not below 21 psf. Both, the
  grid elevation and the 429 psf cap flag are kept as site observations.
* The grid is downloaded once (on the first Utah fill) and kept as one
  `hazard_grid` node (space 65, found by its dataset key tag); later fills
  read it offline. Each snow observation has an `observation.read` edge to
  it, and an accepted pg's value node keeps `value.from` to the
  observation, so pg traces to the grid, the dataset date and the USU URL.
* Code basis (`utah_snow::applies`): IRC projects (Utah R301.6) and IBC 2021
  projects (Utah 1608.2.1) can accept the value. IBC 2024 projects see it
  for reference only, with a note to take pg (and W2) from the ASCE Hazard
  Tool. A site in Utah is decided by the USU map's state outline.
* The jurisdiction table is code-library data (`Utah IBC 2021` Table 7.2-9,
  new edition `Utah IRC 2024` Table R301.2(3), `gone` in `Utah IBC 2024`).
  When the site address names a tabulated city and the site is at or below
  the tabulated elevation plus 100 ft, the table's value is proposed.
* The audit textbook (criteria book, topic `utah_snow`, source `usu2018`)
  explains both readings, the code basis and the limits.

Consequences:
* The first Utah fill downloads about 26 MB from usu.edu; the stored grid is
  about 2.4 MB in the ledger. If USU republishes, the dataset key and date
  change and a new grid is stored.
* W2 stays typed in. If the office buys an ASCE Hazard Tool key, pg and W2
  for ASCE 7-22 can be fetched the same way (ADR 0014).
* Not done: matching a site to a tabulated city by coordinates (only the
  address is used), and local statutory snow loads.
