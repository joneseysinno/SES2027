# The design-code library

SES holds building codes as a graph (plan: [CODE_GRAPH_PLAN](../CODE_GRAPH_PLAN.md),
decision: [ADR 0006](../decisions/0006-design-codes-in-the-graph.md)). Ten
editions are loaded today:

| Standard | Editions | In depth |
| --- | --- | --- |
| ASCE/SEI 7 | 7-16, 7-22 | Ch. 1-4, 7 snow, 11-12 seismic, 20, 26-30 wind, 32 tornado (7-22) |
| ACI 318 | 318-19 | Ch. 5-7, 11, 13, 19-22, 24, 25 (all the retaining wall / foundation / beam clauses) |
| AISC 360 | 360-16, 360-22 | B3, B4, D2, E3, F2, G2, H1, J2, J3 |
| AWC NDS | 2018, 2024 | Ch. 2-4, Supplement Table 4A |
| AWC SDPWS | 2021 | 4.1-4.3 (diaphragms, shear walls) |
| IBC | 2021, 2024 | 1605, 1806.2, 1807.2.3 (what SES cites) |

Every other chapter is outlined (number and short title), so a calc can cite
it and a later pass can fill it in.

There is no NDS 2021. IBC 2021 adopts **NDS 2018** with SDPWS 2021, so NDS
2018 is the edition NDS 2024 supersedes here. The adoption bundles say which
editions go together (`codes/adoptions.code`): IBC 2021 = ASCE 7-16, ACI
318-19, AISC 360-16, NDS 2018, SDPWS 2021; IBC 2024 = ASCE 7-22, ACI 318-19,
AISC 360-22, NDS 2024, SDPWS 2021.

## Where it lives

* Source: one file per edition in `crates/ses-codes/codes/*.code`, in a line
  format made to be checked against a printed copy (`outline.rs` documents it).
* Graph: `ses_codes::seed_document` writes it into space 21 at server start
  (a stamp skips the write when nothing changed). Nodes: edition, provision,
  formula, lookup, symbol, quantity, bundle. Edges: `code.contains` (the
  document tree), `code.interior`, `code.uses` (typed ports), `code.supersedes`
  (with the computed port diff), `code.withdraws`, `code.adopts`.
* Readers: `CodeIndex`, `document::{parent, children, predecessor}`,
  `resolve::resolve` (a calculator's citation to a provision in a frame),
  `diff::{supersessions, withdrawn}`.

## Rules

* **No code text.** Numbers, short paraphrased titles, and our own encoding of
  the math. Tables are only the coefficients calculators need.
* **Every equation carries golden cases** (`golden` lines), evaluated by the
  test suite. An encoding with a failing golden is not admitted.
* **Diffs are computed, not typed.** `was` and `gone` record renumbering and
  withdrawals; which ports an equation gained or lost comes from comparing
  the two encodings.
* **`?` means unverified.** [verify.md](verify.md) is generated from the
  files and lists every flagged item. Check one, drop its `?`, re-record with
  `SES_CODES_UPDATE=1 cargo test -p ses-codes verify`.
* **Calculator citations must resolve.** `ses-calcs` fails if a calculator
  cites a provision of a held standard that the library lacks.

## Findings from loading the library (for aj)

The cross-checks in `crates/ses-calcs/src/crosscheck.rs` compare the
calculators' own tables with the library. Agreeing: Table 1.5-2 Ie (both
editions), Table 4.3-1 residential live loads, NDS Table 2.3.2 load duration
factors. Disagreeing (pinned by tests, not changed):

* **F1 Snow is 7-16 under a 7-22 label.** `ses-criteria` computes
  pf = 0.7 Ce Ct **Is** pg and the minimum as Is·pg up to 20 psf, then 20 Is,
  folded into pf with `max`. ASCE 7-22 removed Is (risk-targeted ground snow),
  and its minimum (7.3.3, was 7.3.4) is pm = pg up to pm,max by risk category
  (25/30/35/40 psf, to verify), as a separate load case.
* **F2 Seismic combination snow factor.** The strength set has
  1.2D + 1.0E + f1 L + **0.2S** cited as 2.3.1 (5). ASCE 7-22 combination 6
  (in 2.3.6) uses **0.15S**; the "(5)/(6)/(7)" numbering is the ASCE 7-10 one
  (7-16 and 7-22 list 0.9D + 1.0W as combination 5 and move seismic to 2.3.6).
  The ASD seismic combination 9 snow term also changed in 7-22 (value to verify).
* **F3 Wind (no calculator yet).** In 7-22 Kd leaves qz (Eq. 26.10-1) and
  enters the pressure equations (27.3-1, 28.3-1, 30.3-1), and Kz uses 2.41 with
  new terrain constants. The library holds both editions, so a wind calculator
  can be written against either frame.
* **F4 NDS Table 4A tension size factor.** `ses_wood::tension_size_factor`
  gives 1.5 for 2x6 and 2x8 and 1.4 for 2x10 and 2x12; the library's Table 4A
  row gives 1.3, 1.2, 1.1, 1.0. Worth checking against the supplement.
