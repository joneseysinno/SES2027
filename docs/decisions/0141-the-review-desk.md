# 0141 The review desk: many projects, one decision at a time

Status: Accepted 2026-12-23 (aj: "plan and execute thru the review page").

Context: the engineer of record looks after several projects at once. My work listed their approvals among ordinary tasks and opened the whole plan. They had to rebuild the picture each time: which job this is, what changed, where they stopped. Three things were also wrong with stamps: the starters' "Stamp and sign" was an ordinary task, a change under a stamp showed only if the step had a "done when" and only on that plan, and anyone on the project could answer it.

## Decision

* **One list, one page.** `/planning/review` gathers a person's approvals on every active project: changed after approval, ready (the one that holds up the most steps first), on its way, sent back. Each opens a page for that decision alone. There is no way to approve several at once, and the button names the project.
* **A look is kept.** When a reviewer decides or leaves, what the page showed (each record at its version, with its words) and their note are stored under the card (`plan.look`, one per person). The next visit starts with the difference. Leaving again changes only the note: the page keeps comparing with the last decision (or the first look), so a change nobody has judged cannot drop out of sight. The words are kept too, so a record deleted since can still be named.
* **Approving what you saw.** The page sends what it showed. If a record moved in the meantime, the approval (or "it makes no difference") is refused and the page is read again.
* **Pieces and changes** are part of `SignalSource`: a suite lists the records a reviewer reads and says in words what changed in one since a version. They reach everyone on the project, so the same limits apply as for a signal's words.
* **Stamps rest on `stamped` signals.** A suite marks the signals a stamp always rests on (issued calculations). The card shows them whether or not the step names them. They are shown, not required: a stamp before every calculation is issued is the engineer's call. After the stamp, a change, a removal or an addition is said on the card.
* **Only the engineer answers for a stamp.** "It makes no difference" on a stamp is its assignee's to say, like the stamp itself.
* **The starters end in a real stamp.** Starters the office has not edited are upgraded. A running job gets it only when a manager takes the newer version (ADR 0133).
* **Finished, but changed, is my work.** My work shows such steps first.

## Not chosen

* Marking a change "you asked for this" or "you did not". Nothing ties a sentence to a changed input, and a wrong guess would steer the engineer away from the thing to look at. What was asked is shown above the changes instead.

## Not yet

* Approvals assigned to nobody are on no desk.
* Stamps given before this have nothing to be compared with.
* Drawings are seen as files and as "the model was saved", not sheet by sheet.
* Review hours, a limit on waiting reviews, review by type, and pointing out unusual results.
