use serde::{Deserialize, Serialize};
use ses_criteria::{
    BuildingCode, BuildingSurface, DesignCriteria, LiveLoadOccupancy, MaterialCriteria,
    SeismicSnapshot, SiteCriteria, SnowCriteria, SurfaceKind, SurfaceLoad, WindBuildingCriteria,
    WindExposure, WindSiteCriteria, evaluate_design_criteria, validate_seismic, validate_site,
    validate_snow, validate_wind_site,
};
use std::sync::Arc;

use ses_calc_store::{PortKind, PortSource, Resolved};
use ses_ports::{
    Endpoint, Graph, GraphExt, NewEdge,
    NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces,
};

use crate::dto::{CriteriaDto, SaveCriteria};
use crate::kinds;

use super::AnalysisService;

mod legacy;
mod record;
mod stories;

#[cfg(test)]
pub(crate) use stories::{item_node as stories_item_node, level_node as stories_level_node};

pub use legacy::converters;

/// The criteria at `node`, with its author from the `criteria.author` edge.
fn read_criteria(graph: &dyn Graph, node: NodeRef) -> SesResult<Option<CriteriaRec>> {
    let Some(bytes) = graph.get(&node)? else {
        return Ok(None);
    };
    let body = record::decode_criteria(node, &bytes)?;
    let author = graph
        .follow(&node, record::AUTHOR, "person")?
        .ok_or_else(|| SesError::Internal(format!("criteria {node} has no author")))?;
    Ok(Some(body.view(author)))
}

/// On-disk criteria node. `site` may still be the legacy flat blob; hazard
/// slices prefer top-level fields when present.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CriteriaRec {
    revision: u32,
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
    /// Counts and numbers of Building criteria (ADR 0047). Its picks are
    /// `pick.is` edges, not fields.
    #[serde(default)]
    building_numbers: std::collections::BTreeMap<String, f64>,
    author: NodeRef,
    updated_at: i64,
}

/// Accepts both slim site JSON and the pre-split kitchen-sink site object.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredSite {
    #[serde(default)]
    address: String,
    #[serde(default)]
    matched_address: String,
    #[serde(default)]
    latitude: Option<f64>,
    #[serde(default)]
    longitude: Option<f64>,
    #[serde(default)]
    risk_category: ses_criteria::RiskCategory,
    #[serde(default)]
    site_class: ses_criteria::SiteClass,
    #[serde(default)]
    elevation_ft: Option<f64>,
    /// Legacy: seismic lived on the site blob.
    #[serde(default)]
    seismic: Option<SeismicSnapshot>,
    #[serde(default)]
    wind_speed_mph: Option<f64>,
    #[serde(default)]
    wind_exposure: Option<WindExposure>,
    #[serde(default)]
    ground_snow_psf: Option<f64>,
    #[serde(default)]
    snow_ce: Option<f64>,
    #[serde(default)]
    snow_ct: Option<f64>,
    #[serde(default)]
    snow_is: Option<f64>,
    #[serde(default)]
    flat_roof_snow_psf: Option<f64>,
}

impl StoredSite {
    fn site(&self) -> SiteCriteria {
        SiteCriteria {
            address: self.address.clone(),
            matched_address: self.matched_address.clone(),
            latitude: self.latitude,
            longitude: self.longitude,
            risk_category: self.risk_category,
            site_class: self.site_class,
            elevation_ft: self.elevation_ft,
        }
    }

    fn legacy_wind(&self) -> WindSiteCriteria {
        WindSiteCriteria {
            wind_speed_mph: self.wind_speed_mph.unwrap_or(115.0),
            wind_exposure: self.wind_exposure.unwrap_or_default(),
            kzt: 1.0,
        }
    }

    fn legacy_snow(&self) -> SnowCriteria {
        SnowCriteria {
            ground_snow_psf: self.ground_snow_psf.unwrap_or(0.0),
            snow_ce: self.snow_ce.unwrap_or(1.0),
            snow_ct: self.snow_ct.unwrap_or(1.0),
            snow_is: self
                .snow_is
                .unwrap_or_else(|| self.risk_category.snow_importance()),
            flat_roof_snow_psf: self.flat_roof_snow_psf,
            winter_wind_w2: None,
        }
    }
}

