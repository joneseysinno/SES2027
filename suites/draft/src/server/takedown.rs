//! What a built set's members carry, for the sheets that check them (ADR
//! 0164). The calc store reads things through this: sizes as the system
//! store answers them, and `carried.*` worked out from the drawing.

use std::collections::BTreeSet;
use std::sync::Arc;

use ses_calc::loads::{CaseAmount, TypedLoad, source_building};
use ses_concrete::footing::{LoadCase, WallPoint};
use ses_ports::{BuildingSource, FlowEdge, Graph, MemberSheets, NodeRef, Principal, SesError, SesResult, Slot, Supplied, SurfaceLoads, ThingAbout, ThingRead, ThingReader};
use ses_system::{Model, ThingId};
use ses_system_store::{Store, SystemGraph};
use ses_wood::beam::{WoodBeamInput, check_beam};

use crate::drawn::sub_model;
use crate::scan::TAKEOFF_KIND;
use crate::scan::takedown::{self, Carried, Down, End, Landing, Takedown};

/// `carried.beam/span_ft`, `carried.beam/loads`, `carried.post/areas`,
/// `carried.wall/areas`: the areas and, on a wall, the point loads along it.
const PREFIX: &str = "carried.";

pub struct DrawnLoads {
    graph: Arc<dyn Graph>,
    things: SystemGraph,
    building: Arc<dyn BuildingSource>,
    sheets: Option<Arc<dyn MemberSheets>>,
}

impl DrawnLoads {
    pub fn new(graph: Arc<dyn Graph>, building: Arc<dyn BuildingSource>) -> Self {
        Self { things: SystemGraph::new(graph.clone(), "drafting"), graph, building, sheets: None }
    }

    /// Where the sheets on the members are read.
    pub fn with_sheets(mut self, sheets: Arc<dyn MemberSheets>) -> Self {
        self.sheets = Some(sheets);
        self
    }

    /// What a beam's own sheet adds to one end of it, lb by case: its weight
    /// and the loads an engineer typed there. The drawn rows are left out,
    /// because the drawing brings them itself. `None`: no sheet yet.
    fn own_end(&self, end: &End, from: &mut BTreeSet<NodeRef>) -> SesResult<Option<TypedLoad>> {
        let Some(sheets) = &self.sheets else { return Ok(None) };
        let mut worst: Option<TypedLoad> = None;
        for s in sheets.sheets_on(node(&end.beam)?)?.into_iter().filter(|s| s.method == "wood.beam") {
            let unread = |e: String| SesError::Invalid(format!("The sheet of {} cannot say what it puts on its supports: {e}. Open it and run it again.", end.name));
            let mut i: WoodBeamInput = serde_json::from_value(s.input).map_err(|e| unread(e.to_string()))?;
            i.loads.retain(|l| !l.drawn);
            // The sheet is for the worst place of its mark; this one's span
            // may differ.
            let mut here = i.clone();
            if let [_, last] = here.supports.as_mut_slice() {
                last.x_ft = end.span;
            }
            let r = check_beam(&here).or_else(|_| check_beam(&i)).map_err(unread)?;
            from.insert(s.sheet);
            let Some(link) = (if end.first { r.links.first() } else { r.links.last() }) else { continue };
            let load = TypedLoad {
                label: format!("{}: its own weight and the loads typed on its sheet", end.name),
                drawn: true,
                cases: CASES
                    .into_iter()
                    .zip([LoadCase::Dead, LoadCase::Live, LoadCase::Snow, LoadCase::RoofLive, LoadCase::Wind, LoadCase::Seismic])
                    .map(|(id, case)| CaseAmount::new(id, (link.get(case).axial * end.part * 10.0).round() / 10.0, "lb"))
                    .filter(|a| a.value != 0.0)
                    .collect(),
                ..Default::default()
            };
            let dead = |l: &TypedLoad| l.amount("dead").map_or(0.0, |a| a.value);
            if worst.as_ref().is_none_or(|w| dead(&load) > dead(w)) {
                worst = Some(load);
            }
        }
        Ok(worst)
    }

    /// The rows of what comes down at one place: its areas, and what the
    /// beams' own sheets add.
    fn rows(&self, d: Down, surfaces: &[SurfaceLoads], from: &mut BTreeSet<NodeRef>) -> SesResult<Vec<TypedLoad>> {
        let mut out: Vec<TypedLoad> = d.patches.iter().map(|p| TypedLoad { height_ft: Some((p.length * 100.0).round() / 100.0), ..row(p.label.clone(), p.surface, p.width, surfaces) }).collect();
        for e in &d.ends {
            out.extend(self.own_end(e, from)?);
        }
        from.extend(nodes(&d.from)?);
        Ok(out)
    }

