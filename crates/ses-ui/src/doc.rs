//! The one way screens save data.
//!
//! A screen never calls a save endpoint itself. It opens a [`Doc`] from the
//! [`DocStore`] (provided once, after sign-in) and edits the local draft. Each
//! document owns one long-lived save loop that:
//!
//! * waits for [`QUIET`] of no edits, then sends the draft (one request at a time,
//!   and again if the draft changed while a request was out);
//! * sends at once on [`Doc::flush`] (page focus-out, Ctrl+S, a button);
//! * on a 409 reloads the server copy and merges field by field
//!   (`base` / `mine` / `theirs`). Different fields → merged and sent again.
//!   The same field → [`SaveState::Conflict`] until [`Doc::keep_mine`] or
//!   [`Doc::take_theirs`];
//! * on a network failure shows [`SaveState::Offline`] and retries.
//!
//! The store lives above the router, so leaving a page never cancels a save,
//! and every screen that opens the same key shares one copy (a change on one
//! screen shows on every other screen at once).
//!
//! Rules stay with each suite: the [`DocSpec`] says how to load and save, and
//! the server decides what is valid. This module is only plumbing.
//!
//! See `docs/architecture/saving.md` in the repository.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::time::Duration;

use dioxus::core::{Runtime, Task, current_scope_id};
use dioxus::prelude::*;
use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures_util::StreamExt;
use futures_util::future::{Either, select};
use serde::Serialize;
use serde::de::DeserializeOwned;
use ses_ports::client::{ApiClient, ApiError};

use crate::use_api;

/// How long the draft must stay unchanged before it is sent.
pub const QUIET: Duration = Duration::from_millis(600);
/// Wait before retrying after the server could not be reached.
const OFFLINE_RETRY: Duration = Duration::from_secs(5);

/// Where a document's save stands. One [`crate::SaveStatus`] chip shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveState {
    Loading,
    Saved,
    /// Edited, waiting for the quiet period.
    Dirty,
    Saving,
    /// Someone else changed the same field. The draft keeps your value.
    Conflict(String),
    /// The server could not be reached; retrying.
    Offline,
    /// The server refused the save (validation, permission). The draft is kept.
    Failed(String),
}

/// A stored document and the revision it was stored at.
#[derive(Clone, Debug, PartialEq)]
pub struct Stored<T> {
    pub doc: T,
    pub revision: u32,
}

type BoxFut<T> = Pin<Box<dyn Future<Output = Result<Stored<T>, ApiError>>>>;

/// How one kind of document is loaded and saved. Written once per suite.
pub struct DocSpec<T: 'static> {
    /// Fetch the current server copy.
    pub load: Rc<dyn Fn(ApiClient) -> BoxFut<T>>,
    /// Store `draft`, expecting the server to still be at `revision`.
    /// Answer the stored copy. Answer an [`ApiError`] with status 409 when the
    /// server moved on; the loop then reloads and merges.
    pub save: Rc<dyn Fn(ApiClient, T, u32) -> BoxFut<T>>,
    /// Write `revision` into the document when the type carries its own copy
    /// of it (design criteria do). `None` when it does not.
    pub stamp: Option<Rc<dyn Fn(&mut T, u32)>>,
}

impl<T: 'static> DocSpec<T> {
    pub fn new<L, LF, S, SF>(load: L, save: S) -> Self
    where
        L: Fn(ApiClient) -> LF + 'static,
        LF: Future<Output = Result<Stored<T>, ApiError>> + 'static,
        S: Fn(ApiClient, T, u32) -> SF + 'static,
        SF: Future<Output = Result<Stored<T>, ApiError>> + 'static,
    {
        Self {
            load: Rc::new(move |api| Box::pin(load(api))),
            save: Rc::new(move |api, doc, rev| Box::pin(save(api, doc, rev))),
            stamp: None,
        }
    }

    pub fn with_stamp(mut self, stamp: impl Fn(&mut T, u32) + 'static) -> Self {
        self.stamp = Some(Rc::new(stamp));
        self
    }
}

enum Msg {
    Changed,
    Flush,
    Reload,
    KeepMine,
}

/// One open document. `Copy`, so closures and child components can hold it.
pub struct Doc<T: 'static> {
    draft: Signal<Option<T>>,
    base: Signal<Option<T>>,
    revision: Signal<u32>,
    status: Signal<SaveState>,
    tx: CopyValue<UnboundedSender<Msg>>,
}

