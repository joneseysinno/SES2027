# 0107 Sheets drawn from the page graph (stage E)

Status: Proposed 2026-12-17. This is stage E of the plan "Analysis pages as bigraphs" (ADR 0100).

Context: Each method printed its detailed steps from strings it wrote beside its arithmetic: `formula: "fb = M×12/S"`, `subst: format!(...)`. Nothing tied the printed line to the number, which is the drift aj's audit found. Since ADR 0105, the page graph is the calculation, so the sheet should be drawn from it.

## Decision

* **`Page::work_steps`** (`ses_calc::page_sheet`) prints one step per compute node, pod by pod (the place graph is the sheet's layout). Within a pod, steps follow run order (depth), numbered `pod.k`.
  * **Formula:** the node's own formula, printed by `ses_formula` with the page's symbols (`fb = M*12/S`).
  * **Substitution:** the same formula with the numbers on its edges, rounded as the sheet shows them.
  * **Result:** the value it makes, with its unit.
  * **Check:** a result ratio ends its step in a check (≤ 1.0).
  * **Refs:** its cites.
  * A sealed node prints its name and what it makes (`name: a, b`, ADR 0148), what it does, and what else it uses.
* **A sealed node's inside is printed under it.** For the wood beam, the method's own detailed steps follow the sealed node that holds that Rust, numbered under it (`3.2.1`):
  * "Reactions, D + L" under the load combinations;
  * "Uniform loads by case" under line loads;
  * "Adjustment factors" under factors;
  * "Deflection" under the deflected shape.

  Nodes nest, and the Rust that is inside a node is shown inside it.
* **The wood beam sheet uses it.** `page_steps` is used by both the sheet screen and `Method::work`. Pictures attach by pod: supports, section, elevation and the governing free body, factors, stability with free body and diagrams, shear picture, bearing at each end, deflected shape. Every step still has a picture and its numbers (`bare_steps`, `incomplete_steps`).
* **The audit textbook** (`wood-beam.book`) lists the new step titles under its topics. Only `steps` lines changed, and they are not in a topic's hash, so ticks do not go stale.
* **Test** (`ses-report/tests/textbook.rs`): on every wood beam golden case, each page step's printed substitution, read back by the independent reader (`ses_report::verify`), gives its printed result. More than 100 lines are read back, and every step is explained by a book topic.

## Limits

* Only the wood beam draws its sheet from its page. The other sheets follow in stage F as each gets a page.
* The short summary (level 1) and the intermediate results (level 2) are unchanged. `Page::key_results` gives the result values for a summary drawn from the graph when the remaining sheets move.
