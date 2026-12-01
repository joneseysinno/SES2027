use serde::{Deserialize, Serialize};
use ses_criteria::{
    BuildingCode, BuildingSurface, DesignCriteria, LiveLoadOccupancy, SiteCriteria, SurfaceKind,
    evaluate_design_criteria,
};
use ses_ports::{
    Endpoint, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces,
};

use crate::dto::{CriteriaDto, SaveCriteria};
use crate::kinds;

use super::AnalysisService;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CriteriaRec {
    revision: u32,
    #[serde(default)]
    code: BuildingCode,
    site: SiteCriteria,
    author: NodeRef,
    updated_at: i64,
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

impl AnalysisService {
    pub fn get_criteria(&self, p: &Principal, project: NodeRef) -> SesResult<CriteriaDto> {
        self.check_project_access(p, project, false)?;
        let criteria = self.load_criteria(project)?;
        let sheet = evaluate_design_criteria(&criteria).map_err(|e| SesError::Invalid(e.to_string()))?;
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
        // Skip the current node; walk older supersedes.
        loop {
            let Some(older) = self.graph.follow(&node, kinds::SUPERSEDES, "older")? else {
                break;
            };
            let Some(rec) = self.graph.get_json::<CriteriaRec>(&older)? else {
                break;
            };
            let mut surfaces = Vec::new();
            for edge in self.graph.edges_at(&older, Some(kinds::SURFACE))? {
                let Some(sid) = edge.role("surface") else {
                    continue;
                };
                if let Some(s) = self.graph.get_json::<SurfaceRec>(&sid)? {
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
            let criteria = DesignCriteria {
                revision: rec.revision,
                code: rec.code,
                site: rec.site,
                surfaces,
            };
            let input = serde_json::to_value(&criteria).unwrap_or(serde_json::Value::Null);
            out.push(crate::dto::HistoryEntryDto {
                id: older,
                title: format!("Revision {}", rec.revision),
                saved_at: rec.updated_at,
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

        evaluate_design_criteria(&body.criteria)
            .map_err(|e| SesError::Invalid(e.to_string()))?;

        let previous = self
            .graph
            .follow(&project, kinds::CRITERIA, "criteria")?;

        let revision = current.revision.saturating_add(1);
        let node = self.graph.alloc_node(spaces::ANALYSIS_CRITERIA)?;
        let rec = CriteriaRec {
            revision,
            code: body.criteria.code,
            site: body.criteria.site.clone(),
            author: p.person,
            updated_at: now_ms(),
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

        for surface in &body.criteria.surfaces {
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

        self.graph.apply(ops)?;
        if let Err(e) = self.activity.record(
            project,
            p.person,
            &format!("updated design criteria (rev {revision})"),
        ) {
            tracing::warn!("could not record criteria activity: {e}");
        }

        self.get_criteria(p, project)
    }

    pub(crate) fn load_criteria(&self, project: NodeRef) -> SesResult<DesignCriteria> {
        let Some(node) = self.graph.follow(&project, kinds::CRITERIA, "criteria")? else {
            return Ok(DesignCriteria::default());
        };
        let rec: CriteriaRec = self
            .graph
            .get_json(&node)?
            .ok_or_else(|| SesError::Internal("criteria node is empty".into()))?;
        let mut surfaces = Vec::new();
        for edge in self.graph.edges_at(&node, Some(kinds::SURFACE))? {
            let Some(sid) = edge.role("surface") else {
                continue;
            };
            if let Some(s) = self.graph.get_json::<SurfaceRec>(&sid)? {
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
        Ok(DesignCriteria {
            revision: rec.revision,
            code: rec.code,
            site: rec.site,
            surfaces,
        })
    }

    pub(crate) fn criteria_node(&self, project: NodeRef) -> SesResult<Option<NodeRef>> {
        Ok(self.graph.follow(&project, kinds::CRITERIA, "criteria")?)
    }
}
