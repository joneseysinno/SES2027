# The system core

One model, [`ses_system`](../../crates/ses-system/src/lib.rs). Why:
[decision 0037](../decisions/0037-systems-core.md). The plan, one step at a
time: [system-core.md](../plans/system-core.md).

The app knows things, kinds, relationships, flows, types, roles and views.
It does not know whether a thing belongs to a building, a crane mat or a
suspension. That is data in a library. This crate has no domain words; a
test reads the source and fails if one appears.

## The words

| Word | What it is |
| --- | --- |
| Thing | One record: a kind, a level, a body, a stable id. `parent` is containment. `props` holds material and form. |
| Level | Part, element, assembly, system. A system may hold a system. |
| Kind | A library row: the faces it offers, and the kinds it is (`is-a`). A child inherits its parents' faces. |
| Relationship | One stored id (`rel.flush`), a word for the screen, and synonyms for search. See [relationship-vocabulary.md](../plans/relationship-vocabulary.md). |
| Place | The relationship that sets a pose: which face it meets, where along it, the gap, the quarter turns, the flip. |
| Flow | A quantity from one port to one or many. [`waves`](../../crates/ses-system/src/flow.rs) orders things so a later thing waits on everything that flows into it. A cycle is flagged and left out of the waves. |
| Type | A reusable shape with roles. Unchecked until an engineer checks it. |
| Role | A slot: a kind, a rule that makes it, the method that checks it, and how each input is fed. |
| View | A query: kind (a descendant counts), level, role name, and the thing it must sit inside. |

A kind reference is a name until the library step stores it as a node.
A thing id is a string until the store step keeps it as a `NodeRef` for life.

## Placement

[`ses_system::solve`](../../crates/ses-system/src/place.rs) places boxes the
way the drafting window does: exact integers, quarter turns only, so a
chain of relationships does not drift. A face frame comes from the body.
The kind must offer that face, including a face inherited from a parent.
Flush slides a thing along the face it meets. Up to changes its size. Centered
lines the middles up. A circle of places is flagged.

The drafting window still solves its own designs. A test builds the same
boxes both ways and compares poses. Moving the window onto this solver is
a later step.

## What a suite does

A suite reads things and links its own nodes to them. It does not own the
things, and a thing does not grow a field that names a suite. Older stores
still have their own enums. Each relationship they store maps to exactly
one [`Meaning`](../../crates/ses-system/src/vocab.rs), and the match is
exhaustive:

| Store | Method |
| --- | --- |
| Criteria parts editor | `Relation::core` |
| Drafting tree | `Rel::core` |
| Drafting window | `RelKind::core`, and a place is `rel.mates` |

`criteria.held` and `criteria.holds` are both `rel.supports`. Held points
backward: the other thing supports this one.

## Adding a domain

Add kinds, types and view styles as data. Do not add a word for that
domain to `ses-system`. A method lives in `calcs/`. When a later step
attaches one to a kind, it applies to that kind and to anything that
[`is_a`](../../crates/ses-system/src/kind.rs) that kind.
