//! Undo and redo of drawn-model edits (ADR 0094).
//!
//! Before each edit the project's system is kept as a
//! [`Snapshot`]: its things, every edge hung on them and the value nodes
//! those edges reach. Undo puts the snapshot back with the same node ids,
//! so connections, checks and values that pointed at a thing still do.
//! The journal is per person and per project, in memory: it is gone when
//! the server stops, and it is cleared when anyone else saves the system
//! in between (undo never takes back someone else's work).

use ses_ports::{NodeRef, Principal, SesError, SesResult, spaces};
use ses_system_store::Snapshot;

use super::DraftService;
use super::systems::GroupsKept;
use crate::dto::DrawnDto;

/// The most edits one person can take back on one project.
pub(super) const DEPTH: usize = 50;

/// One step: the system before it, and the revision it left behind.
#[derive(Clone)]
pub(super) struct Step {
    before: Snapshot,
    /// The named systems and assemblies then.
    groups: GroupsKept,
    after: u64,
}

/// One person's steps on one project.
#[derive(Default)]
pub(super) struct Journal {
    undo: Vec<Step>,
    redo: Vec<Step>,
}

/// Spaces whose nodes come and go with the things they hang on.
const OWNED: [u16; 1] = [spaces::VALUE_SET.id];

impl DraftService {
    /// Run `edit`, keeping what the system was so it can be undone.
    pub(super) fn journaled(
        &self,
        p: &Principal,
        project: NodeRef,
        edit: impl FnOnce() -> SesResult<DrawnDto>,
    ) -> SesResult<DrawnDto> {
        self.edit_access(p, project)?;
        let before = self.system().snapshot(p, project, &OWNED)?;
        let groups = self.keep_groups(project)?;
        let done = self.take_alike(p, project, edit()?)?;
        let mut out = self.sheets_follow(p, project, done)?;
        let after = self.system().load(p, project)?.revision;
        if after != before.revision {
            let mut all = self.journals.lock().expect("journal lock");
            let j = all.entry((project, p.person)).or_default();
            // Someone else saved since this person's last step.
            if j.undo.last().is_some_and(|s| s.after != before.revision) {
                j.undo.clear();
            }
            j.undo.push(Step { before, groups, after });
            if j.undo.len() > DEPTH {
                j.undo.remove(0);
            }
            j.redo.clear();
        }
        (out.undo, out.redo) = self.steps(p, project);
        Ok(out)
    }

    /// Run an edit of several steps: when one fails, what the others did is
    /// put back.
    pub(super) fn all_or_none(&self, p: &Principal, project: NodeRef, edit: impl FnOnce() -> SesResult<DrawnDto>) -> SesResult<DrawnDto> {
        let _guard = self.graph.command();
        let before = self.system().snapshot(p, project, &OWNED)?;
        let groups = self.keep_groups(project)?;
        let done = edit();
        if done.is_err() {
            let now = self.system().revision(project)?;
            if now != before.revision {
                self.restore_groups(project, &groups)?;
                self.system().restore(p, project, now, &before, &OWNED)?;
            }
        }
        done
    }

    /// Take back this person's last edit to the project.
    pub fn undo(&self, p: &Principal, project: NodeRef) -> SesResult<DrawnDto> {
        self.step(p, project, true)
    }

    /// Put back the edit last undone.
    pub fn redo(&self, p: &Principal, project: NodeRef) -> SesResult<DrawnDto> {
        self.step(p, project, false)
    }

    fn step(&self, p: &Principal, project: NodeRef, back: bool) -> SesResult<DrawnDto> {
        self.edit_access(p, project)?;
        let mut all = self.journals.lock().expect("journal lock");
        let j = all.entry((project, p.person)).or_default();
        let (from, to) = if back {
            (&mut j.undo, &mut j.redo)
        } else {
            (&mut j.redo, &mut j.undo)
        };
        let Some(step) = from.last().cloned() else {
            let what = if back { "undo" } else { "redo" };
            return Err(SesError::Invalid(format!("Nothing to {what}")));
        };
        let store = self.system();
        let now = store.snapshot(p, project, &OWNED)?;
        if now.revision != step.after {
            j.undo.clear();
            j.redo.clear();
            return Err(SesError::Conflict(
                "The model was changed by someone else since your last edit, so undo starts again from here.".into(),
            ));
        }
        let groups = self.keep_groups(project)?;
        let guard = self.graph.command();
        self.restore_groups(project, &step.groups)?;
        let rev = store.restore(p, project, now.revision, &step.before, &OWNED)?;
        drop(guard);
        from.pop();
        to.push(Step {
            before: now,
            groups,
            after: rev,
        });
        // The system is now what it was at `step.before.revision`, so the
        // step that left it there now leaves it at `rev`.
        for s in j.undo.iter_mut().chain(j.redo.iter_mut()) {
            if s.after == step.before.revision {
                s.after = rev;
            }
        }
        let undo = j.undo.len();
        let redo = j.redo.len();
        drop(all);
        let saved = store.load(p, project)?;
        let mut dto = self.sheets_follow(p, project, self.drawn_of(project, &saved)?)?;
        dto.undo = undo;
        dto.redo = redo;
        Ok(dto)
    }

    /// How many steps this person can undo and redo on the project.
    pub(super) fn steps(&self, p: &Principal, project: NodeRef) -> (usize, usize) {
        let all = self.journals.lock().expect("journal lock");
        all.get(&(project, p.person))
            .map_or((0, 0), |j| (j.undo.len(), j.redo.len()))
    }
}
