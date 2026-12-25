# 0196 The bytes of outside files live beside the ledger

Status: Accepted 2026-12-25 (aj: "lets build this with the recommendations").
Changes [ADR 0004](0004-all-data-through-infinite-db.md) (all data goes through
infinite-db) for one thing, and where
[ADR 0053](0053-project-files-and-a-document-library.md) keeps the bytes.

Context: a file was a ledger record. The ledger loads its records into memory
when it opens, so 600 MB of files took 1,153 MB of memory and 1,144 MB of disk,
and a 20 MB upload held up everyone's saves for almost 0.2 s. About half of
that was our own encoding, which wrote a file as a list of numbers; the rest
stays however it is encoded. A file could be 32 MB, went up in one request, and
came back whole even for one page.

Decision:

* **Records in the ledger, bytes in a file store** at `<SES_DATA_DIR>/files`,
  each file named by its SHA-256. The ledger still says what exists, whose it
  is and what it must hash to. Suites see the port `ses_ports::blobs::BlobStore`;
  `crates/ses-blobs` is the one that writes folders.
* **A file is stored before its record.** It is written aside, flushed, read
  back and hashed, then moved to its name. A crash leaves a file nobody names,
  never a record without its file.
* **Any kind of file, up to 1 GB,** sent in pieces that can go on after a lost
  connection, and read in parts.
* **Encrypted with the ledger.** Each file has its own key, made from one files
  key kept in the encrypted ledger. A new ledger key or a recovery code
  therefore opens the files too, and rewrites none.
* **Files already in the ledger move out** by `ses-server files move`. It
  changes those records in the whole history and keeps every revision, its time
  and what each past save saw.

Why not keep them in infinite-db: it can leave old records on disk
(`saved_catalogue`), which would cure the memory. It would still take a file as
one value, so no pieces, no parts, and every backup copies every file again.

Consequences:

* The same 600 MB: 101 MB of memory after a restart, 601 MB on disk.
* There are two things to back up. `ses-server backup` takes both, and copies
  only files that are new. It needs the server stopped until infinite-db can
  copy an open ledger (feedback F-24).
* A lost or damaged file is possible while the ledger is fine. `files check`
  finds it; a backup, or adding the file again, mends it.
* ses-pdf starts as a crate in SES and reads through `ProjectFiles::part`. The
  same reads exist over HTTP, for the day it becomes its own program.

How it works: [../architecture/files.md](../architecture/files.md).
