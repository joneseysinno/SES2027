# 0225 Files are edited in their own program and saved back as editions

Status: Accepted 2026-12-26 (aj: "lets build this with the recommendations",
step 6 of https://claude.ai/artifact/Xf8V5rr5S7978mNpsuafsf). Follows
[ADR 0203](0203-editions-and-project-copies.md).

Context: to change a calc in Word a person opened it, saved it somewhere, and
added it as an edition by hand. Nothing said that a colleague was doing the
same, and nothing kept a sealed drawing from being replaced.

Decision:

* **Edit opens a working copy and watches it.** Once a save has come to rest and
  the contents differ, a bar on every page offers it as the next edition.
  Nothing goes to the project by itself: people save every few minutes, and an
  edition for each would bury the ones that matter.
* **A hold tells, it does not lock.** It is a link from the filing to the person.
  That it goes on is only in the server's memory, renewed each minute, and it
  runs out after ten. An admin can end one. What someone else saves meanwhile is
  kept beside the edition in use, and a person chooses. After four hours without
  a save the screen lets go by itself.
* **A file can be frozen on a project.** It stays at its edition until whoever
  froze it, or an admin, unfreezes it. Editing it starts a copy, which becomes a
  file of its own at the first save.
* **SES looks at the file every two seconds** instead of asking the system for
  events. Word and CAD write aside and rename, and the events differ by system
  and by network drive; size and time do not.

Other ways: a real lock keeps work from being saved when someone forgot to let
go, on the day it matters. Renewals in the ledger would write to it every minute
for every open file. WebDAV would let Office save to the server directly, but not
CAD with its references, and it needs a certificate on every computer.

Consequences:

* After a restart of the server every hold counts as just heard of, for ten
  minutes.
* A file someone made in a set's folder, such as a new reference, is not taken
  along. Add the set as an edition to change which files it has.
* The working copy is on one computer. Its changes reach others when they are
  saved to the project.
