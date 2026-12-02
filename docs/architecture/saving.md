# Saving data

**Rule: share the plumbing, keep the rules local.** Every screen in every
suite saves through one path, `ses_ui::Doc`. What counts as valid, who may
edit, and how history is kept stay with each suite's server.

Code: `crates/ses-ui/src/doc.rs` (client), `crates/ses-ui/src/action.rs`
(buttons and one-off commands), each suite's `server/` (rules).
Decision: [0001 One save path](../decisions/0001-one-save-path.md).

## The picture

```
 screen A ─┐                       DocStore (above the router, one per sign-in)
 screen B ─┼─ use_doc("analysis/criteria/<project>") ──► Doc<T> ──► save loop ──► PUT /api/...
 screen C ─┘        same key = same copy                  draft      (one per doc)     │
                                                           status                       ▼
                                                                                suite server:
                                                                                validate, check
                                                                                revision, apply
```

* **One copy per document.** Every screen that opens the same key gets the
  same `Doc`. An edit on the Site page shows on the retaining wall at once.
* **The store sits above the router** (`provide_doc_store()` in
  `ses-desktop/src/main.rs`, right after sign-in). Leaving a page never
  cancels a save.
* **One save loop per document**, not an effect. It waits for `QUIET`
  (600 ms) of no edits, sends, and sends again if the draft changed while the
  request was out. Only one request per document is ever in flight.
* **Status is the same everywhere.** `doc.status_bar()` renders the
  `SaveStatus` chip: Saved, Unsaved, Saving, Offline (retrying), Failed, or
  Conflict with *Keep mine* / *Take theirs*.

## Using it in a screen

1. Write a `DocSpec` once per document kind, next to the screen
   (`suites/analysis-ui/src/criteria_save.rs` and `page_save.rs` are the
   examples). It says how to load and how to save. It holds no rules.

   ```rust
   pub fn criteria_spec(project: String) -> DocSpec<DesignCriteria> {
       DocSpec::new(load_fn, save_fn)              // both call the suite's typed client
           .with_stamp(|c, rev| c.revision = rev)  // if the revision also lives inside T
   }
   ```

2. Open it with a key that names the thing, not the screen:
   `"<suite>/<kind>/<id>"`, e.g. `analysis/criteria/<project>`,
   `analysis/run/<run id>`.

   ```rust
   let doc = use_doc(Some(key), move || criteria_spec(project));
   ```

3. Read with `doc.get()` (subscribes) or `doc.peek()` (does not). Change with
   `doc.edit(|d| ...)` or `doc.set(value)`. Call `doc.flush()` on focus-out,
   Ctrl+S, or a Save button to send now. Show `doc.status_bar()` in the page
   header.

That is all. A screen never calls a save endpoint itself and never keeps its
own "dirty" or "saving" flag.

## Conflicts (409)

The server refuses a save whose `expected_revision` is stale. The loop then
reloads the server copy and does a three-way merge field by field
(base = what we last loaded, mine = the draft, theirs = the server):

* Different fields changed: both kept, merged draft sent again. Nobody sees a thing.
* Same field changed to different values: `SaveState::Conflict(fields)`. The
  draft is kept; the person picks *Keep mine* (save over theirs at the new
  revision) or *Take theirs*.

The merge works on the JSON form of `T`, so it works for any document type
with no extra code.

## Rules stay on the server

The server for each suite decides:

* **Who** may save (role, project membership).
* **What is valid.** Saves of *incomplete* input must be accepted. An
  engineer half-way through a form is not an error. Refuse only values that
  are wrong, not ones that are missing; the calculation sheet shows what is
  still missing.
* **The revision check.** Take the command lock (`graph.command()`), compare
  `expected_revision`, then `apply` all changes in one call.
* **History.** Auto-save sends every few seconds, so do not snapshot every
  save. The analysis suite starts a new history row only when the last save
  is older than `SESSION_GAP_MS` (10 min) or came from someone else; inside a
  session it updates the current row in place (still bumping the revision,
  so the conflict check still works). Never in place once something links to
  that revision: a run's `analysis.used` edge must keep pointing at exactly
  the criteria it was designed for.

## Buttons and one-off commands: `Action`

Not everything is a document. Creating, deleting, approving, and sending are
commands. Use `ses_ui::use_action`:

* `action.run(fut)`: for a button. A second click while busy does nothing.
* `action.queue(fut)`: for edits sent as they happen (a field's
  `onchange`). Every call runs, in order. Never use `run` for these: it drops
  the second quick edit.

## Dioxus traps (0.7)

* **Never read a signal in an effect that also writes it.** Reading subscribes
  the effect, writing re-runs it, and it loops forever. This is exactly why
  criteria never auto-saved (the old `debounce_gen()` in
  `criteria_save.rs`). Use `signal.peek()` for reads you do not want to
  subscribe to.
* An effect that captures a plain value (like a `Doc` handle that changes
  when the project changes) needs `use_reactive!(|doc| ...)`, or it keeps
  the first value forever.
* Timers go through `ses_ui::sleep`, which works on desktop (tokio) and web
  (gloo-timers). Do not call `tokio::time` from UI code.

## Not done yet

* Live updates from other people (server push). Today you see their change
  on reload or on your next save's merge.
* Flush on window close. `DocStore::flush_all()` exists; it is not wired to
  the window's close event yet.
* Graph-level version stamps (`put_if`) so the revision check lives in
  storage instead of each suite.
