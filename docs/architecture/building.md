# The building

One catalog, [`ses_building`](../../crates/ses-building/src/lib.rs). Why:
[decision 0034](../decisions/0034-one-building-catalog.md).

[Decision 0037](../decisions/0037-systems-core.md) keeps these names as the
building library's typed names. [`Thing::kind_path`](../../crates/ses-building/src/lib.rs)
is that name in [`kinds/building.kind`](../../crates/ses-system/kinds/building.kind).
The core ([`ses-system`](system.md)) does not know them. Add a thing here
as this page says, and add the same path to the kind file.

## The words

| Word | What it is |
| --- | --- |
| Criteria | The site and the building specifics that determine the forces: location, ground snow, wind speed, exposure, seismic hazard, site class, risk category, enclosure, the seismic force-resisting choice, materials, and the dead and live load of a surface. |
| System | A function shared across assemblies, as IFC uses the word: gravity (bearing), lateral. An assembly is in a system when it is linked to it, and may be in several (ADR 0144). The kinds of system are data (`kinds/building.systems`), and a person can name more of each kind (ADR 0188). The building as a whole also has this rank. |
| Assembly | Elements that act together: a wall, a floor, a roof, a foundation, a post line. A template fills an assembly. |
| Element | One member: a beam, a column, a footing, a header, a trimmer, a king, a joist, a window, a door, a stud. |
| Part | One piece of an element: a ply. |

A wall is an assembly. A header is an element of that wall. Criteria determines the force on the wall. The header is sized from that force. The header is stored once.

The seismic force-resisting system is a building specific (a row of ASCE 7 Table 12.2-1). It is a pick on Building criteria (ADR 0047), with the diaphragms, stories, occupancy and framing. It is not the wall. Building criteria holds decisions, never geometry: the building's sizes are on Building sizes, beside the sheets that read them (ADR 0210). They are filled in from the 3D model when an engineer says so (ADR 0218), or typed.

A surface's `Wall` load is the exterior-wall dead and live load. It is not the wall itself.

## What already exists

The catalog is the name. Older stores still use their own enums, and each one maps onto a `Thing`. The map is exhaustive, so a new variant does not compile until it names a catalog entry.

| Store | Rust type | What a new kind must do |
| --- | --- | --- |
| Systems saved with criteria | `ses_criteria::parts::PartKind` | `PartKind::thing` |
| Drafting groups | `suite_draft::design::GroupLevel` | `GroupLevel::rank` |
| Derived framing | `ses_framing::MemberKind`, `LayerKind` | `thing` |
| Scene place tree | `ses_view::scene::Level` | `Level::rank` |
| A plan read from a PDF | `ses_plan_read::OpeningKind` | `OpeningKind::thing` |

A block on the snow, wind, and seismic sheets is a projection of the roof systems (`Structure::blocks`). Those sheets do not declare a roof. A diaphragm opening and a shear-wall opening are check geometry for a method. An opening in the building is `Thing::Opening`.

A doubled joist and a tail joist are both `Thing::Joist`. The doubling and the cut are roles of that joist, not new kinds. `MemberKind::Beam` is a beam on its own (`system/beam`), shown on the framing plan. A header is `member/beam/header`, a beam inside a wall.

`Thing::Plate` is `member/plate`, the wall plate. Sheathing and a ply are `plate/sheathing` and `plate/ply`. Those share the geometric kind `plate`, which is also the parent of a crane mat. The library calls the wall plate "Wall plate" so the two are not one kind. A lintel is `member/beam/lintel` in the kind file. It is not a catalog entry until a store has one to map.

## Adding a thing

Add it to `ses_building::Thing` and to `Thing::rank`. Then map the store that already has it. A sheet that needs a header uses `Thing::Header`. It does not add `struct Header` for the building.

King studs are in the catalog so the wall-window template can name them. No store writes one yet.
