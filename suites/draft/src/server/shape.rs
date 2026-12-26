//! The roofs, walls and floors of the drawn model, for the sizes that wind,
//! snow and seismic read (ADR 0218). Read each time, never stored.

use std::sync::Arc;

use ses_criteria::parts::drawn::{DrawnFloor, DrawnRoof, DrawnShape, DrawnWall, Slope};
use ses_criteria::{Axis, RoofForm};
use ses_ports::{Graph, NodeRef, Principal, SesError, SesResult, ShapeSource};
use ses_system::{Made, Pose, Side, ValueOf};
use ses_system_store::{library, protos};

use super::{DraftService, propose};
use crate::drawn::{self, LEVEL, MODEL};
use crate::scan::takedown::{is_floor, is_wall};

const Q_FT: f64 = ses_units::length::Q_PER_IN as f64 * 12.0;
/// Lower than this it is a stem, a curb or a rail, not a storey's wall, ft.
const STOREY_FT: f64 = 4.0;

pub struct DrawnShapes(Arc<dyn Graph>);

impl DrawnShapes {
    pub fn new(graph: Arc<dyn Graph>) -> Self {
        Self(graph)
    }

    pub fn read(&self, project: NodeRef) -> SesResult<Option<DrawnShape>> {
        let graph = self.0.as_ref();
        let nobody = Principal { person: NodeRef::new(ses_ports::spaces::PERSON.id, 0), name: String::new(), email: String::new(), roles: Vec::new() };
        let saved = ses_system_store::Store::trusted(graph).load(&nobody, project)?;
        let Some(root) = DraftService::model_id(&saved) else { return Ok(None) };
        let sub = drawn::sub_model(&saved.model, &root);
        let solved = ses_system::solve(&sub, &super::drawn::kinds_in(graph));
        let mut lib = None;
        let mut out = DrawnShape::default();
        for (i, t) in sub.things.iter().enumerate() {
            let k = t.kind.as_str();
            let roof = k.split('/').next() == Some("roof");
            if k == LEVEL || k == MODEL || !(roof || is_wall(t) || is_floor(t)) {
                continue;
            }
            let (Some(pose), Some(body)) = (solved.poses.get(i), solved.bodies.get(i)) else { continue };
            let (lo, hi) = drawn::world_box(pose, [0.0; 3], body.sizes().map(|l| l.quanta() as f64));
            let (lo, hi) = (lo.map(|v| v / Q_FT), hi.map(|v| v / Q_FT));
            let plan = [lo[0], lo[1], hi[0], hi[1]];
            let unchecked = t.props.get(propose::PROPOSED).is_some_and(|s| s == propose::status_word(crate::scan::Status::Unchecked));
            out.unchecked += usize::from(unchecked);
            if is_wall(t) {
                if hi[2] - lo[2] >= STOREY_FT {
                    out.walls.push(DrawnWall { plan, bottom: lo[2], top: hi[2] });
                }
                continue;
            }
            if !roof {
                out.floors.push(DrawnFloor { plan, bottom: lo[2], top: hi[2] });
                continue;
            }
            let slope = match t.id.as_str().parse::<NodeRef>().ok().map(|n| Ok::<_, SesError>((n, protos::made_from(graph, n)?))).transpose()? {
                Some((node, Some(from))) => {
                    let protos = &match &mut lib {
                        Some(l) => l,
                        none => none.insert(library::library(graph, project)?),
                    }
                    .protos;
                    match protos.resolve(&library::base(&from.proto)) {
                        Ok(r) if drawn::roof::is_sloped(&r) => {
                            let values = ses_system::values_in(&r, &protos::overrides(graph, node)?, Some(body.sizes()));
                            slope_of(&values, &drawn::members(&r, &values, body).0, pose, plan)
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
            out.roofs.push(DrawnRoof { id: t.id.as_str().to_string(), name: t.name.clone(), plan, bottom: lo[2], slope });
        }
        Ok(Some(out))
    }
}

impl ShapeSource for DrawnShapes {
    fn shape(&self, project: NodeRef) -> SesResult<Option<serde_json::Value>> {
        let json = |s| serde_json::to_value(s).map_err(|e| SesError::Internal(format!("the drawn shape did not serialize: {e}")));
        self.read(project)?.map(json).transpose()
    }
}

/// The shape of a roof from the ways its rafters or top chords run down, so
/// a new kind of roof in the library needs nothing here: one way is a single
/// slope, two a gable, more a hip.
fn slope_of(values: &[ValueOf], made: &[Made], pose: &Pose, plan: [f64; 4]) -> Option<Slope> {
    let v = |n: &str| values.iter().find(|x| x.name == n).and_then(ValueOf::number);
    let pitch = v("pitch").filter(|p| *p > 0.0)?;
    // South, north, west, east.
    let mut down = [false; 4];
    for line in made.iter().filter_map(|m| m.line.as_ref()).filter(|l| l.plumb && l.side == Side::Below) {
        let at = |p: &[ses_units::Length; 3]| {
            let p = p.map(|l| l.quanta() as f64);
            drawn::world_box(pose, p, p).0
        };
        let (a, b) = (at(&line.from), at(&line.to));
        let (hi, lo) = if a[2] >= b[2] { (a, b) } else { (b, a) };
        let run = [lo[0] - hi[0], lo[1] - hi[1]];
        let k = usize::from(run[1].abs() > run[0].abs());
        // Not a hip rafter's corner to corner, nor a web of another slope.
        if run[1 - k].abs() > run[k].abs() * 0.01 || ((hi[2] - lo[2]) / run[k].abs() - pitch / 12.0).abs() > 0.01 * pitch {
            continue;
        }
        down[(1 - k) * 2 + usize::from(run[k] > 0.0)] = true;
    }
    let [south, north, west, east] = down;
    let long = if plan[2] - plan[0] >= plan[3] - plan[1] { Axis::X } else { Axis::Y };
    let (form, ridge, reversed) = match down.iter().filter(|d| **d).count() {
        0 => return None,
        // The high edge is across from where it runs down to.
        1 => (RoofForm::Mono, if south || north { Axis::X } else { Axis::Y }, north || east),
        2 if south && north => (RoofForm::Gable, Axis::X, false),
        2 if west && east => (RoofForm::Gable, Axis::Y, false),
        _ => (RoofForm::Hip, long, false),
    };
    let ft = |n: &str| v(n).unwrap_or(0.0).max(0.0) / 12.0;
    Some(Slope { form, pitch, ridge, reversed, heel: ft("heel"), eave: ft("overhang"), rake: ft("rake") })
}
