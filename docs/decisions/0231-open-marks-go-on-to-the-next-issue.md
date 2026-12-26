# 0231 Open marks go on to the next issue

Status: Proposed 2026-12-26 (phase 5 of the markup plan: "a new issue of a
sheet carries its open marks forward"). Extends 0203 and 0230.

Context: marks stay with the edition they were made on, as its sheets may
differ. So a new issue of a set starts clean, and a question still open on the
last one is out of sight just when the answer should be on the new sheet.

Decision:

* **SES offers, a person carries.** The sheet screen says how many open marks
  of earlier issues are not on this one. Nothing is carried unasked: an issue
  may be filed by mistake, or be for another purpose.
* **Open and answered marks go.** Those with no status, such as beam tags, go
  if asked for. Resolved ones stay behind.
* **A carried mark is a new record, linked to the one before**
  (`mark.from`). It keeps who drew it and when, its status, person and
  replies. The earlier issue keeps its own as they were, so both can be read
  as they stood. Its history runs on through the issues. The id comes from the
  mark and the edition, so two people carrying at once make one.
* **A sheet is found by its number**, where only one sheet of each set reads
  as that number, and else by the words it shares with the old one.
  A sheet SES does not find is listed, and a person may say which it is.
* **A mark goes where its part of the drawing is now.** The words round it that
  stand once on each sheet say how far that part moved. The lines and words
  under it are then compared.
* **Where the drawing changed, or SES cannot tell, the mark says so** until
  someone moves it or says it still fits. That is where an answer may
  already be drawn, or a question no longer asked.
* **Scales go too**, for a sheet with none yet that states the same scales.
* A mark the new PDF has in it already is not carried: it comes in from
  the PDF (0226).

Consequences:

* On scans there are no words or lines to read, so every mark on them is one to
  look at.
* A sheet plotted at another size is not rescaled: its marks are to be placed
  by hand.
* A change made on the earlier issue after its marks were carried does not
  follow.
* What changed on a sheet where nobody made a mark is not reported. The same
  comparison could show it.
