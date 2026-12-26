# 0207 A named system takes in what is alike

Status: Proposed 2026-12-25 (aj, 2026-12-25: "an automatic similar type member system", and "Next" to the offer that alike pieces drawn later join a saved group). Extends 0188 and 0206.

Context: the groups of 0206 are worked out and have no name. A named system has a name and a load path, but holds only what a person put in it.

## Decision

* **A named system may keep rules.** A rule is a type and the sizes that differ from the type's own, or the type in any size. It is made from what is in the system, so nobody writes one.
* **After each edit of the model the rules are applied**: what fits is in, what a rule put in and no longer fits is out, and the answer says so. It is part of the edit, so one undo takes back both.
* **When all that a rule holds changes the same way, the rule goes with it.** Four 9' walls made 10' together stay in their system, which now takes in 10' walls. One made 10' leaves.
* **A person's say wins.** What a person put in is not taken out by a rule. What a person took out does not come back, until they put it in again.
* **How it is kept**: the rules and what was left out are on the system's node; the edge of a thing that a rule put in says so (`by`, the rule's key). The thing's own record does not change (0144).
* A verified thing that joins gets the system's sheet as when a person puts it in (0180).

## Consequences

* A wall may join a system that works as bearing or lateral without a person looking at that wall. That is what turning the rule on asks for. It is off unless asked, and Bearing and Lateral themselves have no rules.
* An older system has no rules and works as before.

## Not done

* Pulled shapes are drawn in their own document, so no rule takes them in; they are put in by hand.
* An assembly's makeup is no rule: its pieces are each taken by their own type.
