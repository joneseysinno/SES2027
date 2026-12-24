//! What a built set's members carry, for the sheets that check them (ADR
//! 0164). The calc store reads things through this: sizes as the system
//! store answers them, and `carried.*` worked out from the drawing.

use std::collections::BTreeSet;
use std::sync::Arc;

use ses_calc::loads::{CaseAmount, TypedLoad, source_building};
use ses_ports::{BuildingSource, FlowEdge, Graph, NodeRef, Principal, SesError, SesResult, Slot, Supplied, SurfaceLoads, ThingAbout, ThingRead, ThingReader};
use ses_system::{Model, ThingId};
use ses_system_store::{Store, SystemGraph};

use crate::drawn::sub_model;
use crate::scan::TAKEOFF_KIND;
use crate::scan::takedown::{self, Carried, Takedown};

/// `carried.beam/span_ft`, `carried.beam/loads`, `carried.post/areas`,
/// `carried.wall/areas`.
const PREFIX: &str = "carried.";

pub struct DrawnLoads {
    graph: Arc<dyn Graph>,
    things: SystemGraph,
    building: Arc<dyn BuildingSource>,
}

impl DrawnLoads {
    pub fn new(graph: Arc<dyn Graph>, building: Arc<dyn BuildingSource>) -> Self {
        Self { things: SystemGraph::new(graph.clone(), "drafting"), graph, building }
    }

    fn load(&self, project: NodeRef) -> SesResult<ses_system_store::Saved> {
        let nobody = Principal { person: NodeRef::new(ses_ports::spaces::PERSON.id, 0), name: String::new(), email: String::new(), roles: Vec::new() };
        Store::trusted(self.graph.as_ref()).load(&nobody, project)
    }

    /// The openings drawn in `walls`. One sheet can only read them for
    /// walls that have the same ones: no wall of several is the worst.
    fn openings(&self, walls: &[NodeRef]) -> SesResult<Supplied> {
        let Some(first) = walls.first() else { return Err(SesError::Invalid("This sheet checks no wall.".into())) };
        let model = self.load(self.things.project_of(*first)?)?.model;
        let of = |n: &NodeRef| -> Vec<[f64; 4]> {
            crate::drawn::openings::in_wall(&model, &ThingId::new(n.to_string()))
                .iter()
                .map(|o| [o.x[0], o.x[1] - o.x[0], o.z[0], o.z[1] - o.z[0]].map(|l| l.to_in_f64() / 12.0))
                .collect()
        };
        let own = of(first);
        if walls[1..].iter().any(|w| of(w) != own) {
            return Err(SesError::Invalid("The walls on this sheet have different openings. Give each its own sheet.".into()));
        }
        let rows = own.iter().map(|[x, w, s, h]| serde_json::json!({ "x_ft": x, "width_ft": w, "sill_ft": s, "height_ft": h })).collect();
        // Each wall's record says what openings it has, so this is enough
        // to know when one changes.
        Ok(Supplied { value: serde_json::Value::Array(rows), from: walls.to_vec() })
    }
}

/// The built set `things` are in, on its own.
fn takeoff_of(model: &Model, thing: &ThingId) -> SesResult<Model> {
    let mut at = model.get(thing);
    while let Some(t) = at {
        if t.kind.as_str() == TAKEOFF_KIND {
            return Ok(sub_model(model, &t.id));
        }
        at = t.parent.as_ref().and_then(|p| model.get(p));
    }
    Err(SesError::Invalid("What this member carries is read from a built drawing set, and it is not in one.".into()))
}

/// A row that takes its psf from the criteria surface of its kind, and says
/// so. With no such surface the row carries nothing yet.
fn row(label: String, kind: &str, width_ft: f64, surfaces: &[SurfaceLoads]) -> TypedLoad {
    let s = takedown::surface(surfaces, kind);
    TypedLoad {
        label,
        source: s.map(|_| source_building().to_string()).unwrap_or_default(),
        surface_id: s.map(|s| s.id.clone()).unwrap_or_default(),
        drawn: true,
        width_ft: (width_ft * 100.0).round() / 100.0,
        cases: s.map(|s| s.psf.iter().map(|(c, v)| CaseAmount::new(c, *v, "psf")).collect()).unwrap_or_else(|| vec![CaseAmount::new("dead", 0.0, "psf")]),
        ..Default::default()
    }
}

