# 0049 — One analysis sheet per group of alike members, fed the worst of them

**Status:** Proposed 2026-12-14

## Context

Applying a type makes a check slot on every thing that plays a role a
method checks (step 6). A house has dozens of headers, kings, studs and
wall segments. Until now nothing filled those slots: the engineer made each
check by hand, one thing at a time. In practice an engineer checks the
worst header of a family and writes "H1–H7 similar". The app should do
that, show it, and keep it honest when the building changes.

## Decision

**Grouping is a core rule, and it is data.** `ses_system::group` takes
members (an id, a *bucket* text, and numbers) and a `GroupRule`, and
answers groups. It names no domain.

1. *Same bucket.* Members share a sheet only with the same method, role and
   kind, and the same text for every property the rule does not ignore
   (default ignore: `mark`, `name`, and in the calc store `bearing`, which
   already moves the span).
2. *Close numbers.* A member's numbers are what its role's feeds read from
   it (`feed /span_ft span`, `feed /loads flow.force`). A member joins a
   group when, for every input, it is within the tolerance of the group's
   worst number: `|worst − x| ≤ max(percent × |worst|, absolute)`. Default
   10 %, 0 absolute; any input can have its own tolerance; a cap on members
   per sheet is optional. Plainly: **no member is designed for more than the
   tolerance above what it needs.**
3. *Worst first, first fit.* Members are taken worst first (by each input
   in feed order, then by name), and each goes into the first open group it
   fits, or starts one. The first member of a group governs its first input.
4. *Which end is worst is the role's word.* A feed is worst when high,
   unless the type file ends it with `low` (`feed /length_ft size.x low`:
   a shorter shear wall resists the same force). `Feed::worst`,
   `ses_system::Worst`.

**A group sheet is fed the envelope.** The sheet is one calc node with a
`check.of` edge to each member (attr `by = group`) and a `check.reads` edge
per input per member. When several reads fill one input, evaluation takes
the worst: the larger (or smaller, for `low`) number; for case loads, case
by case, the larger-magnitude axial, shear and moment. When two inputs are
governed by two members, the envelope is a little worse than any one real
member: on the safe side, bounded by the tolerance. Each member's reads are
recorded under their own binding names (`geo:/span_ft@k#n`), so a change to
any member, and nothing else, makes the sheet stale.

**Hand-made and issued sheets are never moved.** A slot filled by a check
made by hand (no `by`) or by an issued sheet is *pinned*. To take a member
out of a group, make its sheet by hand.

**Regrouping keeps sheets.** `POST /api/calc/projects/{id}/sheets` plans,
then: each group reuses the grouper's sheet that already covers most of its
members (its inputs, history and links stay); a new group's sheet starts
from the inputs and links of the sheet its governing member had; the
grouper's sheets left covering nothing are deleted (retired first, so a
member is never on two sheets and a flow never adds two sheets' loads).
A sheet's title follows its members (`header: H1, H2, H3 (+4)`) until the
engineer renames it. Because loads arrive along flows from sheets the plan
just made, the plan runs again (up to six passes) until it settles.
`GET …/sheets` is the plan without applying it.

**The rule is a node.** Space 51 `sheet_rule`, one content-addressed node
per project, `rule.of` to the project, saved with `?version=` like any doc
(`GET/PUT /api/calc/projects/{id}/sheets/rule`).

**Both directions are links.** Member → sheet: `GET /api/calc/things/{id}/checks`.
Sheet → members: `GET /api/calc/nodes/{id}/covers` (members governing
first, each one's numbers and which inputs it governs, and the envelope).

**Screens.** Engineering › *Member sheets*: the rule (tolerance, allowance,
cap, ignored properties, per-input tolerances), every planned sheet with
its members, their numbers and the governing member per input, what is
left alone and what could not be read, and *Make sheets*. A sheet's own
page opens with the members it covers.

## Consequences

* Safety comes from the envelope; the tolerance only trades the number of
  sheets against economy. 0 % makes a sheet per distinct member.
* Loads that are not in the building yet are not grouped on. A header's
  tributary width is typed on its sheet, so headers with the same span but
  different tributaries share a sheet unless the engineer splits them.
  When drafting can give a tributary (a `tributary` share, or a reading),
  it is one more `feed` line in the type file and grouping follows.
* A member whose numbers cannot be read (a header over nothing) is listed,
  not grouped.
* An upstream member without a sheet feeds zero until its sheet runs; the
  page marks such numbers "waits for upstream" and the next pass fixes it.
