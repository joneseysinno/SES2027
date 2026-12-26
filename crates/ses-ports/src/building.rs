//! How drafting reads the building that the criteria own, without naming
//! the analysis suite's types.
//!
//! The analysis suite keeps the building (ADR 0013: parts placed by
//! relationships) under the project's criteria. Drafting draws it in the 3D
//! model when asked (ADR 0210) and reads its loads; this port is the seam.
//! The building comes back as the JSON of `ses_criteria::parts::Structure`,
//! so this crate stays free of the criteria crate.

use crate::error::SesResult;
use crate::node::NodeRef;

/// One surface of the project's Building criteria and its loads in psf
/// (ADR 0110): what a drawn floor, roof or deck puts on what holds it up.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SurfaceLoads {
    /// Its id in the criteria (`roof`), for a load row that follows it.
    #[serde(default)]
    pub id: String,
    /// `roof`, `floor`, `deck`, `garage`, `stairs`, `attic`, `wall`, `other`.
    pub kind: String,
    pub name: String,
    /// Load type id (`dead`, `live`, `snow`, `roof_live`, ...) and psf.
    pub psf: Vec<(String, f64)>,
}

pub trait BuildingSource: Send + Sync {
    /// The project's building as `Structure` JSON, or `None` when its
    /// criteria were never saved.
    fn building(&self, project: NodeRef) -> SesResult<Option<serde_json::Value>>;

    /// The Building criteria's surfaces and their loads (ADR 0110); empty
    /// when the project has none.
    fn surface_loads(&self, _project: NodeRef) -> SesResult<Vec<SurfaceLoads>> {
        Ok(Vec::new())
    }

    /// The wood the project is framed with, as `ses_wood::WoodStock` JSON
    /// (ADR 0222), or `None` for what SES starts with.
    fn wood(&self, _project: NodeRef) -> SesResult<Option<serde_json::Value>> {
        Ok(None)
    }

    /// The deflection limits, spacings and dead loads its sheets start
    /// with, as `ses_wood::SheetStarts` JSON (ADR 0221), or `None` for what
    /// SES starts with.
    fn sheet_starts(&self, _project: NodeRef) -> SesResult<Option<serde_json::Value>> {
        Ok(None)
    }
}

/// No building anywhere (tests, or a server without the analysis suite).
pub struct NoBuilding;

impl BuildingSource for NoBuilding {
    fn building(&self, _: NodeRef) -> SesResult<Option<serde_json::Value>> {
        Ok(None)
    }
}
