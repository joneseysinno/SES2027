# 0051 Drawings read from a PDF, scanned or CAD, become checked finds, then things

Status: Proposed 2026-12-14
Context: aj: "often times we will get a pdf of a design that are just
images. We need to be able to scan those images and build the building from
that, and from vectors if they came from a CAD program. The scanner will
detect diaphragms, walls, openings in walls, foundation walls and footings.
The user should be able to easily click a check box if the scanner was
correct, or change to the appropriate structural type if it was incorrect."

ADR 0016 read CAD PDFs only (lines and layers) and proposed interior walls
to a floor's framing. It left raster scans, footings, foundation walls and a
review screen for later, and it wrote into `ses_building` parts, not into
the system core (ADR 0037), where a building is things placed by
relationships.

## Decision

**One reader for both kinds of drawing.** A scanned page is turned into the
same strokes a CAD page has, then read by the same wall-pair reader
(`ses_plan_read::raster`). Pure Rust, no OCR or ML dependency:

1. Decode the page's biggest image (DCT through `image`, Flate, CCITT G3/G4
   through `fax`; JBIG2 and JPX are refused with a note).
2. Otsu threshold to ink.
3. Deskew: projection profiles at -3..3 deg (0.1 then 0.01 steps); the
   angle with the sharpest row histogram wins (scans are rarely square).
4. Horizontal and vertical ink runs become bars (min 0.04 in at the scan's
   dpi). A bar thicker than 0.035 in gives two faces (a poché wall).
   Broken bars are mended; bars made of short runs with gaps are dashed.
5. Bars become strokes on three made-up layers: `SCAN-SOLID`,
   `SCAN-DASHED` (hidden footings, joists) and `SCAN-MARK` (frame and
   border lines longer than 60% of the page, kept out of clustering).

Without CAD layers, the wall reader is stricter in scanned mode: each wall
line takes one partner (the most common thickness, then the longer run),
glass drawn inside a thicker wall is a window, unmarked gaps 1.5 to 16 ft are
proposed as openings, and only wall groups with at least two walls and a
quarter of the biggest group's length are kept (schedules, title blocks and
details drop out). A text layer, if the scan has one (OCR'd PDFs), is used
for titles and scales the same as CAD.

**A takeoff, not a building.** `ses_plan_read::takeoff` names what each plan
view shows as finds: key (`D1`, `W3`, `W3.O1`, `F2`, `P1`, `S1`), a proposed
kind path from the kind library, a confidence, a one-line why, the shape (ft
from the view's south-west corner), the host find and props (thickness,
stud, width). Rules are plain and explainable: a wall on a foundation view
that is exterior or 7 in and thicker, or that has footing lines on both
sides, is a stem wall; footings come from FOOTING layers or dashed lines
joined under a wall; small squares are pads on the foundation and posts
above; ELECTRICAL/PLUMBING and untitled CAD views (elevations) are skipped.

**Review on the graph.** A drawing set is a node (`scan`, 52) linked to the
project; views (`scan_view`, 53) and finds (`scan_find`, 54) hang from it.
The kind is never a field: `scan.is` links the find to the kind's node in
the kind library, and `scan.proposed` keeps what the reader said, so
"change to the right structural type" is a relink, and the reader's hit
rate can be counted later. Ticking a find links `scan.checked_by` to the
person. Status (unchecked, confirmed, rejected) is a byte on the find. One
`?version=` on the set guards the whole review.

**Build only what a person ticked.** `POST .../scans/{id}/build` makes one
`takeoff` thing under the project root and places the confirmed finds as
things by dimensions, never coordinates:

- a diaphragm per storey, stacked on the one below's top face (gap = storey
  height);
- footings on the lowest diaphragm's bottom face; a stem wall on its
  footing's top face; other walls on their diaphragm's top face;
- openings on their wall's front or right face (along, head height);
- floor openings and posts on the diaphragm's top face.

Heights the drawing does not give (9 ft walls, 8 ft stem walls, 6'-8" heads,
10 in footing depth) are props marked `*.assumed`. Each built thing carries
`scan.key` and `scan.sheet`, and `scan.made` links the find to it, so a
rebuild keeps the same thing ids (checks and sheets on them survive) and
removes things whose finds were unticked. Deleting a set keeps what was
built.

## Consequences

- The app still knows no domain: the reader proposes kind paths, and the
  dropdown lists the library's kinds, so a crane-mat library's kinds show up
  without code changes. Only the reader's rules are building-flavoured.
- `building.kind` gains faces (top, bottom, sides) on support, foundation,
  floor, roof and wall so openings and footings have something to sit on,
  and a `takeoff` kind (level system).
- Non-square plans: walls at an angle are listed but not built (no rotated
  places yet). Curved walls are not read.
- Scale comes from the view's scale text; a scan with no readable scale and
  no text layer uses the page's own scale (1/4" = 1'-0" assumed, noted).

## Not yet

- OCR for scans without a text layer (titles, scale, wall tags). A local
  model through a `PlanDetector` port (ONNX on the GPU) can replace or vote
  with the rules later; finds and the review screen stay the same.
- Calibrate scale by clicking a dimension on the picture.
- Angled walls, roofs from roof plans (pitch), beams and headers from
  framing sheets, JBIG2 images.
- Feeding built walls and diaphragms to the member sheets (ADR 0049).
