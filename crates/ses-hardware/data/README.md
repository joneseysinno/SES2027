# Connector data

Simpson Strong-Tie values, typed in 2026-12-23 from the documents below.
Allowable loads are in pounds at the maker's 160 column (wind or earthquake,
no further increase); sizes are in inches. **No engineer has checked them
against the printed pages yet.** Never add a row from memory.

| File | From | Second source |
| --- | --- | --- |
| `holdowns.csv`, HDUE | Catalog C-C-2026 pp. 60-61 | Flier F-C-HDUE25: every load it lists agrees. It does not list HDUE13 on a 5 1/2 x 5 1/2 post |
| `holdowns.csv`, HDU | Catalog C-C-2021 load table | ICC-ES ESR-2330 (May 2026), DF/SP loads. ESR does not list the SPF/HF loads or HDU14 on a 5 1/2 x 3 1/2 post |
| `cast_straps.csv`, `cast_strap_loads.csv` | Catalog C-C-2026 pp. 67-68 | ICC-ES ESR-2920 (February 2026) and C-C-2021: all loads agree |
| `straps.csv` | Catalog C-C-2026 pp. 291-292 | ICC-ES ESR-2105 (January 2026) |
| `strap_spans.csv` | Catalog C-C-2026 p. 292, Floor to Floor Span Table | C-C-2019: the MSTC and MST rows agree |
| `coils.csv` | Catalog C-C-2026 p. 296 | ESR-2105 loads and nails; end lengths are the catalog's alone |
| `post_bases.csv` | Catalog C-C-2026 p. 77, Post Installation | ICC-ES ESR-1622 (January 2026), Tables 1, 2 and 6. Where they differ the lower is used |
| `ties.csv` | Catalog C-C-2026 p. 300 (H/TSP table) | none yet: ICC-ES ESR-2613 was not reachable |
| `girder_ties.csv` | Catalog C-C-2026 p. 307 (LGT, HGT) | none yet |
| `rafter_hangers.csv` | Catalog C-C-2026 p. 126 (LRUZ) | none yet |

Things to look at when checking:

* Three post base loads differ between the catalog and ESR-1622, and the
  lower (the ESR's) is in the table: ABU88Z uplift 2,570 lb (catalog 4,120),
  ABA66Z uplift 850 lb (catalog 920) and down 10,245 lb (catalog 11,415).
* Post base loads are for DF-L and Southern Pine; the pages give none for
  SPF or Hem-Fir, so none is offered there.
* `ties.csv` F1 is along the wall plate, F2 across it (p. 289, Unity Equation).
  The plans' H1 is no longer listed; H1A is what the 2026 catalog has.
* H2.5A on a 2x4 truss bottom chord with 1 1/2" nails holds 260 lb only
  (p. 300 note 12).
* `rafter_hangers.csv` `carried_by` ledger is the row for a single 2x carrying
  member. Over 45 degrees the download is 0.85 of the table (p. 126).
* HDUE5's height reads 11 15/16 in the catalog and 11 5/16 in the flier. The
  catalog's is used. It changes the drawing only.
* `post` in `straps.csv` is C-C-2026 p. 292 footnote 4: on lumber smaller than
  3 1/2" an MST's nails may split it and the load must be reduced. The page
  gives no reduced load, so none is offered there.
* HDU sizes are ESR-2330's; C-C-2021 gives another anchor centerline.
* MST60 at a 24" clear span reads 5,240 lb DF/SP. The nails of the rows beside
  it would give about 5,420. C-C-2019 and C-C-2026 both print 5,240, so that
  is used.
* Simpson says HDUE replaces the HDU series and calls HDU discontinued
  (seblog.strongtie.com, June 2025).
* Strap widths of LSTHD/STHD (3" on the wood) are from ESR-2920 section 3.1.1.
* `length` of a cast-in strap (the table's L) is taken as what stands above
  the concrete. The pages read do not say so in words. The lengths follow the
  nail counts (about 3/4" a nail) and not the embedments, and STHD14's 30
  nails would not fit in the 12 1/8" left if L were the whole strap. It
  changes the drawing only.
