# 0208 Outside walls bear, and inside walls bear when they are marked

Date: 2026-12-25. Status: accepted (aj: "Only walls marked load bearing", then "outside walls should all be bearing. They all will have out plane forces for sure").
Replaces the bearing rule of 0182; its other parts stand.

## Why

0182 let a wall take load off its neighbours when it was in the bearing system or was the outermost wall under a roof or floor, and asked the engineer to confirm that. Three things did not fit the answer. The outer wall of a house with a porch, or in the notch of an L, is not the outermost one under its roof. Framing that says which way it spans counted every wall it touched as bearing, partitions too, and so did the structural sheets for walls drawn by hand. Verify put a wall in the bearing system because something stood on it.

## Decided

- **Every outside wall bears. An inside wall bears when it is marked:** it is in the bearing system (the Bearing button). For a wall drawn from a set, the Bearing tick on the PDF check decides, or the bearing system.
- **An outside wall** has no other wall of its storey in front of one of its faces, for at least half its length (`drawn/bearing.rs`).
- A foundation wall is never a partition: it bears when a floor or a roof is on it, or as its set says.
- One list, `bearing_walls`, is used by the loads in the 3D window, by framing with a span there, by the structural sheets, and by Verify.
- An inside wall nobody marked still gets its own share of load, but takes none off the others, and the loads say so. On a sheet it is not drawn as bearing. Framing with nothing bearing under it gets a CHECK note there.
- Verify puts outside and marked walls in the bearing system. For another wall it says to click Bearing or Lateral.

## What changes in a project

Beams, posts and walls beside an unmarked inside wall may carry more than before, where framing touches that wall. A wall inside a roof's edge, like one behind a porch beam, now takes its share off its neighbours. Anything verified whose load changed asks to be verified again.

## Not done

- An outside wall that faces another wing over a court, or a wall between a house and a lower garage, is not found: mark it. Until then its neighbours carry more, not less.
- When only part of a building is drawn, an inside wall can look like an outside one. Draw the outside walls first.
- Wind on the face of an outside wall is still typed on its stud sheet.
