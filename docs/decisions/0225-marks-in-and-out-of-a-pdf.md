# 0225 Marks come in from a PDF and go out in a copy of it

Status: Proposed 2026-12-26 (phase 4 of the markup plan: "import reads the
annotations already on a PDF and turns them into marks people can edit";
"export writes the marks as standard PDF annotations"). Extends 0199, 0220.

Context: aj's three sets carry 161 annotations from Bluebeam and one other
program. A sheet drew them as part of the picture, so nobody could change
them in SES, and SES's marks could not leave it. Another office opens the PDF
in Bluebeam.

Decision:

* **Bringing in is asked for, once, for a whole PDF.** The sheet says how many
  marks the PDF has and offers to bring them in. All of them arrive in one
  step. The filed PDF never changes.
* **A brought-in mark is an ordinary mark** with its own history. It also
  keeps who drew it, as the PDF says, and that person is shown as its author.
  `mark.by` names who brought it in, because only that person was signed in.
* **Its id comes from where it was**: filing, edition, page and its name in
  the PDF. Asking twice makes nothing twice, and a mark changed or removed
  here stays so.
* **It looks as it did.** `Look` holds what SES's own tools do not offer:
  height and turn of words, their color, a fill, dashes, a cloud round a note.
* **A box grouped with one short numbered word is a beam tag** (0220). Other
  groups come in as their parts. A drift stays a triangle and words, since
  its drawn length may not be the length it states.
* **What SES cannot draw stays in the picture** and is named to the person:
  stamps, area measurements, replies, attachments. CAD's hidden text helpers
  and links are left without a word.
* **A page with brought-in marks is drawn without the PDF's copy of them**
  (`?bare=true` on a tile), or each would show twice.
* **A sheet with no scale takes the one its marks were measured at**, when
  they all agree. Where people had set another scale, the mark says what the
  PDF read.
* **Going out makes a copy**: the original's bytes, then what is new, as the
  PDF format allows. Marks are lines, polygons, ink and typed words that
  Bluebeam and Acrobat can change. A symbol is a group of them, not a stamp.
* **SES's own record of each mark goes with it** (`SESMark`), so a symbol
  comes back with its values. It counts only while its annotations are as SES
  wrote them, or were only moved. After any other change the annotations
  are read afresh: the other program had the last word.

Consequences:

* `SESMark` is data from a file, so it passes the same checks as a mark from
  a screen.
* Words are in Helvetica and arrows are straight. A callout's bend and its
  typeface are lost on the way in.
* A brought-in cloud that is not a rectangle becomes a plain outline.
* Reading a large PDF takes a second or two, so the last two are kept as read.
* A copy marked up elsewhere comes back as a new edition (0203). Its marks do
  not find the ones they were made from.
* A PDF locked with a password can be marked in SES, but its own marks cannot
  come in and no copy can be saved.
