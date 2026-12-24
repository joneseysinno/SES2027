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
    /// How big it is on plan, in: across it, then along it when it has a
    /// length of its own (a pad). `None` for what a plan draws by its mark.
    pub plan_in: Option<(f64, Option<f64>)>,
}

/// One size a sheet can take, checked under the sheet's own loads.
#[derive(Clone, Debug, PartialEq)]
pub struct SizeChoice {
    /// As the sheet words it; also what [`MemberChecks::resize`] takes.
    pub size: String,
    pub ratio: f64,
    /// What sets the ratio ("Bending").
    pub governs: String,
    pub passes: bool,
}

/// The sizes one sheet offers (ADR 0175).
#[derive(Clone, Debug, PartialEq)]
pub struct Sizes {
    pub title: String,
    /// The one on it now.
    pub now: String,
    /// `Some(true)`: the sheet follows the lightest that works. `None`: a
    /// sheet of this kind holds the size it was given.
    pub follows: Option<bool>,
    pub choices: Vec<SizeChoice>,
}

/// The members one new sheet checks: every one of a mark (or, for posts, of
/// a size). What they carry and how far they span is read from the drawing
/// (ADR 0164), so none of it is passed here.
#[derive(Clone, Debug, PartialEq)]
pub enum Marked {
    /// Beams and headers.
    Beams {
        mark: String,
        things: Vec<NodeRef>,
        /// One of them is over an opening: the span is its clear width.
        clear: bool,
        /// They sit on posts, not on studs.
        on_posts: bool,
        /// The wall or post they must fit, in.
        fits_in: Option<f64>,
    },
    /// Posts; `size` as the drawing words it ("6x6 DF#2").
    Posts { size: String, things: Vec<NodeRef> },
    /// Footings; pads under posts, or strips under walls.
    Footings { mark: String, things: Vec<NodeRef>, pad: bool, width_in: Option<f64>, depth_in: Option<f64>, bars: String },
}

pub trait MemberChecks: Send + Sync {
    /// The sheets that check `thing`, whatever their method.
    fn checks(&self, _thing: NodeRef) -> SesResult<Vec<MemberCheck>> {
        Ok(Vec::new())
    }

    /// Start one sheet that checks all of `members`, with what the drawing
    /// puts on them. Its section is the lightest that works, until an
    /// engineer keeps one.
    fn start(&self, _p: &Principal, _project: NodeRef, _members: &Marked) -> SesResult<NodeRef> {
        Err(SesError::Invalid("This server has no member checks.".into()))
    }

    /// The sizes a sheet offers; `None` for a method that has no one size.
    fn sizes(&self, _p: &Principal, _sheet: NodeRef) -> SesResult<Option<Sizes>> {
        Ok(None)
    }

    /// Put one of its sizes on a sheet and keep it, or (`None`) go back to
    /// the lightest that works. The sheet runs again on the drawing.
    fn resize(&self, _p: &Principal, _sheet: NodeRef, _size: Option<&str>) -> SesResult<()> {
        Err(SesError::Invalid("This server has no member checks.".into()))
    }

    /// Run a sheet again on the drawing as it is now.
    fn refresh(&self, _p: &Principal, _sheet: NodeRef) -> SesResult<()> {
        Err(SesError::Invalid("This server has no member checks.".into()))
    }
}

/// A sheet that checks a member, as it stands.
#[derive(Clone, Debug)]
pub struct MemberSheet {
    pub sheet: NodeRef,
    pub method: String,
    pub input: serde_json::Value,
}

/// Reads the sheets on a member. The calc store's records answer it; drafting
/// asks, to carry down what an engineer put on a beam's own sheet (ADR 0179).
pub trait MemberSheets: Send + Sync {
    fn sheets_on(&self, thing: NodeRef) -> SesResult<Vec<MemberSheet>>;
}

/// No checks anywhere (tests, or a server without the analysis suite).
pub struct NoMemberChecks;

impl MemberChecks for NoMemberChecks {}
