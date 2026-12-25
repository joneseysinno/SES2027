# 0053 Outside documents are filed from one library

Status: Accepted 2026-12-14. The bytes have since moved out of the ledger:
[ADR 0198](0198-file-bytes-live-beside-the-ledger.md). A document has editions and
a project's copy is fixed to one: [ADR 0203](0203-editions-and-project-copies.md).

Context: a project collects PDFs the office did not draw: manufacturer
catalogs, soils reports, cut sheets. Some of those catalogs are used on
many projects. Copying the file into each project would fork the bytes and
the numbers. Sizing an element wants the published depth or capacity, and
the original sheet only when someone asks to see it.

Decision: one library holds each file once. The bytes are a blob
(space 56), content-addressed by sha256, so the same PDF is one node. The
document (space 55) is the name, the media type, and the library tags, and
points at the blob. A project files that document (space 57, one node per
project and document). Filing tags and a note belong to the project; library
tags belong to the document. A project's list matches every word of a query
against the title, the file name, the note, and both sets of tags, and can
also require tags exactly.

A document is private until someone marks it shared. A private document is
visible to the projects that file it, to the person who added it, and to an
admin. Uploading the same bytes again does not rewrite the document and does
not reveal a private one: the caller is told to ask for it to be shared.

An element is sized from catalog rows on the document. The PDF stays the
evidence. A product (space 58) is a designation the document states,
optionally a kind in the kind library, a page, and catalog values
(space 59): one node per published number. A thing is sized from one
product (space 60). `CatalogRead` is the port other suites
use. The original bytes are a separate read, served only when someone opens
the file.

Consequences: two projects that file one catalog share its products, so a
correction is visible to both and a linked calc can go stale from the value
node's version. A value that a calc has linked must not be rewritten in
place once that link exists (the same rule as criteria); nothing links a
catalog value yet, so a correction still rewrites the value. The screen that
binds a member check to a product is the next step. The file itself is not
parsed: the numbers are entered, and the PDF is the evidence.
