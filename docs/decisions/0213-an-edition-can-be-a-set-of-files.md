# 0213 An edition can be a set of files, and the file says its type

Status: Accepted 2026-12-25 (aj: "lets build this with the recommendations",
step 4 of https://claude.ai/artifact/Xf8V5rr5S7978mNpsuafsf). Extends
[ADR 0203](0203-editions-and-project-copies.md).

Context: a DWG draws other files into itself. Stored as separate documents,
they were copied, updated and offered one by one, and a drawing without its
references opens with holes. The type of a file was guessed by the app from its
name, so a renamed file was shown as something it is not.

Decision:

* **An edition is one file or a set.** A set is a main file and those that
  belong with it, each with its place (`Refs/grid.dwg`). The list is part of the
  edition's record, which never changes, so a project copy, an offer or a newer
  edition always takes the whole set.
* **The main file stands for the set.** Its name, type, size and hash are the
  edition's, so whatever reads an edition as one file still works.
* **A set is named by all its files and their places.** The same drawing with
  one changed reference is another edition. Each file's bytes are stored once,
  also when several sets hold it.
* **A place only leads down.** `..` is refused by the server and again by the
  screen that writes the folders.
* **The first and last bytes say the type.** The name only tells apart kinds
  that begin alike, such as an old Word and an old Excel file. What the sender
  says is not asked for.

The plan had a record of its own for a set. A list in the edition does the same
with nothing extra to keep in step.

Consequences:

* A new edition of a set is sent whole. The store keeps unchanged files once,
  but they travel again.
* SES does not read a DWG, so a person picks its references. Picked files that
  include a drawing are kept together until the person says otherwise.
* Files stored before this keep the type guessed from their name.
* Thumbnails and text search need readers that run apart from the server. They
  come next, in a change of their own.
