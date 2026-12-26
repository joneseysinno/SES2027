# Project files and the document library

Outside documents (a manufacturer PDF, a soils report, a cut sheet) live in
one library. A document has editions, and a project's copy is fixed to one of
them. The bytes are stored once. Why:
[ADR 0053](../decisions/0053-project-files-and-a-document-library.md) and
[ADR 0203](../decisions/0203-editions-and-project-copies.md).

The bytes are not in the ledger. They are in a file store beside it:
[ADR 0198](../decisions/0198-file-bytes-live-beside-the-ledger.md).

Code: `suites/library` (records, rules, `/api/library`),
`crates/ses-blobs` (the file store, behind `ses_ports::blobs::BlobStore`),
`crates/ses-file-read` (what is inside a file),
`suites/library-ui` (the project's Files page and the Library page).
The read port is `ses_ports::CatalogRead`.

## What is stored

| Space | Node | Identity |
| --- | --- | --- |
| 55 `library_doc` | title, file name, media type, size, sha256, shared flag, library tags | content address of the sha256 |
| 56 `library_blob` | sha256, media type, size. A record from before the file store holds the bytes until `files move` has run | content address of the sha256. Never list this space; open it by id |
| 57 `library_filing` | this project's tags and note | content address of (project, document) |
| 58 `catalog_product` | designation, page | content address of (edition, designation); of the document instead when it is from before editions |
| 59 `catalog_value` | name, amount, unit | content address of (product, name) |
| 60 `catalog_use` | the choice | content address of the thing |
| 89 `library_edition` | number, name, issue date, file name, media type, size, sha256, and for a set every file with its place | content address of (document, the project that made it if one did, sha256, or for a set all its files and places) |
| 90 `sheet_mark` | one mark: kind, points, words, color, width, look, who drew it elsewhere, removed | picked at random by the screen |
| 91 `sheet_scales` | the scaled areas of one page | content address of (filing, edition, page) |
| 92 `library_offer` | a file offered to the shared library, and the answer | allocated |
| 94 `sheet_symbol` | a symbol someone made: its definition, who it is for, retired | picked at random by the screen |

Edges, all written by this suite:

| Kind | Roles | Meaning |
| --- | --- | --- |
| `file.on` | filing, project, doc | this project files this document |
| `file.at` | filing, edition | the edition the project is fixed to |
| `file.held` | filing, person (attrs `name`, `at`) | who is editing it. It counts only while the server hears of it |
| `file.frozen` | filing, person (attrs `name`, `at`) | who froze it |
| `edition.of` | edition, doc | whose edition it is |
| `edition.stores` | edition, blob | where the bytes are. One for each file of a set |
| `edition.by` | edition, person | who added it |
| `edition.after` | edition, before | the edition it was made from |
| `edition.in` | edition, project | only this project has it. Absent on the document's own editions |
| `doc.stores` | doc, blob | from before editions; no longer written |
| `doc.added` | doc, person | who added it |
| `product.from` | product, doc | the document that states the product |
| `product.at` | product, edition | the edition that states it |
| `product.is` | product, kind (attr `path`) | the kind, when it is one |
| `value.of` | value, product | one published number |
| `mark.on` | mark, filing, edition (attr `page`) | the page a mark is on |
| `mark.from` | mark, before | the mark on an earlier edition it was carried from |
| `mark.by` | mark, person | who drew it |
| `mark.last` | mark, person | who stored its current version |
| `scales.on` | scales, filing, edition (attr `page`) | the page the scales are for |
| `symbol.by` | symbol, person | who made it |
| `symbol.last` | symbol, person | who saved its current version |
| `symbol.for` | symbol, project | the project it is kept for, when it is for one |
| `sizing.uses` | use, thing, product | this thing is sized from this product |
| `offer.by`, `offer.stores` | offer, person or blob | who offered it, and its bytes |
| `offer.for` | offer, doc | the shared document it is an edition of |
| `offer.became` | offer, edition | what it became when accepted |

`system.has` (thing, project) is how a sizing choice finds its project. The
library does not write it.

Do not `alloc_node` in these spaces, except for offers. Ids are content
addresses, so filing the same document twice is the same node, and uploading
the same bytes twice to one project is the same document. The file fields of
space 55 are the first edition's; ask the editions which file a document is now.

## Rules

* A file is of any kind, at most 1 GB, and not empty. The bytes are written once. A
  project that uploads a file the shared library has gets a copy of that
  edition. A file only another project has becomes a document of its own.
* A private document is readable by an admin, by the person who added it,
  and by anyone who can read a project that files it. Anyone else hears
  that it does not exist.
* Shared means any project may copy it. Library keepers
  (`Principal::keeps_library`) add shared documents and editions of them, edit
  them and their products, and share a private document or take that back.
  Everyone else offers, and a keeper answers.
* A project's copy stays at its edition until someone on the project takes
  another (`PUT /files/{id}/edition`). `ProjectFile::newer` is the latest one
  when it came later.
* **A set is one edition of several files** that only work together, such as a
  DWG and its references ([ADR 0214](../decisions/0214-an-edition-can-be-a-set-of-files.md)).
  The first is the main one: the edition's name, type, size and sha256 are its,
  and `EditionDto::set` lists all. Everything done to an edition is done to the
  set: copying, offering, taking a newer one. At most 500 files.
* A file's place in a set (`Refs/grid.dwg`) only leads down. Opening a set makes
  `Documents/SES Files/<name> <edition>` with the same folders, and one where a
  file was changed is left alone.
* **The type is read from the file** (`suites/library/src/filetype.rs`), never
  from what the sender says. The name only tells apart kinds that begin alike.
* A file saved on a project (`POST /files/{id}/editions?from=`) is the next
  edition of a private document, and the project's own edition of a shared one.
  When the copy has moved on since `from`, or someone else holds the file, both
  are kept and it stays put. `Saved` tells which edition was made.
* A member of a project may file, retag, note, and remove a filing. Removing
  a filing leaves the document and its products. An accountant who can see
  every project can read the list and cannot change it.
* Tags are a comma-separated list, compared without case. A project's filter
  matches every word against the title, the file name, the note, the filing
  tags, and the library tags. `?tags=` requires each tag exactly.
* A product's kind, when set, must be a kind already in the library
  (`member/joist`). The path is an attribute of `product.is`; the edge is
  the reference. A quantity stores the amount as text (`9.50` stays `9.50`).
* A PDF is shown in tiles: `GET /api/library/editions/{id}/sheets` gives the page
  sizes and `.../sheets/{page}/{level}/{x}/{y}` one PNG
  ([ADR 0195](../decisions/0195-sheets-are-served-in-tiles.md)).
* Incomplete is allowed: a product may have no page and no quantities yet.
  A missing designation, a quantity without a number, or a kind that is not
  in the library is refused.
* Sizing reads `CatalogRead::products_for` (products of the editions
  this project is at) and `CatalogRead::sizing_of` (the product chosen for a
  thing). The port does not check who is asking; the HTTP routes do.
  Opening the original is `GET /api/library/editions/{id}/file`.
* Opening a file that would run (`.exe`, `.bat`, a script) shows its folder
  instead. A copy saved to Documents never replaces one that differs: it
  becomes `name (2)`.

## The file store

```text
<SES_DATA_DIR>/files/lock              held while a server or a command has the store open
<SES_DATA_DIR>/files/incoming/<id>     an upload under way, <id>.about beside it
<SES_DATA_DIR>/files/ab/cd/<sha256>    a plain file
<SES_DATA_DIR>/files/ab/cd/<name>.ses  a sealed file; its name is a keyed hash
```

* Bytes first, record second, and the graph's command lock only for the
  record. Written aside, flushed, read back, hashed, then renamed.
* A file is never changed. An edited one is a new file with a new hash.
* A sealed file is cut into 256 KiB units, each encrypted by itself (AES-256-GCM),
  so any part can be read without the rest. The format is in
  `crates/ses-blobs/src/form.rs`.
* An upload nobody adds to for a week is dropped when the server starts.

| Call under `/api/library` | Does |
| --- | --- |
| `POST /transfers` `{"size": n}` | starts an upload; answers its `id` |
| `PATCH /transfers/{id}?offset=n` | adds a piece. Every piece but the last is a whole number of 256 KiB; the client sends 4 MB |
| `GET /transfers/{id}` | how much is `held`: where to go on after a lost connection |
| `DELETE /transfers/{id}` | drops it |
| `POST /uploads?transfer={id}`, `POST /projects/{id}/uploads?transfer={id}` | makes the document from it. Without `transfer` the body is the file, up to 64 MB |
| `POST /docs/{id}/editions`, `POST /files/{id}/editions`, `POST /offers`, each with `?transfer={id}` | makes an edition for everyone, one for a project, or an offer from it |
| any of these with `?transfer=set` | makes a set. The body lists the files, main one first: `[{"path": "Plans/S-1.dwg", "transfer": "{id}"}, ..]` |
| `POST /projects/{id}/copies` `{"docs": [..]}` | copies library documents to a project, all or none |
| `GET /editions/{id}/file` | the file, or the part in a `Range` header. `ETag` is its sha256. Under `/docs/{id}` it is the latest edition. `?part=n` is file `n` of a set, 0 the main one |

A reader in the same process uses `ses_ports::ProjectFiles`: `about` for name,
type and size, `part` for bytes from anywhere in the file. Both take the
edition that `keep` answered. ses-pdf is meant to read this way.

Drawing sets still read a whole PDF in memory, so they stop at 64 MB. When the
project's files do not keep one, the set says so and the activity says why.

## Folders, drops and live lists

See [ADR 0224](../decisions/0224-files-are-dropped-without-a-form-into-folders.md).

* A project's folders are the `folder` attribute of its `file.on` links.
  `suite_library::folder` compares and joins them, for the server and the
  screens. Never compare two by their text.
* `suites/library-ui/src/uploads.rs` sends what was dropped, three files at a
  time, above the router. `list.rs` is the list with its folders.
* `ses_ui::files::found` turns what was dropped into files, folders opened.
* The change feed names the lists that a change shows on: `keys::files(project)`
  and `keys::DOCS`. A new kind of record that a list shows is registered with
  `list_of` or `lists_with` in `suites/library/src/server.rs`.

| Call under `/api/library` | Does |
| --- | --- |
| `POST /projects/{id}/moves` | puts files in a folder, all or none |
| `POST /projects/{id}/folders` | renames a folder, or puts it in another |

## Editing and saving back

See [ADR 0225](../decisions/0225-files-are-edited-in-their-own-program.md).

* **A hold** says who is editing a project's file. The screen says so again
  every minute; after ten without a word it has run out
  (`suites/library/src/server/holds.rs`). It locks nothing away: an edition
  someone else saves meanwhile is kept beside the one in use.
* **A frozen file** takes no new edition, stays at its own, and cannot be taken
  off the project. Whoever froze it or an admin unfreezes it. It can still be
  tagged, moved and marked up. Its document may get editions in the library;
  the project is not moved on to them.
* `suites/library-ui/src/editing.rs` is *Edit*: the file goes in a folder of its
  own below `Documents/SES Files/Editing` and opens in its program. SES looks at
  its size and time every two seconds, and at its contents once those rest.
  The list is in `ses_ui::kept` (`%APPDATA%\SES\editing`), so it outlives SES.
* *Done* removes that folder when the project has what is in it. A change that
  was not saved to the project stays there.

| Call under `/api/library` | Does |
| --- | --- |
| `PUT /files/{id}/hold` | takes the hold, or says that it goes on. 409 while someone else has it |
| `DELETE /files/{id}/hold` | lets go. An admin can end anyone's |
| `PUT /files/{id}/freeze`, `DELETE /files/{id}/freeze` | freezes, unfreezes |

## Calculations and their sources

See [ADR 0227](../decisions/0227-calculations-name-the-pages-they-use.md).

* A calculation says where a maker's number is from in its own text, such as
  `Simpson Strong-Tie C-C-2026 p. 77`. `ses_ports::cite` finds that, in results,
  in edition names, in titles and in file names. A new table of a maker needs
  no more than to write its source that way.
* An edition is the document its name says, or else its title or file name. A
  file such as `C-C-2026-p158-164.pdf` is those pages only.
* `suites/library/src/server/cited.rs` finds the PDF page of a printed one: from
  the pages in the file's name, or from the numbers printed page after page.
  Of several pages it takes the one that names the connector.
* The library asks for calculations through `ses_ports::cite::Citations`;
  `ses_calc_store::SheetReader` answers.

| Call under `/api/library` | Does |
| --- | --- |
| `GET /projects/{id}/cited?code=&page=&sheet=` | where that page is: the project's file, or what is missing |
| `GET /files/{id}/uses` | the project's calculations that use a file's numbers |
| `GET /docs/{id}/uses` | the same on every project the person may read |
| `GET /projects/{id}/submittal?all=` | the products, their pages, and what is missing |
| `GET /projects/{id}/submittal.pdf?all=&date=&leave=` | those pages in one PDF, behind a list |
| `POST /projects/{id}/submittal` | the same, put in the project's files |

A submittal ([ADR 0228](../decisions/0228-a-submittal-is-made-from-the-calculations.md))
is put together in `suites/library/src/server/submittal.rs`, and its PDF in
`annots/bind.rs`.

## What is inside the files

Pages, words and a small picture are read out of each file after it is stored
([ADR 0223](../decisions/0223-files-are-read-by-a-process-of-their-own.md)).

* `crates/ses-file-read` reads them, in a process of its own with limits on
  time and memory (`Limits`). A new type is a new arm in `read.rs`; raise
  `VERSION` and every file is read again.
* `suites/library/src/server/readings.rs` has the queue and the search,
  `words.rs` the index. The ports are in `ses_ports::readings`.
* `<SES_DATA_DIR>/derived` keeps the readings, by hash. Delete it at any time.
  `ses-server files clean` drops what belongs to files that are gone.
* `EditionDto::read` says what was read, or that the file still waits.

| Call under `/api/library` | Does |
| --- | --- |
| `GET /search?q=` | searches inside the latest edition of every document the person may read |
| `GET /projects/{id}/search?q=` | searches a project's files, at the editions it is at |
| `GET /editions/{id}/picture` | the small picture, PNG or JPEG |

## Looking after the files

All with the server stopped, and the same environment variables.

| Command | Does |
| --- | --- |
| `ses-server files move --dry-run` | makes and checks the new ledger, then removes it |
| `ses-server files move` | takes the files out of a ledger from before the store. The old ledger is kept as `ledger.with-files-<time>`. An encrypted ledger gets a new recovery code |
| `ses-server files check` | reads every file and compares it with its record |
| `ses-server files clean [--dry-run]` | deletes files no record names, a week after they were stored |
| `ses-server backup <folder>` | copies the ledger as `ledger-<UTC time>`, and the files `<folder>` does not have yet |
| `ses-server restore <folder> --check` | opens the newest backup there and reads every file it names. Changes nothing in the data folder |
| `ses-server restore <folder>` | the same, then puts it back. The ledger that was there is kept as `ledger.before-restore-<time>` |

The backup folder belongs on another disk. It keeps every backup made to it and
each file once; delete a `ledger-<time>` folder to drop that backup. The key
file and the recovery code are not in it.

## Screens

Saving a filing's tags and note, and a document's title, tags, and shared
flag, goes through `ses_ui::Doc`. So do an
edition's name and date. The keys are `library/filing/{id}`,
`library/doc/{id}` and `library/edition/{id}`. Adding a file, copying from the
library, taking an edition, offering, answering, and adding or
removing a product are buttons (`Action::run`).

The project's Files page is `/projects/{id}/files`. The office catalog is
`/library`.

### Marking up a sheet

*Mark up* on a filed PDF opens `/projects/{id}/files/{filing}`
([ADR 0199](../decisions/0199-marks-are-records-kept-until-stored.md)).

* `suites/library/src/markup.rs`: what a mark, a change and a scale are, and
  how changes on their way lie over stored marks. Shared by server and screen.
* `suites/library/src/server/markup.rs`: who may draw, and the records.
  `GET|POST /api/library/files/{filing}/marks/{page}`; a POST is a list of
  changes, each answered on its own. `?edition=` says which edition the
  screen has open; without it, the one the project is at.
  `GET .../{mark}/history` is every
  version, with who and when.
* `suites/library/symbols.json` and `src/symbol.rs`: the engineering symbols
  and how one is worked out at a scale
  ([0220](../decisions/0220-symbols-are-marks-with-values.md)). To add one, add
  it to the file; to change one, add a version. The tests draw them all.
* `suites/library/src/server/symbols.rs`: the symbols people make.
  `GET /api/library/projects/{project}/symbols`, `PUT .../symbols/{symbol}`
  and `GET .../symbols/{symbol}/history`. `src/symbol/make.rs` is what the
  screen does to a definition; `library-ui/src/sheet/maker.rs` and
  `assets/maker.js` are that screen. Its board is painted by `sheet.js`.
* `suites/library/src/live.rs`, `server/live.rs` and
  `library-ui/src/sheet/live.rs`: who has a set open, their pointers, strokes
  as they are drawn, and following someone. In memory only
  ([0204](../decisions/0204-live-marks-over-held-requests.md)).
* `suites/library/src/server/in_pdf.rs`, `server/annots.rs`: marks that were in
  the PDF, and SES's marks put into a copy of it
  ([0226](../decisions/0226-marks-in-and-out-of-a-pdf.md)).
  `GET|POST /api/library/files/{filing}/in-pdf` counts them and brings them in;
  `GET .../marked` is the copy. A tile with `?bare=true` leaves them out.
* Replies, status and who a mark is for
  ([0230](../decisions/0230-a-mark-can-be-talked-about-and-given-to-someone.md)):
  changes like any other in `server/markup.rs`. `GET /api/library/files/{filing}/review`
  is every mark of an edition and the project's team; `library-ui/src/sheet/review.rs`
  is the talk about a mark and the filtered list.
* `suites/library/src/server/forward.rs`: carries open marks to a new issue
  ([0231](../decisions/0231-open-marks-go-on-to-the-next-issue.md)).
  `GET|POST /api/library/files/{filing}/forward` counts what earlier issues
  have and carries it. `crates/ses-plan-read/src/reissue.rs` matches the sheets
  of two issues and compares the drawing round a place;
  `library-ui/src/sheet/forward.rs` is the offer.
* `suites/library-ui/src/outbox.rs`: keeps each change on disk
  (`ses_ui::kept`) and sends it until the server answers. Provided above the
  router.
* `suites/library-ui/assets/sheet.js`: tiles, pan and zoom, the pointer.
  `sheet.rs` decides what a stroke becomes.
* The scales of a page are a `ses_ui::Doc`, `library/scales/{filing}/{edition}/{page}`.
  The marks are read as `library/marks/{filing}/{edition}/{page}` and never saved
  through it.

## What is next

A member check should bind an input to a catalog value through `CatalogRead`,
the same way a criteria value is linked, and refuse to rewrite a value a
calc already links. The numbers are typed today; the PDF is the evidence,
not a parser.
