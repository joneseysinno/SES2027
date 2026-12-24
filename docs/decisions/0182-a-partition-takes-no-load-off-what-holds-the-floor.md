# 0182 A partition takes no load off what holds the floor

Date: 2026-12-24. Status: accepted; the bearing rule waits for the engineer to confirm it.
Builds on 0110 (loads read from links) and 0144 (bearing system), 0180 (verify).

## Why

A roof or floor drawn in the 3D window is linked to every wall it touches. Its load was shared half way to the next of them, whatever that wall was. A partition near a beam took up to half of that side off the beam, and a wall a few feet long did so along the beam's whole length. The size list for that beam or post, and the sheet Verify starts for it, then came out too small.

## Decided

- **A wall takes load off other supports only when it surely bears:** it is in the project's bearing system (the Bearing button in the 3D window), or it is the outermost wall under that roof or floor, within 12 in. Beams and columns always count, because someone drew them to hold something.
- Any other wall may be a partition. It still gets its own share, so it is not underloaded if it does bear.
- What is left out is said on the member's loads: which walls were passed over, and to click Bearing on one that holds the floor.
- A support counts only where it stands opposite. The width a member carries is the most found anywhere along it, and it is used for all of it.

- Verifying a wall puts it in the bearing system only when it surely holds something up: a beam, a wall or set framing is on it, or it is the outermost one. For another wall, Verify says to click Bearing.

This errs on the heavy side. An interior bearing wall nobody marked gives its neighbours more load, never less.

## The assumption to confirm

The outermost wall under a roof or floor bears, even when nobody said so. If a floor runs past its outermost wall to a support that is not drawn, that wall still counts.

## What it touches

- The loads and the size list of beams and posts in the 3D window, worked out each time they are shown.
- Sizes a person kept there from the old list. When the load on one changed, its Size panel says "What bears on it changed since these were kept: check them again".
- Sheets that Verify started from the 3D window. When the load on one changed, its member says "What it carries changed and its sheet has not run since. An engineer has to verify it again." Verifying it runs the sheet again.
- Not the sheets started from a drawing set, or by hand in Analysis: the first use the set's own takedown (0164), and the second use what was typed.
- A partition verified before this change stays in the bearing system, and so still takes load off its neighbours, until someone takes it out.

## Not done

- The thickness or material of a wall does not make it bearing here, unlike in a drawing set.
- A column still counts along the whole length of what is beside it.
- A floor drawn by hand has no span direction, so a rectangle of walls is loaded both ways.
