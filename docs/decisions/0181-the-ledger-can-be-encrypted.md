# 0181 The ledger can be encrypted, under a key kept elsewhere

Status: Proposed 2026-12-24 (aj, 2026-12-24: "how do we encrypt the db?", then
"let's execute this plan"). Changes what ADR 0142 says about the pay rate.

Context: everything in the ledger, pay rates and client data included, could be
read by whoever got hold of the server's files, its disk or a backup. History is
never dropped, so nothing could be made unreadable later either. infinite-db
0.7.0 can encrypt a whole database (its decisions D-050-90 to D-050-92).

## Decision

* **Encryption is a choice of whoever runs the server.** With `SES_KEY_FILE` set,
  a new ledger is encrypted and an existing one is opened with that key. Without
  it nothing changes.
* **The key is a file outside the data folder.** The server refuses one inside
  it: whoever copies the data would copy the key too. A key service can take the
  file's place later without touching the ledger.
* **A recovery code, shown once,** opens the ledger when the key file is lost. It
  is kept on paper. SES stores only its public half, so it cannot show it again,
  only make a new one.
* **An existing ledger is copied, checked and swapped** (`ses-server keys
  encrypt`), as `migrate` does (ADR 0036). The plain one is kept beside it until
  someone deletes it.
* **One key for each ledger, so one for each company** (ADR 0133). Destroying a
  company's keys erases its data everywhere, backups included.

How to do each of these: [encryption.md](../architecture/encryption.md).

## Consequences

* A copied disk or backup shows nothing but file names and sizes.
* Losing both the key file and the recovery code loses the data. No one can help.
* The administrator of a running server can still read everything, and so can
  someone who breaks into it. That needs keys the server never holds.
* Traffic is not covered. The server speaks plain HTTP, so it needs HTTPS in
  front of it before anyone outside connects.
* It needs infinite-db 0.7.0, which 0.6.1 databases move to and not back from
  once encrypted. `keys decrypt` gives a plain ledger again.

## Not yet

* A key for each person, locked to their own devices by a passkey, so that not
  even the server can read their pay rate.
* Keys in a key service.
