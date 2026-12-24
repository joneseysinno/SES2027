# 0144 A system is a link, and a wall can have several

Status: Accepted 2026-12-23 (aj: "wall assembly becomes a system when linked to analysis for bearing and lateral for example", then "start on that").

Context: ADR 0136 settled the words. A wall is an assembly; bearing and lateral are systems. Nothing stored which wall is in which, so analysis could not ask for "the lateral system".

## Decision

* **A system is one node per project and function**: bearing and lateral (`building_system`, space 84). The node is made the first time something joins it.
* **An assembly is in a system by an edge**, `draft.in_system` (`thing`, `system`). A wall in both has two. It stays an assembly with one place in the model. This is IFC's rule too: an element is part of one whole, and assigned to as many systems as it serves.
* **Assemblies and members can join**: walls, floors, roofs, footings, beams, columns. Connections, openings and coverings cannot.
* **The thing's record does not change**, so joining a system makes no check stale. It is one undo step, and a deleted wall that is undone comes back in its systems.
* **The engineer decides.** When something bears on a wall that is not in the bearing system, the panel says so and does nothing.
* **Another suite asks through `ses_ports::SystemSource`.** Analysis lists each system on the Member sheets page with the checks of each thing in it. A check counts for the system its method is about: a shear wall check never makes a wall look checked for bearing.
* **This edge does not say which check covers a wall.** That is `check.of`, as before.

## Not yet

* Starting the missing checks of a system from that list: built since for wood walls in the lateral system, ADR 0147.
* Reading a scanned wall's bearing and shear ticks (ADR 0054) into its systems.
* More systems (gravity framing apart from bearing walls, uplift). One more `SystemFunction` each.
* Systems of pieces made by pulling (ADR 0128), which are not things of the model.
