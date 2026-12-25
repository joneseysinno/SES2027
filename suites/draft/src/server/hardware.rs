//! The makers' connectors in the drawn model (ADR 0135): for each joined
//! detail that names one, where it sits, what it holds and what is wrong.

use std::collections::BTreeMap;

use ses_hardware::{Site, Table};
use ses_ports::{NodeRef, SesResult};
use ses_system::{Pose, ValueOf};
use ses_system_store::protos;

use super::DraftService;
use crate::drawn::hardware::{self, Laid, Material, Spot, Under, Wall};
use crate::dto::{CornersDto, HardwareDto, UpliftFromDto};

pub(super) struct Placed {
    /// The wall it is laid on, by thing id.
    pub wall: String,
    pub said: HardwareDto,
    pub laid: Laid,
}

const Q: f64 = ses_units::length::Q_PER_IN as f64;

fn number(values: &[ValueOf], name: &str) -> Option<f64> {
    values.iter().find(|v| v.name == name).and_then(ValueOf::number)
}

/// A box in the model's frame (quanta) in a thing's own, in inches. Poses
/// turn by quarter turns, so it stays a box.
pub(super) fn seen_from(pose: &Pose, (lo, hi): ([f64; 3], [f64; 3])) -> ([f64; 3], [f64; 3]) {
    let own = |p: [f64; 3]| -> [f64; 3] {
        let d = [0, 1, 2].map(|i| p[i] - pose.pos[i] as f64);
        [0, 1, 2].map(|k| (0..3).map(|i| pose.rot[k][i] as f64 * d[i]).sum::<f64>() / Q)
    };
    let (a, b) = (own(lo), own(hi));
    ([0, 1, 2].map(|i| a[i].min(b[i])), [0, 1, 2].map(|i| a[i].max(b[i])))
}

/// A wood wall of this size, with its studs and plates.
fn framed(size: [f64; 3], values: &[ValueOf]) -> Wall {
    let stud = values
        .iter()
        .find(|v| v.name == "stud")
        .and_then(|v| crate::drawn::section_size(&v.text))
        .map(|(_, d)| d.to_in_f64())
        .unwrap_or(size[1]);
    Wall { size, stud, plate: number(values, "plate").unwrap_or(1.5) }
}

/// The corner straps of the model's force-transfer walls (ADR 0165).
#[derive(Default)]
pub(super) struct Corners {
    /// By wall.
    pub walls: BTreeMap<String, (CornersDto, crate::drawn::corners::Laid)>,
    /// What each wood wall's own check says of it, by wall.
    pub parts: BTreeMap<String, UpliftFromDto>,
    /// Any wall here has a shear wall check.
    pub checked: bool,
}

/// One thing under or beside a wall, in the model's frame.
struct Stands {
    world: ([f64; 3], [f64; 3]),
    made: Material,
}

impl DraftService {
    /// A detail kept from before its maker's table (ADR 0135) has no value
    /// for the post, the wood or the uplift. One set on a place is first
    /// given to the project's copy of the detail, saying what was assumed.
    pub(super) fn give_connector_values(&self, project: NodeRef, thing: &str, set: &[(String, Option<String>)]) -> SesResult<()> {
        let Ok(node) = thing.parse::<NodeRef>() else { return Ok(()) };
        let Some(made) = self.made_from(node)? else { return Ok(()) };
        let r = self.protos_of(project)?.resolve(&made.proto).map_err(ses_ports::SesError::Invalid)?;
        if Table::of_values(r.params.iter().map(|p| p.item.name.as_str())).is_none() {
            return Ok(());
        }
        for (name, _) in set.iter().filter(|(n, _)| r.param(n).is_none()) {
            if let Some(text) = ses_hardware::unsaid(name) {
                let edit = ses_system::bigraph::Edit::AddValue { name: name.clone(), text: text.into() };
                ses_system_store::library::edit(self.graph.as_ref(), project, &made.proto, &edit)?;
            }
        }
        Ok(())
    }

