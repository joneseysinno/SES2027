# 0100 Analysis pages as bigraphs: stage A, see inside a page

Status: Proposed 2026-12-17 (stage A of the plan "Analysis pages as
bigraphs", https://claude.ai/artifact/1jqher35HWWd3u5sz1tgmT).
Context: aj, 2026-12-17: analysis pages were built as shortcut Rust, not
from the graph. Every page should be a bigraph that can be opened in the
node editor to verify it. An audit found that everything *between* pages
was already graph (`calc.input`, `calc.link`, `value.on`, `check.of`), but
everything *inside* a page was not: input and result are one keyed-CBOR
blob, the math is Rust, the formula printed on a step is typed by hand
beside the arithmetic, and about 180 provision formulas in the code
library were evaluated by no calculator (the wood beam computed NDS
Eq. 3.3-6 in Rust beside the library's own encoding).

## Decision

* **A page is a bigraph** (`ses_calc::page::Page`). Place: page ⊃ pods ⊃
  values and compute nodes. Link: a **compute node** is a functional
  hyperedge that reads values and makes values; because edges are nodes,
  it is also a node with a plain name, its formula, the provisions it
  cites and the library equation it is (`implements`). Rust lives only
  inside compute nodes (aj, 2026-12-17). A node that is one formula
  carries it (`expr`, in the code library's grammar); a node whose inside
  is more than a formula is `sealed` and says what it does in a sentence.
* **Stage A derives the page from the stored result.** `Method::page`
  returns it; no number changes, nothing is stored. Value ids use the
  code library's symbol names where it has one (`RB`, `FbE`, `Fbs`, `CL`,
  `fv`), so library formulas read the page by name.
* **The dual run** (`ses_codes::page_check::check_page`): every formula
  node is computed again from what it reads, and every node that
  implements a library equation is computed again with the library's
  formula. Both must agree with the Rust within 0.1 %, and a formula may
  not read a value its node does not declare. `ses-calcs/src/pages.rs`
  runs it on every golden case of every method that describes its page;
  `NOT_YET` lists the rest and may only shrink.
* **The node editor looks inside.** `GraphSource::inside` (default `None`)
  answers what is inside a card; the hub asks only for the card looked
  into (`scope`) and the open cards. `CalcStore` answers with the page:
  pods nested in the calc, values and compute nodes in their pods,
  `page.feeds` / `page.makes` wires, `page.cites` / `page.is` links to the
  provision nodes (content-addressed, `ses_codes::ids::provision`). Each
  compute node's badge says whether it agrees ("Agrees with Eq. 3.3-6",
  "Formula checks", "Differs", "Sealed"). Item ids are hashes of the calc
  and the item in space 77 `PAGE_ITEM`, which is never stored.
* `GET /api/calc/nodes/{id}/page` returns the page and its dual run.
  Every calc page has **Open graph**, which opens the node editor looking
  into that calc with flow order across (inputs left, results right);
  **Whole project** and **Look inside** move between levels.
* **Pilot: `wood.beam`.** All nine golden cases agree, including RB, FbE,
  CL and fv against NDS 2024 Eqs. 3.3-5, 3.3-6 and 3.4-2.

## Consequences

* A printed formula that drifts from the Rust now fails a test.
* Sealed nodes on the wood beam (load combinations, reference values,
  adjustment factors, where the reactions act, bearing stress, deflected
  shape) are the work list for stages C and D: they become graphs of
  smaller nodes, and table lookups become hyperedges to table cells.
* Stage C defines pages in the graph (on the shared `ses-bigraph` crate
  of the systems plan, ADR 0102) and evaluates them, with the Rust kept as
  the second run until they agree everywhere.
