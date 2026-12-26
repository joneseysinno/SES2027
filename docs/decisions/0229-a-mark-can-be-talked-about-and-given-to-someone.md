# 0229 A mark can be talked about and given to someone

Status: Proposed 2026-12-26 (phase 4 of the markup plan: "replies, status,
assigning a mark, filters"). Extends 0199 and 0226.

Context: a review is questions and answers about a set. A cloud asks
something, someone answers, whoever asked agrees or asks again. With marks
alone nobody can see which questions still wait, or for whom.

Decision:

* **A mark has a status: none, open, answered or resolved.** It starts with
  none. Most marks (beam tags, dimensions) ask nothing, and a list of 67 open
  marks says nothing about the two that matter.
* **A reply hands the mark to the other side.** From whoever drew it, it
  becomes open; from anyone else, answered. A resolved mark stays so until a
  person opens it. Nobody here drew a mark that came in from a PDF, so any
  reply answers it.
* **A mark goes to one person on the project's team.** Giving one with no
  status opens it. Someone who leaves the team keeps theirs until it is
  given on.
* **Status and person are part of the mark's own versions**, so its history
  says who changed them and when.
* **A reply is a record of its own**, so two sent at once both stay. Its words
  never change: a second thought is a second reply. Anyone who works on the
  project can take one off or put it back, and it says who did.
* **Replies go through the outbox** as every change does. Undo does not take
  one back, since others may have read it.
* **The list of marks covers one sheet or the whole set**, by status, by who
  drew them and by whom they are for. What a filter leaves out fades on the
  sheet, so what is left stands out where it is.
* **In a PDF** replies are the annotations Bluebeam and Acrobat list as such.
  Accepted, rejected, cancelled and completed come in as resolved. An office's
  own status name comes in as open. Going out, resolved is "Completed"; open
  and answered have no name there, so they are "None" with a key of SES's own.

Consequences:

* Who a mark is for does not go out with a PDF: it names an account in SES.
* A PDF brought in before this can be brought in again for its replies. The
  marks people changed since stay as they are.
* Nothing tells a person outside the set that a mark was given to them. A list
  across projects is a next step, and so is a stamp that waits for open marks.