    fn load(&self, project: NodeRef) -> SesResult<ses_system_store::Saved> {
        let nobody = Principal { person: NodeRef::new(ses_ports::spaces::PERSON.id, 0), name: String::new(), email: String::new(), roles: Vec::new() };
        Store::trusted(self.graph.as_ref()).load(&nobody, project)
    }

    /// What things drawn in the 3D window carry, from what bears on them
    /// (ADR 0110, 0180). Of several on one sheet, the worst.
    fn in_window(&self, project: NodeRef, model: &Model, root: &ThingId, things: &[NodeRef], what: &str) -> SesResult<Supplied> {
        use crate::drawn::loads::{Area, Loads, Tributary, loads, over_opening, worst};
        let sub = sub_model(model, root);
        let lib = ses_system::load(self.graph.as_ref()).ok().filter(|l| !l.kinds.is_empty()).or_else(|| ses_system::builtin().ok()).unwrap_or_else(|| ses_system::Library::new(Vec::new()));
        let solved = ses_system::solve(&sub, &lib);
        let surfaces: Vec<Area> = self.building.surface_loads(project)?.into_iter().map(|a| Area { id: a.id, kind: a.kind, name: a.name, psf: a.psf }).collect();
        let bearing = super::systems::bearing(self.graph.as_ref(), project)?;
        let (roofs, _) = super::drawn::sloped(self.graph.as_ref(), project, &sub, &solved)?;
        let name = |id: &ThingId| sub.get(id).map_or_else(|| id.to_string(), |t| t.name.clone());
        let beam = what.starts_with("beam/");
        let mut all: Vec<Loads> = Vec::new();
        let mut from = BTreeSet::new();
        for id in things.iter().map(|n| ThingId::new(n.to_string())).filter(|i| sub.get(i).is_some()) {
            let hole = sub.get(&id).is_some_and(|t| crate::scene::is_hole(t.kind.as_str()));
            let l = if hole {
                over_opening(&sub, &solved, &surfaces, &bearing, &roofs, &id).ok_or_else(|| SesError::Invalid(format!("{} is not in a wall", name(&id))))?
            } else {
                loads(&sub, &solved, &surfaces, &bearing, &roofs, &id)
            };
            if beam && !hole {
                let n = l.places;
                if n != 2 {
                    return Err(SesError::Invalid(format!("{} bears on {n} things. SES sizes a beam between two supports: put one under each end, or split it over the middle one.", name(&id))));
                }
                let past = l.first_in.max(l.length_in - l.span_in - l.first_in);
                if past > 12.0 {
                    return Err(SesError::Invalid(format!("{} runs {:.1} ft past a support. Start its sheet by hand, with the overhang.", name(&id), past / 12.0)));
                }
            }
            from.extend(l.read.iter().cloned());
            all.push(if beam { l } else { l.heaviest_foot() });
        }
        // A beam's size is used at all of them; of the rest, the heaviest.
        let l = if beam { worst(all) } else { all.into_iter().max_by(|a, b| a.totals().values().sum::<f64>().total_cmp(&b.totals().values().sum::<f64>())) };
        let l = l.ok_or_else(|| SesError::Invalid("None of the members on this sheet can be found in the drawing.".into()))?;
        let ft = |v: f64| (v / 12.0 * 1000.0).round() / 1000.0;
        // Rows with the same source and area are one, a case for each load.
        let mut rows: Vec<TypedLoad> = Vec::new();
        let mut put = |from: &ThingId, area: Option<&Tributary>, load: &str, amount: f64, unit: &str, x_ft: Option<f64>, part: Option<[f64; 2]>| {
            let mut r = TypedLoad { label: name(from), drawn: true, x_ft, from_ft: part.map(|p| p[0]), to_ft: part.map(|p| p[1]), ..Default::default() };
            let (mut amount, mut unit) = (amount, unit);
            if let Some(a) = area
                && let Some(s) = surfaces.iter().find(|s| s.id == a.surface)
            {
                r.source = source_building().to_string();
                r.surface_id = s.id.clone();
                r.width_ft = ft(a.width_in);
                r.height_ft = (a.length_in > 0.0).then(|| ft(a.length_in));
                r.label = format!("{}: {}", r.label, s.name);
                (amount, unit) = (s.psf.iter().find(|(l, _)| l == load).map_or(0.0, |p| p.1), "psf");
            }
            let key = |o: &TypedLoad| (o.label.clone(), o.surface_id.clone(), o.width_ft.to_bits(), [o.height_ft, o.x_ft, o.from_ft, o.to_ft].map(|v| v.map(f64::to_bits)));
            match rows.iter_mut().find(|o| key(o) == key(&r) && o.amount(load).is_none()) {
                Some(o) => o.cases.push(CaseAmount::new(load, amount, unit)),
                None => {
                    r.cases = vec![CaseAmount::new(load, amount, unit)];
                    rows.push(r);
                }
            }
        };
        match what {
            "beam/span_ft" => {}
            "beam/loads" | "wall/areas" | "wall/top" => {
                for u in &l.uniform {
                    let part = u.part.map(|p| p.map(|x| ft((x - l.first_in).clamp(0.0, l.span_in))));
                    if part.is_none_or(|[a, b]| b - a > 0.01) {
                        put(&u.from, u.area.as_ref(), &u.load, u.plf, "plf", None, part);
                    }
                }
                // A foot of a wall or a strip has no place for a point load;
                // verifying it says so.
                for q in l.points.iter().filter(|_| beam) {
                    let x = ((q.at_in - l.first_in) / 12.0).clamp(0.0, l.span_in / 12.0);
                    put(&q.from, None, &q.load, q.lb, "lb", Some((x * 1000.0).round() / 1000.0), None);
                }
            }
            "post/areas" | "pad/areas" => {
                for q in &l.points {
                    put(&q.from, q.area.as_ref(), &q.load, q.lb, "lb", None, None);
                }
            }
            _ => return Err(SesError::Invalid(format!("\"{PREFIX}{what}\" is not something the drawing works out"))),
        }
        let value = if what == "beam/span_ft" { ft(l.span_in).into() } else { serde_json::to_value(rows).map_err(|e| SesError::Internal(e.to_string()))? };
        Ok(Supplied { value, from: nodes(&from)? })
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

/// The drawn model `sub` as the structural sheets read it (ADR 0192).
pub(super) fn for_sheets(graph: &dyn Graph, project: NodeRef, sub: &Model, solved: &ses_system::Solved) -> SesResult<(Model, ses_system::Solved)> {
    let (roofs, _) = super::drawn::sloped(graph, project, sub, solved)?;
    let known = crate::scan::model::Known {
        bearing: super::systems::bearing(graph, project)?,
        lateral: super::systems::lateral(graph, project)?,
        slopes: roofs.into_iter().map(|(id, r)| (id, r.axis)).collect(),
        joists: super::drawn::joists(graph, project, sub, solved)?,
    };
    Ok(crate::scan::model::for_sheets(sub, solved, &known))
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

/// Dead with the larger of live, roof live and snow, lb: only to rank posts.
fn service(rows: &[TypedLoad]) -> f64 {
    let of = |id: &str| rows.iter().map(|r| r.in_unit(id, "lb", r.height_ft.unwrap_or(0.0))).sum::<f64>();
    of("dead") + of("live").max(of("roof_live")).max(of("snow"))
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

const CASES: [&str; 6] = ["dead", "live", "snow", "roof_live", "wind", "seismic"];

/// What a foot of wall weighs by case, plf.
fn plf(strips: &[takedown::Strip], surfaces: &[SurfaceLoads]) -> [f64; 6] {
    let rows: Vec<TypedLoad> = strips.iter().map(|s| row(String::new(), s.surface, s.width, surfaces)).collect();
    CASES.map(|id| (rows.iter().map(|r| r.in_unit(id, "plf", 1.0)).sum::<f64>() * 10.0).round() / 10.0)
}

/// The point loads along a wall in pounds, without those that another one
/// beats in every way: no less load, no more wall or opening beside it. One
/// that brings less than a foot of the wall beside it is no point load.
fn points(all: Vec<(Landing, Vec<TypedLoad>)>, surfaces: &[SurfaceLoads]) -> Vec<WallPoint> {
    let mut out: Vec<WallPoint> = Vec::new();
    for (l, rows) in all {
        let two = |v: f64| (v * 100.0).round() / 100.0;
        let mut p = WallPoint { label: l.label, drawn: true, near_ft: two(l.near), far_ft: two(l.far), open_ft: two(l.open), pier_ft: two(l.pier), wall_here: Some(plf(&l.wall, surfaces)), ..Default::default() };
        for (id, lb) in CASES.into_iter().map(|id| (id, rows.iter().map(|r| r.in_unit(id, "lb", r.height_ft.unwrap_or(0.0))).sum::<f64>())) {
            if let Some(to) = p.case_mut(id) {
                *to = lb.round();
            }
        }
        let down = |c: &[f64; 6]| c[0] + c[1].max(c[2]).max(c[3]);
        if p.by_case().iter().any(|v| *v < 0.0) || down(&p.by_case()) >= p.wall_here.as_ref().map_or(0.0, down) {
            out.push(p);
        }
    }
    let beats = |a: &WallPoint, b: &WallPoint| {
        let (x, y) = (a.by_case(), b.by_case());
        // Uplift goes by more than these: only equals stand for each other.
        let loads = if x.iter().chain(&y).any(|v| *v < 0.0) { x == y && a.far_ft == b.far_ft } else { x.iter().zip(&y).all(|(x, y)| x >= y) };
        let wall = a.wall_here.iter().flatten().zip(b.wall_here.iter().flatten()).all(|(x, y)| x >= y);
        loads && wall && a.pier_ft == b.pier_ft && a.near_ft <= b.near_ft && (a.open_ft > 0.0) == (b.open_ft > 0.0) && a.open_ft <= b.open_ft
    };
    let mut kept: Vec<WallPoint> = Vec::new();
    for p in out {
        if !kept.iter().any(|k| beats(k, &p)) {
            kept.retain(|k| !beats(&p, k));
            kept.push(p);
        }
    }
    kept
}

fn node(t: &ThingId) -> SesResult<NodeRef> {
    // A header over an opening is that opening, a floor's joists that floor.
    crate::scan::model::drawn_id(t.as_str()).0.parse().map_err(|_| SesError::Internal(format!("{t} is not a node")))
}

fn nodes(ids: &BTreeSet<ThingId>) -> SesResult<Vec<NodeRef>> {
    ids.iter().map(node).collect()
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
        let one = ThingId::new(first.to_string());
        let mut drawn_in = None;
        if let Some(m) = super::DraftService::model_id(&saved).filter(|m| saved.model.within(&one, m)) {
            // Under a wall or a post of a drawing set, what lands along it
            // and what the beams' own sheets add count too.
            let from_a_set = saved.model.get(&one).is_some_and(|t| t.props.contains_key(crate::scan::model::SAID));
            if !matches!(what, "wall/areas" | "post/areas") || !from_a_set {
                return self.in_window(project, &saved.model, &m, things, what).map(Some);
            }
            drawn_in = Some(m);
        }
        let lib = ses_system::load(self.graph.as_ref()).ok().filter(|l| !l.kinds.is_empty()).or_else(|| ses_system::builtin().ok()).unwrap_or_else(|| ses_system::Library::new(Vec::new()));
        let (sub, solved) = match &drawn_in {
            Some(m) => {
                let sub = sub_model(&saved.model, m);
                for_sheets(self.graph.as_ref(), project, &sub, &ses_system::solve(&sub, &lib))?
            }
            None => {
                let sub = takeoff_of(&saved.model, &one)?;
                let solved = ses_system::solve(&sub, &lib);
                (sub, solved)
            }
        };
        let t = Takedown::new(&sub, &solved);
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
                let mut read = BTreeSet::new();
                let all = ids.filter_map(|i| t.post(&i)).map(|d| self.rows(d, &surfaces, &mut read)).collect::<SesResult<Vec<_>>>()?;
                let rows = all.into_iter().max_by(|a, b| service(a).total_cmp(&service(b))).ok_or_else(gone)?;
                return Ok(Some(Supplied { value: json(rows)?, from: read.into_iter().collect() }));
            }
            "wall/areas" => {
                let weigh = |s: &[takedown::Strip]| takedown::weight(s, &surfaces);
                let heavy = |p: &[takedown::Patch]| takedown::patches(p, &surfaces);
                let ids: Vec<ThingId> = ids.collect();
                let all: Vec<Carried> = ids.iter().filter_map(|i| t.under_wall(i, &weigh)).collect();
                let mut read: BTreeSet<NodeRef> = nodes(&all.iter().flat_map(|c| c.from.iter().cloned()).collect())?.into_iter().collect();
                let along = ids.iter().flat_map(|i| t.along(i, &heavy, &weigh)).map(|mut l| Ok((l.clone(), self.rows(std::mem::take(&mut l.down), &surfaces, &mut read)?))).collect::<SesResult<Vec<_>>>()?;
                // Of a mark's feet, the heaviest; its point loads are each
                // checked against it.
                let c = all.into_iter().max_by(|a, b| weigh(&a.strips).total_cmp(&weigh(&b.strips)));
                if c.is_none() && along.is_empty() {
                    return Err(gone());
                }
                let areas: Vec<TypedLoad> = c.iter().flat_map(|c| &c.strips).map(|s| row(s.label.clone(), s.surface, s.width, &surfaces)).collect();
                let points = serde_json::to_value(points(along, &surfaces)).map_err(|e| SesError::Internal(e.to_string()))?;
                return Ok(Some(Supplied { value: serde_json::json!({ "areas": areas, "points": points }), from: read.into_iter().collect() }));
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

#[cfg(test)]
mod tests {
    use super::*;
    use ses_ports::{MemberSheet, spaces};

    fn lb(cases: &[(&str, f64)]) -> TypedLoad {
        TypedLoad { cases: cases.iter().map(|(c, v)| CaseAmount::new(c, *v, "lb")).collect(), ..Default::default() }
    }

    fn landing(near: f64, open: f64) -> Landing {
        Landing { label: format!("{near} {open}"), down: Down::default(), at: 0.0, near, far: 9.0, open, pier: 0.0, wall: Vec::new() }
    }

    struct One(serde_json::Value);
    impl MemberSheets for One {
        fn sheets_on(&self, _: NodeRef) -> SesResult<Vec<MemberSheet>> {
            Ok(vec![MemberSheet { sheet: NodeRef::new(spaces::ANALYSIS_RUN.id, 7), method: "wood.beam".into(), input: self.0.clone() }])
        }
    }

    /// The drawn rows stay out: the drawing brings those itself (ADR 0179).
    #[test]
    fn a_beams_sheet_adds_its_weight_and_typed_loads_only() {
        let dir = tempfile::tempdir().unwrap();
        let graph = Arc::new(ses_graph::GraphDb::open(dir.path()).unwrap());
        let mut i = WoodBeamInput::default();
        let plf = |v: f64, drawn: bool| TypedLoad { drawn, cases: vec![CaseAmount::new("dead", v, "plf")], ..Default::default() };
        let end = |i: &WoodBeamInput, span: f64, part: f64| {
            let r = DrawnLoads::new(graph.clone(), Arc::new(ses_ports::NoBuilding)).with_sheets(Arc::new(One(serde_json::to_value(i).unwrap())));
            let mut from = BTreeSet::new();
            let e = End { beam: ThingId::new(NodeRef::new(spaces::ANALYSIS_RUN.id, 9).to_string()), name: "B1".into(), first: true, span, part };
            let l = r.own_end(&e, &mut from).unwrap().unwrap();
            assert_eq!(from.len(), 1, "the post runs again when the beam's sheet does");
            l.amount("dead").unwrap().value
        };
        i.loads = vec![plf(500.0, true)];
        let weight = end(&i, 10.0, 1.0);
        assert!(weight > 0.0 && weight < 500.0, "no drawn load in it: {weight}");
        i.loads.push(plf(100.0, false));
        let both = end(&i, 10.0, 1.0);
        // The design span is a little over the clear one.
        assert!((both - weight - 500.0).abs() < 25.0, "{both} and {weight}");
        assert!((end(&i, 10.0, 0.25) - both / 4.0).abs() < 0.1);
        assert!(end(&i, 20.0, 1.0) > 1.9 * both, "at this place's own span");
    }

    #[test]
    fn a_point_load_another_beats_is_left_out_and_no_other() {
        let all = vec![
            (landing(3.0, 6.0), vec![lb(&[("dead", 1000.0), ("snow", 2000.0)])]),
            (landing(5.0, 8.0), vec![lb(&[("dead", 900.0), ("snow", 2000.0)])]),
            (landing(2.0, 6.0), vec![lb(&[("dead", 500.0)])]),
            (landing(3.0, 0.0), vec![lb(&[("dead", 400.0)])]),
        ];
        let kept: Vec<String> = points(all, &[]).into_iter().map(|p| p.label).collect();
        assert_eq!(kept, ["3 6", "2 6", "3 0"]);
    }
}
