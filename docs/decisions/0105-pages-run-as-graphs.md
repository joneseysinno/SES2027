# 0105 Pages run as graphs (stage C)

Status: Proposed 2026-12-17. This is stage C of the plan "Analysis pages as bigraphs" (ADR 0100).

Context: In stage A the page *described* a run. Rust worked out every number, and the page said where each number came from. That is better than a picture, but the page could still be a story told after the fact. aj's rule is that the Rust lives inside nodes and that a chain of steps is a graph of nodes. The page has to *be* the calculation.

## Decision

* **`Page::run`** (`ses_calc::evaluate`) starts from the page's input values and works **wave by wave**.
  * A wave is every compute node whose reads are known.
  * Nodes in one wave share nothing, so they run side by side on threads (`std::thread::scope`). The hyperedges are the parallelism.
  * A formula node is evaluated by `ses_formula`.
  * A sealed node runs its **kernel**, which is the Rust inside the node.
* **A kernel sees only its edges.** `Reads::get` refuses any value the node does not read. The drawn feed edges are therefore exactly what flows into the Rust. Anything a node uses that is not a number on the page is named on the node (`Compute::uses`), for example "the entered loads" or "species, grade and size".
* **Same Rust, not a copy.** The wood beam's kernels call the same `ses_wood::beam` functions that `check_beam` runs.
  * `check_at` was split into `combo_checks`, `bearings_at`, `end_reactions`, `support_fc` and `deflection_of`, and it now calls them.
  * The kernels feed those functions the page's numbers, including a section resized to the page's `b` and `d`.
* **The page got more honest while being wired.**
  * Each sealed node now reads what its Rust really uses. The load combinations read the bending and shear factors, `aA`/`aB`, `b`, `d` and `L`. The factors read `L`, `b` and `d` (CV and CF depend on them).
  * Bearing is checked at **each end**, `bear_ratio = max(bearA, bearB)`. Before, Rust picked the end and the page hid that choice.
  * `RB ≤ 50` (3.3.3.7) is a result node, because Rust raised the governing ratio for it while the page left it out.
  * Kcr is a value, and braced CL is the formula `1`.
  * The run found an id clash at once: the end reaction `RB` against the slenderness `RB`.
* **Tests** (`ses-calcs/src/pages.rs`):
  * Every page must run, and its run must give every number the Rust gave (0.1%) on every golden case.
  * For the wood beam, a **what-if** on the page (`nL`, `nT`, `opening`) must give what running the method again with the changed input gives, for every value on the page. This holds for at least 10 comparisons across the golden cases.
* **Node editor:**
  * A sealed node that ran shows "Rust inside, runs" and its "Also uses" list.
  * A value the run gives differently is marked "Run differs".
  * `PageDto.run` carries the waves.

## Limits

* The NDS 3.2.1 "half the bearing required" span rule and auto jack studs settle by running the check again, which is a fixed point. The graph runs one pass at the settled layout. For the half-required rule, `reactions_at` returns the settled value. A fixed-point (loop) node is future work.
* The load combinations are one sealed node. In a full bigraph each combination is an instance of a **pattern node** (ADR 0102's `ses-bigraph`), and the governing pick is a `max` node. That comes when `ses-bigraph` is on main.
