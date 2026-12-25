# Project files and the document library

Outside documents (a manufacturer PDF, a soils report, a cut sheet) live in
one library. A project files a document. It does not keep a second copy of
the bytes. Why: [ADR 0053](../decisions/0053-project-files-and-a-document-library.md).

Code: `suites/library` (records, rules, `/api/library`),
`suites/library-ui` (the project's Files page and the Library page).
The read port is `ses_ports::CatalogRead`.

## What is stored

| Space | Node | Identity |
| --- | --- | --- |
| 55 `library_doc` | title, file name, media type, size, sha256, shared flag, library tags | content address of the sha256 |
| 56 `library_blob` | the bytes | content address of the sha256. Never list this space; open it by id |
| 57 `library_filing` | this project's tags and note | content address of (project, document) |
| 58 `catalog_product` | designation, page | content address of (document, designation) |
| 59 `catalog_value` | name, amount, unit | content address of (product, name) |
| 60 `catalog_use` | the choice | content address of the thing |
| 88 `sheet_mark` | one mark: kind, points, words, color, width, removed | picked at random by the screen |
| 89 `sheet_scales` | the scaled areas of one page | content address of (filing, page) |

Edges, all written by this suite:

| Kind | Roles | Meaning |
| --- | --- | --- |
| `file.on` | filing, project, doc | this project files this document |
| `doc.stores` | doc, blob | where the bytes are |
| `doc.added` | doc, person | who added it |
| `product.from` | product, doc | the document that states the product |
| `product.is` | product, kind (attr `path`) | the kind, when it is one |
| `value.of` | value, product | one published number |
| `mark.on` | mark, filing (attr `page`) | the page a mark is on |
| `mark.by` | mark, person | who drew it |
| `scales.on` | scales, filing (attr `page`) | the page the scales are for |
| `sizing.uses` | use, thing, product | this thing is sized from this product |

`system.has` (thing, project) is how a sizing choice finds its project. The
library does not write it.

Do not `alloc_node` in these spaces. Ids are content addresses, so filing
the same document twice is the same node and uploading the same bytes twice
is the same document.

## Rules

* A file is at most 32 MB and is not empty. The bytes are written once. A
  later upload of the same sha256 leaves the blob and the document as they
  are, then files the document on the project.
* A private document is readable by an admin, by the person who added it,
  and by anyone who can read a project that files it. Anyone else hears
  that it does not exist. Uploading those same bytes answers that the file
  is already stored and should be shared, without naming the project.
* Shared means any project may file it. An engineer, drafter, or admin may
  add a shared document from the Library page. Marking a document shared,
  or taking that back, is an edit of the document.
* A member of a project may file, retag, note, and remove a filing. Removing
  a filing leaves the document and its products. An accountant who can see
  every project can read the list and cannot change it.
* Tags are a comma-separated list, compared without case. A project's filter
  matches every word against the title, the file name, the note, the filing
  tags, and the library tags. `?tags=` requires each tag exactly.
* A product's kind, when set, must be a kind already in the library
  (`member/joist`). The path is an attribute of `product.is`; the edge is
  the reference. A quantity stores the amount as text (`9.50` stays `9.50`).
* A PDF is shown in tiles: `GET /api/library/docs/{id}/sheets` gives the page
  sizes and `.../sheets/{page}/{level}/{x}/{y}` one PNG
  ([ADR 0195](../decisions/0195-sheets-are-served-in-tiles.md)).
* Incomplete is allowed: a product may have no page and no quantities yet.
  A missing designation, a quantity without a number, or a kind that is not
  in the library is refused.
* Sizing reads `CatalogRead::products_for` (products on documents this
  project has filed) and `CatalogRead::sizing_of` (the product chosen for a
  thing). The port does not check who is asking; the HTTP routes do.
  Opening the original is `GET /api/library/docs/{id}/file`.

## Screens

Saving a filing's tags and note, and a document's title, tags, and shared
flag, goes through `ses_ui::Doc`. The keys are `library/filing/{id}` and
`library/doc/{id}`. Adding a file, filing an existing one, and adding or
removing a product are buttons (`Action::run`).

The project's Files page is `/projects/{id}/files`. The office catalog is
`/library`.

### Marking up a sheet

*Mark up* on a filed PDF opens `/projects/{id}/files/{filing}`
([ADR 0196](../decisions/0196-marks-are-records-kept-until-stored.md)).

* `suites/library/src/markup.rs`: what a mark, a change and a scale are, and
  how changes on their way lie over stored marks. Shared by server and screen.
* `suites/library/src/server/markup.rs`: who may draw, and the records.
  `GET|POST /api/library/files/{filing}/marks/{page}`; a POST is a list of
  changes, each answered on its own.
* `suites/library-ui/src/outbox.rs`: keeps each change on disk
  (`ses_ui::kept`) and sends it until the server answers. Provided above the
  router.
* `suites/library-ui/assets/sheet.js`: tiles, pan and zoom, the pointer.
  `sheet.rs` decides what a stroke becomes.
* The scales of a page are a `ses_ui::Doc`, `library/scales/{filing}/{page}`.
  The marks are read as `library/marks/{filing}/{page}` and never saved
  through it.

## What is next

A member check should bind an input to a catalog value through `CatalogRead`,
the same way a criteria value is linked, and refuse to rewrite a value a
calc already links. The numbers are typed today; the PDF is the evidence,
not a parser.
