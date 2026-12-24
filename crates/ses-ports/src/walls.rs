//! The shear wall checks of drawn walls (ADR 0143), without drafting naming
//! the analysis suite's types: what a check says a wall's ends pull up with,
//! and which sheet checks which wall. Analysis answers; drafting asks.
//!
//! Drafting has made sure the person may see the project before it reads.

use crate::error::{SesError, SesResult};
use crate::node::NodeRef;
use crate::roles::Principal;

/// Where a sheet's method holds a wall down, and with how much.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    /// The edge of the length of wall it holds, feet from the wall's start
    /// on the sheet.
    pub x_ft: f64,
    /// That length ends here, so its end post is on the start's side of
    /// `x_ft`; otherwise it begins here.
    pub ends: bool,
    /// Pounds (allowable stress), of this story alone.
    pub tension_lb: f64,
}

/// What one shear wall sheet says about a wall it checks.
#[derive(Clone, Debug, PartialEq)]
pub struct WallCheck {
    pub sheet: NodeRef,
    pub title: String,
    /// The design method, as the sheet calls it: it decides `holds`.
    pub method: String,
    /// Along the wall from its start.
    pub holds: Vec<Hold>,
    /// The larger of the wind and seismic unit shears behind it, plf.
    pub shear_plf: f64,
    /// The wall as the sheet has it.
    pub length_ft: f64,
    pub height_ft: f64,
    /// The sheet's openings, start and end, feet from the wall's start.
    pub openings: Vec<[f64; 2]>,
    /// Its inputs moved since it ran.
    pub stale: bool,
    /// Why its tension means nothing yet: no loads, or the example's.
    pub not_ready: Option<String>,
}

impl WallCheck {
    /// The most any one place pulls up with, pounds.
    pub fn tension_lb(&self) -> f64 {
        self.holds.iter().map(|h| h.tension_lb).fold(0.0, f64::max)
    }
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
