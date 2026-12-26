//! Everything in the project's systems, with the
//! checks each thing has for that system (ADR 0144). The drafting suite
//! owns the systems; a check covers a thing by its `check.of` edge.

use std::collections::{BTreeMap, BTreeSet};

use ses_criteria::parts::drawn::DrawnShape;
use ses_ports::{NodeRef, Principal, SesError, SesResult, SystemFunction, WallChecks};

use super::{AnalysisService, walls};
use crate::dto::{StartedChecksDto, SystemCheckDto, SystemDto, SystemThingDto};

/// The system a method's check is about: a shear wall check says nothing
/// about the wall's gravity load, so it never counts for bearing. `None`
/// for a method that is about both, or that nobody has placed: it shows under
/// both.
fn about(method: &str) -> Option<SystemFunction> {
    match method {
        "wood_shearwall" | "wood_diaphragm" | "wood.shear_transfer" | "concrete.special_shearwall" => Some(SystemFunction::lateral()),
        "beam" | "wood.beam" | "concrete.beam" | "column" | "wood.column" | "concrete.column" | "wall_stud" | "floor_joist"
        | "wood.roof_framing" | "foundation" | "crane_pad_bearing" | "retaining_wall" => Some(SystemFunction::bearing()),
        _ => None,
    }
}

impl AnalysisService {
    /// What is drawn in the 3D model that the building's sizes can be read
    /// from (ADR 0218); empty when nothing is.
    pub fn drawn_shape(&self, p: &Principal, project: NodeRef) -> SesResult<DrawnShape> {
        self.check_project_access(p, project, false)?;
        let Some(json) = self.shapes.shape(project)? else { return Ok(DrawnShape::default()) };
        serde_json::from_value(json).map_err(|e| SesError::Internal(format!("the drawn shape could not be read: {e}")))
    }

    pub fn systems(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<SystemDto>> {
        // Listing the runs also checks that this person may see the project.
        let mut checks: BTreeMap<NodeRef, (Option<SystemFunction>, SystemCheckDto)> = BTreeMap::new();
        for c in self.calcs.list(p, project)? {
            let said = SystemCheckDto { id: c.id, title: c.title, method_name: c.method_name, passes: c.passes, stale: c.stale, not_ready: None };
            checks.insert(c.id, (about(&c.method), said));
        }
        // What a wall is made of says which method checks it, so a concrete
        // wall is never offered a wood sheet.
        let wood: BTreeSet<NodeRef> = self.calcs.slots(p, project)?.into_iter().filter(|s| s.method == walls::METHOD).map(|s| s.thing).collect();
        let mut out = Vec::new();
        for s in self.systems.systems(project)? {
            let mut things = Vec::new();
            for t in s.things {
                let edges = self.graph.edges_at(&t.thing, Some(ses_calc_store::kinds::CHECK_OF))?;
                let mut mine: Vec<SystemCheckDto> = Vec::new();
                for check in edges.iter().filter_map(|e| e.role("check")) {
                    if let Some((f, said)) = checks.get(&check)
                        && f.as_ref().is_none_or(|f| *f == s.like)
                        && !mine.iter().any(|m| m.id == check)
                    {
                        mine.push(said.clone());
                    }
                }
                mine.sort_by_key(|c| c.id);
                if s.like == SystemFunction::lateral() && !mine.is_empty() {
                    for w in self.checks(t.thing)? {
                        if let Some(c) = mine.iter_mut().find(|c| c.id == w.sheet) {
                            c.not_ready = w.not_ready;
                        }
                    }
                }
                let can_start = s.like == SystemFunction::lateral() && mine.is_empty() && wood.contains(&t.thing);
                things.push(SystemThingDto { thing: t.thing, name: t.name, kind: t.kind, checks: mine, can_start });
            }
            out.push(SystemDto { function: s.function, name: s.name, about: s.about, things });
        }
        Ok(out)
    }

    /// A shear wall sheet of its own for every wood wall in the lateral
    /// system that has no lateral check (ADR 0147). Pressing it again only
    /// starts what is still missing.
    pub fn start_lateral_checks(&self, p: &Principal, project: NodeRef) -> SesResult<StartedChecksDto> {
        let mut sheets = Vec::new();
        // A wall may be in more than one system that works as lateral.
        let mut started = BTreeSet::new();
        for s in self.systems(p, project)? {
            for t in s.things.iter().filter(|t| t.can_start && started.insert(t.thing)) {
                sheets.push(self.start(p, project, t.thing, &t.name)?);
            }
        }
        Ok(StartedChecksDto { sheets })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// These work out the project's loads; none of them checks a thing.
    const CRITERIA: &[&str] = &[
        "site_criteria", "building_criteria", "building_geometry", "seismic_building", "seismic_criteria", "snow_criteria",
        "wind_site_criteria", "wind_building_criteria", "wind_cc_criteria", "building_loads", "design_criteria",
    ];

    /// A joint can be a post cap or a drag strap, so it shows under both.
    const BOTH: &[&str] = &["wood.connection"];

    /// A new method fails here until someone says which system it is about.
    #[test]
    fn every_method_is_about_a_system() {
        let unplaced: Vec<String> = ses_calcs::registry().infos().into_iter().map(|m| m.id).filter(|m| about(m).is_none() && !CRITERIA.contains(&m.as_str()) && !BOTH.contains(&m.as_str())).collect();
        assert!(unplaced.is_empty(), "say which system these are about: {unplaced:?}");
    }
}
