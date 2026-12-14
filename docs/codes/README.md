# The design-code library

SES holds building codes as a graph (plan: [CODE_GRAPH_PLAN](../CODE_GRAPH_PLAN.md),
decision: [ADR 0006](../decisions/0006-design-codes-in-the-graph.md)). Ten
editions are loaded today:

| Standard | Editions | In depth |
| --- | --- | --- |
| ASCE/SEI 7 | 7-16, 7-22 | Ch. 1-4, 7 snow, 11-12 seismic, 20, 26-30 wind, 32 tornado (7-22) |
| ACI 318 | 318-19 | Ch. 5-7, 11, 13, 18 (special structural walls: 18.2.5–18.2.6, 18.7.5.3–18.7.5.4, 18.10.2–18.10.6, plus 21.2.4), 19-22, 24, 25. Coupling beams (18.10.7), wall piers (18.10.8) and the rest of Chapter 18 are titles only. |
| AISC 360 | 360-16, 360-22 | B3, B4, D2, E3, F2, G2, H1, J2, J3 |
| AWC NDS | 2018, 2024 | Ch. 2-4; Supplement Tables 4A (DF-L, Hem-Fir, SPF, every grade, size factors), 4B (Southern Pine, every grade by width), 4C (MSR), 4D (timbers: beams and stringers, posts and timbers), 5A (the glulam rows the sheets use) |
| Maker SCL | Weyerhaeuser TJ-9020 (Mar 2024), Boise Cascade ICC-ES ESR-1040 (2023) | Microllam LVL, Parallam PSL, TimberStrand LSL; VERSA-LAM grades Boise sells. Maker literature, not codes: each is an edition so its rows can be checked like any table |
| AWC SDPWS | 2021 | 4.1-4.3 (diaphragms, shear walls); unit-shear and Co tables are the calculator subset, still flagged |
| IBC | 2021, 2024 | 1605, 1806.2, 1807.2.3 (what SES cites) |
| Utah IBC amendments | 2021, 2024 | 1613.1.1 snow in effective seismic weight |

Every other chapter is outlined (number and short title), so a calc can cite
it and a later pass can fill it in.

Maker documents load like editions (`weyerhaeuser-tj-9020.code`,
`boise-esr-1040.code`): one `tab LVL` / `tab PSL` / `tab LSL` per product
family with a `product -> Fb Ft Fc Fcp Fv E Emin Gs SG n rho beam col` lookup.
`ses_wood::beam::products` lists every such row as a product, so a new maker or
grade is a library edit. E is true (bending) E and Gs the shear modulus; the
sheets add shear deflection. See ADR 0061.

There is no NDS 2021. IBC 2021 adopts **NDS 2018** with SDPWS 2021, so NDS
2018 is the edition NDS 2024 supersedes here. The adoption bundles say which
editions go together (`codes/adoptions.code`): IBC 2021 = ASCE 7-16, ACI
318-19, AISC 360-16, NDS 2018, SDPWS 2021; IBC 2024 = ASCE 7-22, ACI 318-19,
AISC 360-22, NDS 2024, SDPWS 2021. Utah IBC amendment editions stay in the
library for browse; the live frame overlays the matching Utah Chapter 16
amendment onto the plain IBC adoption when the site is in Utah, so
§1613.1.1 overrides ASCE snow in W without a separate code pick.

## Where it lives

The **database is the master copy** ([ADR 0007](../decisions/0007-code-library-database-is-master.md)).

* **Stored:** space 21 of the ledger. Nodes: edition, provision, formula,
  lookup, symbol, quantity, bundle, release stamp (compact CBOR). Edges:
  `code.contains`, `code.interior`, `code.uses` (typed ports),
  `code.supersedes` (with the computed port diff), `code.withdraws`,
  `code.adopts`, `code.scope`, `code.denotes`. Every id is a content address
  (`ses_codes::ids`): "ASCE 7-22 §7.3" has the same id on every install.
* **Imported:** a release ships as `crates/ses-codes/codes/*.code`, built
  into the binary. `seed_document` imports it once (the stamp skips it
  after that) and writes only what differs, so a corrected value is a new
  revision of the same node and the ledger keeps the old one. The built-in
  starter library (`library.rs`) only fills gaps; it never overwrites.
* **Read back:** `master::load_catalog` rebuilds the whole library from the
  records and edges. A test imports the release, loads it back and checks
  that exporting both gives identical text, so nothing is lost.
* **Higraph:** `higraph::CodeHigraph::read` asks the graph for a higraph
  (infinite-db-reader, inside `ses-graph`): edition ⊃ chapter ⊃ section ⊃
  provision ⊃ formula/table as nesting, adoption bundles and notation as
  membership regions, uses/supersedes/withdraws/denotes as links. It answers
  "is this in force under IBC 2024", "what is in 7-22 §26", "who reads f′c",
  "what replaced this" and checks the structure while it reads.
* **Written out:** `export::export` writes the library as `.code` text again,
  for review in a pull request or to package a release.
