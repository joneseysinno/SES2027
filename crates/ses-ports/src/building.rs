//! How drafting reads the building that the criteria own, without naming
//! the analysis suite's types.
//!
//! The analysis suite keeps the building (ADR 0013: parts placed by
//! relationships) under the project's criteria. Drafting hangs its
//! elements under those parts (ADR 0018) and needs to read them; this port
//! is the seam. The building comes back as the JSON of
//! `ses_criteria::parts::Structure`, so this crate stays free of the
//! criteria crate.
//!
//! The drawing view (ADR 0020) changes the building too: a wall's length,
//! a roof's pitch. It sends the whole changed `Structure` back through
//! `set_building`; the owner keeps its own rules (who may change it,
//! history, conflicts).

use crate::error::{SesError, SesResult};
use crate::node::NodeRef;
use crate::roles::Principal;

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
    /// (ADR 0215), or `None` for what SES starts with.
    fn wood(&self, _project: NodeRef) -> SesResult<Option<serde_json::Value>> {
        Ok(None)
    }

    /// Replace the building with `parts` (`Structure` JSON) for `p`. The
    /// owner checks who may. Read only unless the owner says otherwise.
    fn set_building(
        &self,
        _p: &Principal,
        _project: NodeRef,
        _parts: serde_json::Value,
    ) -> SesResult<()> {
        Err(SesError::Forbidden(
            "The building cannot be changed from here.".into(),
        ))
    }
}

/// No building anywhere (tests, or a server without the analysis suite).
pub struct NoBuilding;

impl BuildingSource for NoBuilding {
    fn building(&self, _: NodeRef) -> SesResult<Option<serde_json::Value>> {
        Ok(None)
    }
}