impl<T> Clone for Doc<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Doc<T> {}
impl<T> PartialEq for Doc<T> {
    fn eq(&self, other: &Self) -> bool {
        self.draft == other.draft
    }
}

impl<T> Doc<T>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + 'static,
{
    /// The draft, or `None` while the first load is out. Subscribes the caller.
    pub fn get(&self) -> Option<T> {
        (self.draft)()
    }

    /// The draft without subscribing the caller (inside effects that also
    /// write the draft).
    pub fn peek(&self) -> Option<T> {
        self.draft.peek().clone()
    }

    /// Change the draft. Saving follows after [`QUIET`].
    pub fn edit(&self, change: impl FnOnce(&mut T)) {
        let mut draft = self.draft;
        let changed = draft.with_mut(|d| match d {
            Some(d) => {
                change(d);
                true
            }
            None => false,
        });
        if changed {
            self.mark_dirty();
        }
    }

    /// Replace the draft (a preset, a restored history entry, a pasted copy).
    pub fn set(&self, value: T) {
        let mut draft = self.draft;
        draft.set(Some(value));
        self.mark_dirty();
    }

    /// Send now instead of waiting for the quiet period.
    pub fn flush(&self) {
        self.send(Msg::Flush);
    }

    /// Fetch the server copy again (drops nothing: unsaved edits are merged).
    pub fn reload(&self) {
        self.send(Msg::Reload);
    }

    /// After a conflict: keep the draft and overwrite the server copy.
    pub fn keep_mine(&self) {
        self.send(Msg::KeepMine);
    }

    /// After a conflict: drop the draft and take the server copy.
    pub fn take_theirs(&self) {
        let theirs = self.base.peek().clone();
        let mut draft = self.draft;
        let mut status = self.status;
        draft.set(theirs);
        status.set(SaveState::Saved);
    }

    pub fn status(&self) -> SaveState {
        (self.status)()
    }

    pub fn revision(&self) -> u32 {
        (self.revision)()
    }

    /// True when the draft differs from the last stored copy.
    pub fn dirty(&self) -> bool {
        (self.draft)() != (self.base)()
    }

    fn mark_dirty(&self) {
        let mut status = self.status;
        if !matches!(*status.peek(), SaveState::Conflict(_) | SaveState::Saving) {
            status.set(SaveState::Dirty);
        }
        self.send(Msg::Changed);
    }

    fn send(&self, msg: Msg) {
        let _ = self.tx.peek().unbounded_send(msg);
    }
}

/// Every open document, keyed by a string the suite picks
/// (`"analysis/criteria/<project>"`, `"analysis/run/<id>"`).
#[derive(Clone)]
pub struct DocStore {
    scope: ScopeId,
    api: ApiClient,
    docs: Rc<RefCell<HashMap<String, Entry>>>,
    tasks: Rc<RefCell<Vec<Task>>>,
}

struct Entry {
    doc: Box<dyn Any>,
    flush: Rc<dyn Fn()>,
}

/// Provide the store. Call once, high enough that pages come and go under it
/// (the desktop does it right after sign-in).
pub fn provide_doc_store() -> DocStore {
    let api = use_api();
    let store = use_hook(|| DocStore {
        scope: current_scope_id(),
        api,
        docs: Rc::new(RefCell::new(HashMap::new())),
        tasks: Rc::new(RefCell::new(Vec::new())),
    });
    {
        let tasks = store.tasks.clone();
        use_drop(move || {
            for t in tasks.borrow_mut().drain(..) {
                t.cancel();
            }
        });
    }
    use_context_provider(|| store.clone())
}

/// The store provided by [`provide_doc_store`].
pub fn use_doc_store() -> DocStore {
    use_context::<DocStore>()
}

