# 0188 Systems are data, everything drawn can join one, and Follow walks it

Status: Proposed 2026-12-24 (aj: "we want to do what makes it easiest to follow complex range of systems and assemblies"; "just worry about structural for now. we want the base done correctly to where it would be fairly easy to link in later"; "we need a way to delete members and systems etc"). Extends 0144 and 0187.

Context: `SystemFunction` was an enum of bearing and lateral, so a new kind of system was code. A pulled shape is not a thing, so it could not be in a system. An assembly could not hold another. The load path showed one step each way.

## Decision

* **A kind of system is a few lines in `crates/ses-system/kinds/*.systems`**: its name, what it is for, and which relationships it passes and which way. `SystemFunction` is the id of one. The words for the two levels below a system (Members, Assemblies) are in the same file. The core still holds no word of a domain; a relationship it does not know is declared by a library (`vocab::declare`).
* **A person names systems.** A named system is a node that says which kind it is like. Bearing and Lateral are always there.
* **A piece is a thing or a pulled shape**, and joins either way by the same edge (`draft.in_system`). An assembly made in the window is a node (`draft.drawn_assembly_of` its project, space 87) and holds pieces and assemblies by `draft.in_assembly`. A piece or an assembly is in one assembly at most, and none is inside itself. What an assembly is in, all of it is in.
* **Follow** (`ses_system::follow`) starts at what nothing in the system passes to and goes a step at a time to what each passes to, so a step holds everything reached at once. `through all` goes on through whatever the model links; `through joined` stays in what has joined. Pulled shapes pass by touching. Doors, windows and connections are not steps. In the window the step is gold, the steps behind it keep their color and the rest can be hidden.
* **Delete is one act** (`POST /drawn/delete`): what is picked goes. A deleted assembly takes what is in it; "Take apart" lets go of the pieces and keeps them. A deleted named system leaves its members in the model; Bearing and Lateral are emptied. The bin is beside the row and in the dock, and the Delete key does the same.
* **Undo keeps the groups too.** A deleted shape gets a new node when it is undone, so a kept step names shapes by key and name, never by node.

The proof is `crates/ses-system/tests/machine.rs` and `a_made_up_machine_is_drawn_joined_and_followed_from_data` in suite-draft: a made-up machine with its own kinds, relationships and system, from data files alone.

## Consequences

* Older projects read as before: `bearing` and `lateral` are the ids they stored.
* Analysis compares a system by the kind it is `like`, so a wall in "North wing bearing" is checked as bearing.
* A shape's own undo is the drawing's. Deleting an assembly of things and shapes takes one undo for the things and one for each shape.

## Not done

* One stud that its wall's type lays out cannot be deleted alone; change the wall's type or its spacing.
* No machine kinds are shipped, and nothing is drawn see-through.
* Follow shows which things pass to which, not how much; the loads stay on the calc sheets.
