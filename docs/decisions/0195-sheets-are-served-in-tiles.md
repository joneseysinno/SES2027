# 0195 Sheets are drawn by the server and served in tiles

Status: Proposed 2026-12-25 (aj: build shared PDF markup inside SES; step 0 of
https://claude.ai/artifact/E1hnsXPvWEmJ4escHNSdHY). Extends 0053.

Context: several people will mark up one engineering set at once. A 36 x 24 in
sheet at 200 dpi is 7,200 x 4,800 pixels, 138 MB, so a screen cannot hold one
whole. Two ways were measured: `hayro` on the server, which SES already uses,
and PDF.js in the app.

Decision:

* **The server draws tiles** of 512 px at 25, 50, 100, 200 and 400 dpi
  (`ses_plan_read::tiles`), from `GET /api/library/docs/{id}/sheets/{page}/{level}/{x}/{y}`.
  `GET .../sheets` gives the page sizes. A second person on a sheet pays
  nothing for drawing it, and a weak laptop shows a heavy sheet as fast as a
  strong one.
* **Four by four tiles are drawn together.** Reading a dense page costs about
  the same for one tile as for sixteen.
* **A place on a sheet is in points from the top left of the page as shown**,
  turned and cropped, at every level. Marks will be stored in it.
* **Drawn tiles stay in memory** (256 MB, longest unused go first). On disk
  they would escape the ledger's encryption (ADR 0181).
* **Reading rights are asked for every tile**, kept or not.

Measured (release build, 4 cores; the slowest page, ms):

| Set | Whole sheet at 50 dpi | 2048 px square at 200 dpi |
| --- | --- | --- |
| A house, 18 sheets of 36 x 24, 161 markups | 39 | 41 |
| A house, 11 sheets of 36 x 24 | 38 | 40 |
| A crane lift plan, 69 pages | 75 | 96 |
| Made up: 120,000 lines and 4,000 words a sheet | 303 | 162 |
| Made up: a 300 dpi scan | 194 | 314 |

PDF.js drew the made up sheets in 0.4 s and 0.9 s the first time. It is good
enough to go back to, but each screen would draw every sheet again.

Consequences:

* Markups already in a PDF are part of the picture. Import has to lift them
  out before they can be edited.
* The whole file is read once a block, from the file store since
  [ADR 0198](0198-file-bytes-live-beside-the-ledger.md). Files may now be 1 GB,
  so a very large PDF costs its size in memory while a block is drawn.
* Not measured: a real scan, many people at once, and a slow network.
