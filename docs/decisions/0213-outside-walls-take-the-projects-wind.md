# 0213 An outside wall's studs take the project's wind

Date: 2026-12-26. Status: accepted (aj, asked whether SES should fill in the out-of-plane wind on outside walls from the project's wind criteria: "Yes").
Builds on 0074 (the C&C wind sheet), 0154 (the stud sheet), 0180 (Verify) and 0208 (outside walls).

## Why

Verify started a stud sheet for a bearing wall with no wind on its face, and the engineer typed the wind on each one. The stud sheet can already follow a block of the wind sheet, at the area of its own studs and kings.

## Decided

- **Verify puts the project's wind on the stud sheet of an outside wall:** components and cladding (ASCE 7 Ch. 30), zone 5, as strength. The sheet reads it again whenever it runs.
- Nothing links a drawn wall to a typed block of the building yet, so the sheet follows **the part with the most wind** (`WORST_BLOCK`): each end of the pressure line is the most of any part that is not a porch. The engineer can pick the wall's own part, or zone 4, on the sheet.
- If one part has no wall wind (over 60 ft), or no building sizes are entered, no wind is filled in, and the sheet says so. Verifying again fills it in once it is known.
- A wind an engineer typed stays.
- An outside wall and an inside wall no longer share a stud sheet.
- A stud sheet with no SDS says that, instead of saying that its studs do not work.

## Not done

- Inside bearing walls: the 5 psf is still typed.
- An outside wall SES does not recognize (0208) gets no wind, and its sheet says it has none.
- Wind on headers across their weak way, and wind on posts.
- Whether zone 4 would do for a wall away from corners.
