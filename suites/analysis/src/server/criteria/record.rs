//! How criteria and surfaces are stored (ADR 0036).
//!
//! A criteria node is a numbered-field CBOR body: its revision and save
//! time, then the sheet itself as keyed CBOR ([`ses_ports::cbor::Keyed`]),
//! because the sheet's shapes live in `ses-criteria` and keep growing
//! (serde defaults read older copies). Who saved it is the
//! `criteria.author` edge (criteria, person). A surface is a small
//! numbered-field body; its criteria is the `analysis.surface` edge.

use serde::{Deserialize, Serialize};
use ses_criteria::{
    BuildingCode, LiveLoadOccupancy, MaterialCriteria, SeismicSnapshot, SnowCriteria, SurfaceKind,
    SurfaceLoad, WindBuildingCriteria, WindSiteCriteria,
};
use ses_ports::cbor::Keyed;
use ses_ports::{Endpoint, NewEdge, NodeRef, Record, SesError, SesResult};

use super::{CriteriaRec, StoredSite, SurfaceRec};

/// criteria (role `criteria`) - person who saved it (role `person`).
pub(super) const AUTHOR: &str = "criteria.author";

pub(super) fn author_edge(node: NodeRef, person: NodeRef) -> NewEdge {
    NewEdge::new(
        AUTHOR,
        vec![Endpoint::new("criteria", node), Endpoint::new("person", person)],
    )
}

/// The sheet: everything of [`CriteriaRec`] but its revision, time and
/// author. Same serde shape (and defaults) as those fields had.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Sheet {
    #[serde(default)]
    code: BuildingCode,
    site: StoredSite,
    #[serde(default)]
    seismic: Option<SeismicSnapshot>,
    #[serde(default)]
    wind_site: Option<WindSiteCriteria>,
    #[serde(default)]
    wind_building: WindBuildingCriteria,
    #[serde(default)]
    snow: Option<SnowCriteria>,
    #[serde(default)]
    materials: MaterialCriteria,
    #[serde(default)]
    adoption: ses_criteria::Adoption,
    #[serde(default)]
    soil: ses_criteria::SoilCriteria,
    #[serde(default)]
    rain_ice: ses_criteria::RainIceCriteria,
    #[serde(default)]
    seismic_building: ses_criteria::SeismicBuildingCriteria,
    #[serde(default)]
    building_numbers: std::collections::BTreeMap<String, f64>,
}

#[derive(Debug, Clone, minicbor::Encode, minicbor::Decode)]
pub(super) struct CriteriaBody {
    #[n(0)]
    revision: u32,
    #[n(1)]
    updated_at: i64,
    #[n(2)]
    sheet: Keyed<Sheet>,
}

impl Record for CriteriaBody {}

impl CriteriaBody {
    pub(super) fn of(r: &CriteriaRec) -> Self {
        CriteriaBody {
            revision: r.revision,
            updated_at: r.updated_at,
            sheet: Keyed(Sheet {
                code: r.code,
                site: r.site.clone(),
                seismic: r.seismic.clone(),
                wind_site: r.wind_site.clone(),
                wind_building: r.wind_building.clone(),
                snow: r.snow.clone(),
                materials: r.materials.clone(),
                adoption: r.adoption,
                soil: r.soil.clone(),
                rain_ice: r.rain_ice.clone(),
                // The story table is graph nodes (`stories`), not record fields.
                seismic_building: {
                    let mut sb = r.seismic_building.clone();
                    sb.levels.clear();
                    sb.items.clear();
                    sb
                },
                building_numbers: r.building_numbers.clone(),
            }),
        }
    }

    pub(super) fn view(self, author: NodeRef) -> CriteriaRec {
        let s = self.sheet.0;
        CriteriaRec {
            revision: self.revision,
            code: s.code,
            site: s.site,
            seismic: s.seismic,
            wind_site: s.wind_site,
            wind_building: s.wind_building,
            snow: s.snow,
            materials: s.materials,
            adoption: s.adoption,
            soil: s.soil,
            rain_ice: s.rain_ice,
            seismic_building: s.seismic_building,
            building_numbers: s.building_numbers,
            author,
            updated_at: self.updated_at,
        }
    }
}

pub(super) fn decode_criteria(id: NodeRef, bytes: &[u8]) -> SesResult<CriteriaBody> {
    ses_ports::cbor::decode(bytes)
        .map_err(|e| SesError::Internal(format!("criteria {id} could not be read: {e}")))
}

#[derive(Debug, Clone, minicbor::Encode, minicbor::Decode)]
pub(super) struct SurfaceBody {
    #[n(0)]
    id: String,
    #[n(1)]
    name: String,
    #[n(2)]
    kind: Keyed<SurfaceKind>,
    #[n(3)]
    dead_psf: f64,
    #[n(4)]
    occupancy: Keyed<LiveLoadOccupancy>,
    #[n(5)]
    live_override_psf: Option<f64>,
    #[n(6)]
    serves: Option<String>,
    #[n(7)]
    loads: Keyed<Option<Vec<SurfaceLoad>>>,
}

impl Record for SurfaceBody {}

impl SurfaceBody {
    pub(super) fn of(s: &SurfaceRec) -> Self {
        SurfaceBody {
            id: s.id.clone(),
            name: s.name.clone(),
            kind: Keyed(s.kind),
            dead_psf: s.dead_psf,
            occupancy: Keyed(s.occupancy),
            live_override_psf: s.live_override_psf,
            serves: s.serves.clone(),
            loads: Keyed(s.loads.clone()),
        }
    }

    pub(super) fn view(self) -> SurfaceRec {
        SurfaceRec {
            id: self.id,
            name: self.name,
            kind: self.kind.0,
            dead_psf: self.dead_psf,
            occupancy: self.occupancy.0,
            live_override_psf: self.live_override_psf,
            serves: self.serves,
            loads: self.loads.0,
        }
    }
}
