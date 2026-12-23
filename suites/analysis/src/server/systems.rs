//! Everything in the project's bearing and lateral systems, with the
//! checks each thing has for that system (ADR 0144). The drafting suite
//! owns the systems; a check covers a thing by its `check.of` edge.

use std::collections::BTreeMap;

use ses_ports::{NodeRef, Principal, SesResult, SystemFunction};

use super::AnalysisService;
use crate::dto::{SystemCheckDto, SystemDto, SystemThingDto};

/// The system a method's check is about: a shear wall check says nothing
/// about the wall's gravity load, so it never counts for bearing. `None`
/// for a method nobody has placed, which shows under both.
fn about(method: &str) -> Option<SystemFunction> {
    match method {
        "wood_shearwall" | "wood_diaphragm" | "wood.shear_transfer" | "concrete.special_shearwall" => Some(SystemFunction::Lateral),
        "beam" | "wood.beam" | "concrete.beam" | "column" | "wood.column" | "concrete.column" | "wall_stud" | "floor_joist"
        | "foundation" | "crane_pad_bearing" | "retaining_wall" => Some(SystemFunction::Bearing),
        _ => None,
    }
}

impl AnalysisService {
    pub fn systems(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<SystemDto>> {
        // Listing the runs also checks that this person may see the project.
        let mut checks: BTreeMap<NodeRef, (Option<SystemFunction>, SystemCheckDto)> = BTreeMap::new();
        for c in self.calcs.list(p, project)? {
            let said = SystemCheckDto { id: c.id, title: c.title, method_name: c.method_name, passes: c.passes, stale: c.stale };
            checks.insert(c.id, (about(&c.method), said));
        }
        let mut out = Vec::new();
        for s in self.systems.systems(project)? {
            let mut things = Vec::new();
            for t in s.things {
                let edges = self.graph.edges_at(&t.thing, Some(ses_calc_store::kinds::CHECK_OF))?;
                let mut mine: Vec<SystemCheckDto> = Vec::new();
                for check in edges.iter().filter_map(|e| e.role("check")) {
                    if let Some((f, said)) = checks.get(&check)
                        && f.is_none_or(|f| f == s.function)
                        && !mine.iter().any(|m| m.id == check)
                    {
                        mine.push(said.clone());
                    }
                }
                mine.sort_by_key(|c| c.id);
                things.push(SystemThingDto { thing: t.thing, name: t.name, kind: t.kind, checks: mine });
            }
            out.push(SystemDto { function: s.function, things });
        }
        Ok(out)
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

    /// A new method fails here until someone says which system it is about.
    #[test]
    fn every_method_is_about_a_system() {
        let unplaced: Vec<String> = ses_calcs::registry().infos().into_iter().map(|m| m.id).filter(|m| about(m).is_none() && !CRITERIA.contains(&m.as_str())).collect();
        assert!(unplaced.is_empty(), "say which system these are about: {unplaced:?}");
    }
}
