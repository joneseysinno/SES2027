# Encrypting the ledger

What it is and why: [ADR 0181](../decisions/0181-the-ledger-can-be-encrypted.md).
Every `ses-server keys` command runs with the server stopped, with the same
environment variables the server runs with.

## Turn it on

1. Choose a place for the key **outside** `SES_DATA_DIR`, and not in any folder
   that is backed up together with it. Set `SES_KEY_FILE` to it, for example
   `C:\SES-keys\ledger.key`.
2. `ses-server keys new` writes a new key there.
3. Copy that file somewhere else, such as a password manager.
4. `ses-server keys encrypt` copies the ledger into an encrypted one, checks the
   copy, puts it in place and prints the recovery code. Then it encrypts the
   files beside it the same way. It needs free disk space for a second ledger
   and a second copy of the files. If it stops during the files, run it again. **Write the code down.** It is shown once.
5. Start the server and check your work.
6. Delete `ledger.plain-<time>`, `files.plain-<time>` and old backups. Until then the data is still
   readable there. A disk can keep deleted data for a while; whole-disk
   encryption such as BitLocker covers that.

A server that starts with a key and no ledger makes an encrypted one and prints
its recovery code.

On Windows, a new key file can be read by whoever can read its folder, so put it
in one that only the server's account can open. Elsewhere the file is made
readable by its owner only.

## Later

| You want to | Do |
| --- | --- |
| Use a new key | point `SES_KEY_FILE` at a new path, `keys new`, then `keys change <old key file>` |
| Open the ledger without its key file | point `SES_KEY_FILE` at a new path, `keys new`, then `keys recover` and type the code |
| Replace a recovery code | `keys recovery-code` |
| Go back to a plain ledger and plain files | `keys decrypt`, then unset `SES_KEY_FILE` |

A new key or code does not reach old backups. They open with the key and the code
they were made with, so keep those as long as the backups.

The files have a key of their own, kept in the ledger. A new ledger key or a
recovery code therefore opens them too, and no file is written again
([files.md](files.md)).

## Erase a company for good

The ledger never forgets, and backups may be anywhere. Their key is what makes
them readable, so:

1. Stop the server.
2. Destroy every copy of the key file, and every earlier one if the key was ever
   changed.
3. Destroy the recovery code, and every earlier one.
4. Delete the data folder, with any `ledger.plain-<time>` and
   `files.plain-<time>` in it.

No copy or backup of the encrypted ledger can be read after that, by anyone. A
backup from before the ledger was encrypted still can, so delete those as well.
This cannot be undone.
