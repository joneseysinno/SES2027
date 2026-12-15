# 0066 The audit sheet is a textbook of the theory behind each calculator

Status: Proposed 2026-12-15 (pilot: wood beam)

Context: ADR 0046 made the audit sheet a peer-review form: reviewer
columns, review cycles, a four-point grid per step, a comment log and a
seal box. aj (2026-12-15) said that misread what was wanted. The audit
document should be the most detailed of all the sheets: a full report of
where the science, theory and physics come from, with free body diagrams,
explanations of why SES does it this way, and boxes to tick each source
once it has been checked by hand. It is a "textbook" of commentary and
examples aj can verify from, and after verification it becomes teaching
material for users. The office's textbooks: Roark's Formulas for Stress and
Strain (8th), Wight, Reinforced Concrete: Mechanics and Design (7th),
Breyer, Design of Wood Structures (7th), McCormac, Design of Reinforced
Concrete.

Decision:

* A new crate, `ses-book`, holds each calculator's book. A book is topics;
  a topic has key equations, text in parts (the idea, the derivation, why
  SES does it this way, assumptions, where it stops applying, checking it
  by hand), the sheet steps it explains (title prefixes), the method's
  pictures it draws (view ids, so the load diagram and the shear / moment
  diagrams are its free body diagrams), and cites.
* The release ships books as `.book` text (`crates/ses-book/books/`),
  imported into the graph at server start once per release (a stamp), the
  same way as the code library. Books, topics and textbooks are
  content-addressed nodes in space 63 `BOOK_ITEM`. Structure is edges:
  `book.has` (book, topic) and `book.cites` (topic, source). A code cite is
  an edge to the provision node in the code library, so "which topics rest
  on NDS Eq. 3.3-6" is a walk; a textbook cite is an edge to the textbook
  node with `at` (chapter or named table) and `claim` (what it should
  support) attributes.
* Verification is on the graph, not in a payload: a mark is a small CBOR
  record in space 64 `BOOK_MARK` (when, who, agrees / does not agree /
  cleared, a note, and the hash of the topic text) tied to the topic and the
  person by one `book.verifies` edge whose `point` names the cite, the
  derivation or the worked example. Marks are never edited; the newest per
  point is its state. When the topic text changes, older marks show as
  stale until checked again.
* Nothing invents a page number. Textbook cites name a chapter or a named
  table and carry `?` until checked against the office copy; they print
  "verify location". Code cites must resolve in the code library (test).
* The print ("Audit textbook" on every sheet) puts the sheet's own worked
  steps, with SES's arithmetic re-check, under the topic that explains them,
  so each topic has a worked example in this calculation's numbers. Steps no
  topic explains are listed at the end with paper boxes. A sheet whose method
  has no book yet prints that list only. The reviewer sign-off form is gone.
* Analysis › Textbook lists the books with their progress and shows one
  book with a box per point (engineers mark; everyone reads).
* `ses-report/tests/textbook.rs` fails when a golden step of a method with
  a book is explained by no topic.

The wood beam book (12 topics) is the pilot. Writing it found one point for
aj: the beam uses the ASCE 7-16 ASD snow factors (1.0S, 0.75S) while it
cites ASCE 7-22 2.4.1, which writes 0.7S and 0.525S for strength-level
snow. That is consistent with today's snow load (7-16 method, finding F1 of
the code library) but must change with it.

Consequences: a new book is a `.book` file added to `ses_book::SOURCES`;
no code. Topics can be rewritten freely: the graph keeps the old text as
revisions and old ticks go stale. Next: books for the retaining wall
(Wight, McCormac, ACI 318-19), the concrete beam and column, the wood
column, the shear walls and the diaphragm; then the book as reading in the
app for users once aj has verified it.
