//! The shear wall checks of drawn walls (ADR 0143), without drafting naming
//! the analysis suite's types: what a check says a wall's ends pull up with,
//! and which sheet checks which wall. Analysis answers; drafting asks.
//!
//! Drafting has made sure the person may see the project before it reads.

use crate::error::{SesError, SesResult};
use crate::node::NodeRef;
use crate::roles::Principal;

/// What one shear wall sheet says about a wall it checks.
#[derive(Clone, Debug, PartialEq)]
pub struct WallCheck {
    pub sheet: NodeRef,
    pub title: String,
    /// Holdown tension at the wall's ends, pounds (allowable stress), of
    /// this story alone.
    pub tension_lb: f64,
    /// The larger of the wind and seismic unit shears behind it, plf.
    pub shear_plf: f64,
    /// The wall as the sheet has it.
    pub length_ft: f64,
    pub height_ft: f64,
    /// Lengths of wall that each need holding down at their own ends; more
    /// than one when openings split a segmented wall.
    pub segments: usize,
    /// Its inputs moved since it ran.
    pub stale: bool,
    /// Why its tension means nothing yet: no loads, or the example's.
    pub not_ready: Option<String>,
}

pub trait WallChecks: Send + Sync {
    /// The shear wall sheets that check `wall`.
    fn checks(&self, _wall: NodeRef) -> SesResult<Vec<WallCheck>> {
        Ok(Vec::new())
    }

    /// The project's shear wall sheets, by title.
    fn sheets(&self, _p: &Principal, _project: NodeRef) -> SesResult<Vec<(NodeRef, String)>> {
        Ok(Vec::new())
    }

    /// Start a sheet for `wall`, its length and height read from the
    /// drawing and its loads left at nothing.
    fn start(&self, _p: &Principal, _project: NodeRef, _wall: NodeRef, _name: &str) -> SesResult<NodeRef> {
        Err(no_analysis())
    }

    /// Say that `sheet` checks `wall`.
    fn link(&self, _p: &Principal, _project: NodeRef, _wall: NodeRef, _sheet: NodeRef) -> SesResult<()> {
        Err(no_analysis())
    }

    /// Say that it does not.
    fn unlink(&self, _p: &Principal, _project: NodeRef, _wall: NodeRef, _sheet: NodeRef) -> SesResult<()> {
        Err(no_analysis())
    }
}

fn no_analysis() -> SesError {
    SesError::Invalid("This server has no shear wall checks.".into())
}

/// No checks anywhere (tests, or a server without the analysis suite).
pub struct NoWallChecks;

impl WallChecks for NoWallChecks {}
