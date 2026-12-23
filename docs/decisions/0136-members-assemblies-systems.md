# 0136 Members, assemblies and systems

Status: Accepted 2026-12-23 (aj: a beam should not be "a system, more like an element or a member"; and "we call them assembly and use ifc system the same way as ifc--wall assembly becomes a system when linked to analysis for bearing and lateral for example").

Context: the library called everything it draws a system, and ranked a beam, a column, a footing, a wall, a floor and a roof as systems. IFC calls a beam an element (`IfcBeam`), a stud wall a whole broken into elements (`IfcWall`, ELEMENTEDWALL), and keeps system (`IfcBuiltSystem`) for elements grouped by a shared function. Mechanical engineers call the wall an assembly. Report: https://claude.ai/artifact/V3g9YGiLWbbNcqtBaftryV

## Decision

* **Element, called a member when it runs along a line**: a beam, a column, a footing. **Assembly**: elements that act together, so a wall, a floor, a roof, a foundation, a post line. **System**: a function assemblies share, such as bearing or lateral. The order of the four ranks (ADR 0028) does not change.
* **The library's Systems shelf is two**: Members (beam, column, footing) and Assemblies (wall, floor, roof). The panel's System slot is called Made from, and the In the model tab is Model so that five tabs fit on one line.
* **Ids do not change.** `system/beam`, `system/column` and `system/post-line` stay as they are, because saved projects name them.
* **Saved things keep the rank they have.** A check goes stale when the record of a thing it reads changes, and a word is no reason to redo a check (`Model::keep_ranks`). A prototype saved as a system reads as what its kind is now, so new things get the new rank.

## Not yet

* Linking an assembly to a bearing or lateral system. An assembly holds its elements, one parent each; a system would be a link across assemblies, so one wall can be in several and stays an assembly.
* An IFC class and type on each kind, for an exporter.
* The designs view's own groups (element, assembly, system) are named by the person and are untouched.
