# 0190 A PDF set is checked on its sheets, in the 3D window

Status: Proposed 2026-12-24 (aj: "right now we have several different windows to create the model. let's combine them into 1 window--read pdf in 3d viewport etc"). Extends 0103, 0173, 0178 and 0187.

Context: a set read in the window hung there, but going over what was read meant leaving for a flat screen. What was put right there did not reach the model: proposing again kept the shape first read.

## Decision

* **The check is a mode of the 3D window** (`check-<set>`). The camera turns square to the sheet and the check's own plan lies exactly over it, on every frame, so a sheet is zoomed, moved and turned like the model. Every tool works there: right, not there, move, add, split, join, kinds and sizes, several at once, more PDFs and pictures, propose structure, and the comparison with the architect.
* **One screen, two layouts.** The check's state and tools are the ones it had; only where they sit differs. The flat layout stays for the structural sheets until they are drawn from the model (step 4 of the plan).
* **Done puts the check in the model.** What was corrected is drawn again in the systems and assemblies it was in, what is not there goes, what was added is drawn. **What an engineer verified is never moved by a sheet**: it is left and named.
* **See it standing** does the same, then tips the sheet back and shows what stands on it.
* **A PDF or a picture is read from the same command** and opens to be checked.
* **Two fingers** zoom and move the sheet and the model on a touch screen.
* `/drafting` goes on to `/drafting/model`, so opening a set does not start the GPU again.

## Consequences

* A sheet that has not been hung lies lined up with one that has, else on the ground, until the check is put in the model.
* A thing moved by hand in the model goes back to its sheet only when its find is corrected after that.

## Not done

* Elevations and sections hang in the model but are not checked there; what they say is in the notes, as before.
* The structural sheets are still their own screen, drawn from the takeoff.
