use serde::{Deserialize, Serialize};
use ses_criteria::{
    BuildingCode, BuildingSurface, DesignCriteria, LiveLoadOccupancy, SeismicSnapshot,
    SiteCriteria, SnowCriteria, SurfaceKind, WindBuildingCriteria, WindExposure, WindSiteCriteria,
    evaluate_design_criteria, validate_seismic, validate_site, validate_snow, validate_wind_site,
};
use std::sync::Arc;

use ses_calc_store::{PortKind, PortSource, Resolved};
use ses_ports::{
    Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces,
};

use crate::dto::{CriteriaDto, SaveCriteria};
use crate::kinds;

use super::AnalysisService;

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
        }
    }

    fn legacy_wind(&self) -> WindSiteCriteria {
        WindSiteCriteria {
            wind_speed_mph: self.wind_speed_mph.unwrap_or(115.0),
            wind_exposure: self.wind_exposure.unwrap_or_default(),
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
}

fn criteria_from_rec(rec: CriteriaRec, surfaces: Vec<BuildingSurface>) -> DesignCriteria {
    let site = rec.site.site();
    let seismic = rec.seismic.or(rec.site.seismic.clone());
    let wind_site = rec.wind_site.unwrap_or_else(|| rec.site.legacy_wind());
    let snow = rec.snow.unwrap_or_else(|| rec.site.legacy_snow());
    DesignCriteria {
        revision: rec.revision,
        code: rec.code,
        site,
        seismic,
        wind_site,
        wind_building: rec.wind_building,
        snow,
        surfaces,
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
        flat_roof_psf: soft.snow.flat_roof_psf(),
        flat_roof_source: "ASCE 7-22 §7.3".into(),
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
        if let Some(s) = graph.get_json::<SurfaceRec>(&sid)? {
            surfaces.push(BuildingSurface {
                id: s.id,
                name: s.name,
                kind: s.kind,
                dead_psf: s.dead_psf,
                occupancy: s.occupancy,
                live_override_psf: s.live_override_psf,
                serves: s.serves,
            });
        }
    }
    surfaces.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(surfaces)
}

/// The current criteria of a project, or the defaults when none were saved.
pub(crate) fn load_criteria(graph: &dyn Graph, project: NodeRef) -> SesResult<DesignCriteria> {
    let Some(node) = graph.follow(&project, kinds::CRITERIA, "criteria")? else {
        return Ok(DesignCriteria::default());
    };
    let rec: CriteriaRec = graph
        .get_json(&node)?
        .ok_or_else(|| SesError::Internal("criteria node is empty".into()))?;
    let surfaces = load_surfaces(graph, &node)?;
    Ok(criteria_from_rec(rec, surfaces))
}

/// Feeds the `criteria` port of every method from the project's current
/// criteria node. The calc store draws a `calc.input` edge to that node and
/// flags the calc stale when the project moves to another one.
pub struct CriteriaSource {
    graph: Arc<dyn Graph>,
}

impl CriteriaSource {
    pub fn new(graph: Arc<dyn Graph>) -> Self {
        Self { graph }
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
        Ok(Resolved { value, node, revision })
    }

    fn current(&self, project: NodeRef) -> SesResult<Option<NodeRef>> {
        Ok(self.graph.follow(&project, kinds::CRITERIA, "criteria")?)
    }
}

impl AnalysisService {
    pub fn get_criteria(&self, p: &Principal, project: NodeRef) -> SesResult<CriteriaDto> {
        self.check_project_access(p, project, false)?;
        let criteria = self.load_criteria(project)?;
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
            let Some(rec) = self.graph.get_json::<CriteriaRec>(&older)? else {
                break;
            };
            let surfaces = load_surfaces(self.graph.as_ref(), &older)?;
            let updated_at = rec.updated_at;
            let revision = rec.revision;
            let criteria = criteria_from_rec(rec, surfaces);
            let input = serde_json::to_value(&criteria).unwrap_or(serde_json::Value::Null);
            out.push(crate::dto::HistoryEntryDto {
                id: older,
                title: format!("Revision {revision}"),
                saved_at: updated_at,
                input,
            });
            node = older;
        }
        Ok(out)
    }

    pub fn save_criteria(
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
            return Err(SesError::Invalid(
                "Ground snow must be zero or more".into(),
            ));
        }

        let previous = self
            .graph
            .follow(&project, kinds::CRITERIA, "criteria")?;

        let revision = current.revision.saturating_add(1);
        let now = now_ms();

        // Pages auto-save every few seconds. While the same person keeps
        // editing (saves closer than SESSION_GAP_MS), update the current
        // revision in place instead of adding a history row per save.
        // Not once a calc has read it: its `calc.input` edge must keep pointing
        // at exactly the criteria it was designed for.
        if let Some(old) = previous {
            if let Some(prev) = self.graph.get_json::<CriteriaRec>(&old)? {
                let same_session = prev.author == p.person
                    && now - prev.updated_at < crate::SESSION_GAP_MS;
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
                        author: p.person,
                        updated_at: now,
                    };
                    let mut ops = vec![Op::put_json(old, &rec)?];
                    for edge in self.graph.edges_at(&old, Some(kinds::SURFACE))? {
                        ops.push(Op::Unlink(edge.id));
                        if let Some(sid) = edge.role("surface") {
                            ops.push(Op::Delete { node: sid });
                        }
                    }
                    self.surface_ops(old, &body.criteria.surfaces, &mut ops)?;
                    self.graph.apply(ops)?;
                    self.changes
                        .changed(&crate::keys::criteria(project), revision as u64);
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
            author: p.person,
            updated_at: now,
        };

        let mut ops = vec![Op::put_json(node, &rec)?];
        if let Some(old) = previous {
            for edge in self.graph.edges_at(&project, Some(kinds::CRITERIA))? {
                ops.push(Op::Unlink(edge.id));
            }
            ops.push(Op::Link(NewEdge::new(
                kinds::SUPERSEDES,
                vec![
                    Endpoint::new("newer", node),
                    Endpoint::new("older", old),
                ],
            )));
        }
        ops.push(Op::Link(NewEdge::new(
            kinds::CRITERIA,
            vec![
                Endpoint::new("project", project),
                Endpoint::new("criteria", node),
            ],
        )));

        self.surface_ops(node, &body.criteria.surfaces, &mut ops)?;

        self.graph.apply(ops)?;
        if let Err(e) = self.activity.record(
            project,
            p.person,
            &format!("updated design criteria (rev {revision})"),
        ) {
            tracing::warn!("could not record criteria activity: {e}");
        }
        self.changes
            .changed(&crate::keys::criteria(project), revision as u64);

        self.get_criteria(p, project)
    }

    /// Store each surface and link it to `node`.
    fn surface_ops(
        &self,
        node: NodeRef,
        surfaces: &[BuildingSurface],
        ops: &mut Vec<Op>,
    ) -> SesResult<()> {
        for surface in surfaces {
            let sid = self.graph.alloc_node(spaces::ANALYSIS_SURFACE)?;
            let srec = SurfaceRec {
                id: surface.id.clone(),
                name: surface.name.clone(),
                kind: surface.kind,
                dead_psf: surface.dead_psf,
                occupancy: surface.occupancy,
                live_override_psf: surface.live_override_psf,
                serves: surface.serves.clone(),
            };
            ops.push(Op::put_json(sid, &srec)?);
            ops.push(Op::Link(NewEdge::new(
                kinds::SURFACE,
                vec![
                    Endpoint::new("criteria", node),
                    Endpoint::new("surface", sid),
                ],
            )));
        }
        Ok(())
    }

    pub(crate) fn load_criteria(&self, project: NodeRef) -> SesResult<DesignCriteria> {
        load_criteria(self.graph.as_ref(), project)
    }
}
