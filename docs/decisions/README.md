# Decisions

One short file per decision that shapes how SES is built, numbered in order.
Copy the template, keep it under a page, never rewrite history: if a decision
changes, add a new file that supersedes the old one and say so in both.

| # | Decision | Status |
| --- | --- | --- |
| [0001](0001-one-save-path.md) | One save path for every screen; rules stay with each suite | Accepted 2026-12-01 |
| [0002](0002-versions-and-change-feed.md) | Versions in the graph, saves announced on a feed | Accepted 2026-12-02 |
| [0003](0003-calculations-on-the-graph.md) | Calculators are shared methods; saved calcs are graph nodes | Accepted 2026-12-02 |
| [0004](0004-all-data-through-infinite-db.md) | All SES data goes through the infinite-db 0.5 ledger | Accepted 2026-12-04 |
| [0005](0005-shared-values-and-code-library.md) | Criteria values are shared nodes; calculators link to them | Accepted 2026-12-04 |
| [0006](0006-design-codes-in-the-graph.md) | Design codes are a graph of editions, provisions and encodings | Accepted 2026-12-05 |
| [0007](0007-code-library-database-is-master.md) | The database is the master copy of the code library; the higraph is read from it | Accepted 2026-12-05 |
| [0008](0008-criteria-sheets-in-an-adopted-code-frame.md) | Criteria sheets read the code library in the project's adopted frame | Accepted 2026-12-05 |
| [0009](0009-building-geometry-as-part-nodes.md) | Building geometry is part nodes joined by step hyperedges | Accepted 2026-12-05; storage superseded by 0013 |
| [0010](0010-roof-snow-per-roof-and-step.md) | Roof snow is worked per roof and per roof step, from the code library | Accepted 2026-12-05 |
| [0011](0011-seismic-building-and-combinations-from-the-library.md) | Seismic building sheet and load combinations read from the code library | Accepted 2026-12-05 |
| [0012](0012-wind-building-sheet.md) | Wind on the building: envelope where low-rise, directional otherwise, plus C&C | Accepted 2026-12-05 |
| [0013](0013-building-as-connected-parts.md) | The building is connected parts; blocks are made from them | Accepted 2026-12-05 |
| [0014](0014-site-data-from-coordinates.md) | Site values (elevation, Kzt) are proposed from the site's coordinates | Accepted 2026-12-05 |
| [0015](0015-framing-systems.md) | Floors call out a framing template; members, checks and schedules are derived | Accepted 2026-12-06 |
| [0016](0016-plans-read-from-pdf.md) | Plans are read from the PDF's lines and proposed to the parts | Accepted 2026-12-06 |
| [0017](0017-building-drafting-library-and-views.md) | Building drafting: a company library, 3D items, views as SVG | Accepted 2026-12-06; superseded by 0018 |
| [0018](0018-building-tree-relational-sheets.md) | The building is one relational node tree; sheets are 2D, Rickert style | Accepted 2026-12-06 |
| [0019](0019-node-editor-canvas.md) | The node editor is a Blender-style canvas over the place graph | Accepted 2026-12-06 (testing) |
| [0020](0020-reading-flow-details-drawing-view.md) | Relationships read left to right; detail nodes; a drawing view | Accepted 2026-12-07 (testing) |
| [0021](0021-retaining-wall-what-if-reinforcement.md) | Retaining wall: what-if reinforcement, free body and bar schedule | Accepted 2026-12-07 (testing) |
| [0022](0022-propped-wall-base-bars-and-bearing-basis.md) | Propped wall: soil-face base bars cut off, bearing basis by wall type | Accepted 2026-12-07 (testing) |

## Template

