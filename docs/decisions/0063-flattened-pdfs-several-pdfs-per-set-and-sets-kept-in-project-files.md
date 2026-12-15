# 0063 Flattened PDFs read by line weight, several PDFs read as one set, and every PDF read is kept in the project's files

Status: Proposed 2026-12-15
Context: aj, on the desktop app: "our pdf reader is not reading the pdf.
claims that there are no plans available. also i would like to be able to
enter multiple pdfs into the reader to give the reader more information",
then "when a pdf is loaded, it should also be saved in the project
files--auto tag as drawing set, and project code".

## What was wrong

The CAD reader (ADR 0016, 0052) finds walls by layer: a layer named for
walls (`A-WALL`, `A-FLOR-WALL-CMU`) or, failing that, a layer whose lines
run in pairs a wall's thickness apart. A PDF that went through a print
driver, or was flattened in Bluebeam or Acrobat, has no layers at all:
every line is on one. Then nothing is named for walls, the one layer holds
dimensions, furniture and hatching as well as walls so it is not "mostly
pairs", and the reader answered "No plan views were found". Printing the
Anderson and Rickert sets through a print driver (no layers, same pen
weights) reproduced it: 0 plans each, against 2 and 7 from the CAD export.

## Decision

**No layers: read the walls by pen weight.** When a CAD sheet has at most
two layers, or none of its layers holds walls, its lines are split into
layers by line weight (`0~0.36pt`) and the pair test runs on those. Walls
are the heaviest weight whose lines run in pairs (lighter pairs are
dimension strings, casework, hatching). Heavier lines inside the walls'
reach join them (some offices pen exterior walls heavier); heavier lines
outside it are the border and title block. With no door or window layers
either, gaps are read the way a scan's are (a gap in a wall line is an
opening; lone pairs are left out). The view says so in its notes. The
flattened Anderson set now reads both plans; the flattened Rickert set
reads 6 of its 7 (its roof framing plan needs the joist layer).

**No plan titles: keep the walls anyway.** When no titled plan is found in
the whole set (text exported as lines has no words to read), each group of
walls is kept as "Plan on <sheet>", with a note to reject it if it is an
elevation or a detail.

**Say why.** When still nothing is found, the error counts the pages drawn
in lines, the pages that are pictures and the near-empty ones, instead of
one sentence for every case.

**Several PDFs are one set.** `ses_plan_read::read_sets` reads every page
of every file together, pages numbered on through the files, each view
naming its file. So plans in one file line up with plans in another, and
the levels, pitches and elevations in one give heads and sills to the
openings on the plans of another. On the review screen you can pick
several PDFs at once to start a set, or add PDFs to a set with "+ PDF"
(`POST /api/draft/scans/{id}/pdfs?file=&version=`). Adding re-reads the
earlier PDFs with the new one: the new file's plans join the set as new
views; earlier views keep every check; their finds take heads and sills
the new elevations give (props they did not have); the set's facts are
the union of what all files say. A PDF with no plans (elevations only) is
fine; it adds what it says. The same file name twice is refused.

**Every PDF read is kept in the project's files.** A new port,
`ses_ports::ProjectFiles` (`keep`, `bytes`), is implemented by the library
suite (ADR 0053) and handed to drafting with `DraftService::with_files`.
Each PDF read is kept on the project tagged "drawing set" and the
project's code (both on the document and on the project's filing), and the
set links to it (`scan.from`, attrs `order`, `name`). The same bytes kept
twice are one document. Adding a PDF to a set reads the earlier ones back
through the same port. A server with no library (tests) still reads; the
PDF is just not kept, and the set lists it without "in the project's
files".

**Wall finds carry their layer and pen weight** (`layer`,
`line_weight_pt`), so the learner (ADR 0059) learns each office's layer
names; "(none)" for a flattened PDF.

## Records

`ScanRec` n(5) files: (name, pages) in order. `ViewRec` n(9) file. Both
optional, so sets read before this open as they were. No new graph
spaces.

## Not done

- No OCR: a scan, or titles drawn as lines, still has no words.
- A flattened sheet has no joist, footing or beam layers, so structural
  plans on it read only their walls.
- Removing one PDF from a set; re-reading a whole set from its files.
- Not clicked through in the desktop app (no GTK in the build container).
