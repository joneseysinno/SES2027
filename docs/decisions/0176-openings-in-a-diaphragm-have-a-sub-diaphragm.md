# 0176 Openings in a diaphragm have a sub-diaphragm

Status: Accepted 2026-12-24 (aj: "the strap length needs to be long enough to bring the force at the corner into the wall down to the sheathing capacity--so it is just statics"; "other places to look are openings in a diaphragm and sub-diaphragms that are creates to take those forces--simialr to that for strap around opening").

`wood_diaphragm` 8.0.0. Follows ADR 0168 from walls to floors and roofs.

## Decision

* **One statics for walls and diaphragms**: `ses_wood::around_opening`. A force-transfer wall is the case with even shear and the band above and below the opening fixed.
* **Straps and blocking run both ways past each corner**, `d` along the length and `s` across the depth. In a wall the studs do one of the two; a floor has neither until it is built in.
* **The lengths are the shortest, tried from the shortest up, that keep four shears within the allowable**: beside the opening, in line with it, at the corners, and along the straps' nails. What they add to the shear is kept alike both ways. The engineer may type either length.
* **Longest is not the fallback.** Toward a wall line the diaphragm's own shear grows, so a longer strap can end up worse. Where no length works the sheet shows the best one and fails.
* **Shares**: the strips share the opening's width by depth; its two ends take half its length each. A side with under 1 ft of sheathing takes nothing and the other takes it all.
* **The sub-diaphragm may be blocked where the rest is not** (`block_openings`). It takes the nailing used near the wall lines.
* **The IBC's prescriptive length is shown beside, not checked** (the project coordinator's pick; aj may change it). Conventional light-frame construction, SDC B to E, openings over 4 ft: ties and blocking run at least the opening's own size. IBC 2021 2308.4.4.1 (floors) and 2308.7.6.1 (roofs). For 2024 SES cites 2308.8.4.1 and 2308.11.5.1, worked out from how the rest of 2308 was renumbered and not read in the book, so both are marked `?`.
* **Coil straps only**, cut to run past both corners.

## Checked

* The Canadian Wood Council's worked floor (openings in wood diaphragm): shears and strap forces within 3% on the sums; its own strips differ because it loads the two edges.
* `StrapZone`'s numbers for a force-transfer wall come out of the shared functions.

## Left

* `shearwall::strap_zone` still has its own copy of the equations; it moves onto the shared ones next.
* The other load direction is another run of the sheet.
* No height-to-width limit is put on the sub-diaphragm. SDPWS gives none for this use.
