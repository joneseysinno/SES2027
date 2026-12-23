# Workflows

A workflow is a plan template whose steps also say when they apply, what
proves them, who approves, and what follows. Why it works this way:
[ADR 0133](../decisions/0133-workflows.md), and
[ADR 0141](../decisions/0141-the-review-desk.md) for the review desk.

## Where things are

| You want | Look at |
| --- | --- |
| What a step can say, and its sentence | `suites/plan/src/flow.rs` |
| The three-way merge of versions | `suites/plan/src/merge.rs` |
| How cards stand, decisions, reactions, the watcher | `suites/plan/src/server/flow.rs` |
| Moving a job to a newer version | `suites/plan/src/server/runs.rs` |
| Past jobs, estimates, the shared file | `suites/plan/src/server/learn.rs` |
| The review desk, looks, what changed since | `suites/plan/src/server/review.rs` |
| The contract between suites | `crates/ses-ports/src/evidence.rs` |
| Which suites are wired in | `crates/ses-server/src/lib.rs` |
| The screens | `suites/plan-ui/src/flow.rs`, `workflow.rs`, `review.rs` |

## Let a workflow wait for your suite

1. Implement `SignalSource` in the suite's server part (see
   `suites/library/src/server/signals.rs`). List each signal once, with an id
   `suite.fact` that never changes: templates store it.
2. `read` answers whether it is met *now*, one line of words, and the records
   it rests on with their versions. Do not store anything.
3. The words are read by everyone on the project. Say counts and names of
   project items. No amounts, rates or people's hours.
4. Add it to the list in `crates/ses-server/src/lib.rs`. The template editor
   offers it without further work.

## Show a reviewer your suite's work

Same trait. `pieces` lists the project's records as a reviewer reads them:
one line each, how close to its limit, whether it needs attention, and the
project page that opens it. `changes` says in words what is different in one
record since a version; answer `None` for a record that is not yours. Mark a
signal `.stamped()` if every stamp rests on it.

## Let a workflow ask your suite

Same file, as a request (`invoice.draft` is the example). A request runs
under the rights of the person who laid out the run. Offer only what is easy
to undo: a draft, not an issued invoice. It can be asked again after a crash
only by a person, so it does not need to detect repeats, but it helps.

## Rules that are easy to break

* A stamp is never overridden, removed, or lost in a merge. New ways to change
  a plan must go through `stamps_held` like `runs.rs` does.
* `done` on a task is not an approval. Ask how the card stands instead.
* Read how a step stands, never store it. Only a person's decision is stored.
* The watcher must stay safe to run at any time and any number of times.
* An approval from the review page sends what it showed (`Decide::seen`). Keep
  it that way in new screens, or someone approves what they did not see.
* Never add a way to stamp several projects at once.
