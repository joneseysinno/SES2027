# 0143 A holdown's uplift comes from the shear wall check

Status: Accepted 2026-12-23 (aj: "get er done", to having the shear wall
check fill in the uplift; follows ADR 0135, 0091 and 0049).

Context: the holdown and strap tables marked the smallest product that holds
the uplift, but the uplift was typed. The shear wall sheet already works it
out. Nothing on screen joined a sheet to a drawn wall, and a new sheet starts
with example loads, whose tension looks as real as any other.

## Decision

* **One link.** A wall and its check are joined by `check.of` alone (role
  `wall`), the edge the member sheets use. No second link is kept, and no
  uplift is saved: it is read each time the model is.
* **The seam is `ses_ports::WallChecks`**: what a wall's sheets say, start a
  sheet, link one, take one off. Analysis answers, drafting asks.
* **The uplift at a wall's foot is its own check's holdown tension and that of
  every wall stacked above it** (`drawn::uplift`), since the end posts carry
  it down. Each upper wall adds v times the height its sheets do not count:
  the depth of the floor under it.
* **All or nothing.** With one wall unchecked there is no total, and the panel
  names the wall. A sheet with the example loads, or none, counts as not
  checked. A wall that reaches past the one below is not added up: its pull is
  not at that wall's ends.
* **A typed uplift is the one used.** When it is less than the checks ask, the
  detail says so.
* **It can be settled from the detail.** The panel shows each wall's part, opens
  its sheet, starts one (length and height read from the wall, loads left at
  nothing), or takes a sheet the project has. In the Details tab the table is
  opened on the most any place asks.
* The wall prototype's check now reads the wall's length and height, as the
  shear wall type already did. Projects keep the prototypes they have.

## What an engineer should know

* A sheet's story shear must include the shear from the stories above, as on
  any shear wall sheet. The uplifts are added, not the shears.
* Each sheet gives the larger of its wind and seismic tension. Adding stories
  governed by different loads is on the safe side.
* A sheet's tension uses the whole length of the wall as its arm. The
  distance to the holdown's bolt is a little less; that is the sheet's
  method, not changed here.
* The sheet's dead load is taken off by the sheet. Dead load beyond what a
  story needs is not carried to the story below.

## Not yet

* Both ends get the same uplift, and holdowns at openings inside a segmented
  wall are named but not drawn.
* Offset walls, and walls over a beam, are worked out by hand.
* Membership of a lateral system (ADR 0144) does not yet make the checks.
