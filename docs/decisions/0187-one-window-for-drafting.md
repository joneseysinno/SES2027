# 0187 One window for drafting

Status: Proposed 2026-12-24 (aj: "we want just 1 3d view"; "the tree lists the parts and assemblies of the drawing. we should be able to filter according to level--part/member, assembly, system"; "i like this system" of the dock and wheel mock-up).

Context: a building was drawn in several windows (Building, 3D model, designs, sets read from a PDF), each with its own ribbon, and the model got about half the width. The app also has to work on a tablet and a phone.

## Decision

* **Drafting opens on the model**, in one 3D window that fills the page. The project tree slides over it from the menu button.
* **Left edge: what is in the model.** Four see-through icons (Systems, Assemblies, Members, Drawing set) each open one list. The open list is also the level: it decides what a click in the picture picks. A click on a stud picks its wall while assemblies are open and the stud while members are (`nest::meant`).
* **Right edge: what goes with it.** Four places that never move: what it is, what to add, checks, how it looks. Their names and contents go with the list being worked in.
* **One list of commands** (`commands::CMDS`), each with two letters. The dock along the bottom, the wheel on a right click (or a finger held still), the search (Ctrl+K) and All are four views of it, and every one of them ends in the same `run`. Seven commands are at hand for each list and for what is picked. Verify is always up, Detail always down and the calc sheet lower left, so the hand can learn them.
* **Only what works is listed.** A command that cannot apply to what is picked is dimmed.
* **Hiding is the window's.** `show_only(keys)` leaves some of the scene in the picture and in reach of a click, for a system, a set of walls or the inside of one assembly. Nothing is hidden in the saved model.
* Closing a list keeps its commands, so there is room to work. The ✕ beside them brings the everyday ones back.
* Under 1200 px one side is open at a time; under 600 px five commands and All.
* **Building leaves the project tree.** Its sheets and its 3D view stay at their paths (`/drafting/sheets`, `/drafting/building`), and nothing of it is deleted: wind, snow and seismic still read the building's typed sizes, which are listed as "Building sizes, typed".

## Consequences

* Letters over the model run commands: the window's own one-letter keys (G, T, F, O, U, L, B, V, N, P, S) are reached by two. Letters right after a digit still type a unit (`300mm`). The other 3D views keep the one-letter keys.
* The lists are words of the program for now: `SystemFunction` has bearing and lateral only, and `nest::role` reads what a thing is from its kind.

## Not done

* Shapes that were pulled are listed under Members but are no things of the model, so they cannot be in a system.
* A set is still checked on its own screen. Designs, loose drawings and field assemblies keep theirs.
* Two fingers do not zoom or turn the model yet.
* Following a load all the way down: the load path shows one step each way.
