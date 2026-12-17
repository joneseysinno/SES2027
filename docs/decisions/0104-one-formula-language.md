# 0104 One formula language

Status: Proposed 2026-12-17. This is stage B of the plan "Analysis pages as bigraphs" (ADR 0100), done jointly with the fix-the-base plan (ADR 0102).

Context: SES had two small formula languages that did the same job and had drifted apart.

* `ses_codes::expr` holds code library equations. It has comparisons, `if`, `exp` and `ln`, and uses IEEE division.
* `ses_system::formula` holds prototype sizes. It has `floor`, `ceil`, `round`, trig, `deg`/`rad`, dotted names (`level1.cover.d`) and unary `+`, and division by zero is an error.

An analysis page's compute node (ADR 0100) holds a formula. A library equation, a page formula and a prototype size must therefore be the same kind of thing, or the graph tells three stories.

## Decision

* **Make a new crate, `ses-formula`.** It has no dependencies and no domain words. Its grammar is the union of the two old languages:
  * comparisons;
  * `if(c, a, b)`, which evaluates only the branch taken, so `if(x > 0, 1/x, 0)` is safe;
  * 16 functions;
  * dotted names;
  * unary `+`/`-`;
  * right-associative `^`.
* **Arithmetic is IEEE.** `eval_finite` refuses a result that is not a number. `ses_system::formula::eval` uses it, so prototypes still refuse `1/0`.
* **Values come from any map or a closure** (the `Values` trait). Code checks, pages and prototypes each keep their own map type.
* **Printing (`Display`) round-trips with only the brackets it needs.** A page can therefore show what the node holds instead of a string typed beside it.
* **The old modules become thin wrappers.**
  * `ses_codes::expr` re-exports the language and keeps `Formula` (`output = expression`).
  * `ses_system::formula` re-exports it and keeps `Env`, `eval` and `ft_in`.
  * `names()` is sorted. `names_into(&mut Vec)` keeps first-appearance order, for prototype passes.
* **Pages are checked by the language.**
  * `Page::problems` refuses a formula that does not parse.
  * It refuses a formula that reads a name no edge feeds.
  * It refuses an edge whose value the formula never reads.

  The drawn feed edges *are* the formula's reads, so the node editor cannot show one thing while the formula does another.
* **A guard test** (`no_second_formula_parser`) fails when a new hand-written expression parser shows up anywhere in the workspace. Three files are excepted because they read numbers *with units*:
  * the input field (`ses-ui/src/expr.rs`);
  * the independent re-reading of printed sheet lines (`ses-report/src/verify.rs`), which is meant to be separate from the method;
  * unit text (`ses-units/src/parse.rs`).

## Consequences

* A code equation can use `ceil`, and a prototype can use `if(span > 240, 2, 1)`.
* One behavior changed for prototypes: an unknown function is now refused when the formula is parsed, not when it is evaluated. The error text for a missing name is now ``no value for `x` ``.
* Next: give the language **units**. Each page value already carries a unit, so a compute node could be checked for dimensional consistency (psi × in² = lb) as part of the dual run. The input field's unit arithmetic would then fold into this crate as well.
