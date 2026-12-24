//! What the analysis sheets say of a drawn member (ADR 0158), without
//! drafting naming the analysis suite's types: the size a sheet settled on
//! and whether it works. Analysis answers; drafting asks, each time it
//! draws, so nothing a sheet says is copied into the drawing.
//!
//! Drafting has made sure the person may see the project before it reads.

use crate::error::{SesError, SesResult};
use crate::node::NodeRef;
use crate::roles::Principal;

/// What one sheet says about a member it checks (`check.of`).
#[derive(Clone, Debug, PartialEq)]
pub struct MemberCheck {
    pub sheet: NodeRef,
    pub title: String,
    /// The section on the sheet, as the sheet words it ("(2) 2x10 DF-L
    /// No.2"); `None` for a method that has no one section.
    pub size: Option<String>,
    /// The highest demand over capacity.
    pub ratio: Option<f64>,
    pub passes: Option<bool>,
    /// Its inputs moved since it ran.
    pub stale: bool,
    /// Why what it says means nothing yet: nobody has put a load on it.
    pub not_ready: Option<String>,
}

/// The beams and headers of one mark, for a sheet that sizes them all.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkedBeams {
    pub mark: String,
    pub beams: Vec<MarkedBeam>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarkedBeam {
    pub thing: NodeRef,
    /// What its span is read from (a header's opening, a beam itself), and
    /// the reading along the span (`size.x`).
    pub span_of: NodeRef,
    pub span: String,
    /// The span is an opening's clear width, not post to post.
    pub clear: bool,
}

pub trait MemberChecks: Send + Sync {
    /// The sheets that check `thing`, whatever their method.
    fn checks(&self, _thing: NodeRef) -> SesResult<Vec<MemberCheck>> {
        Ok(Vec::new())
    }

    /// Start one sheet for a mark: it checks every beam of it, over the
    /// longest span the drawing gives, with no loads yet.
    fn start(&self, _p: &Principal, _project: NodeRef, _beams: &MarkedBeams) -> SesResult<NodeRef> {
        Err(SesError::Invalid("This server has no beam checks.".into()))
    }
}

/// No checks anywhere (tests, or a server without the analysis suite).
pub struct NoMemberChecks;

impl MemberChecks for NoMemberChecks {}