impl From<&DesignCriteria> for StoredSite {
    fn from(c: &DesignCriteria) -> Self {
        Self {
            address: c.site.address.clone(),
            matched_address: c.site.matched_address.clone(),
            latitude: c.site.latitude,
            longitude: c.site.longitude,
            risk_category: c.site.risk_category,
            site_class: c.site.site_class,
            elevation_ft: c.site.elevation_ft,
            seismic: None,
            wind_speed_mph: None,
            wind_exposure: None,
            ground_snow_psf: None,
            snow_ce: None,
            snow_ct: None,
            snow_is: None,
            flat_roof_snow_psf: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SurfaceRec {
    id: String,
    name: String,
    kind: SurfaceKind,
    dead_psf: f64,
    occupancy: LiveLoadOccupancy,
    live_override_psf: Option<f64>,
    serves: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    loads: Option<Vec<SurfaceLoad>>,
}

fn criteria_from_rec(rec: CriteriaRec, surfaces: Vec<BuildingSurface>) -> DesignCriteria {
    let site = rec.site.site();
    let seismic = rec.seismic.or(rec.site.seismic.clone());
    let wind_site = rec.wind_site.unwrap_or_else(|| rec.site.legacy_wind());
    let snow = rec.snow.unwrap_or_else(|| rec.site.legacy_snow());
    DesignCriteria {
        // `load_criteria` puts in what the office started the project with.
        office: Default::default(),
        revision: rec.revision,
        code: rec.code,
        site,
        seismic,
        wind_site,
        wind_building: rec.wind_building,
        snow,
        surfaces,
        roofs: Vec::new(),
        materials: rec.materials,
        adoption: rec.adoption.base(),
        soil: rec.soil,
        rain_ice: rec.rain_ice,
        building: Default::default(),
        seismic_building: rec.seismic_building,
        building_criteria: ses_criteria::BuildingCriteria {
            picks: Default::default(),
            numbers: rec.building_numbers,
        },
    }
}

fn soft_sheet(criteria: &DesignCriteria) -> ses_criteria::DesignCriteriaResult {
    let mut soft = criteria.clone();
    if soft.wind_site.wind_speed_mph <= 0.0 {
        soft.wind_site.wind_speed_mph = 115.0;
    }
    if soft.snow.snow_ce <= 0.0 {
        soft.snow.snow_ce = 1.0;
    }
    if soft.snow.snow_ct <= 0.0 {
        soft.snow.snow_ct = 1.0;
    }
    if soft.snow.snow_is <= 0.0 {
        soft.snow.snow_is = soft.site.risk_category.snow_importance();
    }
    evaluate_design_criteria(&soft).unwrap_or_else(|_| ses_criteria::DesignCriteriaResult {
        risk_category: soft.site.risk_category.id().to_string(),
        site_class: soft.site.site_class.id().to_string(),
        address: soft.site.address.clone(),
        matched_address: soft.site.matched_address.clone(),
        latitude: soft.site.latitude,
        longitude: soft.site.longitude,
        seismic: soft.seismic.clone(),
        wind_speed_mph: soft.wind_site.wind_speed_mph,
        wind_exposure: soft.wind_site.wind_exposure.id().to_string(),
        ground_snow_psf: soft.snow.ground_snow_psf,
        snow_ce: soft.snow.snow_ce,
        snow_ct: soft.snow.snow_ct,
        snow_is: soft.snow.snow_is,
        flat_roof_psf: soft.flat_roof_psf(),
        flat_roof_source: ses_criteria::flat_roof(&soft, &soft.frame())
            .pf
            .cite
            .label(),
        surfaces: Vec::new(),
        assumptions: Vec::new(),
    })
}

fn load_surfaces(graph: &dyn Graph, node: &NodeRef) -> SesResult<Vec<BuildingSurface>> {
    let mut surfaces = Vec::new();
    for edge in graph.edges_at(node, Some(kinds::SURFACE))? {
        let Some(sid) = edge.role("surface") else {
            continue;
        };
        if let Some(bytes) = graph.get(&sid)? {
            let s = ses_ports::cbor::decode::<record::SurfaceBody>(&bytes)
                .map_err(|e| SesError::Internal(format!("surface {sid} could not be read: {e}")))?
                .view();
            surfaces.push(BuildingSurface {
                id: s.id,
                name: s.name,
                kind: s.kind,
                dead_psf: s.dead_psf,
                occupancy: s.occupancy,
                live_override_psf: s.live_override_psf,
                serves: s.serves,
                loads: s.loads,
            });
        }
    }
    surfaces.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(surfaces)
}

/// The roofs typed on the roof snow sheet of criteria node `node`, in the
/// order entered, each with the mark of the part it follows.
fn load_roofs(graph: &dyn Graph, node: &NodeRef) -> SesResult<Vec<ses_criteria::SnowRoof>> {
    let edges = graph.edges_at(node, Some(kinds::ROOF))?;
    if edges.is_empty() {
        return Ok(Vec::new());
    }
    let marks = part_marks(graph, node)?;
    let mut roofs = Vec::new();
    for edge in edges {
        let Some(rn) = edge.role("roof") else { continue };
        let Some(bytes) = graph.get(&rn)? else { continue };
        let body = ses_ports::cbor::decode::<record::RoofBody>(&bytes)
            .map_err(|e| SesError::Internal(format!("roof {rn} could not be read: {e}")))?;
        let part = graph
            .follow(&rn, kinds::ROOF_FOLLOWS, "part")?
            .and_then(|p| marks.get(&p).cloned());
        roofs.push((edge.attr("order").unwrap_or("").to_string(), body.view(part)));
    }
    roofs.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(roofs.into_iter().map(|(_, r)| r).collect())
}

/// Node -> mark (block id) of every building part criteria node `node`
/// reads: the building thing's parts, or its own part nodes.
fn part_marks(graph: &dyn Graph, node: &NodeRef) -> SesResult<std::collections::HashMap<NodeRef, String>> {
    let mut out = std::collections::HashMap::new();
    if let Some(building) = graph.follow(node, kinds::BUILDING, "building")? {
        let project = project_of_thing(graph, building)?;
        let saved = Store::trusted(graph).load(&service(), project)?;
        let root = ThingId::new(building.to_string());
        for (mark, id) in building_things::marks(&root, &saved.model) {
            out.insert(thing_node(&id)?, mark);
        }
        return Ok(out);
    }
    for edge in graph.edges_at(node, Some(kinds::PART))? {
        let Some(n) = edge.role("part") else { continue };
        if let Some(rec) = graph.get_cbor::<PartRec>(&n)? {
            out.insert(n, ses_criteria::Part::from(rec).id);
        }
    }
    Ok(out)
}

/// Ops that store each roof and link it to criteria node `node`; answers
/// the roofs that follow a part, for `roof.follows` once parts have nodes.
fn roof_ops(
    graph: &dyn Graph,
    node: NodeRef,
    roofs: &[ses_criteria::SnowRoof],
    ops: &mut Vec<Op>,
) -> SesResult<Vec<(NodeRef, String)>> {
    let mut follows = Vec::new();
    for (i, roof) in roofs.iter().enumerate() {
        let rn = graph.alloc_node(spaces::SNOW_ROOF)?;
        ops.push(Op::put_record(rn, &record::RoofBody::of(roof))?);
        ops.push(Op::Link(
            NewEdge::new(
                kinds::ROOF,
                vec![Endpoint::new("criteria", node), Endpoint::new("roof", rn)],
            )
            .attr("order", format!("{i:04}")),
        ));
        if let Some(part) = &roof.part {
            follows.push((rn, part.clone()));
        }
    }
    Ok(follows)
}

/// Ops that remove the roofs of criteria node `node` and their edges.
fn drop_roof_ops(graph: &dyn Graph, node: &NodeRef, ops: &mut Vec<Op>) -> SesResult<()> {
    for edge in graph.edges_at(node, Some(kinds::ROOF))? {
        ops.push(Op::Unlink(edge.id));
        if let Some(rn) = edge.role("roof") {
            for e in graph.edges_at(&rn, Some(kinds::ROOF_FOLLOWS))? {
                ops.push(Op::Unlink(e.id));
            }
            ops.push(Op::Delete { node: rn });
        }
    }
    Ok(())
}

/// Stored payload of a building part (one block): compact CBOR, no names
/// of relationships (those are edges).
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct BlockRec {
    #[n(0)]
    id: String,
    #[n(1)]
    name: String,
    #[n(2)]
    x: f64,
    #[n(3)]
    y: f64,
    #[n(4)]
    length: f64,
    #[n(5)]
    width: f64,
    #[n(6)]
    eave_ft: f64,
    /// 0 flat, 1 gable, 2 hip, 3 mono.
    #[n(7)]
    roof: u8,
    #[n(8)]
    pitch: f64,
    /// 0 x, 1 y.
    #[n(9)]
    ridge: u8,
    #[n(10)]
    parapet_ft: f64,
    #[n(11)]
    stories: u32,
    #[n(12)]
    roof_surface: Option<String>,
}

const ROOFS: [ses_criteria::RoofForm; 4] = ses_criteria::RoofForm::ALL;

impl From<&ses_criteria::Block> for BlockRec {
    fn from(b: &ses_criteria::Block) -> Self {
        Self {
            id: b.id.clone(),
            name: b.name.clone(),
            x: b.x,
            y: b.y,
            length: b.length,
            width: b.width,
            eave_ft: b.eave_ft,
            roof: ROOFS.iter().position(|r| *r == b.roof).unwrap_or(0) as u8,
            pitch: b.pitch,
            ridge: (b.ridge == ses_criteria::Axis::Y) as u8,
            parapet_ft: b.parapet_ft,
            stories: b.stories,
            roof_surface: b.roof_surface.clone(),
        }
    }
}

impl From<BlockRec> for ses_criteria::Block {
    fn from(r: BlockRec) -> Self {
        Self {
            id: r.id,
            name: r.name,
            x: r.x,
            y: r.y,
            length: r.length,
            width: r.width,
            eave_ft: r.eave_ft,
            roof: ROOFS.get(r.roof as usize).copied().unwrap_or_default(),
            pitch: r.pitch,
            ridge: if r.ridge == 1 {
                ses_criteria::Axis::Y
            } else {
                ses_criteria::Axis::X
            },
            parapet_ft: r.parapet_ft,
            stories: r.stories,
            roof_surface: r.roof_surface,
            reversed: false,
            overhang: Default::default(),
            porch: false,
        }
    }
}

/// Stored payload of one building part (ADR 0013): compact CBOR. Where the
/// part is lives in its relationship edges, not here.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct PartRec {
    #[n(0)]
    id: String,
    #[n(1)]
    name: String,
    /// 0 foundation, 1 floor, 2 wall, 3 roof, 4 posts, 5 footing, 6 beam.
    #[n(2)]
    kind: u8,
    /// Foundation plan size, ft.
    #[n(3)]
    length: Option<f64>,
    #[n(4)]
    width: Option<f64>,
    /// Foundation top, floor thickness, wall height or roof heel, ft.
    #[n(5)]
    height: f64,
    /// Locked foundation corner (x, y), ft.
    #[n(6)]
    at: Option<Vec<f64>>,
    /// Wall side: 0 north, 1 south, 2 east, 3 west.
    #[n(7)]
    side: Option<u8>,
    #[n(8)]
    parapet: Option<f64>,
    /// Roof form index in `RoofForm::ALL`.
    #[n(9)]
    form: Option<u8>,
    #[n(10)]
    pitch: Option<f64>,
    /// 0 x, 1 y.
    #[n(11)]
    ridge: Option<u8>,
    #[n(12)]
    reversed: Option<bool>,
    /// Roof overhangs north, south, east, west, ft.
    #[n(13)]
    overhang: Option<Vec<f64>>,
    #[n(14)]
    surface: Option<String>,
    /// Footing bottom below grade, or beam depth, ft.
    #[n(15)]
    depth: Option<f64>,
    /// Posts on a post line.
    #[n(16)]
    count: Option<u32>,
    /// Post spacings, ft.
    #[n(17)]
    bays: Option<Vec<f64>>,
    /// A roof open below, as a porch is.
    #[n(18)]
    open: Option<bool>,
}

const SIDES: [ses_criteria::Side; 4] = [
    ses_criteria::Side::North,
    ses_criteria::Side::South,
    ses_criteria::Side::East,
    ses_criteria::Side::West,
];

fn side_ix(s: ses_criteria::Side) -> u8 {
    SIDES.iter().position(|x| *x == s).unwrap_or(0) as u8
}

fn side_from(s: &str) -> Option<ses_criteria::Side> {
    SIDES.iter().copied().find(|x| x.label() == s)
}

impl From<&ses_criteria::Part> for PartRec {
    fn from(p: &ses_criteria::Part) -> Self {
        use ses_criteria::PartKind as K;
        let mut r = PartRec {
            id: p.id.clone(),
            name: p.name.clone(),
            kind: 0,
            length: None,
            width: None,
            height: 0.0,
            at: None,
            side: None,
            parapet: None,
            form: None,
            pitch: None,
            ridge: None,
            open: None,
            reversed: None,
            overhang: None,
            surface: None,
            depth: None,
            count: None,
            bays: None,
        };
        match &p.kind {
            K::Foundation {
                form,
                length,
                width,
                top_ft,
                at,
            } => {
                r.form = Some(
                    ses_criteria::FoundationForm::ALL
                        .iter()
                        .position(|x| x == form)
                        .unwrap_or(0) as u8,
                );
                r.length = Some(*length);
                r.width = Some(*width);
                r.height = *top_ft;
                r.at = at.map(|a| a.to_vec());
            }
            K::Floor { thickness_ft } => {
                r.kind = 1;
                r.height = *thickness_ft;
            }
            K::Wall {
                side,
                height_ft,
                parapet_ft,
            } => {
                r.kind = 2;
                r.side = Some(side_ix(*side));
                r.height = *height_ft;
                r.parapet = (*parapet_ft != 0.0).then_some(*parapet_ft);
            }
            K::Roof {
                form,
                pitch,
                ridge,
                reversed,
                heel_ft,
                overhang,
                surface,
                open,
            } => {
                r.kind = 3;
                r.open = open.then_some(true);
                r.form = Some(ROOFS.iter().position(|x| x == form).unwrap_or(0) as u8);
                r.pitch = Some(*pitch);
                r.ridge = Some((*ridge == ses_criteria::Axis::Y) as u8);
                r.reversed = reversed.then_some(true);
                r.height = *heel_ft;
                let o = [overhang.north, overhang.south, overhang.east, overhang.west];
                r.overhang = o.iter().any(|v| *v != 0.0).then(|| o.to_vec());
                r.surface = surface.clone();
            }
            K::Posts {
                count,
                bays_ft,
                base_ft,
            } => {
                r.kind = 4;
                r.height = *base_ft;
                r.count = (*count != 0).then_some(*count);
                r.bays = (!bays_ft.is_empty()).then(|| bays_ft.clone());
            }
            K::Footing {
                width_ft,
                thickness_ft,
                bottom_ft,
            } => {
                r.kind = 5;
                r.width = Some(*width_ft);
                r.height = *thickness_ft;
                r.depth = Some(*bottom_ft);
            }
            K::Beam { depth_ft } => {
                r.kind = 6;
                r.depth = Some(*depth_ft);
            }
        }
        r
    }
}

impl From<PartRec> for ses_criteria::Part {
    fn from(r: PartRec) -> Self {
        use ses_criteria::PartKind as K;
        let kind = match r.kind {
            0 => K::Foundation {
                form: ses_criteria::FoundationForm::ALL
                    .get(r.form.unwrap_or(0) as usize)
                    .copied()
                    .unwrap_or_default(),
                length: r.length.unwrap_or(0.0),
                width: r.width.unwrap_or(0.0),
                top_ft: r.height,
                at: r
                    .at
                    .as_deref()
                    .and_then(|a| (a.len() == 2).then(|| [a[0], a[1]])),
            },
            1 => K::Floor {
                thickness_ft: r.height,
            },
            2 => K::Wall {
                side: SIDES[r.side.unwrap_or(0).min(3) as usize],
                height_ft: r.height,
                parapet_ft: r.parapet.unwrap_or(0.0),
            },
            3 => {
                let o = r.overhang.unwrap_or_default();
                let at = |i: usize| o.get(i).copied().unwrap_or(0.0);
                K::Roof {
                    form: ROOFS
                        .get(r.form.unwrap_or(0) as usize)
                        .copied()
                        .unwrap_or_default(),
                    pitch: r.pitch.unwrap_or(0.0),
                    ridge: if r.ridge == Some(1) {
                        ses_criteria::Axis::Y
                    } else {
                        ses_criteria::Axis::X
                    },
                    reversed: r.reversed.unwrap_or(false),
                    heel_ft: r.height,
                    overhang: ses_criteria::Overhangs {
                        north: at(0),
                        south: at(1),
                        east: at(2),
                        west: at(3),
                    },
                    surface: r.surface,
                    open: r.open.unwrap_or(false),
                }
            }
            5 => K::Footing {
                width_ft: r.width.unwrap_or(0.0),
                thickness_ft: r.height,
                bottom_ft: r.depth.unwrap_or(0.0),
            },
            6 => K::Beam {
                depth_ft: r.depth.unwrap_or(0.0),
            },
            _ => K::Posts {
                count: r.count.unwrap_or(0),
                bays_ft: r.bays.unwrap_or_default(),
                base_ft: r.height,
            },
        };
        ses_criteria::Part {
            id: r.id,
            name: r.name,
            kind,
        }
    }
}

/// Blocks saved before parts existed (`criteria.block` nodes).
fn load_legacy_blocks(graph: &dyn Graph, node: &NodeRef) -> SesResult<Vec<ses_criteria::Block>> {
    let mut blocks: Vec<(String, ses_criteria::Block)> = Vec::new();
    for edge in graph.edges_at(node, Some(kinds::BLOCK))? {
        let Some(part) = edge.role("part") else {
            continue;
        };
        if let Some(rec) = graph.get_cbor::<BlockRec>(&part)? {
            let order = edge.attr("order").unwrap_or("").to_string();
            blocks.push((order, rec.into()));
        }
    }
    // Keep the order the engineer entered them in.
    blocks.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(blocks.into_iter().map(|(_, b)| b).collect())
}

/// The building of criteria node `node`: its part nodes and relationship
/// edges, with blocks made from them. Criteria saved as blocks only are
/// read as blocks and given parts.
fn load_blocks(graph: &dyn Graph, node: &NodeRef) -> SesResult<ses_criteria::BuildingGeometry> {
    if let Some(building) = graph.follow(node, kinds::BUILDING, "building")? {
        return load_building(graph, building);
    }
    let mut parts: Vec<(String, NodeRef, ses_criteria::Part)> = Vec::new();
    for edge in graph.edges_at(node, Some(kinds::PART))? {
        let Some(n) = edge.role("part") else { continue };
        if let Some(rec) = graph.get_cbor::<PartRec>(&n)? {
            parts.push((edge.attr("order").unwrap_or("").to_string(), n, rec.into()));
        }
    }
    if parts.is_empty() {
        let mut g = ses_criteria::BuildingGeometry {
            blocks: load_legacy_blocks(graph, node)?,
            ..Default::default()
        };
        g.sync();
        return Ok(g);
    }
    parts.sort_by(|a, b| a.0.cmp(&b.0));
    let mut systems = Vec::new();
    for (_, n, p) in &parts {
        for edge in graph.edges_at(n, Some(kinds::SYSTEM))? {
            let Some(sn) = edge.role("system") else {
                continue;
            };
            if let Some(rec) = graph.get_cbor::<ses_framing::rec::SystemRec>(&sn)? {
                systems.push(ses_criteria::SystemOn {
                    part: p.id.clone(),
                    system: rec.into(),
                });
            }
        }
    }
    let id_of: std::collections::HashMap<NodeRef, String> =
        parts.iter().map(|(_, n, p)| (*n, p.id.clone())).collect();
    let id = |e: &ses_ports::Edge, role: &str| e.role(role).and_then(|n| id_of.get(&n).cloned());
    let num =
        |e: &ses_ports::Edge, k: &str| e.attr(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    let mut seen = std::collections::HashSet::new();
    let mut links = Vec::new();
    // Each relationship once, in part order (edges read from the part they place).
    for (_, n, _) in &parts {
        for edge in graph.edges_at(n, None)? {
            if !seen.insert(edge.id) {
                continue;
            }
            let link = match edge.kind.as_str() {
                kinds::ON => {
                    let lower: Vec<String> = edge
                        .endpoints
                        .iter()
                        .filter(|e| e.role == "lower")
                        .filter_map(|e| id_of.get(&e.node).cloned())
                        .collect();
                    id(&edge, "upper").map(|upper| ses_criteria::Link::On { upper, lower })
                }
                kinds::ATTACHES => match (id(&edge, "part"), id(&edge, "host")) {
                    (Some(part), Some(host)) => Some(ses_criteria::Link::Attached {
                        part,
                        host,
                        below_eave_ft: num(&edge, "below_eave"),
                        depth_ft: num(&edge, "depth"),
                        from_ft: num(&edge, "from"),
                        width_ft: num(&edge, "width"),
                    }),
                    _ => None,
                },
                kinds::HELD => match (id(&edge, "part"), id(&edge, "support")) {
                    (Some(part), Some(support)) => Some(ses_criteria::Link::Held { part, support }),
                    _ => None,
                },
                kinds::BESIDE => match (
                    id(&edge, "part"),
                    id(&edge, "host"),
                    edge.attr("side").and_then(side_from),
                ) {
                    (Some(part), Some(host), Some(side)) => Some(ses_criteria::Link::Beside {
                        part,
                        host,
                        side,
                        offset_ft: num(&edge, "offset"),
                    }),
                    _ => None,
                },
                _ => None,
            };
            if let Some(link) = link {
                links.push((edge.attr("order").unwrap_or("").to_string(), link));
            }
        }
    }
    links.sort_by(|a, b| a.0.cmp(&b.0));
    let links = links.into_iter().map(|(_, l)| l).collect();
    let structure = ses_criteria::Structure {
        parts: parts.into_iter().map(|(_, _, p)| p).collect(),
        links,
        systems,
    };
    Ok(ses_criteria::BuildingGeometry::from_parts(structure))
}

/// Ops that remove the building part nodes of criteria node `node` (parts,
/// and blocks saved before parts) and every edge at them.
fn drop_block_ops(graph: &dyn Graph, node: &NodeRef, ops: &mut Vec<Op>) -> SesResult<()> {
    let mut seen = std::collections::HashSet::new();
    for kind in [kinds::BLOCK, kinds::PART] {
        for edge in graph.edges_at(node, Some(kind))? {
            let Some(part) = edge.role("part") else {
                continue;
            };
            for e in graph.edges_at(&part, None)? {
                if seen.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                    // A framing system belongs to its part.
                    if e.kind == kinds::SYSTEM
                        && let Some(sys) = e.role("system")
                    {
                        ops.push(Op::Delete { node: sys });
                    }
                }
            }
            ops.push(Op::Delete { node: part });
        }
    }
    Ok(())
}

// --- the building in the system store (system-core step 5) -----------------

use ses_criteria::parts::things as building_things;
use ses_system::{Level, Thing, ThingId};
use ses_system_store::{Store, kinds as system_kinds};

/// The kind of the root thing made for a project that has none yet (the
/// drafting window uses the same word).
const PROJECT_ROOT: &str = "project";

/// The criteria suite has already checked who may read or write; the store
/// is asked as a trusted suite.
fn service() -> Principal {
    Principal {
        person: NodeRef::new(spaces::PERSON.id, 0),
        name: "SES".into(),
        email: String::new(),
        roles: vec![ses_ports::Role::Admin],
    }
}

fn project_of_thing(graph: &dyn Graph, thing: NodeRef) -> SesResult<NodeRef> {
    for e in graph.edges_at(&thing, Some(system_kinds::HAS))? {
        if e.role("thing") == Some(thing)
            && let Some(project) = e.role("project")
        {
            return Ok(project);
        }
    }
    Err(SesError::Internal(format!("{thing} is in no project")))
}

fn thing_node(id: &ThingId) -> SesResult<NodeRef> {
    id.as_str()
        .parse()
        .map_err(|_| SesError::Internal(format!("{id} is not a node")))
}

/// The building thing `building`, read from its project's system, with the
/// framing systems its floors call out.
fn load_building(graph: &dyn Graph, building: NodeRef) -> SesResult<ses_criteria::BuildingGeometry> {
    let project = project_of_thing(graph, building)?;
    let saved = Store::trusted(graph).load(&service(), project)?;
    let root = ThingId::new(building.to_string());
    let mut structure =
        building_things::from_things(&root, &saved.model).map_err(SesError::Internal)?;
    for (mark, id) in building_things::marks(&root, &saved.model) {
        let n = thing_node(&id)?;
        for edge in graph.edges_at(&n, Some(kinds::SYSTEM))? {
            if edge.role("part") != Some(n) {
                continue;
            }
            if let Some(sn) = edge.role("system")
                && let Some(rec) = graph.get_cbor::<ses_framing::rec::SystemRec>(&sn)?
            {
                structure.systems.push(ses_criteria::SystemOn {
                    part: mark.clone(),
                    system: rec.into(),
                });
            }
        }
    }
    // Systems in part order, as they were entered.
    let order: Vec<String> = structure.parts.iter().map(|p| p.id.clone()).collect();
    structure
        .systems
        .sort_by_key(|s| order.iter().position(|id| *id == s.part));
    Ok(ses_criteria::BuildingGeometry::from_parts(structure))
}

/// Write `building` as the project's building thing, and `ops` (the
/// criteria record and its edges) with it in one write. Parts keep their
/// things (their nodes) by id; framing systems keep their nodes too.
/// `criteria` is the criteria node that will read it.
fn save_building(
    graph: &dyn Graph,
    project: NodeRef,
    criteria: NodeRef,
    building: &ses_criteria::BuildingGeometry,
    ops: Vec<Op>,
    roof_follows: &[(NodeRef, String)],
    values_on: &[(NodeRef, Vec<String>)],
) -> SesResult<()> {
    let store = Store::trusted(graph);
    let who = service();
    let saved = store.load(&who, project)?;
    let mut model = saved.model.clone();
    let root = match saved.root.clone() {
        Some(root) => root,
        None => {
            model
                .things
                .push(Thing::new("new:project", PROJECT_ROOT, Level::System));
            ThingId::new("new:project")
        }
    };
    let found = saved
        .model
        .things
        .iter()
        .find(|t| t.kind.as_str() == building_things::KIND)
        .map(|t| t.id.clone());
    let (me, keep) = match &found {
        Some(id) => (id.clone(), building_things::marks(id, &saved.model)),
        None => (ThingId::new("new:building"), Default::default()),
    };
    if let Some(id) = &found {
        model
            .things
            .retain(|t| &t.id != id && t.parent.as_ref() != Some(id));
    }
    let structure = &building.parts;
    let mut fresh = building_things::to_things(structure, &me, Some(&root), &keep);
    saved.model.keep_ranks(&mut fresh);
    let mark_of: Vec<(String, ThingId)> = fresh
        .iter()
        .filter_map(|t| t.props.get("mark").map(|m| (m.clone(), t.id.clone())))
        .collect();
    model.things.extend(fresh);
    let gone: Vec<NodeRef> = keep
        .iter()
        .filter(|(mark, _)| !structure.parts.iter().any(|p| &p.id == *mark))
        .map(|(_, id)| thing_node(id))
        .collect::<SesResult<_>>()?;
    // Force flows follow the relationships (the library's flow rules), so a
    // post that bears on a footing passes its load to it. Those a takeoff
    // made stay.
    let rules = ses_system::builtin_flow_rules().map_err(SesError::Internal)?;
    let flows = ses_system::rederive_flows(&saved.model, &saved.flows, &model, &rules);
    store.save_then(&who, project, saved.revision, Some(&root), &model, &flows, |ids| {
        let mut ops = ops;
        let node_of = |mark: &str| {
            mark_of
                .iter()
                .find(|(m, _)| m == mark)
                .and_then(|(_, id)| ids.get(id).copied())
        };
        let building_node = ids[&me];
        // The criteria read this building.
        let read = NewEdge::new(
            kinds::BUILDING,
            vec![
                Endpoint::new("criteria", criteria),
                Endpoint::new("building", building_node),
            ],
        );
        let read_id = ses_ports::migrate::link_id(&read);
        let has_read = graph
            .edges_at(&criteria, Some(kinds::BUILDING))?
            .iter()
            .any(|e| e.id == read_id);
        if !has_read {
            for e in graph.edges_at(&criteria, Some(kinds::BUILDING))? {
                ops.push(Op::Unlink(e.id));
            }
            ops.push(Op::LinkAs(ses_ports::Edge {
                id: read_id,
                kind: read.kind,
                endpoints: read.endpoints,
                attrs: read.attrs,
            }));
        }
        // A removed part's framing system goes with it.
        for n in &gone {
            for e in graph.edges_at(n, Some(kinds::SYSTEM))? {
                if let Some(sys) = e.role("system") {
                    ops.push(Op::Delete { node: sys });
                }
            }
        }
        // Framing systems: one node per part, kept.
        for p in &structure.parts {
            let Some(n) = node_of(&p.id) else { continue };
            let want = structure.systems.iter().find(|s| s.part == p.id);
            let have: Vec<_> = if keep.contains_key(&p.id) {
                graph
                    .edges_at(&n, Some(kinds::SYSTEM))?
                    .into_iter()
                    .filter(|e| e.role("part") == Some(n))
                    .collect()
            } else {
                Vec::new()
            };
            match (want, have.first().and_then(|e| e.role("system"))) {
                (Some(sys), Some(node)) => {
                    let rec = ses_framing::rec::SystemRec::from(&sys.system);
                    if graph.get_cbor::<ses_framing::rec::SystemRec>(&node)?.as_ref() != Some(&rec)
                    {
                        ops.push(Op::put_cbor(node, &rec)?);
                    }
                }
                (Some(sys), None) => {
                    let node = graph.alloc_node(spaces::FRAMING_SYSTEM)?;
                    ops.push(Op::put_cbor(
                        node,
                        &ses_framing::rec::SystemRec::from(&sys.system),
                    )?);
                    ops.push(Op::Link(NewEdge::new(
                        kinds::SYSTEM,
                        vec![Endpoint::new("part", n), Endpoint::new("system", node)],
                    )));
                }
                (None, Some(node)) => {
                    for e in &have {
                        ops.push(Op::Unlink(e.id));
                    }
                    ops.push(Op::Delete { node });
                }
                (None, None) => {}
            }
        }
        // Typed roofs follow their parts (ADR 0073).
        for (roof, mark) in roof_follows {
            if let Some(part) = node_of(mark) {
                ops.push(Op::Link(NewEdge::new(
                    kinds::ROOF_FOLLOWS,
                    vec![Endpoint::new("roof", *roof), Endpoint::new("part", part)],
                )));
            }
        }
        // Roof steps, derived on every save: only the changed ones move.
        let mut want = std::collections::BTreeSet::new();
        for st in ses_criteria::building_steps(building) {
            let (Some(u), Some(l)) = (node_of(&st.upper), node_of(&st.lower)) else {
                continue;
            };
            let e = NewEdge::new(
                kinds::ADJOINS,
                vec![Endpoint::new("upper", u), Endpoint::new("lower", l)],
            )
            .attr("side", st.side.label())
            .attr("length", format!("{}", st.length))
            .attr("height", format!("{}", st.height))
            .attr("lu_upper", format!("{}", st.lu_upper))
            .attr("lu_lower", format!("{}", st.lu_lower));
            let id = ses_ports::migrate::link_id(&e);
            if want.insert(id) && graph.edges_at(&u, Some(kinds::ADJOINS))?.iter().all(|x| x.id != id) {
                ops.push(Op::LinkAs(ses_ports::Edge {
                    id,
                    kind: e.kind,
                    endpoints: e.endpoints,
                    attrs: e.attrs,
                }));
            }
        }
        // Each value acts on the parts it names (`value.on`): a wall
        // pressure on its walls, an uplift on its roof. Edges at a removed
        // part are unlinked by the store's own write.
        let touches_gone =
            |e: &ses_ports::Edge| e.endpoints.iter().any(|p| gone.contains(&p.node));
        for (value, marks) in values_on {
            let parts: Vec<NodeRef> = marks.iter().filter_map(|m| node_of(m)).collect();
            ops.extend(ses_codes::on_ops(graph, *value, &parts, &touches_gone)?);
        }
        let mut seen = std::collections::BTreeSet::new();
        for (_, id) in &keep {
            let n = thing_node(id)?;
            if gone.contains(&n) {
                continue;
            }
            for e in graph.edges_at(&n, Some(kinds::ADJOINS))? {
                if !want.contains(&e.id) && seen.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
        }
        Ok(ops)
    })?;
    Ok(())
}

/// Copy the building of every project whose criteria were saved before
/// system-core step 5 into the system store (copy-and-convert, ADR 0036).
/// The old part nodes stay under their criteria; the criteria node gets a
/// `criteria.building` edge, so a second run copies nothing. Answers how
/// many moved.
pub fn move_buildings(graph: &dyn Graph) -> SesResult<usize> {
    let _lock = graph.command();
    let mut moved = 0;
    for (project, _) in graph.list(spaces::PROJECT)? {
        let Some(node) = graph.follow(&project, kinds::CRITERIA, "criteria")? else {
            continue;
        };
        if graph.follow(&node, kinds::BUILDING, "building")?.is_some() {
            continue;
        }
        let building = load_blocks(graph, &node)?;
        if building.parts.is_empty() {
            continue;
        }
        save_building(graph, project, node, &building, Vec::new(), &[], &[])?;
        moved += 1;
    }
    Ok(moved)
}

/// The current criteria of a project, or the defaults when none were saved.
pub(crate) fn load_criteria(graph: &dyn Graph, project: NodeRef) -> SesResult<DesignCriteria> {
    let office = super::office::started_with(graph, project)?;
    let Some(node) = graph.follow(&project, kinds::CRITERIA, "criteria")? else {
        // Nothing saved: what the office started it with.
        let mut c = DesignCriteria::default();
        office.put(&mut c);
        c.office = office;
        return Ok(c);
    };
    let rec: CriteriaRec = read_criteria(graph, node)?
        .ok_or_else(|| SesError::Internal("criteria node is empty".into()))?;
    let surfaces = load_surfaces(graph, &node)?;
    let mut criteria = criteria_from_rec(rec, surfaces);
    criteria.office = office;
    criteria.building = load_blocks(graph, &node)?;
    criteria.roofs = load_roofs(graph, &node)?;
    let surface_id = |n: &NodeRef| -> Option<String> {
        let bytes = graph.get(n).ok()??;
        Some(ses_ports::cbor::decode::<record::SurfaceBody>(&bytes).ok()?.view().id)
    };
    let (levels, items) = stories::load(graph, &project, &surface_id)?;
    criteria.seismic_building.levels = levels;
    criteria.seismic_building.items = items;
    // Picks are the project's own (`pick.of`), not the criteria record's.
    for p in ses_codes::picks::picks_of(graph, &project)? {
        if !p.by_default {
            criteria.building_criteria.picks.insert(p.criterion, p.option);
        }
    }
    Ok(criteria)
}

/// Ops that make the project's pick nodes match `criteria` (ADR 0047):
/// every pick criterion of the library, chosen or by default, as a
/// `pick.is` edge to its option's library node. The seismic system an
/// older seismic sheet saved counts as chosen.
pub(crate) fn pick_ops(graph: &dyn Graph, project: NodeRef, criteria: &DesignCriteria) -> SesResult<Vec<Op>> {
    use ses_criteria::definitions::{Answer, library};
    let lib = library();
    let wanted = with_frame(graph, criteria, |frame| {
        let mut wanted = Vec::new();
        for def in lib.criteria.iter().filter(|d| d.answer == Answer::Pick) {
            let chosen = criteria.building_criteria.picks.get(&def.id).cloned();
            let (option, by_default) = match chosen {
                Some(o) => (o, false),
                None if def.id == ses_criteria::building_criteria::ids::SEISMIC_SYSTEM => {
                    (criteria.seismic_system(), false)
                }
                None => match &def.default {
                    Some(d) => (d.clone(), true),
                    None => continue,
                },
            };
            let cites = def
                .cite_of(&option)
                .and_then(|r| r.cite(frame))
                .map(|c| vec![ses_codes::ids::provision(&c.edition, &c.loc)])
                .unwrap_or_default();
            wanted.push(ses_codes::picks::WantedPick {
                criterion: def.id.clone(),
                criterion_label: def.name.clone(),
                option_label: def.label_of(&option),
                option,
                by_default,
                cites,
            });
        }
        wanted
    })?;
    Ok(ses_codes::picks::sync_picks(graph, project, &wanted)?)
}

/// Ops that make the project's shared value nodes match `criteria`, each
/// with `value.cites` edges to the provisions it comes from, and the
/// project's `project.adopts` edge to its adoption bundle.
///
/// Values are evaluated in the frame of the database's copy of the code
/// library (ADR 0007), so a table row corrected on the verify screen is the
/// row used; the shipped release is the fallback while the library is not
/// seeded.
pub(crate) fn value_ops(
    graph: &dyn Graph,
    index: &ses_codes::LibraryIndex,
    project: NodeRef,
    criteria: &DesignCriteria,
) -> SesResult<Vec<Op>> {
    Ok(value_ops_on(graph, index, project, criteria)?.0)
}

/// Each value node the criteria keep, with the building part ids (marks)
/// it acts on; empty for a value that acts on no part. `save_building`
/// turns these into `value.on` edges once every part has its node.
pub(crate) type ValuesOn = Vec<(NodeRef, Vec<String>)>;

/// [`value_ops`], also answering which parts each value acts on.
pub(crate) fn value_ops_on(
    graph: &dyn Graph,
    index: &ses_codes::LibraryIndex,
    project: NodeRef,
    criteria: &DesignCriteria,
) -> SesResult<(Vec<Op>, ValuesOn)> {
    let (mut ops, on) = with_frame(graph, criteria, |frame| -> SesResult<(Vec<Op>, ValuesOn)> {
        // A concept only the document library defines is left off (not an
        // error) until that library is seeded, so a save never fails on it.
        let values = ses_criteria::criteria_values_in(criteria, frame);
        let marks: std::collections::HashMap<String, Vec<String>> =
            values.iter().map(|v| (v.key.clone(), v.on.clone())).collect();
        let mut wanted: Vec<ses_codes::WantedValue> =
            values
                .into_iter()
                .map(|v| ses_codes::WantedValue {
                    cites: v
                        .cite
                        .iter()
                        .map(|c| ses_codes::ids::provision(&c.edition, &c.loc))
                        .collect(),
                    key: v.key,
                    label: v.label,
                    group: v.group,
                    concept: if index.quantity(&v.concept).is_some() { v.concept } else { String::new() },
                    value: v.value,
                    unit: v.unit,
                    source: v.source,
                    from: Vec::new(),
                })
                .collect();
        // A value that still equals what the site survey proposed names
        // that source and links to the evidence (`value.from`).
        if let Some((survey, nodes)) = super::site_data::load(graph, &project)? {
            let topo = ses_criteria::site_data::topo(criteria, &survey, frame);
            let proposals = ses_criteria::site_data::proposals(criteria, &survey, topo.as_ref());
            for w in &mut wanted {
                if let Some(p) = proposals.iter().find(|p| p.key == w.key && p.accepted && !p.reference_only) {
                    w.from = super::site_data::evidence(&p.key, &nodes);
                    w.source = p.source.clone();
                }
            }
        }
        let (ops, nodes) = ses_codes::sync_values_keyed(
            graph,
            project,
            spaces::CRITERIA_VALUE,
            index,
            &wanted,
        )?;
        let mut on: ValuesOn = nodes
            .into_iter()
            .map(|(key, node)| (node, marks.get(&key).cloned().unwrap_or_default()))
            .collect();
        on.sort_by_key(|(n, _)| (n.space, n.id));
        Ok((ops, on))
    })??;
    ops.extend(ses_codes::adopt_ops(
        graph,
        project,
        criteria.adoption.bundle(),
    )?);
    ops.extend(pick_ops(graph, project, criteria)?);
    Ok((ops, on))
}

/// A value as a person reads it: at most four decimals, no trailing zeros.
fn short_number(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// Run `f` in the adopted frame over the database's copy of the code
/// library (ADR 0007), so a table row corrected on the verify screen is the
/// row used; the shipped release is the fallback while the library is not
/// seeded. Utah sites overlay the Chapter 16 amendment on the IBC bundle.
pub(crate) fn with_frame<R>(
    graph: &dyn Graph,
    criteria: &DesignCriteria,
    f: impl FnOnce(&ses_criteria::Frame) -> R,
) -> SesResult<R> {
    let adoption = criteria.adoption.base();
    let master = ses_codes::master::load_catalog(graph)
        .ok()
        .filter(|c| c.bundle(adoption.bundle()).is_some());
    let frame = match &master {
        Some(cat) => ses_criteria::Frame::new_for_site(cat, adoption, &criteria.site)
            .map_err(|e| SesError::Invalid(e.to_string()))?,
        None => ses_criteria::Frame::for_site(adoption, &criteria.site),
    };
    Ok(f(&frame))
}

/// Building criteria answers must name the library's criteria and options
/// (ADR 0047); counts are whole numbers of at least one.
fn check_building_criteria(graph: &dyn Graph, c: &DesignCriteria) -> SesResult<()> {
    use ses_criteria::definitions::{Answer, library};
    let lib = library();
    with_frame(graph, c, |frame| {
        for (id, option) in &c.building_criteria.picks {
            let def = lib
                .criterion(id)
                .filter(|d| d.answer == Answer::Pick)
                .ok_or_else(|| SesError::Invalid(format!("There is no building criterion '{id}' to pick.")))?;
            if !def.options_in(frame).iter().any(|o| &o.id == option) {
                return Err(SesError::Invalid(format!(
                    "{} has no option '{option}' in {}.",
                    def.name,
                    c.adoption.base().bundle()
                )));
            }
        }
        for (id, v) in &c.building_criteria.numbers {
            let def = lib
                .criterion(id)
                .filter(|d| d.answer != Answer::Pick)
                .ok_or_else(|| SesError::Invalid(format!("There is no building criterion '{id}' to enter.")))?;
            let whole = def.answer == Answer::Count;
            if !v.is_finite() || *v < 0.0 || (whole && (*v < 1.0 || v.fract() != 0.0)) {
                return Err(SesError::Invalid(format!(
                    "{} must be {}.",
                    def.name,
                    if whole { "a whole number of at least 1" } else { "zero or more" }
                )));
            }
        }
        Ok(())
    })?
}

/// Numbers that must be finite and not negative when entered.
fn check_entered(label: &str, v: Option<f64>) -> SesResult<()> {
    match v {
        Some(v) if !(v.is_finite() && v >= 0.0) => {
            Err(SesError::Invalid(format!("{label} must be zero or more")))
        }
        _ => Ok(()),
    }
}

/// Feeds the `criteria` port of every method from the project's current
/// criteria node. The calc store draws a `calc.input` edge to that node and
/// flags the calc stale when the project moves to another one.
pub struct CriteriaSource {
    graph: Arc<dyn Graph>,
    library: ses_codes::LibraryCache,
}

impl CriteriaSource {
    pub fn new(graph: Arc<dyn Graph>) -> Self {
        Self {
            graph,
            library: ses_codes::LibraryCache::default(),
        }
    }
}

/// Drafting reads the building through this (ADR 0018).
impl ses_ports::BuildingSource for CriteriaSource {
    fn wood(&self, project: NodeRef) -> SesResult<Option<serde_json::Value>> {
        let wood = load_criteria(self.graph.as_ref(), project)?.materials.wood;
        serde_json::to_value(wood).map(Some).map_err(|e| SesError::Internal(format!("the project's wood did not serialize: {e}")))
    }

    fn building(&self, project: NodeRef) -> SesResult<Option<serde_json::Value>> {
        if self
            .graph
            .follow(&project, kinds::CRITERIA, "criteria")?
            .is_none()
        {
            return Ok(None);
        }
        let criteria = load_criteria(self.graph.as_ref(), project)?;
        let value = serde_json::to_value(&criteria.building.parts)
            .map_err(|e| SesError::Internal(format!("building did not serialize: {e}")))?;
        Ok(Some(value))
    }

    /// Each Building criteria surface and its loads (ADR 0110), for the
    /// drawn model's loads.
    fn surface_loads(&self, project: NodeRef) -> SesResult<Vec<ses_ports::SurfaceLoads>> {
        if self
            .graph
            .follow(&project, kinds::CRITERIA, "criteria")?
            .is_none()
        {
            return Ok(Vec::new());
        }
        let criteria = load_criteria(self.graph.as_ref(), project)?;
        Ok(criteria
            .surfaces
            .iter()
            .filter_map(|s| {
                let (name, psf) = ses_criteria::loads::surface_amounts(&criteria, &s.id)?;
                let kind = serde_json::to_value(s.kind)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_ascii_lowercase))
                    .unwrap_or_default();
                Some(ses_ports::SurfaceLoads { id: s.id.clone(), kind, name, psf })
            })
            .collect())
    }
}

/// The drawing view changes the building through this (ADR 0020): the same
/// save as the criteria screen, so the same rules (engineers only, a
/// revision, the change feed).
impl ses_ports::BuildingSource for AnalysisService {
    fn building(&self, project: NodeRef) -> SesResult<Option<serde_json::Value>> {
        CriteriaSource::new(self.graph.clone()).building(project)
    }

    fn surface_loads(&self, project: NodeRef) -> SesResult<Vec<ses_ports::SurfaceLoads>> {
        CriteriaSource::new(self.graph.clone()).surface_loads(project)
    }

    fn set_building(
        &self,
        p: &Principal,
        project: NodeRef,
        parts: serde_json::Value,
    ) -> SesResult<()> {
        let parts: ses_criteria::parts::Structure = serde_json::from_value(parts)
            .map_err(|e| SesError::Invalid(format!("not a building: {e}")))?;
        let mut criteria = self.load_criteria(project)?;
        let expected_revision = criteria.revision;
        criteria.building.parts = parts;
        self.save_criteria(
            p,
            project,
            crate::dto::SaveCriteria {
                expected_revision,
                criteria,
            },
        )?;
        Ok(())
    }
}

impl PortSource for CriteriaSource {
    fn kind(&self) -> PortKind {
        PortKind::Criteria
    }

    fn resolve(&self, project: NodeRef) -> SesResult<Resolved> {
        let criteria = load_criteria(self.graph.as_ref(), project)?;
        let node = self.current(project)?;
        let revision = criteria.revision;
        let value = serde_json::to_value(&criteria)
            .map_err(|e| SesError::Internal(format!("criteria did not serialize: {e}")))?;
        Ok(Resolved {
            value,
            node,
            revision,
        })
    }

    fn current(&self, project: NodeRef) -> SesResult<Option<NodeRef>> {
        Ok(self.graph.follow(&project, kinds::CRITERIA, "criteria")?)
    }

    /// Projects whose criteria were saved before values were nodes get
    /// them now, so a new calc can link to them.
    fn publish_values(&self, project: NodeRef) -> SesResult<()> {
        // Values written before every number was one have no group.
        if ses_codes::values_of(self.graph.as_ref(), &project)?.iter().any(|v| !v.group.is_empty()) {
            return Ok(());
        }
        let _lock = self.graph.command();
        let criteria = load_criteria(self.graph.as_ref(), project)?;
        let index = self.library.get(self.graph.as_ref())?;
        let ops = value_ops(self.graph.as_ref(), &index, project, &criteria)?;
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        Ok(())
    }
}

impl AnalysisService {
    pub fn get_criteria(&self, p: &Principal, project: NodeRef) -> SesResult<CriteriaDto> {
        self.check_project_access(p, project, false)?;
        // The criteria, its surfaces, blocks, roofs, stories and picks are
        // separate nodes: read them all at one moment, so a save landing
        // halfway cannot mix two revisions on one page.
        let criteria = ses_ports::at_one_moment(self.graph.as_ref(), |g| load_criteria(g, project))?;
        // Combined sheet for DTO; per-slice pages evaluate locally. Prefer Ok
        // even when wind/snow are incomplete so Site/Seismic still load.
        let sheet = evaluate_design_criteria(&criteria).unwrap_or_else(|_| soft_sheet(&criteria));
        let history = self.criteria_history(project)?;
        Ok(CriteriaDto {
            project,
            criteria,
            sheet,
            history,
        })
    }

    fn criteria_history(&self, project: NodeRef) -> SesResult<Vec<crate::dto::HistoryEntryDto>> {
        let mut out = Vec::new();
        let Some(mut node) = self.graph.follow(&project, kinds::CRITERIA, "criteria")? else {
            return Ok(out);
        };
        // Auto-saves in one sitting rewrite the current node in place. The
        // ledger kept every one of those copies; list them too, so an
        // accidental overwrite can be undone from the history panel.
        self.in_place_history(&node, true, &mut out)?;
        // Walk newer -> older. Only the edge where `node` is the newer end
        // counts: the edge that made `node` obsolete also touches it, and
        // following that one would lead back to `node` forever.
        let mut seen = std::collections::HashSet::from([node]);
        loop {
            let older = self
                .graph
                .edges_at(&node, Some(kinds::SUPERSEDES))?
                .into_iter()
                .find(|e| e.role("newer") == Some(node))
                .and_then(|e| e.role("older"));
            let Some(older) = older.filter(|o| seen.insert(*o)) else {
                break;
            };
            if self.graph.get(&older)?.is_none() {
                break;
            }
            self.in_place_history(&older, false, &mut out)?;
            node = older;
        }
        Ok(out)
    }

    /// Save the design criteria, then bring every sheet that reads them up to
    /// date (in the background, where the server does that).
    pub fn save_criteria(
        &self,
        p: &Principal,
        project: NodeRef,
        body: SaveCriteria,
    ) -> SesResult<CriteriaDto> {
        let saved = self.keep_criteria(p, project, body)?;
        self.calcs.changed(p, project);
        Ok(saved)
    }

    fn keep_criteria(
        &self,
        p: &Principal,
        project: NodeRef,
        body: SaveCriteria,
    ) -> SesResult<CriteriaDto> {
        if !p.can_run_analysis() {
            return Err(SesError::Forbidden(
                "Only engineers can change design criteria.".into(),
            ));
        }
        self.check_project_access(p, project, true)?;
        // Parts are the source; blocks are made from them (or, from a client
        // that only sends blocks, parts from the blocks).
        let mut body = body;
        body.criteria.building.sync();
        // Stored adoption is the IBC year only; Utah overlays from the site.
        body.criteria.adoption = body.criteria.adoption.base();

        let _lock = self.graph.command();
        let current = self.load_criteria(project)?;
        if body.expected_revision != current.revision {
            return Err(SesError::Conflict(
                "Design criteria changed since you opened them. Reload and try again.".into(),
            ));
        }

        // Validate each slice independently so a bad wind value cannot block site/seismic.
        validate_site(&body.criteria.site).map_err(|e| SesError::Invalid(e.to_string()))?;
        validate_seismic(&body.criteria.site, &body.criteria.seismic)
            .map_err(|e| SesError::Invalid(e.to_string()))?;
        // Wind/snow: only fail when the engineer has entered invalid non-default values.
        // Incomplete (zero wind) is allowed on the store; those sheets surface their own errors.
        if body.criteria.wind_site.wind_speed_mph > 0.0 {
            validate_wind_site(&body.criteria.wind_site)
                .map_err(|e| SesError::Invalid(e.to_string()))?;
        }
        if body.criteria.snow.snow_ce > 0.0
            && body.criteria.snow.snow_ct > 0.0
            && body.criteria.snow.snow_is > 0.0
            && body.criteria.snow.ground_snow_psf >= 0.0
        {
            validate_snow(&body.criteria.snow).map_err(|e| SesError::Invalid(e.to_string()))?;
        } else if body.criteria.snow.ground_snow_psf < 0.0
            || !body.criteria.snow.ground_snow_psf.is_finite()
        {
            return Err(SesError::Invalid("Ground snow must be zero or more".into()));
        }

        let m = &body.criteria.materials;
        for (label, v) in [
            ("Concrete f′c", m.concrete_fc_psi),
            ("Reinforcement fy", m.rebar_fy_psi),
            ("Allowable soil bearing", m.soil_bearing_psf),
        ] {
            if !(v.is_finite() && v > 0.0) {
                return Err(SesError::Invalid(format!(
                    "{label} must be greater than zero"
                )));
            }
        }
        let soil = &body.criteria.soil;
        let rain = &body.criteria.rain_ice;
        for (label, v) in [
            (
                "Ground elevation",
                body.criteria.site.elevation_ft.map(f64::abs),
            ),
            ("Topographic factor Kzt", Some(body.criteria.wind_site.kzt)),
            (
                "Winter wind parameter W2",
                body.criteria.snow.winter_wind_w2,
            ),
            ("Lateral bearing", soil.lateral_bearing_pcf),
            ("Friction coefficient", soil.friction),
            ("Active pressure", soil.active_efp_pcf),
            ("At-rest pressure", soil.at_rest_efp_pcf),
            ("Passive pressure", soil.passive_efp_pcf),
            ("Soil unit weight", soil.unit_weight_pcf),
            ("Frost depth", soil.frost_depth_in),
            ("Rainfall intensity", rain.rain_intensity_in_hr),
            ("Ice thickness", rain.ice_thickness_in),
            ("Wind with ice", rain.ice_wind_mph),
        ] {
            check_entered(label, v)?;
        }
        for surface in &body.criteria.surfaces {
            for load in surface.loads.iter().flatten() {
                if load.psf.is_some_and(|v| !v.is_finite()) {
                    return Err(SesError::Invalid(format!(
                        "{} {} load is not a number",
                        surface.name,
                        load.load.label()
                    )));
                }
            }
        }

        for roof in &body.criteria.roofs {
            for (label, v) in [
                ("slope", roof.pitch),
                ("eave to ridge", roof.eave_to_ridge_ft),
                ("overhang", roof.overhang_ft),
                ("R-value", roof.r_value),
                ("Ct", roof.ct),
                ("Ce", roof.ce),
            ] {
                if v.is_some_and(|v| !v.is_finite() || v < 0.0) {
                    return Err(SesError::Invalid(format!(
                        "{} {label} must be zero or more",
                        roof.name
                    )));
                }
            }
        }
        check_building_criteria(self.graph.as_ref(), &body.criteria)?;

        let previous = self.graph.follow(&project, kinds::CRITERIA, "criteria")?;

        let revision = current.revision.saturating_add(1);
        let now = now_ms();

        // Pages auto-save every few seconds. While the same person keeps
        // editing (saves closer than SESSION_GAP_MS), update the current
        // revision in place instead of adding a history row per save.
        // Not once a calc has read it: its `calc.input` edge must keep pointing
        // at exactly the criteria it was designed for.
        if let Some(old) = previous {
            if let Some(prev) = read_criteria(self.graph.as_ref(), old)? {
                let same_session =
                    prev.author == p.person && now - prev.updated_at < crate::SESSION_GAP_MS;
                let used_by_a_run = ses_calc_store::used_as_input(self.graph.as_ref(), &old)?;
                if same_session && !used_by_a_run {
                    let rec = CriteriaRec {
                        revision,
                        code: body.criteria.code,
                        site: StoredSite::from(&body.criteria),
                        seismic: body.criteria.seismic.clone(),
                        wind_site: Some(body.criteria.wind_site.clone()),
                        wind_building: body.criteria.wind_building.clone(),
                        snow: Some(body.criteria.snow.clone()),
                        materials: body.criteria.materials.clone(),
                        adoption: body.criteria.adoption,
                        soil: body.criteria.soil.clone(),
                        rain_ice: body.criteria.rain_ice.clone(),
                        seismic_building: body.criteria.seismic_building.clone(),
                        building_numbers: body.criteria.building_criteria.numbers.clone(),
                        author: p.person,
                        updated_at: now,
                    };
                    let mut ops = vec![Op::put_record(old, &record::CriteriaBody::of(&rec))?];
                    for edge in self.graph.edges_at(&old, Some(kinds::SURFACE))? {
                        ops.push(Op::Unlink(edge.id));
                        if let Some(sid) = edge.role("surface") {
                            ops.push(Op::Delete { node: sid });
                        }
                    }
                    let surface_nodes = self.surface_ops(old, &body.criteria.surfaces, &mut ops)?;
                    drop_roof_ops(self.graph.as_ref(), &old, &mut ops)?;
                    let follows =
                        roof_ops(self.graph.as_ref(), old, &body.criteria.roofs, &mut ops)?;
                    ops.extend(stories::sync_ops(self.graph.as_ref(), project, &body.criteria.seismic_building, &surface_nodes)?);
                    drop_block_ops(self.graph.as_ref(), &old, &mut ops)?;
                    let (more, on) = self.value_ops_on(project, &body.criteria)?;
                    ops.extend(more);
                    save_building(
                        self.graph.as_ref(),
                        project,
                        old,
                        &body.criteria.building,
                        ops,
                        &follows,
                        &on,
                    )?;
                    return self.get_criteria(p, project);
                }
            }
        }

        let node = self.graph.alloc_node(spaces::ANALYSIS_CRITERIA)?;
        let rec = CriteriaRec {
            revision,
            code: body.criteria.code,
            site: StoredSite::from(&body.criteria),
            seismic: body.criteria.seismic.clone(),
            wind_site: Some(body.criteria.wind_site.clone()),
            wind_building: body.criteria.wind_building.clone(),
            snow: Some(body.criteria.snow.clone()),
            materials: body.criteria.materials.clone(),
            adoption: body.criteria.adoption,
            soil: body.criteria.soil.clone(),
            rain_ice: body.criteria.rain_ice.clone(),
            seismic_building: body.criteria.seismic_building.clone(),
                        building_numbers: body.criteria.building_criteria.numbers.clone(),
            author: p.person,
            updated_at: now,
        };

        let mut ops = vec![
            Op::put_record(node, &record::CriteriaBody::of(&rec))?,
            Op::Link(record::author_edge(node, p.person)),
        ];
        if let Some(old) = previous {
            for edge in self.graph.edges_at(&project, Some(kinds::CRITERIA))? {
                ops.push(Op::Unlink(edge.id));
            }
            ops.push(Op::Link(NewEdge::new(
                kinds::SUPERSEDES,
                vec![Endpoint::new("newer", node), Endpoint::new("older", old)],
            )));
        }
        ops.push(Op::Link(NewEdge::new(
            kinds::CRITERIA,
            vec![
                Endpoint::new("project", project),
                Endpoint::new("criteria", node),
            ],
        )));

        let surface_nodes = self.surface_ops(node, &body.criteria.surfaces, &mut ops)?;
        let follows = roof_ops(self.graph.as_ref(), node, &body.criteria.roofs, &mut ops)?;
        ops.extend(stories::sync_ops(self.graph.as_ref(), project, &body.criteria.seismic_building, &surface_nodes)?);
        let (more, on) = self.value_ops_on(project, &body.criteria)?;
        ops.extend(more);
        save_building(
            self.graph.as_ref(),
            project,
            node,
            &body.criteria.building,
            ops,
            &follows,
            &on,
        )?;
        if let Err(e) = self.activity.record(
            project,
            p.person,
            &format!("updated design criteria (rev {revision})"),
        ) {
            tracing::warn!("could not record criteria activity: {e}");
        }

        self.get_criteria(p, project)
    }

    /// Every stored copy of criteria node `node`, newest first. `skip_latest`
    /// leaves out the copy that is current. Consecutive identical copies
    /// are listed once.
    fn in_place_history(
        &self,
        node: &NodeRef,
        skip_latest: bool,
        out: &mut Vec<crate::dto::HistoryEntryDto>,
    ) -> SesResult<()> {
        // Surfaces, blocks, and roofs are separate nodes. Each copy is shown
        // with the surfaces, blocks, and roofs that commit actually had.
        // The author is not shown here; every copy of one node has the same.
        let author = self.graph.follow(node, record::AUTHOR, "person")?.unwrap_or(*node);
        let mut copies = self.graph.history_claims(node)?;
        if skip_latest {
            copies.pop();
        }
        let mut last: Option<serde_json::Value> = None;
        for claim in copies.into_iter().rev() {
            let Ok(rec) = record::decode_criteria(*node, &claim.payload).map(|c| c.view(author))
            else {
                continue;
            };
            // Every read for this copy at the commit that wrote it.
            let view = self.graph.as_of(&claim)?;
            let surfaces = load_surfaces(view.as_ref(), node)?;
            let blocks = load_blocks(view.as_ref(), node)?;
            let roofs = load_roofs(view.as_ref(), node)?;
            let updated_at = rec.updated_at;
            let revision = rec.revision;
            let mut criteria = criteria_from_rec(rec, surfaces);
            criteria.building = blocks;
            criteria.roofs = roofs;
            let mut input = serde_json::to_value(&criteria).unwrap_or(serde_json::Value::Null);
            let mut same = input.clone();
            if let Some(o) = same.as_object_mut() {
                o.remove("revision");
            }
            if last.as_ref() == Some(&same) {
                continue;
            }
            last = Some(same);
            if let Some(o) = input.as_object_mut() {
                o.insert("revision".into(), serde_json::json!(revision));
            }
            out.push(crate::dto::HistoryEntryDto {
                id: *node,
                title: format!("Revision {revision}"),
                saved_at: updated_at,
                input,
            });
        }
        Ok(())
    }

    /// The ops that make the project's shared value nodes match `criteria`
    /// (see `ses_codes::values`). Unchanged values get no op, so only the
    /// calcs linked to a value that moved go stale.
    /// Also answers the parts each value acts on, for a save that writes the
    /// building too (`save_building` links them).
    fn value_ops_on(&self, project: NodeRef, criteria: &DesignCriteria) -> SesResult<(Vec<Op>, ValuesOn)> {
        value_ops_on(self.graph.as_ref(), &*self.library()?, project, criteria)
    }

    pub fn criteria_values(
        &self,
        p: &Principal,
        project: NodeRef,
    ) -> SesResult<Vec<crate::dto::CriteriaValueDto>> {
        self.check_project_access(p, project, false)?;
        Ok(self
            .calcs
            .project_values(project)?
            .into_iter()
            .map(|e| {
                let mut dto = value_dto(self.graph.as_ref(), e.value);
                if let Some((calc, title)) = e.calc {
                    dto.calc = Some(calc);
                    dto.calc_title = title;
                }
                dto
            })
            .collect())
    }

    /// Where one criteria input goes (ADR 0062): the shared values it moves
    /// (found by nudging it, see `ses_criteria::uses`), each with what reads
    /// it along graph links, and for a building criterion the calcs linked
    /// to its pick node. The root is the input; nothing is stored.
    pub fn criteria_used_by(
        &self,
        p: &Principal,
        project: NodeRef,
        q: crate::dto::UsedByQuery,
    ) -> SesResult<ses_ports::describe::UseNode> {
        use ses_criteria::uses::{Nudge, moved, variants};
        use ses_ports::describe::UseNode;
        self.check_project_access(p, project, false)?;
        // The criteria, its surfaces, blocks, roofs, stories and picks are
        // separate nodes: read them all at one moment, so a save landing
        // halfway cannot mix two revisions on one page.
        let criteria = ses_ports::at_one_moment(self.graph.as_ref(), |g| load_criteria(g, project))?;
        let mut keys = std::collections::BTreeSet::new();
        let keys_choice = q.choices.as_deref().is_some_and(|c| !c.trim().is_empty());
        let current = q
            .field
            .as_deref()
            .and_then(|f| serde_json::to_value(&criteria).ok()?.pointer(f)?.as_f64());
        if let Some(field) = q.field.as_deref().filter(|f| f.starts_with('/')) {
            let nudge = match q.choices.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                Some(list) => Nudge::Choice(list.split(',').map(|s| s.trim().to_string()).collect()),
                None => Nudge::Number,
            };
            let base = with_frame(self.graph.as_ref(), &criteria, |f| {
                ses_criteria::criteria_values_in(&criteria, f)
            })?;
            for v in variants(&criteria, field, &nudge) {
                let other = with_frame(self.graph.as_ref(), &v, |f| ses_criteria::criteria_values_in(&v, f))?;
                keys.extend(moved(&base, &other));
            }
        }
        let mut root = UseNode {
            title: "This input".into(),
            kind: "Input".into(),
            ..UseNode::default()
        };
        if let Some(criterion) = q.pick.as_deref().filter(|c| !c.is_empty()) {
            let node = ses_codes::picks::pick_node(project, criterion);
            if let Some(pick) = ses_codes::picks::read_pick(self.graph.as_ref(), &node)? {
                let readers = self.calcs.used_by(p, node)?;
                root.children.push(UseNode {
                    node: Some(node),
                    title: pick.criterion_label.clone(),
                    kind: "Project choice".into(),
                    via: "is stored as".into(),
                    detail: pick.label.clone(),
                    children: readers,
                    ..UseNode::default()
                });
            }
        }
        let values = ses_codes::values_of(self.graph.as_ref(), &project)?;
        for v in values.into_iter().filter(|v| keys.contains(&v.key)) {
            let readers = self.calcs.used_by(p, v.node)?;
            // The input's own copy carries its number; the rest are worked
            // out from it.
            let entered = !keys_choice && current.is_some_and(|n| (n - v.value).abs() <= 1e-9 * n.abs().max(1.0));
            root.children.push(UseNode {
                node: Some(v.node),
                title: v.label.clone(),
                kind: "Shared value".into(),
                via: if entered { "is published as".into() } else { "works out".into() },
                detail: format!("{} {}", short_number(v.value), v.unit).trim().to_string(),
                children: readers,
                ..UseNode::default()
            });
        }
        // Published copies first, then what is worked out, each by title.
        root.children.sort_by(|a, b| (a.via != "is published as", &a.title).cmp(&(b.via != "is published as", &b.title)));
        Ok(root)
    }

    /// Store each surface and link it to `node`. Answers each surface id's node.
    fn surface_ops(
        &self,
        node: NodeRef,
        surfaces: &[BuildingSurface],
        ops: &mut Vec<Op>,
    ) -> SesResult<std::collections::HashMap<String, NodeRef>> {
        let mut nodes = std::collections::HashMap::new();
        for surface in surfaces {
            let sid = self.graph.alloc_node(spaces::ANALYSIS_SURFACE)?;
            nodes.insert(surface.id.clone(), sid);
            let srec = SurfaceRec {
                id: surface.id.clone(),
                name: surface.name.clone(),
                kind: surface.kind,
                dead_psf: surface.dead_psf,
                occupancy: surface.occupancy,
                live_override_psf: surface.live_override_psf,
                serves: surface.serves.clone(),
                loads: surface.loads.clone(),
            };
            ops.push(Op::put_record(sid, &record::SurfaceBody::of(&srec))?);
            ops.push(Op::Link(NewEdge::new(
                kinds::SURFACE,
                vec![
                    Endpoint::new("criteria", node),
                    Endpoint::new("surface", sid),
                ],
            )));
        }
        Ok(nodes)
    }

    pub(crate) fn load_criteria(&self, project: NodeRef) -> SesResult<DesignCriteria> {
        load_criteria(self.graph.as_ref(), project)
    }
}

/// A shared value as the screens see it, with the concept's name and the
/// symbols each code edition uses for it.
pub(crate) fn value_dto(
    graph: &dyn Graph,
    v: ses_codes::SharedValue,
) -> crate::dto::CriteriaValueDto {
    let lib = &ses_codes::LIBRARY;
    let concept_name = v
        .concept
        .as_deref()
        .and_then(|c| lib.quantity(c))
        .map(|q| q.name.to_string());
    let symbols = v
        .concept
        .as_deref()
        .map(|c| {
            lib.symbols_for(c)
                .into_iter()
                .map(|s| format!("{} {}", s.edition, s.text))
                .collect()
        })
        .unwrap_or_default();
    let cites = v
        .cites
        .iter()
        .filter_map(|n| ses_codes::document::read_provision(graph, n).ok().flatten())
        .map(|p| format!("{} {}", p.edition, p.loc))
        .collect();
    crate::dto::CriteriaValueDto {
        id: v.node,
        key: v.key,
        label: v.label,
        group: v.group,
        calc: None,
        calc_title: String::new(),
        concept: v.concept,
        concept_name,
        symbols,
        value: v.value,
        unit: v.unit,
        source: v.source,
        cites,
        version: v.version,
    }
}

/// The criteria record is rewritten on every save, with the revision screens
/// hold (ADR 0120).
pub(super) fn register_documents(docs: &ses_ports::Documents) {
    docs.register(spaces::ANALYSIS_CRITERIA, |g, node, _| {
        let Some(project) = g.follow(node, kinds::CRITERIA, "project")? else {
            return Ok(Vec::new());
        };
        let revision = read_criteria(g, *node)
            .map_err(|e| ses_ports::GraphError::Codec(e.to_string()))?
            .map_or(0, |r| r.revision);
        Ok(vec![ses_ports::Doc::project(project, crate::keys::criteria(project), revision as u64)])
    });
}
