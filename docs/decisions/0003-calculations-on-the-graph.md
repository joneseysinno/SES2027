# 0003 Calculators are shared methods; saved calcs are graph nodes

Status: Accepted 2026-12-02

## Context

Calculators lived inside the analysis suite (`suites/analysis/src/calc.rs`):
the trait, the registry and every calculator. No other suite could use
them, and they carried UI decisions (`SheetGroup`, `has_sheet`). Each
calculator took `&DesignCriteria` as its only possible upstream. A run's
`u32` version was overwritten on every save, so a code change silently
recomputed old work. The graph, meant to be the backbone, held runs as
opaque JSON with one hard-wired edge (`analysis.used`).

The design codes and their math are about to go in. Everything added after
that would inherit these habits, so the structure had to change first.

## Decision

1. **A calculator is a method** (`ses_calc::Method`): a pure, versioned
   function from inputs plus *ports* to an `Outcome` (result, governing
   ratios, pass/fail, warnings). Methods live in `calcs/<family>` crates and
   know nothing about suites, screens or storage. `ses-calcs` builds the one
   registry the composition roots use.
2. **Versions are semver and pinned.** Major = numbers or input meaning
   changed; minor = new optional inputs; patch = no golden changes. A stored
   calc made by another major is never recomputed silently: saves are refused
   until someone previews and accepts the upgrade (migrated inputs, before
   and after ratios), and the old save goes to history.
3. **A saved calculation is a calc node** (`ses-calc-store`). What it read
   from other nodes is a `calc.input` edge stamped with the source's graph
   version. A calc whose source moved on is flagged *stale*, not rerun.
   Calcs can be *issued* (frozen); only admins reopen. Each node carries a
   sha256 fingerprint of method, version, inputs and bound values.
4. **Suites group, they do not own.** The analysis suite forwards its run
   endpoints to the store, feeds the criteria port (`CriteriaSource`), and
   keeps its ribbon/tree grouping in `suite-analysis-ui`. Any suite can show
   the same calc nodes through `/api/calc`.
5. **Goldens guard the numbers.** `crates/ses-calcs/goldens/` holds recorded
   outcomes; `cargo test -p ses-calcs` fails on any drift. The move itself
   changed no number (18 of 18 cases identical to before).

Storage names were kept (space 9 `analysis_run`, 19 `analysis_revision`,
edges `analysis.about`, `analysis.history`) and every new record field has a
default, so existing data loads with no migration. Existing method ids keep
their spelling; new ones are dotted by family (`steel.beam`).

## Consequences

* A new calculator is one crate (or one file in a family crate), one line in
  the registry and its golden cases. No suite changes unless a suite wants a
  screen for it.
* "What used this?" and "is this still current?" are graph walks
  (`dependents`, `used_as_input`, `stale`), which is what QC needs.
* Methods that never read criteria (crane pad, members, wood lateral) no
  longer get a criteria edge. That is the truth, and it means editing
  criteria does not freeze them or mark those calcs stale.
* Bumping a major now has a cost (users review upgrades). That is the point.

Left for later stages: the retaining wall's own copies of beta1/Whitney, Rankine Ka and load
combinations replaced by `ses-concrete`/`ses-soil`/`ses-criteria` (this
changes numbers, so it is a major bump with new goldens); calc-to-calc ports
(`CaseLoads`); announcing dependents on the change feed when a source
changes.

### Future: design codes as a higraph (theory only, not built)

aj, 2026-12-02: codes should be nested nodes (edition, chapter, clause,
provision or table), each linked to its newer version with the changes
shown. This decision keeps that open:

* A clause or table node can be a port source like criteria: a method
  declares the clauses it reads, the store draws `calc.input` edges to them,
  and "which calcs used ASCE 7-22 §26.10?" is a walk.
* A newer edition is a `supersedes` link carrying the diff. Moving a calc to
  it is the same preview/accept flow as a method upgrade.
* The retaining wall already cites code per step (`calc_retaining_wall::refs`);
  those citations become stable node addresses rather than strings.

## Addendum (2026-12-02): screens from descriptions

Methods may describe their inputs and draw themselves (`Method::schema`,
`Method::sketch`, `Method::edit`), and `ses-calc-ui` generates the screen.
Chosen so a new calculator, or a calculator reused in another suite, gets
its screen without new UI code, and so web and mobile render the same
descriptions from `/api/calc/methods/{id}/schema`. Each input's clause
reference carries a graph-style address (`code:{code}/{loc}`) so it can
become an edge once codes are nodes. Piloted on the retaining wall beside
its classic screen; the classic screen goes once the generated one is
accepted.