    pub(super) fn corners_of(&self, project: NodeRef, sub: &ses_system::Model, solved: &ses_system::Solved) -> SesResult<Corners> {
        let (all, kinds) = (self.protos_of(project)?, self.kind_library());
        let (wall_kind, foot) = (ses_system::KindRef::new("wall"), ses_system::KindRef::new("port/wood-bottom"));
        let mut checks = super::uplift::Checks::new(self, sub, solved, Vec::new());
        let mut out = Corners::default();
        for (i, t) in sub.things.iter().enumerate().filter(|(_, t)| kinds.is_a(&t.kind, &wall_kind)) {
            let Ok(node) = t.id.as_str().parse::<NodeRef>() else { continue };
            let Some(made) = self.made_from(node)? else { continue };
            let Ok(r) = all.resolve(&made.proto) else { continue };
            if !r.ports.iter().any(|p| kinds.is_a(&p.item.kind, &foot)) {
                continue;
            }
            let wall = framed(checks.size(i), &self.values_in(&r, node, None)?);
            let (checked, corners) = checks.corners(i, &wall);
            out.checked |= checked;
            out.parts.insert(t.id.as_str().to_string(), checks.own(i));
            if let Some(c) = corners {
                out.walls.insert(t.id.as_str().to_string(), c);
            }
        }
        Ok(out)
    }

