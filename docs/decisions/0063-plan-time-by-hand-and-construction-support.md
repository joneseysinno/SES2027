# 0063 Plan time can be corrected by hand; Construction Management becomes Construction Support

Status: Accepted 2026-12-15
Context: aj asked for three changes to a project's plan page.

1. Time saved by a timer could not be changed from the plan. A timer left
   running over lunch, or started on the wrong step, put the wrong figure on
   the card and on the invoice. Entries could only be edited on the project
   suite's My time list, away from the card.
2. In the task panel each checklist step's timer sat at the far right of a
   wide row (`.check-row .inline-check { flex: 1 }`), so on a big screen it
   was hard to tell which clock belonged to which step.
3. "Construction Management" was a department, a rate class and a phase in
   the starters, with tasks such as a pre-construction meeting and a
   pre-lift meeting. The office does not run construction. What it does
   while others build is answer questions: contractor RFIs, submittals and
   shop drawings, site questions, and observations when asked.

Decision:

* **Time on a card is corrected in place.** The card's time panel lists
  every entry (`CardTime.log`): day, who, step, time, and how it got its
  figure (`TimeSource`: timer, typed in, corrected). Your own open entries
  (draft or sent back, not billed) have Edit: the figure (`1:30`, `1.5h`,
  `90m`), the day, the step, and why. Time can also be typed in without a
  timer. The plan suite does this through the `ProjectWork` port
  (`log_time`, `correct_time`, `remove_time`, `time_history`), so the
  project suite's rules still decide: only the owner, only open entries,
  1 minute to 24 hours, no more than 24 hours on a day.
* **History is the graph's.** A correction is a new `Put` of the same
  entry node, never a new node. infinite-db keeps every payload a node has
  had, so the entry's history is `Graph::history(entry)`, read back as
  `TimeRevision`s (figure, day, step, how, why, when). The entry body gains
  two optional fields, `#[n(8)] source` and `#[n(9)] why`; older entries
  read as "saved". The project's activity also records each correction and
  removal ("corrected time from 1h 35m to 1h ... : left it running").
  Who changed it needs no edge: only the owner may.
* **A step's clock sits beside its text.** The row reads checkbox, text,
  timer, time on the step, a dotted leader, then the rate picker. The row
  being timed is tinted green with a bar on its left edge.
* **Construction Support.** The department and rate class are renamed
  "Construction Support". `ses_ports::RENAMED_WORK` lists `(old, new)` and
  `current_work_name` / `same_work` read an old name as the new one
  everywhere a name is compared or shown: plan cards and templates (on
  read), department leads, colours (`d-cs`), the office rate schedule,
  project rates, invoice pricing and invoice line text. Nothing stored is
  rewritten in place: billed time keeps the tag it was billed under, and a
  rate saved under the old name prices time tagged with either name.
* **Starters are reshaped** around questions. Residential Wood and ICF get a
  "Construction questions" phase: Answer contractor RFIs, Review submittals
  and shop drawings (with a checklist per job type), Site questions and
  field fixes; observations stay, marked "(when asked)"; the
  pre-construction meeting is gone. BTH answers fabricator questions with
  the shop submittal review. Lift Plans answers crane and rigging contractor
  questions instead of running a pre-lift meeting, and the ground site visit
  is Engineering.
* **Untouched starters follow the shipped version.** At start-up a stored
  starter that the app seeded and nobody has saved since (no author,
  `updated_at == created_at`, not archived) is replaced by the shipped one.
  A starter someone edited is left alone. Plans keep their own copy.

Consequences: hand-typed and corrected time is visible on the card with its
reason, so a reviewer sees why a figure moved. A renamed department or
rate needs only a new line in `RENAMED_WORK`. Removing an entry deletes the
node, which ends its history (the activity line remains); submitted or
approved time is locked and has to be sent back first.