```markdown
# NNNN Title

Status: Proposed | Accepted YYYY-MM-DD | Superseded by NNNN
Context: what problem forced a choice.
Decision: what we do now, in one or two sentences, then details.
Consequences: what gets easier, what gets harder, what is left to do.
```
| [0023](0023-exact-lengths-and-units.md) | Lengths are exact integers of 1/640 mm; units only change printing | Accepted 2026-12-08 |
| [0024](0024-drafting-window-camera-is-the-origin.md) | Drafting window: the camera is the origin; WebGPU only; n-D | Accepted 2026-12-08 |
| [0025](0025-drafting-window-on-webgpu.md) | Drafting window on WebGPU: one Rust renderer, served as wasm | Accepted 2026-12-08 |
| [0026](0026-parts-drawn-from-their-fields.md) | Parts drawn from their fields; scenes with semantic zoom | Accepted 2026-12-08 |
| [0026](0026-single-curtain-cantilever-stems.md) | Cantilever stems may have one curtain (11.7.2.3 exception); designer picks | Accepted 2026-12-08 |
| [0027](0027-parts-from-scratch-and-a-3d-mouse.md) | Parts made from scratch in the drafting window; a 3D mouse | Accepted 2026-12-08 |
| [0028](0028-assemblies-and-systems-from-elements.md) | Assemblies and systems made from elements; copies and repeats | Accepted 2026-12-08 |
| [0029](0029-flush-up-to-centred-relationships.md) | Flush, up to and centred: relationships after a part's place; splitting a repeat | Accepted 2026-12-09 |
| [0030](0030-analysis-sheet-layout.md) | Analysis sheets: the page scrolls, pods collapse, inputs sit in one centered column | Accepted 2026-12-09 |
| [0031](0031-shapes-as-part-bodies.md) | Steel shapes and lumber as part bodies; the Member tool | Accepted 2026-12-09 |
| [0032](0032-wood-diaphragm-derived-page.md) | Wood diaphragm: loads by source, wall lines linked by label, flexible or rigid, derived page with pictures | Accepted 2026-12-09 |
| [0033](0033-one-input-component.md) | One input component for every typed entry; pages follow the saved document | Accepted 2026-12-09 |
| [0034](0034-one-building-catalog.md) | One catalog for the building: a wall is a system, criteria determines the forces | Accepted 2026-12-09 |
| [0035](0035-retaining-wall-your-design-and-optimized.md) | Retaining wall: your design is the sheet, the optimized design beside it; a page follows the run it shows | Accepted 2026-12-09 |
| [0036](0036-json-is-never-a-store.md) | JSON is never a store: records are links, tags and CBOR; prefs on the person; copy-and-convert migration | Accepted 2026-12-09 |
| [0037](0037-systems-core.md) | One system core; buildings, crane mats, turbines are libraries of data on it | Proposed 2026-12-10 |
| [0038](0038-node-editor-graph-king.md) | The node editor draws lenses over the whole graph, on WebGPU, in n-D | Proposed 2026-12-10 |
| [0039](0039-special-structural-wall.md) | Special structural wall: one wall, typed demands, ACI 318-19 | Accepted 2026-12-10 |
| [0040](0040-wall-openings-and-loads.md) | Special structural wall: derived shear and moment, openings, f′c flagged | Accepted 2026-12-10 |
| [0041](0041-special-wall-boundary-triggers.md) | Special wall: boundary elements only where 18.10.6 triggers them; ordinary edges get 18.10.6.5 ties | Accepted 2026-12-10 |
| [0042](0042-lintel-strut-and-tie-and-pictures.md) | Special wall lintels as strut-and-tie coupling beams; result pictures of forces, stresses and bars | Accepted 2026-12-10 |
| [0043](0043-concrete-beam-and-lintel.md) | A concrete lintel is the rectangular beam check with opening loads | Accepted 2026-12-10 |
| [0044](0044-wood-beam-and-header.md) | A wood header is the NDS beam check, one combination at a time | Proposed 2026-12-12 |
| [0045](0045-special-wall-sheet-refactor.md) | Special wall sheet: geometry, loading and construction pods with minimum reinforcement, cover condition and default boundary extent | Accepted 2026-12-12 |
| [0046](0046-one-report-audit-and-input-pictures.md) | One report and a multi-reviewer audit sheet for every analysis sheet; printed arithmetic re-checked; a picture in every input pod; input usage graph | Accepted 2026-12-13 |
| [0047](0047-building-criteria-as-picks.md) | Building criteria are project-wide picks (data file, `pick.is` edges); Table 12.2-1 in full; geometry belongs to Drafting | Proposed 2026-12-14 |
| [0048](0048-load-entry-from-building-and-diaphragm.md) | A load is a label and a table of types, filled from a building surface, a diaphragm line, or by hand | Accepted 2026-12-14 |
| [0049](0049-one-sheet-per-group-of-alike-members.md) | One analysis sheet per group of alike members, fed the worst of them | Proposed 2026-12-14 |
| [0050](0050-nodes-view-and-right-click-relationships.md) | The drafting window shows the structure as nodes (glass boundaries, dots, names, relationship wires); a right click shows one node's relationships across suites | Proposed 2026-12-14 |
| [0051](0051-scanned-drawings-to-things.md) | Drawings read from a PDF (scanned or CAD) become checked finds on the graph, then things placed by dimensions | Proposed 2026-12-14 |
| [0052](0052-architectural-set-to-structural-sheets.md) | An architectural set (plans, elevations, sections, notes, markups) becomes a proposed structure to check and structural sheets | Proposed 2026-12-14 |
| [0053](0053-project-files-and-a-document-library.md) | Outside documents are filed onto projects from one library; sizing reads catalog rows and opens the original on request | Accepted 2026-12-14 |
| [0054](0054-wall-roles-edits-stairs-elevations-takeoff-nodes.md) | Walls carry bearing/shear/non-structural ticks, finds can be dragged and typed over, stairs and elevations are read, shear walls brace for lateral, and the takeoff opens in the drafting window as nodes | Proposed 2026-12-14 |
| [0055](0055-stage-pages-side-by-side-or-a-right-tab.md) | Stage pages sit side by side when they fit; otherwise the closed page is a tab on the right | Accepted 2026-12-14 |
| [0056](0056-point-loads-on-a-special-wall.md) | Point loads on the special wall: factored per case, split to piers and lintels, with bearing (22.8) and effective-length (11.2.3.1, 11.5.3.1) checks | Accepted 2026-12-14 |
| [0057](0057-wood-and-concrete-columns.md) | Wood and concrete columns are two worksheets fed by the force flow and sized by an optimizer shown beside the engineer's choice | Proposed 2026-12-14 |
| [0058](0058-handles-pieces-roof-slopes-stair-sheet-walls-in-3d.md) | Every find has handles; outlines and roof bays split into pieces checked for re-entrant corners; roof slopes come off the elevations; stairs get a sheet; walls show their openings in 3D and open up close | Proposed 2026-12-14 |
| [0059](0059-a-small-learner-for-reading-and-writing-drawings.md) | A small learner of our own (not a vector database) learns each office's drawings from the engineer's answers on the scan review, proposes a second opinion with reasons, asks about the least sure first, and draws structural sheets in a learnt style | Proposed 2026-12-14 |
| [0060](0060-plans-read-as-framing-plans-and-added-openings.md) | A plan reads as the framing plan of what its walls carry, members are drawn one by one, and openings can be added | Proposed 2026-12-14 |
| [0061](0061-wood-design-values-and-maker-scl-in-the-code-library.md) | NDS Supplement Tables 4A-4D (every grade, Southern Pine, MSR, timbers) and Weyerhaeuser / Boise Cascade SCL are code library data; SCL deflection adds shear | Proposed 2026-12-14 |
| [0062](0062-dropdowns-used-by-tree-and-stage-order.md) | Dropdowns are EngineerInputs with their meaning in the info part; every input can show the graph tree of where its value goes; stage pages keep document order (inputs left) and the chosen tab survives a remount | Proposed 2026-12-15 |
| [0063](0063-plan-time-by-hand-and-construction-support.md) | Time on a plan card is typed in or corrected in place with its history kept on the graph; step timers sit beside their text; Construction Management becomes Construction Support (questions while others build) | Accepted 2026-12-15 |
| [0064](0064-flattened-pdfs-several-pdfs-per-set-and-sets-kept-in-project-files.md) | PDFs with no layers are read by pen weight; several PDFs are read as one set; every PDF read is kept in the project's files tagged "drawing set" and the project code | Proposed 2026-12-15 |
| [0065](0065-structural-sets-door-swings-framing-built-walls-by-hand.md) | Pages drawn as stream arrays are read (structural sets); a framing plan's walls are the storey under it; door swings and elevations tell doors from windows; joist, truss and rafter bays are built (split roofs one per piece, rafters at their slope); walls added and deleted by hand | Proposed 2026-12-15 |
| [0066](0066-structural-sheets-made-from-the-drawing-framing-drawn-by-hand.md) | Structural sheets are made from what the takeoff built (the drawing); beams are proposed where joists end with no wall under them; joists, trusses, rafters and beams are drawn on a plan by hand and kept when proposing again | Proposed 2026-12-15 |
| [0067](0067-analysis-ribbon-category-menus.md) | The analysis ribbon reaches a sheet through its category menu; the tree still lists saved runs | Proposed 2026-12-15 |
| [0068](0068-one-drawing-from-several-sheets.md) | Plans of one storey of one building, from one PDF or several (architectural and structural), combine into one view: finds both show are one, the surer kind wins, what only one shows joins | Proposed 2026-12-15 |
| [0069](0069-audit-textbook.md) | The audit sheet becomes an audit textbook: each calculator's theory, derivations, reasons and sources (code library and the office's textbooks) on the graph, the sheet's numbers as worked examples, and a verification mark per point | Proposed 2026-12-15 |
| [0070](0070-load-combinations-follow-the-adopted-edition.md) | Load combinations come from the code library in the project's ASCE 7 edition (no typed factors; 7-22 snow is strength level); every calculator ships its audit textbook (a test fails without one) | Proposed 2026-12-15 |
| [0071](0071-utah-ground-snow-from-the-study-grid.md) | Utah ground snow load is read offline from the Utah Snow Load Study grid (downloaded once into the library): the larger of the USU page's value and the grid at the site; accepted for IRC and IBC 2021 projects, reference only under IBC 2024 | Accepted 2026-12-15 |
| [0072](0072-fire-resistance-construction-type.md) | "Construction type" becomes "Fire-resistance construction type (IBC Ch. 6)"; IBC Table 601 and the exterior-wall table (602 / 705.5) are library data; criteria can print code tables in an input's info part | Proposed 2026-12-15 |
| [0073](0073-roof-snow-roof-by-roof.md) | Roof snow roof by roof: typed roofs are nodes (space 66) that may follow a drawn part; each roof its own Ce, Ct, pf, Cs, ps; slippery curves and the 7-22 R-value Ct in the code library; ps of every roof leads the sheet | Proposed 2026-12-15 |
| [0074](0074-wind-cc-sheet-and-loads-on-parts.md) | Wind C&C is its own criteria sheet beside Wind (MWFRS), each element group at its own effective wind area; every wind pressure and force is linked to the building parts it acts on by a `value.on` hyperedge | Proposed 2026-12-15 |
| [0075](0075-textbook-beside-the-results.md) | Every sheet's results page has a Results / Textbook switch: the book beside the sheet, with the sheet's own steps under each topic | Proposed 2026-12-15 |
| [0076](0076-story-table-for-seismic-weight.md) | The seismic sheet takes W from a story table: levels and rows of a Building loads component × an area, with 12.7.2 snow, partition and storage shares from the code library; levels and rows are graph nodes linked to their surface | Proposed 2026-12-15 |
| [0079](0079-alternates-and-schedules.md) | A sheet may offer alternates (contractor options): shared option nodes linked from a per-sheet offer node, checked again on every read; Engineering › Schedules lists each sheet's member by mark with its alternates. The wood beam's loads picture draws the loads as entered, and the wood beam gains its detailed level (free body per combination, shear with the ends left out, stability, bearing) | Proposed 2026-12-15 |
| [0080](0080-wood-beam-sizing-first.md) | Wood beam sizing first: clear opening and bearing per end (jack studs by count or Auto, post, plate, wall, hanger), span centre to centre of bearing; one load list drawn like a beam program (labelled bands, scaled point arrows, ruler); families to size are `size.tries` edges to shared family nodes (spaces 71-72); the sheet follows Suggested until a section is kept; per-pod collapsed More | Proposed 2026-12-15 |
| [0081](0081-accept-on-the-drawing-and-a-properties-panel.md) | Scan review: accept and discard chips on the drawing (A, D, Tab least sure first, Shift+A with openings, box select, folded badges); the right side shows the properties the graph needs with where each came from (typed, read, conflict, assumed); sheets that disagree keep the architect's value and the other beside it; Build reads plate height and footing depth; decks are a kind | Proposed 2026-12-15 |
| [0082](0082-notes-read-as-assemblies.md) | The whole set is read: numbered general notes rebuilt from text pieces and plan labels are read as assemblies (studs, framing, spacing, sheathing, headers), kept as note nodes (space 73); which finds each covers is worked out from scope words and where a label sits (label > narrow note > general note; the find's own and typed values win); notes are accepted or discarded on the review and Build carries their values; an accepted note becomes a shared, unchecked system-core type whose roles the things it covers play | Proposed 2026-12-15 |
| [0083](0083-prototypes-ports-and-connections.md) | Systems and connection details are prototypes (values with formulas, ports with port kinds, generators, held prototypes, roles, notes); variations derive and hold only changes; things pin their prototype's version and hold only overrides (space 76), flagged when it changes; tweaks on a project save to the library as a variation; a connection is a physical `conn.joins` hyperedge with a thing of its own for its parts; spaces 74-76 | Proposed 2026-12-16 |
| [0084](0084-bodies-gestures-and-generated-members.md) | Core bodies are a box, a named section along an axis, or a prism (outline + depth), each placed by its box; a path or outline drawn on a level's face becomes placed things pinned to their prototype (sizes from its values); generators lay out members in the host's frame (repeat, run, once, at each feature), worked out, never stored | Proposed 2026-12-16 |
| [0085](0085-relationships-carry-their-own-words.md) | A relationship carries its writer's own words (`Constraint::said`, `said.*` attributes on its edge); the drafting window keeps a relationship's typed text there instead of numbered `rel.N` props; old saves read once and are dropped on the next save | Proposed 2026-12-16 |
| [0086](0086-levels-drawing-routes-and-member-layout.md) | A drawn model is a `model` thing holding `level` things (top face at the elevation); `/api/draft/protos` and `/projects/{id}/drawn/*` list the library, add levels, draw a path or outline with a prototype and show the scene; generators gain `flat`, `at`, `length`; the scene draws a drawn thing as its members | Proposed 2026-12-16 |
| [0087](0087-free-bodies-as-data.md) | Free bodies are data (`ses_calc::fbd`: nodes, members, actions), drawn one way on every sheet: forces to scale, tags + key table, ΣF/ΣM row, N/V/M diagrams; `levels.rs` fails a body that does not close; wood column, concrete column, concrete beam, foundation drawn | Proposed 2026-12-16 |
| [0088](0088-drawing-tools-on-a-level.md) | The window gains Path and Outline tools (set from a prototype's draw-by), `hook` puts the grid on a level's top, levels draw as a frame; the Model source and panel add levels and draw library systems, the server maps plane points onto the level | Proposed 2026-12-16 |
| [0089](0089-junctions-where-ports-touch.md) | Ports are faces of their thing (`at`); two drawn things' ports touch when their faces meet within an inch along more than a foot; a junction is such a pair with a fitting detail (specific details first, generic-only pairs dropped when a specific one fits); `POST .../drawn/connect` joins it with `protos::connect`; worked out on read, only connections stored | Proposed 2026-12-16 |
| [0090](0090-detail-sections-cut-from-the-model.md) | A detail's section is cut from the drawn model at its junction: plane square to the meeting's longest run, members cut/beyond/envelope, the detail's section-sized members stand on the lower thing inside the upper, its uses and notes become notes; `GET .../drawn/section`, Section button on each junction | Proposed 2026-12-16 |
| [0091](0091-shear-transfer-check-on-the-detail.md) | `wood.shear_transfer` checks a diaphragm-to-wall-top detail per foot (ASD unit shear from the edition's rows, NDS yield-mode edge nails, catalog clips; book, goldens, 3 levels); `protos::play_own_role` makes drawn things and connections play their prototype's own role so check slots appear | Proposed 2026-12-16 |
| [0092](0092-permit-sheet-from-the-model.md) | One permit sheet (S1, 17x11) laid out from the drawn model: framing plan of the highest level over the walls below, callouts and up to three cut details, check slots, prototype notes, title block (NOT FOR CONSTRUCTION while unchecked); printed by usvg + krilla + krilla-svg; `GET .../drawn/sheet.{svg,pdf}`, Print sheet button | Proposed 2026-12-16 |
| [0093](0093-editing-drawn-things-and-the-library.md) | A drawn thing is edited through its values (source shown, reset, body follows), its prototype (change within kind and draw-by, update, save as variation) and its place (move, stretch, turn, delete with its connections); the library is a family tree where a variation shows only what it changes and is made by typing only that | Proposed 2026-12-16 |
| [0094](0094-undo-drawn-model-edits.md) | Undo / redo of drawn-model edits: `Store::snapshot` keeps the model, every edge hung on its things and their owned value nodes; `Store::restore` puts them back with the same node ids (revive + `LinkAs`); per-person journal of 50 steps, refused when anyone else saved in between; `POST .../drawn/{undo,redo}`, buttons, Ctrl+Z | Proposed 2026-12-16 |
| [0095](0095-handles-on-drawn-things.md) | Drawn things have handles (server computes `start` / `end` along a run, `move`; outline `move` at its corner); the window (`ses_view::handles`) draws the picked thing's, drags with snaps to other handles and grid steps, proposes `Made::Handle`; `POST .../handle` turns it into a place (undoable); Ctrl+Z over the window | Proposed 2026-12-16 |
| [0096](0096-drawing-sets-proposed-into-the-drawn-model.md) | A drawing set is proposed into the drawn model: storeys become levels, each unrejected find a thing from the nearest prototype (kind is-a, draw-by, thickness within 2"), centred on the line read, pale until checked; ✓ / ✗ in the model updates the review; plan lines under each level; `ses_learn` learns which prototype people chose | Proposed 2026-12-16 |
| [0097](0097-the-other-systems-and-details.md) | The other systems and their details as prototypes: ICF special wall, strip footing, LVL/glulam/sawn beam, concrete slab diaphragm, deck; ports by material; twelve joining details; the old detail list moved into the library; generator `at` per axis, `section`, host sizes | Proposed 2026-12-17 |
