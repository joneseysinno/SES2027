# 0203 Documents have editions, and a project's copy stays at one

Status: Accepted 2026-12-25 (aj: "lets build this with the recommendations",
step 3 of https://claude.ai/artifact/Xf8V5rr5S7978mNpsuafsf). Extends
[ADR 0053](0053-project-files-and-a-document-library.md) and follows
[ADR 0101](0101-each-project-owns-its-library.md): a project owns what it
copies and is offered updates.

Context: a document was its exact bytes. A new catalog was an unrelated file,
nothing said the old one was superseded, and changing the numbers of a product
changed them on every job at once. A private file could be on one project only:
a second project adding it was refused and told that it exists. Anyone on a
project that used a shared document could rewrite it.

Decision:

* **A document has editions.** An edition is one file and never changes. The
  library's count up; the highest number is the latest. Its name and issue date
  may be blank.
* **A project's copy is a filing fixed to one edition.** It holds the project's
  tags and note, and no bytes. A newer edition shows as "Update available".
  Someone on the project takes it, and can go back.
* **A shared file changed on a project becomes an edition only that project
  has.** The library's file is untouched and other projects do not hear of it.
* **Products belong to an edition.** A new edition can start with the products
  of the one before, without their pages. A project sizes from the edition it is
  at, and a member already sized keeps its numbers until someone chooses again.
* **Two saves from the same start are both kept.** A save names the edition it
  was made from. When the project's copy has moved on since, it stays where it
  is and a person chooses.
* **Library keepers change the shared library**: administrators, and people
  with the role `Librarian` ("Library keeper"). Everyone else offers a new
  document, an edition, or a project's file, and a keeper accepts or declines.
* **The same private file on two projects is two documents** over one stored
  file. Neither project hears of the other.

Why a role and not a list of names: roles already have a screen and are checked
on every request.

Consequences:

* The first start after this gives each document its first edition, and fixes
  its filings and products to it (`adopt_editions`). Ids of documents, filings
  and products stay. It adds records and changes none.
* Engineers and drafters who are not keepers can no longer add to the shared
  library or change the products of a shared document. An administrator names
  keepers under People.
* Another suite reads a file it kept by its edition (`KeptFile::edition`). A
  drawing set linked before this names the document, which is read as its first
  edition: the file the set was read from.
* Marks and scales ([ADR 0199](0199-marks-are-records-kept-until-stored.md))
  belong to a filing, an edition and a page. A newer edition starts clean, and
  going back shows them again. A screen says which edition it has open, so a
  mark sent after the project moved on lands where it was drawn. The first
  start puts older marks on the first edition.
* A project has one copy of a document, so it cannot hold two editions of one
  catalog at once.
