//! Project suite rules. Plain synchronous methods over the `Graph` port so
//! they can be tested without HTTP.
//!
//! Who may do what:
//! * Admin: everything, on every project.
//! * Accountant and billing: read every project, no edits.
//! * Everyone else: projects they are a member of. Members add tasks and log
//!   their own time. Project managers (a flag on membership) also manage
//!   members, close the project, and approve time.
//! * Only an admin or engineer starts a project, and becomes its manager.

use std::sync::Arc;

use ses_ports::{
    Endpoint, Graph, NewEdge, NodeRef, Op, SesError, SesResult, SpaceDecl,
};


pub(super) use super::store::{ActivityRec, ClientRec, ProjectRec, Stored, TaskRec, TimeRec};

pub struct ProjectService {
    pub(super) graph: Arc<dyn Graph>,
    pub(super) changes: Arc<dyn ses_ports::ChangeLog>,
}

pub(super) fn link(kind: &str, r1: &str, n1: NodeRef, r2: &str, n2: NodeRef) -> Op {
    Op::Link(NewEdge::new(
        kind,
        vec![Endpoint::new(r1, n1), Endpoint::new(r2, n2)],
    ))
}

pub(super) fn clean(label: &str, value: &str, max: usize) -> SesResult<String> {
    let v = value.trim();
    if v.is_empty() {
        return Err(SesError::Invalid(format!("{label} is required")));
    }
    if v.chars().count() > max {
        return Err(SesError::Invalid(format!("{label} is too long")));
    }
    Ok(v.to_string())
}

pub(super) fn validate_date(s: &str) -> SesResult<()> {
    let format = time::macros::format_description!("[year]-[month]-[day]");
    let date = time::Date::parse(s, &format)
        .map_err(|_| SesError::Invalid("The date must look like 2027-03-14".into()))?;
    let today = time::OffsetDateTime::now_utc().date();
    if date > today.saturating_add(time::Duration::days(1)) {
        return Err(SesError::Invalid("The date is in the future".into()));
    }
    if date.year() < 2000 {
        return Err(SesError::Invalid("The date is too far in the past".into()));
    }
    Ok(())
}

pub(super) fn validate_minutes(minutes: u32) -> SesResult<()> {
    if minutes == 0 || minutes > 24 * 60 {
        return Err(SesError::Invalid(
            "Time must be between 1 minute and 24 hours".into(),
        ));
    }
    Ok(())
}

impl ProjectService {
    pub fn new(graph: Arc<dyn Graph>) -> Self {
        Self {
            graph,
            changes: Arc::new(ses_ports::NoChanges),
        }
    }

    /// Announce saves on the server's change feed (see `ses_ports::changes`).
    pub fn with_changes(mut self, changes: Arc<dyn ses_ports::ChangeLog>) -> Self {
        self.changes = changes;
        self
    }

    pub(super) fn load<T: Stored>(&self, node: NodeRef, space: SpaceDecl, what: &str) -> SesResult<T> {
        if node.space != space.id || T::SPACE.id != space.id {
            return Err(SesError::Invalid(format!("That is not a {what}")));
        }
        T::read(self.graph.as_ref(), node)?
            .ok_or_else(|| SesError::NotFound(format!("{what} not found")))
    }
}