impl DocStore {
    /// Open (or reuse) the document at `key`. Safe to call on every render.
    pub fn open<T>(&self, key: &str, spec: impl FnOnce() -> DocSpec<T>) -> Doc<T>
    where
        T: Clone + PartialEq + Serialize + DeserializeOwned + 'static,
    {
        if let Some(existing) = self.docs.borrow().get(key) {
            if let Some(doc) = existing.doc.downcast_ref::<Doc<T>>() {
                return *doc;
            }
        }
        let (tx, rx) = unbounded();
        let doc = Doc {
            draft: Signal::new_in_scope(None, self.scope),
            base: Signal::new_in_scope(None, self.scope),
            revision: Signal::new_in_scope(0, self.scope),
            status: Signal::new_in_scope(SaveState::Loading, self.scope),
            tx: CopyValue::new_in_scope(tx, self.scope),
        };
        let task = Runtime::current().spawn(
            self.scope,
            save_loop(doc, spec(), self.api.clone(), rx),
        );
        self.tasks.borrow_mut().push(task);
        self.docs.borrow_mut().insert(
            key.to_string(),
            Entry {
                doc: Box::new(doc),
                flush: Rc::new(move || doc.flush()),
            },
        );
        doc
    }

    /// Ask every open document to send now (before the window closes, say).
    pub fn flush_all(&self) {
        for entry in self.docs.borrow().values() {
            (entry.flush)();
        }
    }
}

/// Open a document from the shared store. `None` key (nothing picked yet) → `None`.
pub fn use_doc<T>(key: Option<String>, spec: impl FnOnce() -> DocSpec<T>) -> Option<Doc<T>>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + 'static,
{
    let store = use_doc_store();
    key.map(|k| store.open(&k, spec))
}

async fn sleep(d: Duration) {
    crate::time::sleep(d).await
}

async fn save_loop<T>(doc: Doc<T>, spec: DocSpec<T>, api: ApiClient, mut rx: UnboundedReceiver<Msg>)
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + 'static,
{
    let Doc {
        mut draft,
        mut base,
        mut revision,
        mut status,
        ..
    } = doc;

    // First load.
    loop {
        match (spec.load)(api.clone()).await {
            Ok(stored) => {
                revision.set(stored.revision);
                base.set(Some(stored.doc.clone()));
                draft.set(Some(stored.doc));
                status.set(SaveState::Saved);
                break;
            }
            Err(e) if e.status == 0 => {
                status.set(SaveState::Offline);
                sleep(OFFLINE_RETRY).await;
            }
            Err(e) => {
                status.set(SaveState::Failed(format!("Load failed: {}", e.message)));
                // Wait for a reload request before trying again.
                loop {
                    match rx.next().await {
                        Some(Msg::Reload) => break,
                        Some(_) => continue,
                        None => return,
                    }
                }
            }
        }
    }

    let mut waiting = false;
    loop {
        let msg = if waiting {
            match select(rx.next(), Box::pin(sleep(QUIET))).await {
                Either::Left((m, _)) => m,
                Either::Right(_) => Some(Msg::Flush),
            }
        } else {
            rx.next().await
        };
        let Some(msg) = msg else { return };
        match msg {
            Msg::Changed => {
                waiting = true;
                continue;
            }
            Msg::Reload => {
                waiting = false;
                if let Some(next) = refetch_and_merge(&spec, &api, doc).await {
                    if next {
                        waiting = true;
                    }
                }
                continue;
            }
            Msg::KeepMine => {
                // The base is already the server copy; just send the draft.
                status.set(SaveState::Saving);
            }
            Msg::Flush => {
                if matches!(*status.peek(), SaveState::Conflict(_)) {
                    waiting = false;
                    continue;
                }
            }
        }
        waiting = false;

        // Send until the draft matches what is stored, one request at a time.
        loop {
            let Some(sent) = draft.peek().clone() else { break };
            if base.peek().as_ref() == Some(&sent) {
                if !matches!(*status.peek(), SaveState::Conflict(_)) {
                    status.set(SaveState::Saved);
                }
                break;
            }
            status.set(SaveState::Saving);
            let rev = *revision.peek();
            match (spec.save)(api.clone(), sent.clone(), rev).await {
                Ok(stored) => {
                    revision.set(stored.revision);
                    base.set(Some(stored.doc.clone()));
                    let unchanged = draft.peek().as_ref() == Some(&sent);
                    if unchanged {
                        draft.set(Some(stored.doc));
                    } else if let Some(stamp) = &spec.stamp {
                        // Edited while the request was out: keep the edits,
                        // move them onto the new revision, and go round again.
                        draft.with_mut(|d| {
                            if let Some(d) = d {
                                stamp(d, stored.revision);
                            }
                        });
                    }
                    status.set(SaveState::Saved);
                }
                Err(e) if e.status == 409 => match refetch_and_merge(&spec, &api, doc).await {
                    Some(true) => continue,
                    _ => break,
                },
                Err(e) if e.status == 0 => {
                    status.set(SaveState::Offline);
                    sleep(OFFLINE_RETRY).await;
                }
                Err(e) => {
                    status.set(SaveState::Failed(e.message));
                    break;
                }
            }
        }
    }
}

