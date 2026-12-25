# Saving data

**Rule: share the plumbing, keep the rules local.** Every screen in every
suite saves through one path, `ses_ui::Doc`. (Marks on a PDF are
the one exception: [0196](../decisions/0196-marks-are-records-kept-until-stored.md).) What counts as valid, who may
edit, and how history is kept stay with each suite's server.

Code: `crates/ses-ui/src/doc.rs` (client store), `crates/ses-ui/src/action.rs`
(one-off commands), `crates/ses-ports/src/changes.rs` (change feed),
`Op::Expect` / `Graph::version` in `crates/ses-ports/src/graph.rs` (revision
check in storage), each suite's `server/` (rules).
Decisions: [0001 One save path](../decisions/0001-one-save-path.md),
[0002 Versions in the graph, changes on a feed](../decisions/0002-versions-and-change-feed.md).

## The picture

```
 screen A ─┐                     DocStore (above the router, one per sign-in)
 screen B ─┼─ use_doc(keys::contact(id)) ─► Doc<T> ─► save loop ─► PUT …?version=N
 screen C ─┘      same key = same copy        draft     (one per doc)      │
                                              status        ▲              ▼
                                                            │       suite server: rules,
                                         GET /api/changes ──┘       Op::Expect{node, N},
                                         (long-poll: "key K is      apply (the commit
                                          now at revision M")       itself is the news)
```

* **One copy per document.** Every screen that opens the same key gets the
  same `Doc`. An edit on the Site page shows on the retaining wall at once.
* **The store sits above the router** (`provide_doc_store()` in
  `ses-desktop/src/main.rs`, right after sign-in). Leaving a page never
  cancels a save.
* **One save loop per document**, not an effect. It waits for `QUIET`
  (600 ms) of no edits, sends, and sends again if the draft changed while the
  request was out. Only one request per document is ever in flight.
* **Other people's saves show up by themselves.** The store long-polls
  `GET /api/changes`; when a key it has open moves past the revision it
  holds, that document reloads and merges (your unsaved edits stay).
* **Nothing is lost on close.** Closing the window or signing out sends
  every open document first (at most 5 s, so a dead server cannot hold the
  app open).
* **Status is the same everywhere.** `doc.status_bar()` renders the
  `SaveStatus` chip: Saved, Unsaved, Saving, Offline (retrying), Failed, or
  Conflict with *Keep mine* / *Take theirs*.

## Using it in a screen

1. **Name the document in the suite crate**, in its `keys` module, so the
   server and the screens use the same string:

   ```rust
   // suites/project/src/lib.rs
   pub mod keys {
       pub fn contact(id: impl std::fmt::Display) -> String { format!("project/contact/{id}") }
   }
   ```

2. **Write a `DocSpec`** next to the screen. It says how to load and save,
   nothing else. The revision it reports is what the server checks.

   ```rust
   fn contact_spec(id: NodeRef) -> DocSpec<ContactFields> {
       DocSpec::new(
           move |api| async move {
               let c: ClientDto = api.get(&client::contact(id)).await?;
               Ok(Stored { revision: c.version, doc: c.info })
           },
           move |api, info, version| async move {
               let c = client::update_client_at(&api, id, version, &info).await?;
               Ok(Stored { revision: c.version, doc: c.info })
           },
       )
   }
   ```

   Keep bookkeeping that changes on every save (`version`, `updated_at`) out
   of `T`, or zero it in the spec, so it never looks like an edit.

3. **Open it** and edit the draft:

   ```rust
   let doc = use_doc(Some(suite_project::keys::contact(id)), move || contact_spec(id));
   ```

   Read with `doc.get()` (subscribes) or `doc.peek()` (does not). Change with
   `doc.edit(|d| ...)` or `doc.set(value)`. `doc.flush()` sends now. Show
   `doc.status_bar()` in the page header.

A screen never calls a save endpoint itself and never keeps its own "dirty"
or "saving" flag.

### Forms: save when you leave a field

For typed text (names, phone numbers, rates) saving every 600 ms of quiet
fights the person: the server tidies "8015551234" to "801-555-1234" while
they are still typing. Use `use_doc_form(doc)`:

