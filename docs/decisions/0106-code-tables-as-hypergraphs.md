# 0106 Code tables as hypergraphs, wood material as a higraph (stage D)

Status: Proposed 2026-12-17. This is stage D of the plan "Analysis pages as bigraphs" (ADR 0100).

Context: aj, 2026-12-04: "tables only derived from the graph". aj, 2026-12-17: "convert tables to graphs (bi, hi, or hyper)... we should be able to create a table from the graph". The code library stored each table as one record holding all its rows. That is about 1,350 rows in 17 editions, all as blobs. The wood beam looked up NDS values through the in-memory catalog, and no page could show where a factor came from beyond "Table 4A".

## Decision

* **A table is a hypergraph.**
  * Each number is a `Cell` node (space 21, content-addressed by table, row identity and column). It holds the number, its `?` flag and its printed order.
  * A `code.cell` hyperedge joins the cell to its table (role `table`) and to one **key** node per axis (roles `k0`, `k1`, ...).
  * A key node is `species DFL`, `grade No2`, `property Fb` or `duration ten_years`. It is shared by every table and edition that keys on it. `DFL` alone meets at least four tables.
* **The printed table is derived.**
  * `cells::rows` pivots cells into rows in printed order.
  * `CodeHigraph::read` and `master::load_catalog` fill table records from their cells, so the browser, the export and the master copy read the table as printed.
  * The stored table record keeps only its shape (axes and outputs).
  * Test: every table of every edition round-trips from its cells (keys, numbers and `?` flags).
* **Checks edit cells.** An office row check writes only the changed cells. The table record is written again without rows so that a stale check is refused. A new release leaves a checked table's cells as the office left them.
* **The wood material is a higraph** (`ses_codes::material`), drawn over the cells and never stored.
  * The species key is a blob. Region 0 holds its grades, each grade showing its reference values from the material's own tables.
  * Each **adjustment factor table** of the edition is an **orthogonal region**: CD by duration, CM by property, Ci, Cr, CF, Kcr and the others. A factor table is one that does not key on species and whose outputs are factors. A state is one row.
  * One state in every region is one service condition. NDS 4.3.1's product of factors is Harel's AND-decomposition.
  * `material::current` picks the newest edition that tables the species.
* **Pages link to keys.**
  * A compute node can name the table keys it looks up by (`Compute::keys`). The wood beam's reference values name species and grade for sawn lumber and timbers.
  * The node editor draws `page.keys` links. Looking inside the species key opens the material higraph.
  * The hub now opens cards inside opened cards (`GraphSource::inside` asked again for cards an inner part shows).

## Limits / next

* Calculators still read values through the in-memory catalog, which is parsed from the same `.code` files. The graph and the catalog agree by the round-trip test, but a calc does not yet read the graph.
* Species and grade are still Rust enums. They map to key texts (`Species::key`), so the key nodes are the shared identity. Turning the enums into key nodes read from the library is the step that lets an office add a species without code.
* Footnote rules on cells (Table 4A's "Fb·CF ≤ 1150 keeps CM = 1") are still Rust inside the factors kernel. As rules on cells they would be reaction rules over the higraph (ADR 0102's `ses-bigraph`).
* Glulam and SCL products are maker data, not species keys. They get the same treatment when the product tables become cells.