/// Reload the server copy and fold the unsaved draft into it. Answers
/// `Some(true)` when there is a merged draft left to send, `Some(false)` when
/// nothing is left or a conflict needs the person, `None` when the reload failed.
async fn refetch_and_merge<T>(spec: &DocSpec<T>, api: &ApiClient, doc: Doc<T>) -> Option<bool>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + 'static,
{
    let Doc {
        mut draft,
        mut base,
        mut revision,
        mut status,
        ..
    } = doc;
    let theirs = match (spec.load)(api.clone()).await {
        Ok(t) => t,
        Err(e) => {
            status.set(if e.status == 0 {
                SaveState::Offline
            } else {
                SaveState::Failed(format!("Reload failed: {}", e.message))
            });
            return None;
        }
    };
    let old_base = base.peek().clone();
    let mine = draft.peek().clone();
    revision.set(theirs.revision);
    base.set(Some(theirs.doc.clone()));

    let (Some(old_base), Some(mine)) = (old_base, mine) else {
        draft.set(Some(theirs.doc));
        status.set(SaveState::Saved);
        return Some(false);
    };
    if mine == old_base {
        draft.set(Some(theirs.doc));
        status.set(SaveState::Saved);
        return Some(false);
    }
    match merge(&old_base, &mine, &theirs.doc) {
        Merge::Clean(mut merged) => {
            if let Some(stamp) = &spec.stamp {
                stamp(&mut merged, theirs.revision);
            }
            let more = merged != theirs.doc;
            draft.set(Some(merged));
            status.set(if more { SaveState::Dirty } else { SaveState::Saved });
            Some(more)
        }
        Merge::Conflict(mut kept, fields) => {
            if let Some(stamp) = &spec.stamp {
                stamp(&mut kept, theirs.revision);
            }
            draft.set(Some(kept));
            status.set(SaveState::Conflict(format!(
                "Someone else changed {} while you were editing.",
                fields.join(", ")
            )));
            Some(false)
        }
    }
}

enum Merge<T> {
    Clean(T),
    /// Your values kept; the fields both sides changed.
    Conflict(T, Vec<String>),
}

/// Three-way merge through JSON: for each field, whoever changed it wins;
/// when both changed it to different values, yours is kept and the field is
/// reported.
fn merge<T>(base: &T, mine: &T, theirs: &T) -> Merge<T>
where
    T: Clone + Serialize + DeserializeOwned,
{
    let (Ok(b), Ok(m), Ok(t)) = (
        serde_json::to_value(base),
        serde_json::to_value(mine),
        serde_json::to_value(theirs),
    ) else {
        return Merge::Conflict(mine.clone(), vec!["the document".into()]);
    };
    let mut conflicts = Vec::new();
    let merged = merge_value(&b, &m, &t, "", &mut conflicts);
    match serde_json::from_value::<T>(merged) {
        Ok(v) if conflicts.is_empty() => Merge::Clean(v),
        Ok(v) => Merge::Conflict(v, conflicts),
        Err(_) => Merge::Conflict(mine.clone(), vec!["the document".into()]),
    }
}