fn beam_rows(c: &Carried, surfaces: &[SurfaceLoads]) -> Vec<TypedLoad> {
    c.strips
        .iter()
        .map(|s| {
            let whole = s.from < 0.01 && s.to > c.span - 0.01;
            let mut r = row(s.label.clone(), s.surface, s.width, surfaces);
            if !whole {
                (r.from_ft, r.to_ft) = (Some(s.from), Some(s.to));
            }
            r
        })
        .collect()
}

fn nodes(ids: &BTreeSet<ThingId>) -> SesResult<Vec<NodeRef>> {
    ids.iter().map(|t| t.as_str().parse().map_err(|_| SesError::Internal(format!("{t} is not a node")))).collect()
}

impl ThingReader for DrawnLoads {
    fn supply(&self, things: &[NodeRef], reading: &str) -> SesResult<Option<Supplied>> {
        if reading == ses_ports::OPENINGS {
            return self.openings(things).map(Some);
        }
        let Some(what) = reading.strip_prefix(PREFIX) else { return Ok(None) };
        let Some(first) = things.first() else { return Ok(None) };
        let project = self.things.project_of(*first)?;
        let saved = self.load(project)?;
        let sub = takeoff_of(&saved.model, &ThingId::new(first.to_string()))?;
        let lib = ses_system::load(self.graph.as_ref()).ok().filter(|l| !l.kinds.is_empty()).or_else(|| ses_system::builtin().ok()).unwrap_or_else(|| ses_system::Library::new(Vec::new()));
        let t = Takedown::new(&sub, &ses_system::solve(&sub, &lib));
        let surfaces = self.building.surface_loads(project)?;
        let ids = things.iter().map(|n| ThingId::new(n.to_string()));
        let json = |v: Vec<TypedLoad>| serde_json::to_value(v).map_err(|e| SesError::Internal(e.to_string()));
        let gone = || SesError::Invalid("None of the members on this sheet can be found in the drawing.".into());
        let (value, from) = match what {
            "beam/span_ft" | "beam/loads" => {
                let places: Vec<Carried> = ids.filter_map(|i| t.beam(&i)).collect();
                let c = takedown::worst(&places, &surfaces).ok_or_else(gone)?;
                let v = if what == "beam/loads" { json(beam_rows(&c, &surfaces))? } else { serde_json::Value::from((c.span * 1000.0).round() / 1000.0) };
                (v, c.from)
            }
            "post/areas" => {
                let all: Vec<_> = ids.filter_map(|i| t.post(&i)).collect();
                let from = all.iter().flat_map(|p| p.1.iter().cloned()).collect();
                let (patches, _) = all.into_iter().max_by(|a, b| takedown::patches(&a.0, &surfaces).total_cmp(&takedown::patches(&b.0, &surfaces))).ok_or_else(gone)?;
                let rows = patches.into_iter().map(|p| TypedLoad { height_ft: Some((p.length * 100.0).round() / 100.0), ..row(p.label, p.surface, p.width, &surfaces) }).collect();
                (json(rows)?, from)
            }
            "wall/areas" => {
                let weigh = |s: &[takedown::Strip]| takedown::weight(s, &surfaces);
                let all: Vec<Carried> = ids.filter_map(|i| t.under_wall(&i, &weigh)).collect();
                let from = all.iter().flat_map(|c| c.from.iter().cloned()).collect();
                let c = all.into_iter().max_by(|a, b| weigh(&a.strips).total_cmp(&weigh(&b.strips))).ok_or_else(gone)?;
                (json(c.strips.iter().map(|s| row(s.label.clone(), s.surface, s.width, &surfaces)).collect())?, from)
            }
            _ => return Err(SesError::Invalid(format!("\"{reading}\" is not something the drawing works out"))),
        };
        Ok(Some(Supplied { value, from: nodes(&from)? }))
    }

    fn read(&self, thing: NodeRef, reading: &str) -> SesResult<ThingRead> {
        self.things.read(thing, reading)
    }
    fn expected(&self, project: NodeRef) -> SesResult<Vec<(NodeRef, String, String)>> {
        self.things.expected(project)
    }
    fn slots(&self, project: NodeRef) -> SesResult<Vec<Slot>> {
        self.things.slots(project)
    }
    fn about(&self, project: NodeRef) -> SesResult<Vec<ThingAbout>> {
        self.things.about(project)
    }
    fn project_of(&self, thing: NodeRef) -> SesResult<NodeRef> {
        self.things.project_of(thing)
    }
    fn flows(&self, project: NodeRef) -> SesResult<Vec<FlowEdge>> {
        self.things.flows(project)
    }
}