* Other readers: `CodeIndex`, `resolve::resolve` (a calculator's citation to
  a provision in a frame), `diff::{supersessions, withdrawn}`.

## The verify screen

Desktop: **Analysis › Codes › Code library** (`/analysis/codes`). Everything
on it is read from the database (`ses_codes::browse`, served by the analysis
suite at `/api/analysis/codes`).

* **All editions:** provisions, how many still carry a `?`, how many have been
  checked, and the adoption bundles.
* **An edition:** its contents as the higraph nests them (chapter, section,
  provision), each row marked `?` or *checked*; a filter shows only what is
  left to check.
* **A provision:** number and title, the "what changed" line, the provision it
  replaces and what replaced it (with the computed port diff), the adoptions
  it is in force under, every equation with its symbols and worked examples
  (evaluated live, pass or fail), and every table row.
* **Checking:** type which copy you compared with once ("ASCE 7-22 printed,
  errata to 2024"), then press *Matches* on a row, *Number and title match my
  copy*, or *Confirmed* on a change line; or *Correct* a row's values or the
  title. Engineers only; everyone else can read.

A check is a record in space 23 (`code_check`) joined to the item and the
person by one `code.checks` hyperedge, with when, the copy, and the before and
after of a correction. The item itself gets a new revision without its `?`
(the ledger keeps the old one), so `verify.md` and the export follow. A
checked item belongs to the office: a later release import leaves it alone.

## Rules

* **No code text.** Numbers, short paraphrased titles, and our own encoding of
  the math. Tables are only the coefficients calculators need.
* **Every equation carries golden cases** (`golden` lines), evaluated by the
  test suite. An encoding with a failing golden is not admitted.
* **Diffs are computed, not typed.** `was` and `gone` record renumbering and
  withdrawals; which ports an equation gained or lost comes from comparing
  the two encodings.
* **`?` means unverified.** [verify.md](verify.md) is generated from the
  library as the database holds it and lists every flagged item. Check one, drop its `?`, re-record with
  `SES_CODES_UPDATE=1 cargo test -p ses-codes verify`.
* **Calculator citations must resolve.** `ses-calcs` fails if a calculator
  cites a provision of a held standard that the library lacks.

## Findings from loading the library (for aj)

The cross-checks in `crates/ses-calcs/src/crosscheck.rs` compare the
calculators' own tables with the library. Agreeing: Table 1.5-2 Ie (both
editions), Table 4.3-1 residential live loads, NDS Table 2.3.2 load duration
factors. Disagreeing (pinned by tests, not changed):

* **F1 Snow is 7-16 under a 7-22 label.** *Fixed 2026-12-05 (ADR 0008):
  snow now evaluates the adopted edition's own Eq. 7.3-1 and minimum from
  this library. Since ADR 0010 the roof snow sheet treats pm per roof as its
  own uniform case (drifts are added to ps, not pm); the single value used
  for Building loads surfaces is still max(pf, pm).* `ses-criteria` computed
  pf = 0.7 Ce Ct **Is** pg and the minimum as Is·pg up to 20 psf, then 20 Is,
  folded into pf with `max`. ASCE 7-22 removed Is (risk-targeted ground snow),
  and its minimum (7.3.3, was 7.3.4) is pm = pg up to pm,max by risk category
  (25/30/35/40 psf, to verify), as a separate load case.
* **F2 Seismic combination snow factor.** *Fixed 2026-12-05 (ADR 0011):
  combinations are read from the adopted edition's 2.3/2.4 tables.* The strength set had
  1.2D + 1.0E + f1 L + **0.2S** cited as 2.3.1 (5). ASCE 7-22 combination 6
  (in 2.3.6) uses **0.15S**; the "(5)/(6)/(7)" numbering is the ASCE 7-10 one
  (7-16 and 7-22 list 0.9D + 1.0W as combination 5 and move seismic to 2.3.6).
  The ASD seismic combination 9 snow term also changed in 7-22 (value to verify).
* **F3 Wind.** *Building wind sheet added 2026-12-05 (ADR 0012), written
  against either edition's frame.* In 7-22 Kd leaves qz (Eq. 26.10-1) and
  enters the pressure equations (27.3-1, 28.3-1, 30.3-1), and Kz uses 2.41 with
  new terrain constants. The library holds both editions, so a wind calculator
  can be written against either frame.
* **F4 NDS Table 4A tension size factor.** *Fixed 2026-12-14 (ADR 0061): every
  size factor is now read from the library's Table 4A rows (checked against
  the AWC 2018 Supplement).* `ses_wood::tension_size_factor` gave 1.5 for 2x6
  and 2x8 and 1.4 for 2x10 and 2x12; Table 4A gives 1.3, 1.2, 1.1, 1.0. The
  diaphragm chords and shear wall end posts used it (methods bumped to 6.0.0
  and 2.0.0). The wood trait's own bending CF also had 1.3 for a 2x4 (1.5).