fn merge_value(
    b: &serde_json::Value,
    m: &serde_json::Value,
    t: &serde_json::Value,
    path: &str,
    conflicts: &mut Vec<String>,
) -> serde_json::Value {
    use serde_json::Value;
    if m == t {
        return m.clone();
    }
    if m == b {
        return t.clone();
    }
    if t == b {
        return m.clone();
    }
    if let (Value::Object(bo), Value::Object(mo), Value::Object(to)) = (b, m, t) {
        let mut out = serde_json::Map::new();
        let keys: std::collections::BTreeSet<&String> =
            bo.keys().chain(mo.keys()).chain(to.keys()).collect();
        for k in keys {
            let null = Value::Null;
            let child = if path.is_empty() {
                k.clone()
            } else {
                format!("{path}.{k}")
            };
            let v = merge_value(
                bo.get(k).unwrap_or(&null),
                mo.get(k).unwrap_or(&null),
                to.get(k).unwrap_or(&null),
                &child,
                conflicts,
            );
            if !(v.is_null() && !mo.contains_key(k) && !to.contains_key(k)) {
                out.insert(k.clone(), v);
            }
        }
        return Value::Object(out);
    }
    conflicts.push(if path.is_empty() { "the document".into() } else { path.to_string() });
    m.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct Site {
        address: String,
        wind: f64,
        snow: f64,
    }

    fn s(a: &str, w: f64, sn: f64) -> Site {
        Site { address: a.into(), wind: w, snow: sn }
    }

    #[test]
    fn different_fields_merge() {
        let base = s("1 Main", 115.0, 20.0);
        let mine = s("1 Main", 120.0, 20.0);
        let theirs = s("1 Main", 115.0, 25.0);
        match merge(&base, &mine, &theirs) {
            Merge::Clean(v) => assert_eq!(v, s("1 Main", 120.0, 25.0)),
            Merge::Conflict(..) => panic!("should merge"),
        }
    }

    #[test]
    fn same_field_conflicts_and_keeps_mine() {
        let base = s("1 Main", 115.0, 20.0);
        let mine = s("1 Main", 120.0, 20.0);
        let theirs = s("1 Main", 130.0, 20.0);
        match merge(&base, &mine, &theirs) {
            Merge::Conflict(v, fields) => {
                assert_eq!(v.wind, 120.0);
                assert_eq!(fields, vec!["wind".to_string()]);
            }
            Merge::Clean(_) => panic!("should conflict"),
        }
    }

    #[test]
    fn same_change_on_both_sides_is_clean() {
        let base = s("1 Main", 115.0, 20.0);
        let both = s("2 Oak", 115.0, 20.0);
        assert!(matches!(merge(&base, &both, &both), Merge::Clean(_)));
    }
}

impl<T> Doc<T>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + 'static,
{
    /// The status chip and Save button every editing screen shows in its
    /// page header (`commands:`).
    pub fn status_bar(&self) -> Element {
        let doc = *self;
        rsx! {
            SaveStatus {
                state: doc.status(),
                revision: doc.revision(),
                on_save: move |_| doc.flush(),
                on_keep_mine: move |_| doc.keep_mine(),
                on_take_theirs: move |_| doc.take_theirs(),
            }
        }
    }
}

/// One look for "where is my save" on every screen.
#[component]
pub fn SaveStatus(
    state: SaveState,
    #[props(default)] revision: u32,
    on_save: EventHandler<()>,
    #[props(default)] on_keep_mine: Option<EventHandler<()>>,
    #[props(default)] on_take_theirs: Option<EventHandler<()>>,
) -> Element {
    let (text, tone) = match &state {
        SaveState::Loading => ("Loading…".to_string(), "muted"),
        SaveState::Saved => (format!("Saved · rev {revision}"), "ok"),
        SaveState::Dirty => ("Unsaved changes".to_string(), "muted"),
        SaveState::Saving => ("Saving…".to_string(), "muted"),
        SaveState::Offline => ("Offline, will retry".to_string(), "warn"),
        SaveState::Conflict(m) => (m.clone(), "warn"),
        SaveState::Failed(m) => (format!("Not saved: {m}"), "bad"),
    };
    let conflict = matches!(state, SaveState::Conflict(_));
    let busy = matches!(state, SaveState::Saving | SaveState::Loading);
    let dirty = !matches!(state, SaveState::Saved | SaveState::Loading);
    rsx! {
        span { class: "save-status {tone}", title: "{text}", "{text}" }
        if conflict {
            if let Some(keep) = on_keep_mine {
                crate::Button { onclick: move |_| keep.call(()), "Keep mine" }
            }
            if let Some(take) = on_take_theirs {
                crate::Button { onclick: move |_| take.call(()), "Take theirs" }
            }
        } else {
            crate::Button {
                busy,
                onclick: move |_| on_save.call(()),
                if dirty { "Save" } else { "Saved" }
            }
        }
    }
}