```rust
let form = use_doc_form(doc);              // render only once doc.get() is Some
EngineerInput { label: "Phone", text: form.value.read().phone.clone(),
        on_text: move |t| form.value.write().phone = t,
        on_commit: move |_| form.commit() } // fires on leaving the field
```

When the document changes underneath (a tidied save, someone else's save),
only the fields that changed there are copied into the form (`ses_ui::rebase`),
so whatever you are typing stays. Examples: `project-ui/src/contacts.rs`,
`invoice-ui/src/rates.rs` (a rate is typed as text and stored once it reads as
money).

### Calculator workbenches: follow the document

A workbench edits a local `inp` signal (the sketch, the generated form and
the examples all write it) and `PageSave::track` hands it to the run's
`Doc`. It must also take what comes back: call
`save.use_follow(inp, generation, to_input)` once. It does two things:

* When the stored copy changes (a save came back with linked values filled
  in, someone else saved, a history restore), it is merged into `inp` with
  `ses_ui::rebase` (base = the copy the page last took, mine = `inp`,
  theirs = the document), so edits still waiting are kept.
* When the page unmounts, the last edit is handed to the `Doc` and sent at
  once. Effects run after render, so without this the keystroke typed just
  before clicking away never reached the store.

Inputs the server overwrites from `Method::links` are shown locked
(`CalcForm { locked: save.locked() }`): typing into them could only be
undone by the next save.

### Server-side edits: `doc.command`

Some edits are better expressed as intent than as a new copy: "move part P2
by 3 mm", "rename this part". Send them through the document:

```rust
doc.command(move |api, rev| async move {
    let a = client::move_part(&api, id, &mark, rev as u32, by).await?;
    Ok(Stored { revision: a.summary.revision as u64, doc: a })
});
```

Commands run in order with the saves (edits typed before a command go
first), each on top of the last, and the answer becomes the document. On a
409 the document reloads and the command runs once more at the new revision,
which is right for intent ("move by 3 mm" lands on top of someone else's
move). Example: drafting (`draft-ui/src/ledger.rs`).

The command runs in the document store, the scope above the screen. A
signal the screen created is dropped when the screen closes, so writing it
from the command warns and can run after the screen is gone. Call
`resume_here` in the event handler, `send` the result from the command, and
update the screen's signals in that closure. `on_changed` and other
callbacks already run in the scope that created them.

## Conflicts (409)

A save carries the revision it was made from. The server refuses a stale one
with 409. The loop then reloads and does a three-way merge field by field
(base = what we last loaded, mine = the draft, theirs = the server):

* Different fields changed: both kept, merged draft sent again. Nobody sees a thing.
* Same field changed to different values: `SaveState::Conflict(fields)`. The
  draft is kept; the person picks *Keep mine* or *Take theirs*.
* A 409 that is not about revisions (e.g. "another contact is already called
  that"): the reload shows the server did not move, so the loop stops with
  `Failed(message)` instead of sending the same thing forever.

The merge works on the JSON form of `T`, so it works for any document type.

## Rules stay on the server

The server for each suite decides:

* **Who** may save (role, project membership).
* **What is valid.** Accept *incomplete* input; refuse only values that are
  wrong. An engineer half-way through a form is not an error.
* **The revision check.** Prefer the graph's own: take `?version=N`
  (`ses_ports::ExpectVersion` as an axum `Query`) and put
  `expect.op(node)` (an `Op::Expect`) in the same `apply` as the write. The
  graph refuses the whole command if the node moved, under its own lock,
  with no revision field in the suite's record. Answer `graph.version(&node)`
  in the DTO (`version` / `revision`). Older suites (criteria, drafting) keep
  their own revision numbers; that is fine, the client does not care.
* **Saves announce themselves** (ADR 0120). `GET /api/changes` reads the
  ledger's own commit feed: each commit names the nodes it touched, and each
  suite's `register_documents` says which document keys a node of a space
  belongs to, at the revision its GET answers (`Documents::register_node`
  for a node that is its own document, `register_owned` for one reached over
  an edge, `register` for anything else). Each answer carries a `Scope`
  (`Office`, `Project`, `Person`); the feed passes on only what the caller
  may open, so a key from a project they are not on never reaches them.
  Over-naming is fine: a screen
  already at that revision ignores it. The cursor is the ledger's, so a
  server restart does not reload anyone. Tests read
  `graph.commits_after(cursor)` and `Documents::changes_of`.
* **History.** Auto-save sends every few seconds, so do not snapshot every
  save. The analysis suite starts a new history row only when the last save
  is older than `SESSION_GAP_MS` (10 min) or came from someone else; inside a
  session it updates the current row in place. Never in place once something
  links to that revision (a run's `analysis.used` edge must keep pointing at
  exactly the criteria it was designed for).

## Buttons and one-off commands: `Action`

Not everything is a document. Creating, deleting, approving, issuing,
recording a payment, "set a new rate from today" are commands that do not
edit something open on screen. Use `ses_ui::use_action`:

* `action.run(fut)`: for a button. A second click while busy does nothing.
* `action.queue(fut)`: for edits sent as they happen (a field's `onchange`)
  on things that are not a `Doc`. Every call runs, in order.

If the command changes a document that is open (an assembly), use
`doc.command` instead, so it is ordered with that document's saves.

## Where each screen stands (2026-12-02)

| Screen | Path |
| --- | --- |
| Design criteria pages, retaining wall, history | `Doc` (criteria revision) |
| Calculator pages (runs) | `Doc` (graph version, `?version=`) |
| Contacts (edit) | `Doc` + `use_doc_form` (graph version) |
| Office rates by type of work | `Doc` + `use_doc_form` (graph version) |
| Drafting assembly | `Doc` + `doc.command` (assembly revision) |
| Plan task editor | `Action::queue` (each edit is a command on the plan) |
| Plan template editor | Explicit **Save**: a template is published as a version that new projects copy, and its problems must be fixed first, so half-edited copies are not saved. A deliberate exception. |
| Create / delete / approve / issue / pay / set a dated rate | `Action::run` (commands, not documents) |

## Dioxus traps (0.7)

* **Never read a signal in an effect that also writes it.** Reading subscribes
  the effect, writing re-runs it, and it loops forever. This is exactly why
  criteria never auto-saved (the old `debounce_gen()` in
  `criteria_save.rs`). Use `signal.peek()` for reads you do not want to
  subscribe to.
* An effect that captures a plain value (like a `Doc` handle that changes
  when the project changes) needs `use_reactive!(|doc| ...)`, or it keeps
  the first value forever.
* **Hooks before any early `return`.** `let Some(x) = .. else { return rsx!{} }`
  above a `use_signal` breaks hook order when `x` comes and goes.
* Timers go through `ses_ui::sleep`, which works on desktop (tokio) and web
  (gloo-timers). Do not call `tokio::time` from UI code.

* **An input's `value` attribute is volatile.** Dioxus writes `value` (and
  `checked`, `selected`) into the element on *every* render, even when the
  string did not change. A text box rendered as `value: "{x}"` while
  someone types is overwritten whenever a render lands with an older `x`:
  fast typing loses characters (`4000` stored as `400`) and a field can
  jump back to a stored value. Use `ses_ui::EngineerInput` for every typed
  entry: it has no `value` attribute (first text from `initial_value`,
  later text written only while the box is not focused). See
  [ADR 0033](../decisions/0033-one-input-component.md).

## Still open

* The change feed lives in server memory: after a server restart clients
  get `reset` and reload everything they have open, which is correct but
  not free. Nothing is lost.
* The feed tells everyone signed in which keys changed (not the content).
  If key names ever become sensitive, filter by project access in
  `api::change_routes`.
* Version stamps live in `ses-graph` on infinite-db (ADR 0004): the version
  is counted from the ledger's revisions, and `Op::Expect` is checked before
  anything is asserted. The change feed is still in memory; Phase 2 moves
  it onto the ledger's claim feed so a restart no longer resets clients.
