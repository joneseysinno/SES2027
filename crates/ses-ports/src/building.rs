//! How drafting reads the building that the criteria own, without naming
//! the analysis suite's types.
//!
//! The analysis suite keeps the building (ADR 0013: parts placed by
//! relationships) under the project's criteria. Drafting hangs its
//! elements under those parts (ADR 0018) and needs to read them; this port
//! is the seam. The building comes back as the JSON of
//! `ses_criteria::parts::Structure`, so this crate stays free of the
//! criteria crate.

use crate::error::SesResult;
use crate::node::NodeRef;

pub trait BuildingSource: Send + Sync {
    /// The project's building as `Structure` JSON, or `None` when its
    /// criteria were never saved.
    fn building(&self, project: NodeRef) -> SesResult<Option<serde_json::Value>>;
}

/// No building anywhere (tests, or a server without the analysis suite).
pub struct NoBuilding;

impl BuildingSource for NoBuilding {
    fn building(&self, _: NodeRef) -> SesResult<Option<serde_json::Value>> {
        Ok(None)
    }
}
