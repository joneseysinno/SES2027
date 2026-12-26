//! Who is editing a project's file, and which files stay as they are
//! (ADR 0225).
//!
//! A hold is a link from the filing to a person, so every list hears of it.
//! That it goes on is kept in memory: a computer says so every minute, and a
//! ledger is no place for that. After a restart of the server every hold
//! counts as just heard of.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ses_ports::{NodeRef, Op, Principal, SesError, SesResult, now_ms};

use super::service::LibraryService;
use super::store;
use crate::dto::{MarkedBy, ProjectFile};
use crate::kinds;

/// Without a word for this long, a hold has run out.
pub(super) const RUNS_OUT: Duration = Duration::from_secs(10 * 60);

pub(super) struct Holds {
    started: Instant,
    heard: Mutex<HashMap<NodeRef, Instant>>,
}

impl Default for Holds {
    fn default() -> Self {
        Self { started: Instant::now(), heard: Mutex::default() }
    }
}

impl Holds {
    fn with<T>(&self, f: impl FnOnce(&mut HashMap<NodeRef, Instant>) -> T) -> T {
        f(&mut self.heard.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    fn hear(&self, filing: NodeRef) {
        self.with(|all| {
            all.retain(|_, at| at.elapsed() < RUNS_OUT);
            all.insert(filing, Instant::now());
        });
    }

    fn goes_on(&self, filing: NodeRef) -> bool {
        self.with(|all| all.get(&filing).copied()).unwrap_or(self.started).elapsed() < RUNS_OUT
    }

    /// As if nothing had been heard of it for too long.
    #[cfg(test)]
    pub(super) fn run_out(&mut self, filing: NodeRef) {
        self.started = Instant::now().checked_sub(RUNS_OUT).expect("the computer runs for longer than that");
        self.with(|all| all.remove(&filing));
    }
}

fn by(p: &Principal, kind: &str, filing: NodeRef) -> Op {
    let mut edge = store::edge(kind, &[("filing", filing), ("person", p.person)]);
    edge.attrs.insert("name".into(), p.name.clone());
    edge.attrs.insert("at".into(), now_ms().to_string());
    Op::LinkAs(edge)
}

impl LibraryService {
    fn marked(&self, kind: &str, filing: NodeRef) -> SesResult<Option<MarkedBy>> {
        let edges = self.graph.edges_at(&filing, Some(kind))?;
        Ok(edges.first().and_then(|e| {
            Some(MarkedBy { person: e.role("person")?, name: e.attr("name")?.to_string(), at: e.attr("at")?.parse().ok()? })
        }))
    }

    /// Who is editing a file, unless their hold ran out.
    pub(super) fn held_by(&self, filing: NodeRef) -> SesResult<Option<MarkedBy>> {
        Ok(self.marked(kinds::HELD_BY, filing)?.filter(|_| self.holds.goes_on(filing)))
    }

    pub(super) fn frozen_by(&self, filing: NodeRef) -> SesResult<Option<MarkedBy>> {
        self.marked(kinds::FROZEN_BY, filing)
    }

    fn unmark(&self, kind: &str, filing: NodeRef) -> SesResult<Vec<Op>> {
        Ok(store::unlink_all(&self.graph.edges_at(&filing, Some(kind))?))
    }

    /// Refuse what would change a frozen file.
    pub(super) fn not_frozen(&self, filing: NodeRef) -> SesResult<()> {
        match self.frozen_by(filing)? {
            Some(by) => Err(SesError::Conflict(format!("{} froze this file, so it stays as it is. Save the change as a file of its own.", by.name))),
            None => Ok(()),
        }
    }

    /// Say that `p` is editing a file, or still is. Refused while someone
    /// else is.
    pub fn hold(&self, p: &Principal, filing: NodeRef) -> SesResult<ProjectFile> {
        self.work_project(p, self.filing_project(filing)?)?;
        let lock = self.graph.command();
        self.not_frozen(filing)?;
        match self.held_by(filing)? {
            Some(by) if by.person != p.person => return Err(SesError::Conflict(format!("{} is editing this file", by.name))),
            Some(_) => self.holds.hear(filing),
            None => {
                let mut ops = self.unmark(kinds::HELD_BY, filing)?;
                ops.push(by(p, kinds::HELD_BY, filing));
                // Heard first: a list read right after must not miss it.
                self.holds.hear(filing);
                self.graph.apply(ops)?;
            }
        }
        drop(lock);
        self.file_dto(p, filing)
    }

    /// Stop editing. An admin can end someone else's hold, left on a computer
    /// that is far away.
    pub fn let_go(&self, p: &Principal, filing: NodeRef) -> SesResult<ProjectFile> {
        self.work_project(p, self.filing_project(filing)?)?;
        let lock = self.graph.command();
        if self.held_by(filing)?.is_some_and(|by| by.person != p.person) && !p.is_admin() {
            return Err(SesError::Forbidden("Only the person editing it or an admin can end that".into()));
        }
        let ops = self.unmark(kinds::HELD_BY, filing)?;
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        drop(lock);
        self.file_dto(p, filing)
    }

    /// Keep a project's file as it is, such as a sealed drawing: it stays at
    /// its edition, and on the project.
    pub fn freeze(&self, p: &Principal, filing: NodeRef) -> SesResult<ProjectFile> {
        self.work_project(p, self.filing_project(filing)?)?;
        let lock = self.graph.command();
        if let Some(by) = self.held_by(filing)?.filter(|by| by.person != p.person) {
            return Err(SesError::Conflict(format!("{} is editing this file", by.name)));
        }
        if self.frozen_by(filing)?.is_none() {
            let mut ops = self.unmark(kinds::HELD_BY, filing)?;
            ops.push(by(p, kinds::FROZEN_BY, filing));
            self.graph.apply(ops)?;
        }
        drop(lock);
        self.file_dto(p, filing)
    }

    pub fn unfreeze(&self, p: &Principal, filing: NodeRef) -> SesResult<ProjectFile> {
        self.work_project(p, self.filing_project(filing)?)?;
        let lock = self.graph.command();
        if let Some(by) = self.frozen_by(filing)? {
            if by.person != p.person && !p.is_admin() {
                return Err(SesError::Forbidden(format!("Only {} or an admin can unfreeze this file", by.name)));
            }
            self.graph.apply(self.unmark(kinds::FROZEN_BY, filing)?)?;
        }
        drop(lock);
        self.file_dto(p, filing)
    }
}
