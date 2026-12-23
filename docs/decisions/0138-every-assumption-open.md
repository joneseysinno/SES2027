# 0138 Every assumption is open to the engineer

Status: Accepted 2026-12-23 (aj: "the engineer on analysis sheets need to be
able to change all input settings ... the calculator has it in the calc but
the engineer has no way to modify the assumption ... give each category its
own card. wood needs control over each factor. we can have defaults, but
engineer needs to be able to make changes quickly and easily"; "I can't
easily put L in beam bracing length"; "need info button for every input with
code, example and other notes")

Context: the wood beam worked with about thirty numbers the form did not
show: reference values, wet service, temperature, size, volume, stability
and duration factors, the creep factor, patterned loads. They were right by
default and could not be changed. An expression could name typed inputs only,
so the design span, which the sheet works out, had no name. Most inputs had
no help, or no code reference.

## Decision

* **A blank box is a question the sheet answers.** An assumption is an
  optional number (`Kind::optional`). Blank means the calculator's value.
  `Method::in_use` lists that value and where it comes from, and the form
  shows it grey in the empty box ("1.15"), with its source in the info part.
  Typing replaces it. The line under a typed box keeps the calculator's
  value in sight, with a button that goes back to it.
* **The check reads the engineer's value in the one place it read its own.**
  For wood, `ses_wood::own` holds the list (`own_values!`), so a factor is
  one line there, one line where it is applied, and one box. Tests type the
  calculator's own value into every box (nothing may change), halve each
  factor (its check must move), and require a box for every line.
* **A value stays with what it was typed for.** Fb and CM go with the
  species and grade or product, CF, CV, CL, b and d with the section. For
  another member, in the sizing table or after a change, they are set aside
  and the box says so in red. Otherwise an Fb typed for one lumber would
  size every glulam. Typing one keeps the member on the sheet, as Use does:
  the sheet stops following Suggested until told to again.
* **A box names only the checks it moves** (`InputSpec::drives`, tested by
  typing in every box), and a card shows its worst ratio, not all of them.
* **What was changed is on the record.** The step "Values set by the
  engineer" prints each value beside the one it replaced, with the reason
  typed; a note on the result says the same; and the printed inputs show the
  value in use for each blank box, with its source.
* **One card for each category**, the most changed at the top. No input
  hides under "More". A card seldom opened starts closed (`Group::folded`),
  says how many values on it are the engineer's, and opens itself when there
  are any.
* **Numbers the sheet works out have names** (`Method::derived`): `L`, `b`,
  `d` on the wood beam. With several spans `L` is the longest and `L1`, `L2`
  are each one. Each says which inputs it is worked from, so an expression
  that would go round in a circle is refused; the rest are worked until
  nothing moves (`exprs::settle`).
* **A box offers the names it can take** ("x ="), and usual entries as
  buttons (`InputSpec::picks`: `L`, `L/2`).
* **The info part has a fixed order**: what it is, what a blank box means,
  code, where the value comes from when no code sets it, example, notes,
  limits. `Schema::unexplained` lists inputs that lack one, and a test keeps
  a list of calculators still to do, which may only shrink.

No stored sheet changes: the golden results of `wood.beam` (6.2.0) and
`wood.column` (3.1.0) are the same to the last digit. NDS Table 2.3.3 (Ct) is
new in the code library, typed from memory and marked `?`.

## Left

* The older sheets built by hand, which have no form of their own to open.
* On the special concrete shear wall a typed φ for shear is used for every pier.
* The bearing area factor Cb is one number for all supports.
* A typed CL is one number for every load combination.
