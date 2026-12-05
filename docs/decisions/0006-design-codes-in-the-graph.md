# 0006 Design codes are a graph of editions, provisions and encodings

Status: Accepted 2026-12-05 (aj: "let's get the code base in: ASCE 7-16 & 22,
AISC 360-16 & 22, NDS 2021, 2024, SDPWS 2021, ACI 318-19").

Context: calculators cited codes as strings (`ClauseRef`, `CodeRef`) that
named no edition reliably, kept their own copies of code tables, and nothing
said what changed between editions. ADR 0005 started the code graph with
quantities and symbols (CG0, CG2, CG3); the document layer, the computation
layer and editions linked to each other were still plan.

Decision: load the editions as a graph in `ses-codes`, from one checkable
source file per edition.

1. **Document (L1).** Every chapter, section, table, equation and figure SES
   needs is a provision node, filed by a `code.contains` edge (the place
   forest; parents derived from the numbering).
2. **Computation (L3, CG5 in part).** Equations are formula interiors in our
   own expression language, evaluated in tests against golden cases (D-CG16).
   Tables are lookup interiors (rows as data). Ports are `code.uses` edges to
   edition symbols, which denote typed quantities (D-CG4).
3. **Editions.** `code.supersedes` links an edition and each provision to its
   predecessor, with the port-signature diff computed from the two encodings
   (D-CG7); `code.withdraws` records what an edition dropped, with why.
4. **Frames.** Adoption bundles (`code.adopts`, D-CG14) pick editions, and a
   calculator's citation resolves in a frame to a provision address
   (`code:<key>/<loc>`, the same string `ClauseRef::address` makes).
5. **Licensing.** No code text; `?` marks what aj has not yet checked;
   `docs/codes/verify.md` lists it.

Consequences: "what changed in 7-22 snow", "which equations read f′c", "what
does IBC 2024 adopt" are graph walks. A calculator can read a coefficient from
the library instead of a private copy; none do yet (moving them is a reviewed
change with a method major version). Next: `calc.cites` edges from calc nodes
to provisions; calculators reading lookups (Table 1.5-2, 2.3.x combinations,
Table 4A) from the library; applicability charts (CG9); authoring NDS
2018→2024 diffs; aj's verification pass.
