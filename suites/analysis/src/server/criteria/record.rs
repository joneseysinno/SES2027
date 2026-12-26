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
    sheet_starts: ses_wood::SheetStarts,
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
                sheet_starts: r.sheet_starts.clone(),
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
            sheet_starts: s.sheet_starts,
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

/// A roof of the roof snow sheet (ADR 0073): numbered fields, no names of
/// relationships. Its criteria is the `criteria.roof` edge; the building
/// part it follows is the `roof.follows` edge.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct RoofBody {
    #[n(0)]
    pub id: String,
    #[n(1)]
    pub name: String,
    /// 0 flat, 1 gable, 2 hip, 3 mono; none: from the part.
    #[n(2)]
    pub shape: Option<u8>,
    #[n(3)]
    pub pitch: Option<f64>,
    #[n(4)]
    pub eave_to_ridge_ft: Option<f64>,
    #[n(5)]
    pub overhang_ft: Option<f64>,
    #[n(6)]
    pub thermal: Keyed<ses_criteria::Thermal>,
    #[n(7)]
    pub r_value: Option<f64>,
    #[n(8)]
    pub ventilated: bool,
    #[n(9)]
    pub exposure: Keyed<ses_criteria::RoofExposure>,
    #[n(10)]
    pub surface: Keyed<ses_criteria::RoofSurface>,
    #[n(11)]
    pub ct: Option<f64>,
    #[n(12)]
    pub ce: Option<f64>,
    /// Absent in roofs saved before it was asked: not said.
    #[n(13)]
    pub members: Option<Keyed<ses_criteria::RoofMembers>>,
}

impl Record for RoofBody {}

fn shape_ix(s: ses_criteria::RoofForm) -> u8 {
    match s {
        ses_criteria::RoofForm::Flat => 0,
        ses_criteria::RoofForm::Gable => 1,
        ses_criteria::RoofForm::Hip => 2,
        ses_criteria::RoofForm::Mono => 3,
    }
}

fn shape_of(i: u8) -> ses_criteria::RoofForm {
    match i {
        1 => ses_criteria::RoofForm::Gable,
        2 => ses_criteria::RoofForm::Hip,
        3 => ses_criteria::RoofForm::Mono,
        _ => ses_criteria::RoofForm::Flat,
    }
}

impl RoofBody {
    pub(super) fn of(r: &ses_criteria::SnowRoof) -> Self {
        RoofBody {
            id: r.id.clone(),
            name: r.name.clone(),
            shape: r.shape.map(shape_ix),
            pitch: r.pitch,
            eave_to_ridge_ft: r.eave_to_ridge_ft,
            overhang_ft: r.overhang_ft,
            thermal: Keyed(r.thermal),
            r_value: r.r_value,
            ventilated: r.ventilated,
            exposure: Keyed(r.exposure),
            surface: Keyed(r.surface),
            ct: r.ct,
            ce: r.ce,
            members: Some(Keyed(r.members)),
        }
    }

    /// The roof, following `part` (a block id) when it has one.
    pub(super) fn view(self, part: Option<String>) -> ses_criteria::SnowRoof {
        ses_criteria::SnowRoof {
            id: self.id,
            name: self.name,
            part,
            shape: self.shape.map(shape_of),
            pitch: self.pitch,
            eave_to_ridge_ft: self.eave_to_ridge_ft,
            overhang_ft: self.overhang_ft,
            thermal: self.thermal.0,
            r_value: self.r_value,
            ventilated: self.ventilated,
            exposure: self.exposure.0,
            surface: self.surface.0,
            ct: self.ct,
            ce: self.ce,
            members: self.members.map(|m| m.0).unwrap_or_default(),
        }
    }
}
