# CODE_GRAPH_PLAN — Building codes as readers over InfiniteDB 0.5

> **Status: theory / plan draft.** Section of the future `READERS_PLAN.md`. Builds only on the
> claim shape and reader contract in `STORAGE_CONTRACT.md` and the place / higraph / composition
> semantics carried forward from `BIGRAPH_PLAN.md` (Appendix A). Touches nothing in storage.

**Goal:** Store ACI 318 (-14, -19, -25), ASCE 7 (-16, -22) and AISC 360 (-16, -22) once, in a
shared library, so analysis templates can be built from them and reused across many projects.
Editions, jurisdictions, firm interpretations and project data must coexist without copying,
and every calc package must re-derive byte-identically years later.

**Thesis:** A building code is not one graph. It is four views of one claim set, each a reader:

1. **Document** — where a provision *is* (place forest per edition scope).
2. **Concern** — what a provision *belongs to* (higraph membership, overlapping blobs).
3. **Computation** — what a provision *computes* (typed, dimensioned dataflow hypergraph in the
   provision's interior; ports are quantities).
4. **Applicability** — when a provision *applies* (a condition chart over vector keys; a
   provision is an open cell, a member's conditions are a closed point).

Templates sit above all four and bind to **concepts**, never to edition provisions. The frame
picks the edition. Evaluation runs outside the DB; results return as testimony with lineage.

**Three properties make this fit InfiniteDB specifically:**

- *Testimony.* Code text, errata, commentary, design guides, firm interpretations and project
  judgments are all streams with different authority. Nothing is overwritten; frames decide.
- *CALM split.* Enumerating candidate provisions and checks is monotone and runs live.
  Exceptions, governing selection and "all checks pass" are non-monotone and run behind a seal.
- *Editions are natural sealed cuts.* A published edition plus its errata changes only at
  errata events, so the non-monotone half of code logic seals once per edition revision and is
  cheap. Only project data moves.

**Relation to existing documents.**
- `STORAGE_CONTRACT.md` is **governing**. Everything here is kinds, tags and reader indexes fed
  by the claim feed (D-SC7). No new reserved kind, no codec change, no storage-internal index.
- `BIGRAPH_PLAN.md` Appendix A (ACI 318-19 × Bowles) is **kept and extended**: its place forest,
  blobs, orthogonal regions, ports and editions are layers 1–2 here. Its golden cases stay as
  written; this plan adds layers 3–4 and the template layer.
- `INFINITEDB_050_PLAN.md`: this plan starts only after the reader contract and claim feed land
  (§0).
- Engineer calculator (exact arithmetic, units) is the evaluation engine and the source of
  dimension types. This plan defines the interface to it, not its internals.

**Licensing rule (binding on every task and fixture):** store section identifiers, short
paraphrased titles, and *our own* encoding of the mathematics. Never store code text, commentary
text or table images. Every section number in a fixture is checked against a licensed copy
before the fixture is pinned. Hazard data (ASCE Hazard Tool) is external testimony, not
computation.

**How to drive this with Cursor:** one task = one Cursor session / one PR. Feed the task's
Problem/Fix/Tests block, the cited invariants and decision records. Waves are dependency-ordered;
tasks inside a wave are independent unless marked. Every task ends green with the 0.5 regression
bar unchanged. A test that cannot pass unmodified is a semantic change and needs a decision
record.

---

## 0. Prerequisites, sequencing, regression bar

**Prerequisites (from `INFINITEDB_050_PLAN.md` / `STORAGE_CONTRACT.md`):**
- Claim shape with `TagSet` varint maps (D-SC9) and open `Kind` strings.
- Claim feed with version-vector cursor (D-SC7) and reader-index hosting above storage (D-SC8).
- Sealed-cut input to readers (§7.4); readers at the same cut agree by construction.
- Shared vector-key library (`infinite-db-vkey`) with axis-agnostic prefix lanes (D-SC10).
- Place reader and higraph reader (enclosure, distributive / boundary attachment, orthogonal
  regions, ports, editions) from `READERS_PLAN.md`.

**Regression bar:** the 0.5 storage suite and the Appendix A golden cases
(`higraph_aci_bowles`) stay green and unedited through every wave of this plan.

**Waves:**
- **Wave C0 — vocabulary and gates (CG0–CG1).** Kind/tag registry, decision records, the three
  "inside" relations named and separated.
- **Wave C1 — quantity spine (CG2–CG4).** Quantity concepts, dimension signatures, symbol
  `denotes` edges, unit-system validity.
- **Wave C2 — computation layer (CG5–CG8).** Provision interiors, typed ports, concept
  interfaces and edition implementations, signature diff.
- **Wave C3 — applicability layer (CG9–CG11).** Per-edition condition charts, applicability
  cells, exception stratification behind the edition seal.
- **Wave C4 — demand / capacity (CG12–CG14).** Delegation edges, check hyperedges, method
  coupling (LRFD / ASD), governing selection.
- **Wave C5 — templates and projects (CG15–CG18).** Templates as bigraphs with sites, project
  instantiation by composition, library revision ceilings, interpretation streams.
- **Wave C6 — self-verification and fixtures (CG19–CG21).** Golden worked examples as admission
  gates, the reference fixtures in §8.

C0 → C1 → C2 strictly ordered. C3 depends on C0 only. C4 depends on C2 and C3. C5 depends on C4.
C6 depends on everything but its fixture skeletons can start after C1.

---

## 1. Scope

**In scope**
- Library scopes per edition: ACI 318-14, 318-19, 318-25; ASCE 7-16, 7-22; AISC 360-16, 360-22.
  Additional standards (AISC 341, ACI 350, Bowles, design guides) follow the same pattern.
- Quantity concept library with dimension signatures; per-code symbols bound by `denotes`.
- Provision interiors: equation, table-lookup and conditional nodes; typed boundary ports.
- Concept nodes as interfaces; edition provisions as implementations; port-signature diffs.
- Condition charts per edition; applicability as open cells; project conditions as points.
- Exceptions and overrides as stratified, edition-sealed defeasible rules.
- Delegation edges between codes; check hyperedges (demand, capacity, criterion).
- Method coupling: AISC LRFD ↔ ASCE 7 strength combinations; ASD ↔ allowable-stress combinations.
- Adoption bundles (jurisdiction → edition set) as frames.
- Templates with sites and open names; project instantiation; library revision pinning.
- Interpretation streams (firm, office, project) as judgment overlays.
- Golden worked examples as admission gates for provision encodings.

**Explicitly NOT in scope**
- **Storage.** No new reserved kind, no codec change, no storage-internal index (D-SC6). Any task
  that needs one is wrong: stop and re-scope.
- **The truth layer.** Frames, judgments, provenance, branches, HLC are used, not changed.
- **Evaluation.** Equation solving, unit arithmetic, FEA and member analysis run in the
  calculator / analysis engine. The DB stores the graph, inputs and results as testimony.
- **Arbitration.** Choosing among valid options (method, interpretation, governing judgment when
  testimony conflicts) is Bion.
- **Code text.** See the licensing rule.
- **Hazard computation.** Ground-motion and wind-speed values come from external services and
  are filed as site testimony.
- **Template authoring UX.** Bion / app layer.

---

## 2. Vocabulary (CG0 enforces it in review)

Three different "inside" relations will be confused by people and by Cursor. They are never
interchangeable:

| relation | meaning | structure | reader |
|---|---|---|---|
| **contains** | where a provision is filed in the document | forest (`place`) | place reader |
| **encloses** | what concern a provision belongs to | DAG (`place` ∪ `member`) | higraph reader |
| **applies-within** | under which conditions a provision is in force | prefix containment of vector-key cells in a condition chart | applicability reader |

Other terms:
- **Quantity concept** — an edition-independent physical quantity with a dimension signature.
- **Symbol** — a code's local name for a quantity concept, within one edition scope.
- **Provision** — the smallest citable unit we model (section, subsection, equation or table
  entry; see D-CG3). Has exactly one `place` parent.
- **Concept (interface)** — an edition-independent design function ("one-way shear strength of
  concrete"). Has a port signature. Implemented by provisions.
- **Implementation** — an edition provision that realizes a concept.
- **Check** — a hyperedge relating a demand port, a capacity port and a criterion.
- **Adoption bundle** — a node naming a consistent set of edition scopes (plus amendments) for a
  jurisdiction; the basis of a project frame.
- **Template** — a library node whose interior is a bigraph with sites (holes) and open names
  (concept-typed ports).
- **Instance** — a project node attached at the template's boundary with its sites bound.

---

## 3. Model

### 3.1 Layer summary

| layer | kinds (ordinary claims) | tags (reader-interpreted) | reader |
|---|---|---|---|
| L1 document | `place` | `edition`, `provision_level` | place |
| L2 concern | `member`, `decomposition`, `port` | `attach` (boundary / distributive), `region` | higraph |
| L3 computation | `quantity`, `symbol`, `denotes`, `equation`, `lookup`, `conditional`, `flow`, `implements`, `supersedes`, `interface` | `dim`, `unit_system`, `port_dir`, `optional` | dataflow |
| L4 applicability | `chart` (condition chart; a reserved storage kind used as-is), `place` with vector key, `except`, `overrides` | `axis_type`, `axis_edition` | applicability |
| demand/capacity | `delegates`, `check`, `method`, `couples` | `criterion` (LRFD / ASD / service), `combo_set` | check |
| templates | `template`, `site`, `binds`, `instance_of`, `adopts` | `ceiling`, `site_role` | composition |
| verification | `golden` | `source_ref`, `tolerance` | dataflow |

`chart` and `place` are the only storage-reserved kinds used, and only with their existing
shape rules. Every other kind is an ordinary claim. The tag registry lives with the readers
(CG0), never in storage.

### 3.2 Layer 3 in detail — provisions as typed functions

- A provision's interior is a small hypergraph: `equation`, `lookup` (table) and `conditional`
  nodes connected by `flow` hyperedges.
- Boundary ports are endpoints with `role` = port name, `port_dir` = in / out, and a `denotes`
  link (via the symbol) to a quantity concept. A port's type is the concept's dimension
  signature, not its spelling.
- Equations are stored as our own encoded expression payload (opaque to storage), evaluated by
  the calculator. The payload names ports, never raw symbols from another scope.
- A **concept** node declares an interface: a set of in-ports and out-ports, each with a quantity
  concept and an `optional` flag. Provisions `implements` the concept.
- `supersedes` links an implementation to its predecessor in the previous edition. It is
  authored testimony, never derived (BIGRAPH Appendix A.6).

### 3.3 Layer 4 in detail — the condition chart

- One condition chart per edition scope family (ASCE 7-22's chart is a different chart from
  ASCE 7-16's when axis subdivisions differ; see D-CG8).
- Axes (initial set, typed by `axis_type`): seismic design category, risk category, site class,
  exposure category, concrete density class, member type, section slenderness class
  (flange / web), design method (LRFD / ASD), load-combination set.
- Each axis is a **structural / relational** axis: data-subdivided, with subdivision boundaries
  placed where the codes cut (D-SC10). Ordinal ranges are encoded so that the ranges codes
  actually use are single prefixes where possible.
- A provision's applicability is one or more **open** vector keys (cells). A member's or
  project's conditions are a **closed** vector key (point). "Applies" is lane-wise prefix
  containment of the point in any of the provision's cells.
- Ranges that cross subdivision boundaries decompose into at most O(log n) prefixes per axis.

### 3.4 Demand / capacity

- ASCE 7 scopes are demand graphs: hazard → load → combination → demand ports.
- ACI 318 and AISC 360 scopes are capacity graphs: material + geometry → nominal strength →
  design / allowable strength ports.
- A `check` hyperedge has three endpoints: `demand`, `capacity`, `criterion`. The
  demand-to-capacity ratio is derived output from evaluation, filed as testimony.
- `delegates` edges point from a code's "loads per the applicable building code" provisions to
  a **concept** in the demand library, never to a specific edition provision.
- `method` is an exclusive (OR) decomposition inside AISC 360 (LRFD / ASD) and inside ASCE 7
  combinations (strength / allowable stress). A `couples` port contract between the two regions
  requires matching selections.

---

## 4. Decision records (to enter in `SEMANTICS.md` as D-CG*)

- **D-CG1 — Code graph is four readers over one claim set.**
  *Decided:* document, concern, computation and applicability are separate readers sharing the
  place reader as base (§7.4 reader layering). No reader owns another's structure.
  *Rejected:* one "code graph" reader with a merged schema. It would collapse the three inside
  relations (§2) into one and make every change cross every layer.

- **D-CG2 — Library and project scopes are separate.**
  *Decided:* each edition is its own library scope; quantity concepts, concepts (interfaces) and
  templates live in a shared library scope; projects are their own scopes. Project frames admit
  library scopes; library frames never admit project scopes.
  *Rejected:* copying library content into projects. It breaks reproducibility pinning (D-CG13)
  and multiplies authoring.

- **D-CG3 — Granularity: the node is the provision; equations and tables are interior nodes.**
  *Decided:* one node per citable provision; its equations, table lookups and conditionals are
  interior nodes. Table rows are interior lookup entries, not provisions.
  *Rejected:* chapter-level nodes (applicability and port typing get muddy); clause-level
  sentence nodes (cross-reference authoring explodes).
  *Gate:* revisit after fixture B (§8) if a provision interior exceeds ~50 nodes.

- **D-CG4 — Quantities are typed by dimension, not by name.**
  *Decided:* every port resolves through `symbol` → `denotes` → `quantity` to a dimension
  signature supplied by the calculator's units layer. Port compatibility is signature equality
  plus concept identity, never string match.

- **D-CG5 — Unit-system validity is declared on equation nodes.**
  *Decided:* empirical equations with unit-dependent constants (√f′c terms valid only in psi;
  SI editions use different constants) carry a `unit_system` tag. The dataflow reader reports an
  equation evaluated outside its declared system. The calculator may carry fractional dimensions
  (e.g. √psi) explicitly.
  *Rejected:* normalizing all equations to SI at ingest. It hides the constant's origin and makes
  golden cases from the inch-pound edition unverifiable.

- **D-CG6 — Concepts are interfaces; edition provisions are implementations.**
  *Decided:* templates and delegation edges bind to concepts. A frame resolves a concept to the
  implementation admitted by its adoption bundle. A concept with no admitted implementation
  resolves to `Absent` (e.g. tornado loads under an ASCE 7-16 frame).

- **D-CG7 — Port-signature changes across editions are reported, never adapted.**
  *Decided:* when an implementation's ports differ from the concept's interface, or from its
  predecessor's, the dataflow reader emits a `SignatureDiff { added, removed, retyped }`. A
  template that does not bind an added required port shows a boundary-report violation under
  the new frame. No automatic defaults.
  *Rejected:* silent default values for new inputs. A default is an engineering judgment and
  belongs in an interpretation stream.

- **D-CG8 — Condition charts are per edition; axis subdivisions are chart specs.**
  *Decided:* axis definitions are part of each edition's chart spec (immutable once admitted).
  When an axis changes between editions (ASCE 7-22 added site classes BC, CD, DE), the editions
  have different charts. A `correspond` mapping between axis cells is authored testimony.
  *Rejected:* one global condition chart. It would force rekeying on every edition change.

- **D-CG9 — Applicability is a prefix query; distributive expansion is replaced, not added.**
  *Decided:* where a higraph distributive applicability edge (BIGRAPH D-B16) covers a condition
  range, the applicability reader answers it by chart containment and never materializes the
  edge product. The distributive edge remains valid and is equivalent by golden case.

- **D-CG10 — Exceptions are stratified defeasible rules, resolved behind the edition seal.**
  *Decided:* `except` and `overrides` edges carry a stratum. Resolution evaluates strata in order
  over a sealed cut. Library-side resolution seals per edition revision (errata advance it).
  Project-side resolution seals per calculation run.
  *Rejected:* live exception resolution. Adding an exception can retract an applicability answer,
  so it is non-monotone by definition.
  *Gate:* an exception cycle (A excepts B excepts A within one stratum) is reported in
  `ExceptionReport.cycles`, never repaired.

- **D-CG11 — Checks are hyperedges; governing selection is non-monotone.**
  *Decided:* listing checks for a member is monotone. Ratios are evaluation output. Selecting the
  governing check (argmax) and declaring "all checks pass" (universal) require a sealed cut and
  return the cut they were computed at.

- **D-CG12 — Method coupling is a port contract.**
  *Decided:* LRFD ↔ strength combinations and ASD ↔ allowable-stress combinations are `couples`
  contracts between the AISC method region and the ASCE 7 combination region. A mismatch is a
  boundary-report violation, not a write error.

- **D-CG13 — Projects pin the library by revision ceiling.**
  *Decided:* a project frame = adoption bundle scopes + library scope at revision ceiling R +
  project scope + interpretation streams. Upgrading the library is raising R; the reader can diff
  derived results between R and R′.

- **D-CG14 — Adoption bundles are nodes; jurisdictions are frames.**
  *Decided:* an `adopts` node names edition scopes and amendment scopes for a jurisdiction and
  model-code edition. Mixed editions and local amendments are expressed as bundle contents,
  never as edits to library scopes.

- **D-CG15 — Interpretations are judgment streams.**
  *Decided:* firm-, office- and project-level readings of ambiguous provisions, and method
  choices (which design-guide procedure, which Bowles method), are judgment claims in their own
  streams, overlaid by frames.

- **D-CG16 — Provision encodings are admitted only with passing golden cases.**
  *Decided:* each computation interior carries `golden` claims (inputs, expected outputs,
  tolerance, source reference). A library frame admits an implementation only if its golden
  cases pass under the calculator at the library seal. Failures are reported, never hidden.
  *Rejected:* trusting encodings by review alone; that is the hollow-artifact class the 0.4 audit
  found.

---

## 5. Invariants

- **INV-CG-STORAGE-UNCHANGED** — no task in this plan adds a reserved kind, codec field or
  storage-internal index. Checked by the storage regression bar and a codec golden.
- **INV-CG-THREE-INSIDE** — contains, encloses and applies-within are computed by different
  readers; changing `member` edges never changes containment or applicability results, and
  vice versa.
- **INV-CG-PORT-TYPED** — two ports connect only if their quantity concepts are equal and
  dimension signatures match; a mismatch appears in `DataflowReport.type_errors`.
- **INV-CG-UNIT-VALIDITY** — evaluating an equation outside its `unit_system` is reported.
- **INV-CG-EDITION-FRAME** (extends INV-HG-EDITION-FRAME) — switching a project between adoption
  bundles changes resolved implementations and derived results only; stored claims are
  byte-identical before and after.
- **INV-CG-SIGNATURE-DIFF** — for every `supersedes` pair, `SignatureDiff` is computed and
  stable at a seal; added required ports unbound by a template surface in its boundary report.
- **INV-CG-APPLY-MONOTONE** — adding a provision, or a cell to a provision, can only grow the
  candidate-applicable set for a fixed point (live, no seal).
- **INV-CG-APPLY-EQUIV** — chart-containment applicability equals distributive-edge expansion
  on every fixture where both are expressed.
- **INV-CG-EXCEPTION-SEALED** — exception resolution refuses to run without a `SealedCut`.
- **INV-CG-GOVERN-SEALED** — governing selection and all-pass refuse to run without a
  `SealedCut` and report the cut they used.
- **INV-CG-METHOD-COUPLING** — every check under a frame has consistent method and combination
  selections, or a contract violation names it.
- **INV-CG-CEILING-REPRO** — re-deriving a project's results at the same frame and ceiling is
  byte-identical, under any compaction, sharding or serialization order.
- **INV-CG-GOLDEN-ADMISSION** — no implementation without passing golden cases is admitted under
  a library frame.

---

## 6. Monotonicity ledger (reader obligations, STORAGE_CONTRACT §7.3)

| query | monotone | runs | notes |
|---|---|---|---|
| provisions enclosed by a concern blob | yes | live | higraph reader |
| intersection of two blobs | yes | live | Appendix A golden 1 |
| candidate-applicable provisions for a point | yes | live | chart prefix containment |
| implementations of a concept under a frame | yes | live | resolution may be `Absent` |
| signature diff between editions | no | seal | absence of a port is non-monotone |
| exception / override resolution | no | seal (edition) | stratified |
| final applicable set (after exceptions) | no | seal | |
| checks for a member | yes | live | enumeration only |
| governing check (argmax) | no | seal (run) | |
| all checks pass | no | seal (run) | universal quantifier |
| unbound required template ports | no | seal | absence |
| method-coupling violations | no | seal | absence of a match |
| golden admission | no | seal (library) | |

---

## 7. Tasks

> **SES status (2026-12-04).** CG0, CG2 and CG3 run inside SES as crate
> `ses-codes` (registry of kinds and tags, 21 quantity concepts typed by
> dimension, 32 symbols over ACI 318-14/-19, AISC 360-22, ASCE 7-16/-22,
> IBC 2021, duplicate/untyped report). Project criteria values are nodes
> that `denote` those concepts, and calculator inputs link to them
> (`calc.link`, typed by concept). See
> `docs/decisions/0005-shared-values-and-code-library.md`. CG1
> (SEMANTICS.md entries) and CG4 onward are not started. Every identifier
> still needs the licensed-copy check of section 8 before fixtures pin it.
>
> **2026-12-05:** the document layer and part of CG5/CG7/D-CG14 run too:
> ASCE 7-16/-22, ACI 318-19, AISC 360-16/-22, NDS 2018/2024, SDPWS 2021 and
> IBC 2021/2024 as provision forests with formula and lookup interiors,
> golden cases, computed supersedes diffs and adoption bundles. See
> `docs/codes/README.md` and ADR 0006.
>
> **2026-12-05 (later):** the ledger is the master copy (ADR 0007):
> content-addressed ids, lossless read-back, imports instead of re-seeding,
> and the document reader as a real higraph (`ses_codes::higraph`, done by
> infinite-db-reader inside `ses-graph`) with adoption and notation as
> membership regions. Next: the verify screen over it.

### Wave C0 — vocabulary and gates

**CG0 — Tag and kind registry for the code graph.**
*Problem:* readers need shared meanings for tags and kinds, and storage reserves none (D-SC9).
*Fix:* a reader-side registry: every kind and tag in §3.1 with id, value type and owning reader.
Lint for the §2 vocabulary in code and docs (no "contains" where "encloses" is meant).
*Tests:* registry round-trip; unknown tag ignored by every reader; vocabulary lint golden.

**CG1 — Decision records D-CG1–D-CG16 and invariants.**
*Problem:* decisions without evidence drift (the T13 finding).
*Fix:* enter §4 and §5 in `SEMANTICS.md`, each with its evidentiary finding or gate.
*Tests:* doc check that every D-CG and INV-CG id cited in code exists in `SEMANTICS.md`.

### Wave C1 — quantity spine

**CG2 — Quantity concepts with dimension signatures.**
*Problem:* five codes name the same quantities differently; nothing links them.
*Fix:* `quantity` claims in the shared library scope carrying a dimension signature from the
calculator units layer. Seed set: material strengths and moduli, section properties, member
geometry, forces and moments, spectral and wind parameters, resistance and safety factors.
*Tests:* signature round-trip through the calculator; duplicate-concept detection report.

**CG3 — Symbols and `denotes`.**
*Problem:* f′c (ACI), Fy (AISC), SDS (ASCE 7) are local names.
*Fix:* `symbol` claims per edition scope with one `denotes` edge each to a quantity. "Same thing
across codes" is derived as shared concept.
*Tests:* cross-code join (ACI f′c and an AISC composite-design concrete strength symbol resolve
to one concept); a symbol with two `denotes` edges appears in the report.

**CG4 — Unit-system validity (D-CG5).**
*Problem:* empirical constants hide units.
*Fix:* `unit_system` tag on equation nodes; dataflow reader checks evaluation context.
*Tests:* a √f′c-in-psi equation evaluated with SI inputs is reported; the same quantity through
the SI-edition equation is not; fractional dimension carried exactly by the calculator.

### Wave C2 — computation layer

**CG5 — Provision interiors.**
*Problem:* provisions must be evaluable functions, not just document nodes.
*Fix:* interior `equation`, `lookup`, `conditional` nodes and `flow` hyperedges under each
modeled provision; boundary ports with direction and symbol.
*Tests:* topological order exists for every interior; a dangling interior port is reported; an
interior with a cycle is reported.

**CG6 — Concepts as interfaces; `implements`.**
*Problem:* templates must survive edition changes.
*Fix:* `interface` concept nodes with port signatures; `implements` edges from provisions;
frame resolution concept → implementation.
*Tests:* concept resolves differently under two frames; a concept with no admitted
implementation resolves `Absent`.

**CG7 — `supersedes` and `SignatureDiff` (D-CG7).**
*Problem:* edition changes alter inputs, not just coefficients.
*Fix:* sealed reader computing added / removed / retyped ports per `supersedes` pair.
*Tests:* fixture B golden (§8.B).

**CG8 — Dataflow type checking (INV-CG-PORT-TYPED).**
*Problem:* composition must catch wiring errors before evaluation.
*Fix:* port compatibility by concept + dimension; `DataflowReport { type_errors, unbound,
unit_violations }`.
*Tests:* connecting a stress port to a force port is reported; a correct wiring has an empty
report.

### Wave C3 — applicability layer

**CG9 — Per-edition condition charts (D-CG8).**
*Problem:* applicability is a region in condition space, and axes differ by edition.
*Fix:* `chart` claims per edition with the §3.3 axes; subdivision trees authored per axis so
the ranges codes use are single prefixes where possible; `correspond` mapping between editions'
axis cells.
*Tests:* fixture C goldens (§8.C).

**CG10 — Applicability cells and the applicability reader (D-CG9).**
*Problem:* "which provisions apply to this member" must be fast and monotone.
*Fix:* provisions file open vector keys (cells); members file closed points; reader index on
the shared vector-key library returns candidates by prefix containment.
*Tests:* INV-CG-APPLY-MONOTONE property test; INV-CG-APPLY-EQUIV against distributive expansion
on the Appendix A SDC blob.

**CG11 — Exceptions and overrides (D-CG10).**
*Problem:* "except where…" retracts applicability.
*Fix:* `except` / `overrides` edges with strata; sealed resolver; `ExceptionReport { cycles,
unresolved }`.
*Tests:* adding an exception removes exactly the excepted provision from the final set at the
next seal and nothing from the live candidate set; a same-stratum cycle is reported; resolver
without a seal does not compile / returns the seal-required error.

### Wave C4 — demand / capacity

**CG12 — `delegates` to demand concepts.**
*Problem:* capacity codes defer loads to "the applicable building code".
*Fix:* `delegates` edges from capacity provisions to demand **concepts**; frame resolves the
ASCE 7 edition.
*Tests:* the same AISC provision delegates to ASCE 7-16 combinations under one bundle and 7-22
under another with no change to stored claims.

**CG13 — Check hyperedges (D-CG11).**
*Problem:* checks must be first-class and enumerable.
*Fix:* `check` claims with demand, capacity and criterion endpoints; evaluation results filed as
testimony with computation lineage; sealed governing and all-pass.
*Tests:* enumeration monotone; governing selection reports its cut; adding a check after the seal
does not change the sealed answer.

**CG14 — Method coupling (D-CG12).**
*Problem:* LRFD resistance with allowable-stress combinations is a silent, common error.
*Fix:* `method` OR-decompositions in AISC 360 and ASCE 7 scopes; `couples` contract.
*Tests:* fixture A golden 4 (§8.A).

### Wave C5 — templates and projects

**CG15 — Templates as bigraphs with sites.**
*Problem:* analysis templates must be reusable across projects without copying.
*Fix:* `template` nodes in the library scope; interiors wire concept ports, checks and sites;
`site` roles name what a project must supply (member, geometry, conditions, demands).
*Tests:* a template with an unbound site reports it; a template references no edition provision
directly (lint).

**CG16 — Project instantiation by composition.**
*Problem:* projects use templates as black boxes.
*Fix:* project `instance_of` edge with boundary attachment; `binds` edges fill sites; the
composition reader plugs bindings into sites at read time.
*Tests:* replacing template interior nodes leaves the instance edge, its home and its judgment
pins unchanged (extends Appendix A golden 7).

**CG17 — Adoption bundles and library ceilings (D-CG13, D-CG14).**
*Problem:* reproducible calc packages and jurisdiction rules.
*Fix:* `adopts` nodes; project frame = bundle + library at ceiling R + project + interpretation
streams; result diff between ceilings R and R′.
*Tests:* INV-CG-CEILING-REPRO under compaction and reordering; raising R changes exactly the
results downstream of changed library claims.

**CG18 — Interpretation streams (D-CG15).**
*Problem:* firms read ambiguous provisions differently.
*Fix:* judgment claims in interpretation streams; frames overlay them.
*Tests:* two offices' frames over the same library produce different resolved methods; the
library is byte-identical.

### Wave C6 — self-verification and fixtures

**CG19 — Golden admission (D-CG16).**
*Problem:* encodings can exist and be wrong.
*Fix:* `golden` claims on implementations; sealed admission check runs the calculator; failures
listed in `AdmissionReport`.
*Tests:* a deliberately mis-encoded coefficient fails admission and the implementation resolves
`Unadmitted` under the library frame.

**CG20 — Fixtures A, B, C (§8).**
*Fix:* fixture builders and pinned golden tests.

**CG21 — Appendix A extension.**
*Fix:* add layers 3–4 to the ACI 318-19 × Bowles fixture without editing its existing goldens.
*Tests:* all Appendix A goldens unchanged and green.

---

## 8. Reference fixtures

All section identifiers below are as best recalled and **must be checked against licensed copies
before pinning**. Fixtures store identifiers, paraphrased titles and our own math encoding only.

### 8.A ASCE 7-22 × AISC 360-22 — demand / capacity and method coupling

Shape: a simply supported, laterally braced wide-flange floor beam, gravity only.

- Demand: ASCE 7-22 Chapter 2 combinations; strength set (2.3) and allowable-stress set (2.4) as
  an OR decomposition. Dead and live load as project testimony.
- Capacity: AISC 360-22 Chapter F, doubly symmetric compact I-shape flexure (F2), yielding limit
  state with unbraced length not exceeding Lp; method region LRFD (B3.1) / ASD (B3.2).
- Check: required flexural strength vs design (LRFD) or allowable (ASD) strength.

Golden cases:
1. W18x50, Fy = 50 ksi, Lb ≤ Lp: nominal moment equals Fy·Zx with Zx = 101 in³, giving
   Mp = 5050 kip-in (420.8 kip-ft); φbMn = 379 kip-ft (LRFD, φ = 0.90) and Mn/Ωb = 252 kip-ft
   (ASD, Ω = 1.67). Verify against the AISC Manual maximum-moment table before pinning.
2. Enumerating checks for the beam returns the flexural yielding check; adding a shear check
   later only grows the list (live).
3. Governing selection over {flexure, shear} is refused without a seal; with a seal it names the
   cut used.
4. Pairing the LRFD method region with the allowable-stress combination set produces exactly one
   `couples` contract violation and no write error.
5. Switching the bundle from (ASCE 7-16, AISC 360-16) to (ASCE 7-22, AISC 360-22) changes resolved
   implementations only; stored claims byte-identical (INV-CG-EDITION-FRAME).

### 8.B ACI 318-14 → 318-19 one-way shear — signature diff

- Concept: one-way shear strength provided by concrete.
- 318-14 implementation: simplified expression without member size effect.
- 318-19 implementation: table-based expression adding the size-effect factor λs and the
  longitudinal reinforcement ratio ρw (and axial-load term).

Golden cases:
1. `SignatureDiff` for the `supersedes` pair lists the added ports (λs, ρw) and nothing removed.
2. A template bound only to the 318-14 signature shows those ports as unbound required ports
   under a 318-19 frame, and nothing under a 318-14 frame.
3. A firm interpretation stream that supplies a binding rule for ρw clears the violation under
   frames that admit the stream only.
4. The √f′c term evaluated with SI inputs through the inch-pound equation is reported
   (INV-CG-UNIT-VALIDITY).

### 8.C ASCE 7-16 vs 7-22 condition charts — applicability

- Axes: SDC (A–F), risk category (I–IV), site class.
- 7-16 site-class axis: A, B, C, D, E, F. 7-22 site-class axis adds BC, CD, DE. Different charts
  (D-CG8), with an authored `correspond` mapping.

Golden cases:
1. A provision whose cell covers SDC D–F contains a member point at SDC E and not one at SDC C.
2. Adding a second cell to that provision grows the applicable set for every point and shrinks
   it for none (INV-CG-APPLY-MONOTONE).
3. A 7-16 site class D point maps through `correspond` to the 7-22 cells it may land in, reported
   as one-to-many; the mapping is testimony, not derived.
4. Applicability by chart equals distributive expansion of the Appendix A SDC D–F blob over the
   same provisions (INV-CG-APPLY-EQUIV).
5. An exception provision that excludes a subset of the SDC D–F cell removes exactly that subset
   at the edition seal and nothing in the live candidate set.

---

## 9. Decision gates

- **G-CG-GRANULARITY** — after fixture B: if any interior exceeds ~50 nodes, revisit D-CG3.
- **G-CG-AXES** — after fixture C: if more than ~10% of applicability ranges need more than 4
  prefixes on one axis, revisit that axis's subdivision tree.
- **G-CG-EXCEPTION-STRATA** — if real provisions need more than 3 strata or produce cycles in
  practice, evaluate a full defeasible-logic resolver before Wave C5.
- **G-CG-EVAL-BOUNDARY** — confirm the calculator interface (expression payload format,
  dimension signature format, fractional dimensions) before CG5.
- **G-CG-AUTHORING** — measure authoring hours per provision on fixtures A–C; if ingestion
  dominates, build an ingestion tool before Wave C5.

---

## 10. Honest costs

- **Authoring dominates.** Cross-references, concept mappings, `supersedes` and `correspond`
  pairs, exceptions and golden cases are authored, not derivable. The graph is only as good as
  that work.
- **Licensing constrains fixtures.** No code text means every equation is re-encoded by us and
  must be verified against licensed copies. That is also the reason golden admission exists.
- **Signature diffs will be noisy at first.** Concept interfaces will be wrong until several
  editions are modeled; expect interface revisions early.
- **Per-edition charts duplicate axis definitions.** Accepted to avoid rekeying (D-CG8).
- **Three inside relations.** The vocabulary rule (CG0) is the countermeasure; review for it.
- **Hazard and site data are external.** The DB records them with provenance; it cannot validate
  them.
- **Evaluation is out of process.** Sealed admission and governing selection depend on calculator
  determinism; the calculator must be exact (rationals) or the goldens need declared tolerances.

---

## Appendix — initial kind / tag registry draft

**Kinds:** `quantity`, `symbol`, `denotes`, `interface`, `implements`, `supersedes`, `equation`,
`lookup`, `conditional`, `flow`, `except`, `overrides`, `correspond`, `delegates`, `check`,
`method`, `couples`, `template`, `site`, `binds`, `instance_of`, `adopts`, `golden`; plus
reserved `place` and `chart` used with their storage shape rules, and `member`, `decomposition`,
`port` from the higraph reader.

**Tags:** `edition`, `provision_level`, `attach`, `region`, `dim`, `unit_system`, `port_dir`,
`optional`, `axis_type`, `axis_edition`, `stratum`, `criterion`, `combo_set`, `ceiling`,
`site_role`, `source_ref`, `tolerance`.