    pub(super) fn hardware_of(&self, project: NodeRef, sub: &ses_system::Model, solved: &ses_system::Solved) -> SesResult<Vec<Placed>> {
        let all = self.protos_of(project)?;
        // The details that name a connector, first: most models have none.
        let mut details = Vec::new();
        for t in sub.things.iter().filter(|t| t.kind.as_str().starts_with("connection")) {
            let Ok(node) = t.id.as_str().parse::<NodeRef>() else { continue };
            let Some(made) = self.made_from(node)? else { continue };
            let Ok(r) = all.resolve(&made.proto) else { continue };
            let Some(table) = Table::of_values(r.params.iter().map(|p| p.item.name.as_str())) else { continue };
            details.push((node, made.proto.as_str().to_string(), table, self.values_in(&r, node, None)?));
        }
        if details.is_empty() {
            return Ok(Vec::new());
        }
        let kinds = self.kind_library();
        let mut stands: Vec<Stands> = Vec::new();
        let mut walls: BTreeMap<String, (usize, Vec<ValueOf>)> = BTreeMap::new();
        // Walls of any make: one above may still be a generic box.
        let mut every = Vec::new();
        let wall_kind = ses_system::KindRef::new("wall");
        for (i, t) in sub.things.iter().enumerate() {
            let Ok(node) = t.id.as_str().parse::<NodeRef>() else { continue };
            let Some(made) = self.made_from(node)? else { continue };
            let Ok(r) = all.resolve(&made.proto) else { continue };
            let (Some(pose), false) = (solved.poses.get(i), r.is_connection()) else { continue };
            if kinds.is_a(&t.kind, &wall_kind) {
                every.push(i);
            }
            let has = |kind: &str| r.ports.iter().any(|p| kinds.is_a(&p.item.kind, &ses_system::KindRef::new(kind)));
            let values = self.values_in(&r, node, None)?;
            let made = if has("port/wood-top") {
                Some(Material::Wood { plates: number(&values, "top_plates").unwrap_or(2.0) * number(&values, "plate").unwrap_or(1.5) })
            } else if has("port/concrete-top") || has("port/foundation-top") {
                Some(Material::Concrete { foam: number(&values, "foam").unwrap_or(0.0) })
            } else if has("port/plane-top") {
                Some(Material::Floor)
            } else {
                None
            };
            if let Some(made) = made {
                let size = solved.bodies.get(i).unwrap_or(&t.body).sizes().map(|l| l.quanta() as f64);
                stands.push(Stands { world: crate::drawn::world_box(pose, [0.0; 3], size), made });
            }
            if has("port/wood-bottom") {
                walls.insert(t.id.as_str().to_string(), (i, values));
            }
        }
        let mut checks = super::uplift::Checks::new(self, sub, solved, every);
        let mut out = Vec::new();
        for (node, proto, table, values) in details {
            let joined = protos::connections_at(self.graph.as_ref(), node)?;
            let Some((id, (i, wall_values))) = joined
                .iter()
                .filter(|j| j.conn == node)
                .flat_map(|j| &j.ends)
                .find_map(|(_, thing, _)| walls.get_key_value(&thing.to_string()))
            else {
                continue;
            };
            let (thing, pose) = (&sub.things[*i], &solved.poses[*i]);
            let size = solved.bodies.get(*i).unwrap_or(&thing.body).sizes().map(|l| l.to_in_f64());
            let wall = framed(size, wall_values);
            let stud = wall.stud;
            let named = values.iter().find(|v| v.name == table.param());
            let mut said = HardwareDto {
                connection: node.to_string(),
                proto,
                on: thing.name.clone(),
                param: table.param().into(),
                product: named.map(|v| v.text.clone()).unwrap_or_default(),
                own: named.is_some_and(|v| matches!(v.source, ses_system::Source::Here)),
                holds_lb: None,
                fasteners: String::new(),
                clear_in: None,
                depth_in: stud,
                wrong: Vec::new(),
                uplift: checks.under(*i),
            };
            let mut site = match Site::of(values.iter().map(|v| (v.name.as_str(), v.text.as_str()))) {
                Ok(s) => Site { depth: stud, ..s },
                Err(why) => {
                    said.wrong.push(why);
                    out.push(Placed { wall: id.clone(), said, laid: Laid::default() });
                    continue;
                }
            };
            said.uplift.typed_lb = site.uplift;
            // Nothing goes where the checks say nothing pulls up. A typed
            // uplift is for every place.
            if site.uplift.is_none() && said.uplift.checked_lb.is_some() {
                said.uplift.places.retain(|p| p.lb.is_some_and(|lb| lb >= 0.5));
            }
            let spots: Vec<Spot> = said.uplift.places.iter().map(|p| Spot { x: p.along_in, ends: p.ends }).collect();
            match (site.uplift, said.uplift.checked_lb) {
                (Some(t), Some(c)) if t + 0.5 < c => {
                    said.wrong.push(format!("{t:.0} lb of uplift is typed and the shear wall checks ask {c:.0} lb"));
                }
                (None, c) => site.uplift = c,
                _ => {}
            }
            let product = ses_hardware::find(&said.product).filter(|p| p.table == table);
            let Some(product) = product else {
                said.wrong.push(format!("\"{}\" is not in the maker's table; pick one from it", said.product));
                out.push(Placed { wall: id.clone(), said, laid: Laid::default() });
                continue;
            };
            said.product = product.model.clone();
            let under: Vec<Under> = stands
                .iter()
                .map(|s| {
                    let (lo, hi) = seen_from(pose, s.world);
                    Under { lo, hi, made: s.made }
                })
                .collect();
            let laid = hardware::lay(product, &site, &wall, &under, &spots);
            said.clear_in = laid.clear;
            said.wrong.extend(laid.wrong.iter().cloned());
            match product.rate(&Site { clear: laid.clear, ..site.clone() }) {
                // Nothing is held where it cannot be put.
                Ok(r) if laid.wrong.is_empty() => {
                    if let Some(u) = site.uplift.filter(|u| r.allowable < *u) {
                        said.wrong.push(format!("{} holds {:.0} lb and {u:.0} lb is asked of it", product.model, r.allowable));
                    }
                    said.holds_lb = Some(r.allowable);
                    said.fasteners = r.fasteners;
                }
                Ok(_) => {}
                Err(why) => {
                    let why = format!("{} {why}", product.model);
                    if !said.wrong.iter().any(|w| w.contains(&why)) {
                        said.wrong.push(why);
                    }
                }
            }
            out.push(Placed { wall: id.clone(), said, laid });
        }
        Ok(out)
    }
}
