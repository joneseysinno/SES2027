# 0059 A small learner of our own learns each office's drawings, and the sheets are written in a learnt style

Status: Proposed 2026-12-14
Context: aj: "now that we are starting to read pdfs, is it a good time to
bring in ruvector or similar library to learn how to read different pdfs",
then "if profiles and such will beat ruvector, then should we build our own
learner? smaller more efficient", then "let's start the engine to help in
reading, writing a pdf."

The scanner (ADR 0051, 0052, 0054) reads a set with fixed rules: layer
names, paired-line gaps, title words. Every office draws differently
(Anderson's walls are on `A-FLOR-WALL-CMU`; Rickert's scans throw phantom
12 in "walls" out of schedules). Each time the engineer ticks, retypes or
rejects a find, the graph already keeps the reader's guess (`scan.proposed`)
beside the answer (`scan.is` and the find's status). Those pairs are
labelled lessons that pile up as work is done, and nothing used them.

We will have dozens of sets per office, thousands of finds, not millions.

## Decision

**Build a small learner of our own, `crates/ses-learn`; do not bring in a
vector database or a neural network now.** At this size, counting and
nearest-match beat training a model, explain themselves, run anywhere
(desktop, web, phone: no native dependency), and are deterministic, so they
can be tested with goldens like the calculators. The crate is a port
(`ses_learn::Learner`); a vector index (ruvector) or an ONNX model on the
GPU can stand behind it later without callers changing.

The crate knows no domain (a test keeps domain words out). A **case** is
named numbers, words, the reader's label and confidence, and links
(relation, the other end's label). A **lesson** is a case and the person's
answer. The model:

1. **Reader prior.** The reader's label gets its confidence; the rest is
   shared by how often each answer occurs. "Not there" is a label like any
   other (`reject`).
2. **Tallies (naive Bayes).** Per answer label: each number's mean and
   spread, each word's count; once overall and once per group (office).
   Each number scores how much better it fits the label than everything
   (log likelihood ratio, spread pooled within labels), each word how much
   more often it came with the label; each piece is capped at ±4 and the
   sum is divided by √pieces (the pieces are not independent). An office's
   tally counts as much as the overall one at 20 lessons.
3. **Nearest past case.** Brute force over the lessons: numbers in pooled
   spreads, words by overlap, another office counts as a little farther.
   Close past cases answered alike count on their own, however few lessons
   there are, and the reader's say shrinks while they do: a line rejected
   twice in this office is proposed as rejected the third time.
4. **Pool.** A weighted product: the learner's weight grows with the
   lessons about this kind of guess (half at 15); a little of the reader's
   view is always mixed back in, so twelve lessons never claim 100 %.
   Below 10 lessons in all, only the rules act.
5. **Rules as priors.** Relationships already know things before any
   lesson: an opening sits in a wall (or floor); a foundation wall stands
   on a footing; a footing under a rejected wall is suspect. A broken rule
   multiplies the label's chance by its factor (0.35 to 0.75); it lowers
   confidence and never changes a find on its own. Rules are data
   (`suite_draft::learn::rules`).
6. **Reasons.** Every suggestion names its evidence: the past case it
   looked like ("Like W5 on A-101 (Set two), which was answered reject"),
   the numbers usual for its label (only within one spread of the label's
   average), the telling words, a broken rule.
7. **Least sure first.** Doubt = 1 − (best − second), plus a quarter when
   the learner disagrees with the reader. The review offers those finds
   first, so each check teaches the most (active learning).

**What a find looks like to the learner** (`suite_draft::learn::case_of`):
every numeric prop (thickness, width, length, heights), drawn length and
width, distance to the view's edge and share of the view (schedule rows
and title blocks sit at the edge), the reader's confidence; words for the
source (cad/scan), the reader's label, the mark letter, the storey, the
sheet's discipline letter, the view title's words, text props (exterior,
stud); links to its host's current label and the labels it hosts.

**Reading profiles on the graph.** Space 61 `read_profile` is one office
(name, "ours"); a set links to it with `read.from` (scan, profile). What a
profile has learnt is not stored: the model is rebuilt from every set's
answers when any review changes (a cache keyed by each set's version and
profile link), so it can never disagree with the graph. Learning crosses
projects on purpose (an office's habits are not a project's).

**How a set looks** (space 62 `read_style`, `read.style` (style, scan)):
when a PDF is read, its sheet sizes, text heights (1/256 in bins), pen
widths (1/1000 in bins, weighted by length) and layer names (length and
usual pen) are measured into a `StyleTally`. It is kept because the PDF is
not. A new set is linked to the office it looks like without asking when
likeness ≥ 0.7 and beats the next office by 0.15 (layer names weigh 60 %:
they are an office's fingerprint; text and pens 20 % each); otherwise the
review shows "Looks like Anderson's drawings (83 % alike) [Link]". A
scanned set has no line work and is never auto-linked.

**Writing in a learnt style.** The structural sheets (ADR 0052) are drawn
in a profile's style: text heights snap to its usual heights (within 40 %,
so a note stays a note), and pens map light/medium/heavy (20th, 60th, 95th
percentile by length) onto the sheet's line classes. Which profile: the one
marked "Our own office" if any (structural sheets are our product: read
a few of our own past sets into a profile to teach it our look), else the
set's own office (to match the architect's set it will be bound with).

**Screen.** On the scan review, above the views: the office (pick, new,
or the likely one), how much was learnt, and "Check these first" chips
(least sure). Under each find's reasons: "Learnt: not there (reject)? (61 %)
Like W5 on ..." when the learner disagrees, or "Learnt: agrees (97 %). Like
..." when a past case backs the reader. Nothing is ticked for the person.

## Consequences

* Every check now teaches. The more sets from an office, the fewer finds
  need fixing; a new office starts from the rules and the overall tally.
* Explainable and testable: `ses-learn` has goldens
  (`crates/ses-learn/tests/goldens/suggestions.json`; record changes with
  `SES_GOLDEN_UPDATE=1 cargo test -p ses-learn` and say why).
* Deleting a set deletes its measured style and forgets its lessons (they
  were its finds). A "keep lessons after delete" switch can come later.
* Not yet learnt: layer name → meaning per find. The reader does not
  record which layer a find's lines came from; once it puts a `layer` prop
  on wall finds, the tallies learn "A-FLOR-WALL-CMU means wall" with no
  change here (layer words are just words). Same for line weight per find.
* The learner gives a second opinion only; it does not change what the
  reader proposes or builds. A later step can let a sure, agreeing learner
  raise the reader's confidence (so "Tick all 80 % sure" covers more), and
  let profiles carry layer names the reader should treat as walls.
* Scale path: if lessons reach hundreds of thousands, or raster scans need
  a trained detector, an ONNX model or an embedding index plugs in behind
  `ses_learn::Learner`; the profiles, lessons and screens stay.
* Pages as graphs (lines, arcs, text as nodes; touching, parallel, labels
  as edges) is the natural next feature source, and fits graph-first: a
  wall is a pattern in the page graph, not pixels.
