# 0223 Files are read by a process of their own, and searched by their words

Status: Accepted 2026-12-25 (aj: "lets build this with the recommendations",
step 4 of https://claude.ai/artifact/Xf8V5rr5S7978mNpsuafsf). Follows
[ADR 0214](0214-an-edition-can-be-a-set-of-files.md).

Context: a library of catalogs is only useful when a person can find the page
that says `LUS28`. That takes the words out of every file, and files come from
anywhere. A broken or hostile one can make a reader loop, crash, or take all
memory, and SES must not go down with it.

Decision:

* **One process for each file.** The server starts itself again as
  `ses-server read-file`, sends the file in and takes pages, words and a small
  picture back part by part. It is stopped after 3 minutes and ends at 1.5 GB
  of memory. What came before that is kept, and the reason is shown.
* **One file at a time, after it is stored.** Nobody's save waits for it. A
  new file goes ahead of older ones.
* **Readings are kept by the file's hash** and the reader's version, in
  `<data>/derived`. A file is read once however many projects have it. All of
  it can be deleted and is made again, so backups leave it out. It says what
  the files say, so it is sealed when they are.
* **The search goes over what a person may see.** It takes the lists they can
  open anyway, a project's files at its own editions or the documents, and
  looks only at those.
* **Words are found by how they begin.** All of them must be on one page;
  pages where they stand together come first.

Other ways: a search engine such as Tantivy would write its index in the open
beside sealed files, and is far more than an office's files need. A limit set
through the operating system differs on Windows and Linux; counting in the
allocator (`cap`) is the same on both.

Consequences:

* The process has the rights of the server's account. This keeps SES running.
  It is not a cage for a file that takes over its reader.
* The words of every file are in the server's memory: each word once, and
  four bytes for each file that has it.
* Read today: PDF, JPEG, PNG, WebP, GIF, TIFF, Word, Excel and PowerPoint (not
  the old `.doc` and `.ppt`), text and CSV. Not yet: email, HEIC photos, DWG,
  DXF, and scans without hidden text.
* The words behind a page are as the PDF has them. Numbers in a table come out
  in rows, but nothing says which column they stood in.
