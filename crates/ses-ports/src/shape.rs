//! How the building's sizes are read from the 3D model (ADR 0218).
//!
//! The drafting suite owns the model; the analysis suite owns the sizes that
//! wind, snow and seismic use. This port is the other way round from
//! [`crate::BuildingSource`]. The shape comes as the JSON of
//! `ses_criteria::parts::drawn::DrawnShape`, so this crate stays free of the
//! criteria crate.

use crate::error::SesResult;
use crate::node::NodeRef;

/// Reads the roofs, walls and floors drawn in a project's 3D model. The
/// caller checks who may see the project.
pub trait ShapeSource: Send + Sync {
    /// `None` when nothing is drawn.
    fn shape(&self, project: NodeRef) -> SesResult<Option<serde_json::Value>>;
}

/// No drawn model anywhere (tests, or a server without drafting).
pub struct NoShape;

impl ShapeSource for NoShape {
    fn shape(&self, _: NodeRef) -> SesResult<Option<serde_json::Value>> {
        Ok(None)
    }
}
