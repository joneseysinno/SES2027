# 0224 Files are dropped without a form, into folders that are only names

Status: Accepted 2026-12-26 (aj: "lets build this with the recommendations",
step 5 of https://claude.ai/artifact/Xf8V5rr5S7978mNpsuafsf). Follows
[ADR 0203](0203-editions-and-project-copies.md).

Context: ten catalogs meant ten forms, a project's files were one long list,
and what a colleague added showed only after the page was opened again.

Decision:

* **A drop asks nothing.** Files and whole folders dropped anywhere on the
  Files page go in the open folder, below the folders they came in, each under
  its own name. One that fails stops none of the others.
* **One question is left.** A file whose name is in that folder already, with
  other contents, waits: a person says if it is a new edition, another file,
  or a mistake. The same contents are recognized and not sent.
* **A folder is a name on the link between a file and its project**
  (`folder` on `file.on`). There is no record of one: it is there while a file
  is in it, and renaming it renames it on every file in it, in one command.
  The filing keeps its version, so what was checked against a file stays good
  when the file is moved. Capitals make no difference, as on Windows.
* **A list says when it changed.** The library answers a change with the lists
  that show it (`library/files/<project>`, `library/docs`), and a screen reads
  `DocStore::heard(key)` in its fetch. Many changes at once count as one.

Other ways: a record for each folder would keep an empty one, and would have
to be kept in step with its files, by everyone at once. Saving a file of the
same name as a new edition by itself would be right most days, and on the
others would put a stranger's `S-101.pdf` under this one's name.

Consequences:

* An empty folder is gone when the page is left.
* A drawing and its references dropped loose become separate files. To keep
  them as one item, use "Add files with a title or tags".
* Files being sent are lost when SES closes. Drop them again: those that came
  through are recognized.
