//! What a workflow step can wait for, and what it can ask for, without the
//! planning suite naming another suite's types (ADR 0133).
//!
//! * A **signal** is a fact a suite can answer again at any time ("every
//!   calculation is issued"). It is a state, not a message: nothing is lost
//!   when the server was down while it became true.
//! * A **request** is something a suite may be asked to do. The suite keeps
//!   its own rules and may refuse; a workflow never writes its records.
//!
//! Whatever a signal says is shown to everyone on the project, also people
//! who cannot open the suite it comes from: counts and names of project
//! items only, never amounts, rates or people's details.

use serde::{Deserialize, Serialize};

use crate::error::{SesError, SesResult};
use crate::node::NodeRef;
use crate::roles::Principal;

/// A signal a suite can answer for a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalDecl {
    /// `analysis.issued`; stored in workflows, so it never changes meaning.
    pub id: String,
    /// The suite's name as people read it.
    pub suite: String,
    /// Reads after "done when": "every calculation is issued".
    pub label: String,
    /// What the optional detail narrows, as a hint: "sheet name contains".
    /// Empty when the signal takes none.
    #[serde(default)]
    pub detail: String,
    /// Its proofs are separate items a step can be repeated for (one review
    /// per filed shop drawing).
    #[serde(default)]
    pub items: bool,
    /// An engineer's stamp rests on this signal's records even when the
    /// workflow does not say so: a change to one after the stamp is shown.
    #[serde(default)]
    pub stamped: bool,
}

impl SignalDecl {
    pub fn new(id: &str, suite: &str, label: &str) -> Self {
        Self {
            id: id.into(),
            suite: suite.into(),
            label: label.into(),
            detail: String::new(),
            items: false,
            stamped: false,
        }
    }
    pub fn detail(mut self, hint: &str) -> Self {
        self.detail = hint.into();
        self
    }
    pub fn items(mut self) -> Self {
        self.items = true;
        self
    }
    pub fn stamped(mut self) -> Self {
        self.stamped = true;
        self
    }
}

/// One record a signal rests on, at the version it was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    pub node: NodeRef,
    pub version: u64,
    pub title: String,
}

/// How a signal stands on one project right now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalState {
    pub met: bool,
    /// "3 of 5 calculations issued".
    pub says: String,
    pub proof: Vec<Proof>,
}

/// One thing a reviewer looks at before deciding: a calculation, a filed
/// document. Read afresh every time, for people on the project only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub node: NodeRef,
    /// Moves whenever the record does.
    pub version: u64,
    /// The heading it is listed under: "Calculations".
    pub group: String,
    pub title: String,
    /// How it stands: "issued, soil bearing at 94%". A change of these words
    /// counts as a change, also when the record itself did not move.
    pub says: String,
    /// Needs a closer look: it fails, or its inputs moved on.
    #[serde(default)]
    pub worry: bool,
    /// How close it is to its limit (1.0 is at it), where that means
    /// something. The closest are listed first.
    #[serde(default)]
    pub ratio: Option<f64>,
    /// Where it opens, inside the project: `engineering/runs/9.12`.
    pub open: String,
}

/// Implemented by each suite that has facts a workflow can wait for.
pub trait SignalSource: Send + Sync {
    fn signals(&self) -> Vec<SignalDecl> {
        Vec::new()
    }
    /// The state of one of [`Self::signals`] on `project`.
    fn read(&self, project: NodeRef, signal: &str, detail: &str) -> SesResult<SignalState> {
        let _ = (project, detail);
        Err(SesError::Invalid(format!("Nothing answers \"{signal}\"")))
    }
    /// What people call one of this suite's records; `None` when the node is
    /// not this suite's, or is gone.
    fn title(&self, node: NodeRef) -> SesResult<Option<String>> {
        let _ = node;
        Ok(None)
    }
    /// What a reviewer of `project` should look at from this suite.
    fn pieces(&self, project: NodeRef) -> SesResult<Vec<Piece>> {
        let _ = project;
        Ok(Vec::new())
    }
    /// What changed on one of this suite's records since `version`, a line
    /// each ("Footing width: 24 in, now 30 in"). `None` when the node is not
    /// this suite's; empty when it cannot tell.
    fn changes(&self, node: NodeRef, version: u64) -> SesResult<Option<Vec<String>>> {
        let _ = (node, version);
        Ok(None)
    }
}

/// Something a suite can be asked to do for a workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestDecl {
    /// `invoice.draft`; stored in workflows.
    pub id: String,
    pub suite: String,
    /// Reads after "then": "prepare a draft invoice".
    pub label: String,
}

impl RequestDecl {
    pub fn new(id: &str, suite: &str, label: &str) -> Self {
        Self {
            id: id.into(),
            suite: suite.into(),
            label: label.into(),
        }
    }
}

/// Implemented by each suite a workflow may ask. Only things that are easy
/// to undo belong here: issuing, stamping and sending are always a person's
/// own step.
pub trait RequestTarget: Send + Sync {
    fn requests(&self) -> Vec<RequestDecl>;
    /// Do it as `p`, under this suite's own rules. Answers one line on what
    /// was done, with no amounts in it.
    fn ask(&self, p: &Principal, project: NodeRef, request: &str) -> SesResult<String>;
}
