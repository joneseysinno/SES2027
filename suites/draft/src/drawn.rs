//! A model drawn from prototypes (ADR 0086): levels to draw on, things
//! drawn on them, and the members each thing's prototype lays out.
//!
//! The drawn model is one thing (kind [`MODEL`]) in the project's system.
//! Its levels (kind [`LEVEL`]) sit on its top face, each lifted to its
//! elevation; walls and floors are drawn on a level's top face
//! (`ses_system_store::protos::draw`). Members (studs, plates, joists) are
//! never stored: [`members`] works them out from the thing's prototype and
//! values each time the scene is drawn.

pub mod bearing;
pub mod edits;
pub mod handles;
pub mod corners;
pub mod hardware;
pub mod uplift;
pub mod lift;
pub mod loads;
pub mod openings;
pub mod roof;
#[cfg(feature = "server")]
pub mod pdf;
pub mod section;
pub mod size;

pub mod sheet;

use std::collections::{BTreeMap, BTreeSet};

use ses_system::{Body, Level, Made, Model, Place, Pose, Resolved, Thing, ThingId, ValueOf};
use ses_units::Length;

/// The kind of the thing that holds a drawn model.
pub const MODEL: &str = "model";
/// The kind of a level: a datum whose top face is at its elevation.
pub const LEVEL: &str = "level";

/// The kind of a thing that shows a field assembly in the model.
pub const MEASURED: &str = "field-assembly";

/// Whether things of `kind` have a document of their own that says what is
/// in them (ADR 0196). The model holds each as one thing.
pub fn is_built(kind: &str) -> bool {
    matches!(kind, crate::design::things::KIND | MEASURED)
}

/// Whether a drawn thing can be in a bearing or lateral system (ADR 0144):
/// an assembly or a member can. The connections between them, openings and
/// what fills or covers them cannot.
pub fn may_join_system(kind: &str) -> bool {
    !matches!(
        kind.split('/').next().unwrap_or(kind),
        "" | MODEL | LEVEL | "connection" | "void" | "filler" | "covering" | "takeoff"
    )
}

/// How a thing is drawn once its sheet has sized it, inches (ADR 0180).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sized {
    /// Across and up.
    Beam([f64; 2]),
    /// Narrow and wide side.
    Post([f64; 2]),
    /// Across a wall, or both ways, and thick.
    Footing { plan: (f64, Option<f64>), thick: f64 },
}

/// A level is a plate this thin; its top face is the datum. One quantum
/// would do, but a sixteenth reads in a list of sizes.
pub fn level_thickness() -> Length {
    Length::inch_fraction(1, 16)
}

/// The model's own body: as big as its levels, as thin as one.
pub fn model_thing(id: ThingId, parent: Option<ThingId>, x: Length, y: Length) -> Thing {
    let mut t = Thing::new(id, MODEL, Level::System);
    t.name = "Model".into();
    t.parent = parent;
    t.body = Body::new_box(x, y, level_thickness());
    t
}

/// A level `name` at `elevation`, `x` by `y`, on the model's top face. Its
/// top face is at the elevation (the model's top is at one thickness, the
/// level adds another).
pub fn level_thing(
    id: ThingId,
    model: &ThingId,
    name: &str,
    elevation: Length,
    x: Length,
    y: Length,
) -> Thing {
    let mut t = Thing::new(id, LEVEL, Level::System);
    t.name = name.to_string();
    t.parent = Some(model.clone());
    t.body = Body::new_box(x, y, level_thickness());
    let two = Length::from_quanta(level_thickness().quanta() * 2);
    t.place = Some(Place {
        on: model.clone(),
        face: "top".into(),
        at: [Length::ZERO, Length::ZERO],
        gap: Length::from_quanta(elevation.quanta() - two.quanta()),
        turn: 0,
        flip: false,
        locked: true,
    });
    t.props
        .insert("elevation".into(), elevation.quanta().to_string());
    t
}

/// A level's elevation, from its record.
pub fn elevation_of(t: &Thing) -> Length {
    t.props
        .get("elevation")
        .and_then(|q| q.parse().ok())
        .map(Length::from_quanta)
        .unwrap_or(Length::ZERO)
}

/// The model thing and everything inside it, on its own: the model is
/// the one thing that sits where the system starts. What has a document of
/// its own ([`is_built`]) is in it as one thing, without its parts.
pub fn sub_model(model: &Model, root: &ThingId) -> Model {
    let mut keep: Vec<ThingId> = vec![root.clone()];
    let mut i = 0;
    while i < keep.len() {
        let at = keep[i].clone();
        i += 1;
        if at != *root && model.get(&at).is_some_and(|t| is_built(t.kind.as_str())) {
            continue;
        }
        for t in &model.things {
            if t.parent.as_ref() == Some(&at) && !keep.contains(&t.id) {
                keep.push(t.id.clone());
            }
        }
    }
    let mut things: Vec<Thing> = model
        .things
        .iter()
        .filter(|t| keep.contains(&t.id))
        .cloned()
        .collect();
    if let Some(r) = things.iter_mut().find(|t| &t.id == root) {
        r.place = None;
    }
    Model { things }
}

/// Points drawn on a plane (as the window hands them: the plane's zero
/// and axes in the model's frame, the points in plane lengths) as points
/// on a level's top face, from its corner. `pose` is the level's. Refused
/// unless the plane is that top face (ADR 0088).
pub fn on_level(
    pose: &ses_system::Pose,
    plane: &ses_view::DrawPlane,
    pts: &[[Length; 2]],
) -> Result<Vec<[Length; 2]>, String> {
    let col = |k: usize| pose.rot[k].map(|v| v as f64);
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (u, v) = (plane.u, plane.v);
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    if dot(n, col(2)) < 0.999 {
        return Err("Draw on the top of a level".into());
    }
    let z = plane.zero;
    let zero = [z.x.quanta(), z.y.quanta(), z.z.quanta()].map(|q| q as f64);
    let rel = |w: [f64; 3]| {
        let d = [
            w[0] - pose.pos[0] as f64,
            w[1] - pose.pos[1] as f64,
            w[2] - pose.pos[2] as f64,
        ];
        [dot(d, col(0)), dot(d, col(1)), dot(d, col(2))]
    };
    let top = level_thickness().quanta() as f64;
    if (rel(zero)[2] - top).abs() > 1.0 {
        return Err("Draw on the top of a level".into());
    }
    Ok(pts
        .iter()
        .map(|p| {
            let (a, b) = (p[0].quanta() as f64, p[1].quanta() as f64);
            let w = [0, 1, 2].map(|k| zero[k] + u[k] * a + v[k] * b);
            let l = rel(w);
            [
                Length::from_quanta(l[0].round() as i64),
                Length::from_quanta(l[1].round() as i64),
            ]
        })
        .collect())
}

/// A level read from the drawing (ADR 0099).
#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    /// Above where the model starts (its datum).
    pub elevation: Length,
    pub name: String,
    pub things: Vec<ThingId>,
}

/// The levels of a drawn model, read from what is drawn: the heights
/// where things' tops line up (within 1/16"), lowest first. Levels are
/// not stored; move what is drawn and they move with it. The model, its
/// pinned reference planes and things inside other things are left out.
pub fn tops(sub: &Model, solved: &ses_system::Solved, model: &ThingId) -> Vec<Top> {
    let datum = sub
        .index(model)
        .and_then(|i| Some(solved.poses.get(i)?.pos[2] + solved.bodies.get(i)?.sizes()[2].quanta()))
        .unwrap_or(0);
    let mut at: Vec<(i64, &Thing)> = Vec::new();
    for (i, t) in sub.things.iter().enumerate() {
        if &t.id == model || t.kind.as_str() == LEVEL || t.parent.as_ref() != Some(model) {
            continue;
        }
        let (Some(pose), Some(body)) = (solved.poses.get(i), solved.bodies.get(i)) else {
            continue;
        };
        let s = body.sizes().map(|l| l.quanta() as f64);
        let (_, hi) = world_box(pose, [0.0; 3], s);
        at.push((hi[2].round() as i64 - datum, t));
    }
    at.sort_by_key(|(z, _)| *z);
    let tol = level_thickness().quanta();
    let mut out: Vec<(i64, Vec<&Thing>)> = Vec::new();
    for (z, t) in at {
        match out.last_mut() {
            Some((z0, ts)) if z - *z0 <= tol => ts.push(t),
            _ => out.push((z, vec![t])),
        }
    }
    out.into_iter()
        .map(|(z, ts)| {
            let mut names: Vec<(String, usize)> = Vec::new();
            for t in &ts {
                match names.iter_mut().find(|(n, _)| *n == t.name) {
                    Some((_, c)) => *c += 1,
                    None => names.push((t.name.clone(), 1)),
                }
            }
            let what = names
                .iter()
                .map(|(n, c)| {
                    if *c > 1 {
                        format!("{n} ({c})")
                    } else {
                        n.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            Top {
                elevation: Length::from_quanta(z),
                name: format!("Top of {what}"),
                things: ts.iter().map(|t| t.id.clone()).collect(),
            }
        })
        .collect()
}

/// What newly drawn things touch, as links to record (ADR 0110): the
/// thing that gets each one, and the relationship.
///
/// * A new thing whose bottom rests on another thing's top (within 1/16",
///   overlapping in plan) bears on it; a thing already drawn resting on a
///   new thing's top bears on the new one.
/// * A run (a wall, beam or footing: its own x along its length) whose far
///   end lands on something it bears on, other than what it was drawn on,
///   goes up to that thing's far face at the same distance, so the end
///   follows it when it moves.
/// * A column whose top is under something within 4' goes up to that
///   thing's underside and carries it.
///
/// Levels and the model itself are reference planes, never linked.
pub fn contact_links(
    sub: &Model,
    solved: &ses_system::Solved,
    made: &[ThingId],
) -> Vec<(ThingId, ses_system::Constraint)> {
    use ses_system::{Constraint, Meaning};
    let tol = level_thickness().quanta() as f64;
    let reach = Length::feet(4).quanta() as f64;
    let boxed: Vec<Option<([f64; 3], [f64; 3])>> = sub
        .things
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if t.kind.as_str() == LEVEL || t.kind.as_str() == MODEL || t.parent.is_none() {
                return None;
            }
            let (pose, body) = (solved.poses.get(i)?, solved.bodies.get(i)?);
            let s = body.sizes().map(|l| l.quanta() as f64);
            Some(world_box(pose, [0.0; 3], s))
        })
        .collect();
    let overlap = |a: &([f64; 3], [f64; 3]), b: &([f64; 3], [f64; 3])| {
        (0..2).all(|k| a.1[k].min(b.1[k]) - a.0[k].max(b.0[k]) > tol)
    };
    let said = || BTreeMap::from([("made".to_string(), "drawn".to_string())]);
    let rel =
        |meaning: Meaning, to: &ThingId, own_face: &str, face: &str, offset: f64| Constraint {
            meaning,
            own_face: own_face.into(),
            to: to.clone(),
            face: face.into(),
            offset: Length::from_quanta(offset.round() as i64),
            locked: false,
            said: said(),
        };
    // The name of the face of thing `i` whose outward normal points along
    // `d` in the model's frame.
    let face_along = |i: usize, d: [i64; 3]| -> Option<&'static str> {
        let (pose, body) = (solved.poses.get(i)?, solved.bodies.get(i)?);
        ["top", "bottom", "front", "back", "left", "right"]
            .into_iter()
            .find(|name| {
                ses_system::face_frame(body, name).is_some_and(|f| {
                    let w = [0, 1, 2].map(|r| (0..3).map(|k| pose.rot[k][r] * f.n[k]).sum::<i64>());
                    w == d
                })
            })
    };
    let mut out: Vec<(ThingId, Constraint)> = Vec::new();
    // A beam's end follows its post and a post goes up to its beam. Said of
    // the same two, neither could be placed: what is said first stands.
    let mut placed_by: Vec<Vec<usize>> = sub
        .things
        .iter()
        .map(|t| {
            let on = t.place.iter().map(|p| &p.on);
            let to = t.rels.iter().filter(|r| ses_system::places(r.meaning)).map(|r| &r.to);
            on.chain(to).filter_map(|o| sub.index(o)).collect()
        })
        .collect();
    let mut follow = |a: usize, b: usize| {
        let (mut seen, mut todo) = (BTreeSet::new(), vec![b]);
        while let Some(i) = todo.pop() {
            if i == a {
                return false;
            }
            if seen.insert(i) {
                todo.extend(&placed_by[i]);
            }
        }
        placed_by[a].push(b);
        true
    };
    for id in made {
        let Some(n) = sub.index(id) else { continue };
        let Some(nb) = boxed[n] else { continue };
        let t = &sub.things[n];
        let drawn_on = t.place.as_ref().map(|p| p.on.clone());
        let column = t.kind.as_str().contains("column");
        let mut above: Option<(f64, usize)> = None;
        for (s, sb) in boxed.iter().enumerate() {
            let Some(sb) = sb else { continue };
            if s == n {
                continue;
            }
            let other = &sub.things[s].id;
            if !overlap(&nb, sb) {
                continue;
            }
            if (nb.0[2] - sb.1[2]).abs() <= tol {
                out.push((
                    id.clone(),
                    rel(Meaning::BearsOn, other, "bottom", "top", 0.0),
                ));
                // A run's far end on it follows it.
                if !column
                    && drawn_on.as_ref() != Some(other)
                    && let Some(pose) = solved.poses.get(n)
                {
                    let d = [pose.rot[0][0], pose.rot[0][1], pose.rot[0][2]];
                    let along = |p: [f64; 3]| (0..3).map(|k| p[k] * d[k] as f64).sum::<f64>();
                    let end = along(nb.0).max(along(nb.1));
                    let (s_lo, s_hi) = (along(sb.0).min(along(sb.1)), along(sb.0).max(along(sb.1)));
                    if end >= s_lo - tol
                        && end <= s_hi + tol
                        && let (Some(own), Some(far)) = (face_along(n, d), face_along(s, d))
                        && follow(n, s)
                    {
                        out.push((id.clone(), rel(Meaning::UpTo, other, own, far, end - s_hi)));
                    }
                }
            } else if !column && (sb.0[2] - nb.1[2]).abs() <= tol {
                out.push((
                    other.clone(),
                    rel(Meaning::BearsOn, id, "bottom", "top", 0.0),
                ));
            } else if column
                && sb.0[2] > nb.1[2] - tol
                && sb.0[2] - nb.1[2] <= reach
                && above.is_none_or(|(z, _)| sb.0[2] < z)
            {
                above = Some((sb.0[2], s));
            }
        }
        if let Some((_, s)) = above {
            let other = &sub.things[s].id;
            if follow(n, s) {
                out.push((id.clone(), rel(Meaning::UpTo, other, "top", "bottom", 0.0)));
            }
            out.push((
                other.clone(),
                rel(Meaning::BearsOn, id, "bottom", "top", 0.0),
            ));
        }
    }
    out
}

/// Face `face` of a thing (body `body`, posed at `pose`) as a pose of its
/// own: at the face's corner, its first two columns the face's two
/// directions, its third the outward normal. A thing placed on the face
/// sits at `at` in that frame (ADR 0099).
pub fn face_pose(pose: &ses_system::Pose, body: &Body, face: &str) -> Option<ses_system::Pose> {
    let f = ses_system::face_frame(body, face)?;
    let world = |v: [i64; 3]| -> [i64; 3] {
        [0, 1, 2].map(|i| pose.rot[0][i] * v[0] + pose.rot[1][i] * v[1] + pose.rot[2][i] * v[2])
    };
    Some(ses_system::Pose {
        rot: [world(f.u), world(f.v), world(f.n)],
        pos: pose.apply(f.corner),
    })
}

/// Where points drawn on the window's plane land on a thing (ADR 0099):
/// the face of `body` (posed at `pose`) the plane is square to, how far
/// off that face the plane is along its outward normal, and the points
/// from the face's corner. `snapped`: the plane was a face of the thing
/// itself, so it must lie on that face (within 1/16"); otherwise it is a
/// work plane anywhere, placed by its distance off the thing.
pub fn on_face(
    pose: &ses_system::Pose,
    body: &Body,
    plane: &ses_view::DrawPlane,
    pts: &[[Length; 2]],
    snapped: bool,
) -> Result<(String, Length, Vec<[Length; 2]>), String> {
    let rot = |v: [i64; 3]| -> [f64; 3] {
        let c = |k: usize| pose.rot[k].map(|x| x as f64);
        let (c0, c1, c2) = (c(0), c(1), c(2));
        [0, 1, 2].map(|i| c0[i] * v[0] as f64 + c1[i] * v[1] as f64 + c2[i] * v[2] as f64)
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (u, v) = (plane.u, plane.v);
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let z = plane.zero;
    let zero = [z.x.quanta(), z.y.quanta(), z.z.quanta()].map(|q| q as f64);
    let tol = level_thickness().quanta() as f64;
    for name in ["top", "bottom", "front", "back", "left", "right"] {
        let Some(f) = ses_system::face_frame(body, name) else {
            continue;
        };
        let fn_ = rot(f.n);
        if dot(n, fn_) < 0.999 {
            continue;
        }
        let corner = pose.apply(f.corner).map(|q| q as f64);
        let d = [0, 1, 2].map(|k| zero[k] - corner[k]);
        let gap = dot(d, fn_);
        if snapped && gap.abs() > tol {
            continue;
        }
        let (fu, fv) = (rot(f.u), rot(f.v));
        let out = pts
            .iter()
            .map(|p| {
                let (a, b) = (p[0].quanta() as f64, p[1].quanta() as f64);
                let w = [0, 1, 2].map(|k| d[k] + u[k] * a + v[k] * b);
                [
                    Length::from_quanta(dot(w, fu).round() as i64),
                    Length::from_quanta(dot(w, fv).round() as i64),
                ]
            })
            .collect();
        let gap = if snapped { 0 } else { gap.round() as i64 };
        return Ok((name.to_string(), Length::from_quanta(gap), out));
    }
    Err(if snapped {
        "Draw on a flat face of it".into()
    } else {
        "Draw on a plane square to the model for now".into()
    })
}

/// Where a port of a drawn thing is, in the model's frame: one or more
/// flat boxes (min and max corners, quanta), one per face the port's `at`
/// names (ADR 0089). `top`, `bottom` (or `underside`), `start` and `end`
/// (the thing's own x ends), `front`, `back`, `left`, `right`, and `each
/// edge` (its four sides).
#[derive(Clone, Debug, PartialEq)]
pub struct PortFace {
    pub thing: ThingId,
    pub port: String,
    pub kind: ses_system::KindRef,
    pub boxes: Vec<([f64; 3], [f64; 3])>,
    /// Any touch counts, however small ([`ANY_CONTACT`]).
    pub any: bool,
}

/// A port whose `at` ends `(any contact)` meets whatever touches it, however
/// small the touch: a beam's seat on a wall is only as long as the wall is
/// thick (ADR 0098).
pub const ANY_CONTACT: &str = "(any contact)";

/// The faces a port's `at` names, in the body's own frame.
fn faces_of(at: &str) -> Vec<&'static str> {
    match at.trim().trim_end_matches(ANY_CONTACT).trim() {
        "top" => vec!["top"],
        "bottom" | "underside" => vec!["bottom"],
        "start" | "left" => vec!["left"],
        "end" | "right" => vec!["right"],
        "front" => vec!["front"],
        "back" => vec!["back"],
        "each edge" | "edges" | "sides" => vec!["left", "right", "front", "back"],
        _ => vec![],
    }
}

/// Every port of thing `t` (posed at `pose`, made from `r`) as faces in
/// the model's frame. A port whose `at` names no face is left out.
pub fn port_faces(t: &Thing, pose: &ses_system::Pose, r: &Resolved) -> Vec<PortFace> {
    let s = t.body.sizes().map(|v| v.quanta() as f64);
    let local = |face: &str| -> ([f64; 3], [f64; 3]) {
        let (mut lo, mut hi) = ([0.0; 3], s);
        match face {
            "top" => lo[2] = s[2],
            "bottom" => hi[2] = 0.0,
            "left" => hi[0] = 0.0,
            "right" => lo[0] = s[0],
            "front" => hi[1] = 0.0,
            _ => lo[1] = s[1],
        }
        (lo, hi)
    };
    r.ports
        .iter()
        .filter_map(|port| {
            let p = &port.item;
            let boxes: Vec<_> = faces_of(&p.at)
                .into_iter()
                .map(|f| {
                    let (lo, hi) = local(f);
                    world_box(pose, lo, hi)
                })
                .collect();
            (!boxes.is_empty()).then(|| PortFace {
                thing: t.id.clone(),
                port: p.name.clone(),
                kind: p.kind.clone(),
                boxes,
                any: p.at.trim_end().ends_with(ANY_CONTACT),
            })
        })
        .collect()
}

/// A box in a thing's own frame (quanta) as a box in the model's frame.
/// Poses turn by quarter turns, so the box stays square to the axes.
pub fn world_box(pose: &ses_system::Pose, lo: [f64; 3], hi: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let world = |p: [f64; 3]| -> [f64; 3] {
        let c = |k: usize| pose.rot[k].map(|v| v as f64);
        let (c0, c1, c2) = (c(0), c(1), c(2));
        [0, 1, 2].map(|i| pose.pos[i] as f64 + c0[i] * p[0] + c1[i] * p[1] + c2[i] * p[2])
    };
    let (a, b) = (world(lo), world(hi));
    (
        [0, 1, 2].map(|i| a[i].min(b[i])),
        [0, 1, 2].map(|i| a[i].max(b[i])),
    )
}

/// Where two ports touch: the middle of the first overlap of their faces,
/// each grown by `tol` (quanta), when the overlap is longer than `min`
/// (quanta) along at least one axis: a line or a patch, not a corner
/// where one wall's end grazes another face.
pub fn touching(a: &PortFace, b: &PortFace, tol: f64, min: f64) -> Option<[f64; 3]> {
    meeting(a, b, tol, min).map(|(lo, hi)| [0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0))
}

/// The box where two ports touch (see [`touching`]), not grown: where a
/// gap under `tol` parts them, its two sides (ADR 0090 cuts the section
/// across its longest run).
pub fn meeting(a: &PortFace, b: &PortFace, tol: f64, min: f64) -> Option<([f64; 3], [f64; 3])> {
    // Of the faces that touch, the longest touch: a floor's side face
    // grazing a wall's face at the floor's corner is a short line, its
    // front face along the wall a long one (ADR 0098).
    let mut best: Option<(f64, ([f64; 3], [f64; 3]))> = None;
    for (alo, ahi) in &a.boxes {
        for (blo, bhi) in &b.boxes {
            let lo = [0, 1, 2].map(|i| (alo[i] - tol).max(blo[i] - tol));
            let hi = [0, 1, 2].map(|i| (ahi[i] + tol).min(bhi[i] + tol));
            if (0..3).all(|i| lo[i] <= hi[i]) && (0..3).any(|i| hi[i] - lo[i] > min) {
                let (l, h) = (
                    [0, 1, 2].map(|i| alo[i].max(blo[i])),
                    [0, 1, 2].map(|i| ahi[i].min(bhi[i])),
                );
                let found = (
                    [0, 1, 2].map(|i| l[i].min(h[i])),
                    [0, 1, 2].map(|i| l[i].max(h[i])),
                );
                let size = (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f64::max);
                if best.as_ref().is_none_or(|(s, _)| size > *s) {
                    best = Some((size, found));
                }
            }
        }
    }
    best.map(|(_, found)| found)
}

/// The cross-section of a size as typed, width then depth: sawn lumber
/// (`2x6`, `(2) 2x10 DF-L No. 2`, dressed per the standard sizes) and
/// I-joists (`11 7/8" TJI 210`). Anything else (sheathing, hardware) is
/// not a section: `None`.
pub fn section_size(text: &str) -> Option<(Length, Length)> {
    let t = text.trim();
    // "(2) 2x10": plies side by side.
    let (plies, rest) = match t.strip_prefix('(') {
        Some(r) => {
            let (n, rest) = r.split_once(')')?;
            (n.trim().parse::<i64>().ok()?, rest.trim())
        }
        None => (1, t),
    };
    if plies < 1 {
        return None;
    }
    // A bar, `#4`: its size in eighths of an inch across.
    if let Some(n) = rest.strip_prefix('#') {
        let eighths: i64 = n.split_whitespace().next()?.parse().ok()?;
        let d = Length::inch_fraction(eighths, 8);
        return (eighths > 0).then_some((Length::from_quanta(d.quanta() * plies), d));
    }
    // Typed both ways, `1 3/4" x 11 7/8" LVL`, `5 1/8" x 12" GLB`.
    if let Some((a, b)) = rest.split_once(" x ") {
        let w = leading_inches(a)?;
        let d = b
            .split('"')
            .next()
            .and_then(|d| leading_inches(&format!("{d}\"")))?;
        return Some((Length::from_quanta(w.quanta() * plies), d));
    }
    // Round, `18" round`: drawn as its square.
    if let Some(d) = rest
        .strip_suffix("round")
        .or_else(|| rest.strip_suffix("dia"))
    {
        let d = leading_inches(d)?;
        return Some((d, d));
    }
    if let Some(at) = rest.find("TJI") {
        let depth = leading_inches(&rest[..at])?;
        let series: String = rest[at + 3..]
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        let flange = match series.as_str() {
            "110" => Length::inch_fraction(7, 4),
            "210" => Length::inch_fraction(33, 16),
            "230" | "360" => Length::inch_fraction(37, 16),
            "560" => Length::inch_fraction(7, 2),
            _ => return None,
        };
        return Some((Length::from_quanta(flange.quanta() * plies), depth));
    }
    let word = rest.split_whitespace().next()?;
    // A steel shape by its AISC name, `W8x18`, `HSS6x6x1/4` (ADR 0110):
    // its flange width across and its depth up.
    if let Some(sec) = ses_shapes::find(word)
        && !matches!(sec.outline, ses_shapes::Outline::Rect { .. })
    {
        let (w, d) = sec.outline.size();
        return Some((
            Length::from_quanta(Length::from_in_f64(w).quanta() * plies),
            Length::from_in_f64(d),
        ));
    }
    let (a, b) = word
        .to_ascii_lowercase()
        .split_once('x')
        .map(|(a, b)| (a.to_string(), b.to_string()))?;
    let (a, b) = (a.parse::<i64>().ok()?, b.parse::<i64>().ok()?);
    let w = dressed(a)?;
    let d = dressed(b)?;
    Some((Length::from_quanta(w.quanta() * plies), d))
}

/// A nominal size's dressed size: 2 -> 1 1/2", 4 -> 3 1/2", 6 -> 5 1/2",
/// 8 and up lose 3/4" (dimension lumber, dry).
fn dressed(nominal: i64) -> Option<Length> {
    match nominal {
        1 => Some(Length::inch_fraction(3, 4)),
        2..=6 => Some(Length::inch_fraction(nominal * 2 - 1, 2)),
        8..=24 => Some(Length::inch_fraction(nominal * 4 - 3, 4)),
        _ => None,
    }
}

fn leading_inches(text: &str) -> Option<Length> {
    match ses_system::read_text(text.trim()) {
        ses_system::Worth::Length(l) => Some(l),
        ses_system::Worth::Number(n) => Some(Length::from_in_f64(n)),
        _ => None,
    }
}

/// The members `r` lays out inside a thing of body `host`, with its
/// values. Members whose size is not a section (sheathing, hardware) are
/// left out of the drawing; the flags say which.
/// A thing's prop naming one member split out of a pattern and its own
/// size: `split.<pattern>.<index>` = size (ADR 0102).
pub const SPLIT: &str = "split.";

/// The members split out of `t`'s patterns, by (pattern, index).
pub fn splits_of(t: &Thing) -> BTreeMap<(String, usize), String> {
    t.props
        .iter()
        .filter_map(|(k, v)| {
            let rest = k.strip_prefix(SPLIT)?;
            let (pattern, index) = rest.rsplit_once('.')?;
            Some(((pattern.to_string(), index.parse().ok()?), v.clone()))
        })
        .collect()
}

/// Give each split-out member its own size, keeping which way it lies.
/// Answers a flag for a size that is not drawn.
pub fn apply_splits(made: &mut [Made], splits: &BTreeMap<(String, usize), String>) -> Vec<String> {
    let mut flags = Vec::new();
    for m in made.iter_mut() {
        let Some(size) = splits.get(&(m.maker.clone(), m.index)) else {
            continue;
        };
        let Body::Section { shape, w, d, .. } = &mut m.body else {
            continue;
        };
        let Some((nw, nd)) = section_size(size) else {
            flags.push(format!(
                "{} {}: \"{size}\" is not drawn as a member",
                m.maker,
                m.index + 1
            ));
            continue;
        };
        // Lying as the pattern's size lay: flat when it was.
        let flat = section_size(shape).is_some_and(|(ow, od)| ow == *d && od == *w && ow != od);
        (*w, *d) = if flat { (nd, nw) } else { (nw, nd) };
        *shape = size.clone();
    }
    flags
}

/// The row of joists floor `host` at `pose` is made of; `None` when it lays
/// out fewer than two.
pub fn floor_joists(r: &Resolved, values: &[ValueOf], host: &Body, pose: &Pose) -> Option<crate::scan::model::Joists> {
    let made = members(r, values, host).0;
    let row: Vec<&Made> = made.iter().filter(|m| m.kind.as_str() == "member/beam/joist").collect();
    let (a, b) = (row.first()?, row.last()?);
    let Body::Section { shape, .. } = &a.body else { return None };
    // They run square to the way the row goes on.
    let apart = |k: usize| (b.at[k].quanta() - a.at[k].quanta()).abs();
    if apart(0) == apart(1) {
        return None;
    }
    let own = usize::from(apart(0) > apart(1));
    let spacing_in = values.iter().find(|v| v.name == "spacing")?.number().filter(|s| *s > 0.0)?;
    Some(crate::scan::model::Joists { axis: usize::from(pose.rot[own][1] != 0), spacing_in, size: shape.clone() })
}

pub fn members(r: &Resolved, values: &[ValueOf], host: &Body) -> (Vec<Made>, Vec<String>) {
    let (made, mut flags) = ses_system::generate(r, values, host, &BTreeMap::new(), &section_size);
    // A generator that gives its own section (a wall's core) is drawn
    // whatever its size says.
    let own: Vec<&str> = r
        .gens
        .iter()
        .filter(|g| !g.item.section.is_empty())
        .map(|g| g.item.name.as_str())
        .collect();
    let mut kept = Vec::new();
    for m in made {
        match &m.body {
            // A maker's connector: the detail's own place for it is worked
            // out with the wall (`hardware`).
            Body::Section { shape, .. } if ses_hardware::find(shape).is_some() => {}
            Body::Section { shape, .. }
                if section_size(shape).is_none() && !own.contains(&m.maker.as_str()) =>
            {
                let note = format!("{}: \"{shape}\" is not drawn as members", m.maker);
                if !flags.contains(&note) {
                    flags.push(note);
                }
            }
            _ => kept.push(m),
        }
    }
    flags.retain(|f| !f.contains("is not in the catalog"));
    (kept, flags)
}

/// Thing props for kept size options (ADR 0110): `size.option.<n>` holds
/// one option, `size.drawn` which is drawn, `size.loads` the loads they
/// were kept for (a change asks for a re-check).
pub const SIZE: &str = "size.";
pub const SIZE_OPTION: &str = "size.option.";
pub const SIZE_DRAWN: &str = "size.drawn";
pub const SIZE_LOADS: &str = "size.loads";

/// One kept option as a prop value: family, label, width, depth, ratio,
/// governs, split by a unit separator.
pub fn kept_text(o: &crate::dto::SizeOfferDto) -> String {
    [
        o.family.clone(),
        o.label.clone(),
        o.width_in.to_string(),
        o.depth_in.to_string(),
        o.ratio.to_string(),
        o.governs.clone(),
    ]
    .join("\u{1f}")
}

/// The kept options in order.
pub fn kept_sizes(props: &BTreeMap<String, String>) -> Vec<crate::dto::SizeOfferDto> {
    let mut out: Vec<(usize, crate::dto::SizeOfferDto)> = props
        .iter()
        .filter_map(|(k, v)| {
            let i: usize = k.strip_prefix(SIZE_OPTION)?.parse().ok()?;
            let f: Vec<&str> = v.split('\u{1f}').collect();
            let num = |j: usize| f.get(j).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
            Some((
                i,
                crate::dto::SizeOfferDto {
                    family: f.first()?.to_string(),
                    label: f.get(1)?.to_string(),
                    width_in: num(2),
                    depth_in: num(3),
                    ratio: num(4),
                    governs: f.get(5).unwrap_or(&"").to_string(),
                },
            ))
        })
        .collect();
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, o)| o).collect()
}

/// The loads a thing carries, rounded to the pound, as one line: kept
/// sizes remember it so a change in what bears on it asks for a re-check.
pub fn loads_signature(l: &loads::Loads) -> String {
    let mut parts: Vec<String> = l
        .totals()
        .into_iter()
        .map(|(k, v)| format!("{k}={v:.0}"))
        .collect();
    parts.push(format!("span={:.0}", l.span_in));
    parts.join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box thing posed at `pos` (inches) in the model's frame.
    fn posed(id: &str, x: f64, y: f64, z: f64, pos: [f64; 3]) -> (Thing, ses_system::Pose) {
        let mut t = Thing::new(ThingId::new(id), "thing", Level::System);
        t.body = Body::new_box(
            Length::from_in_f64(x),
            Length::from_in_f64(y),
            Length::from_in_f64(z),
        );
        let pose = ses_system::Pose {
            pos: pos.map(|v| Length::from_in_f64(v).quanta()),
            ..ses_system::Pose::START
        };
        (t, pose)
    }

    /// ADR 0089: a floor sitting on a wall's top touches the wall's top
    /// along its edge; a second wall at the far end meets it only at a
    /// corner, which is not a junction.
    #[test]
    fn a_wall_top_touches_the_floor_edge_above_it() {
        let protos = ses_system::builtin_protos().unwrap();
        let wall = protos
            .resolve(&ses_system::ProtoRef::new("wall/wood-2x6-16"))
            .unwrap();
        let floor = protos
            .resolve(&ses_system::ProtoRef::new("floor/wood-diaphragm"))
            .unwrap();
        // A 24 ft wall 5 1/2" thick, 9'-1 1/8" tall; a 24 x 16 ft floor on it.
        let (w, wp) = posed("w", 288.0, 5.5, 109.125, [0.0, 0.0, 0.0]);
        let (f, fp) = posed("f", 288.0, 192.0, 11.875, [0.0, 0.0, 109.125]);
        let wf = port_faces(&w, &wp, &wall);
        let ff = port_faces(&f, &fp, &floor);
        let port = |all: &[PortFace], n: &str| all.iter().find(|p| p.port == n).unwrap().clone();
        assert_eq!(port(&ff, "edge").boxes.len(), 4, "each edge is four faces");
        let q = ses_units::length::Q_PER_IN as f64;
        let at = touching(&port(&wf, "top"), &port(&ff, "edge"), q, 12.0 * q).unwrap();
        assert_eq!(at.map(|v| (v / q).round()), [144.0, 0.0, 109.0]);
        assert!(touching(&port(&wf, "bottom"), &port(&ff, "edge"), q, 12.0 * q).is_none());
        // A wall across the floor's left side, 3 ft off: its top meets
        // the floor's underside but not an edge.
        let (x, xp) = posed("x", 5.5, 192.0, 109.125, [36.0, 0.0, 0.0]);
        let xf = port_faces(&x, &xp, &wall);
        assert!(touching(&port(&xf, "top"), &port(&ff, "edge"), q, 12.0 * q).is_none());
        assert!(touching(&port(&xf, "top"), &port(&ff, "bearing"), q, 12.0 * q).is_some());
    }

    #[test]
    fn sizes_dress_like_lumber_and_read_i_joists() {
        let i = |n, d| Length::inch_fraction(n, d);
        assert_eq!(section_size("2x6 DF-L No. 2"), Some((i(3, 2), i(11, 2))));
        assert_eq!(section_size("(2) 2x10"), Some((i(3, 1), i(37, 4))));
        assert_eq!(section_size("4x4"), Some((i(7, 2), i(7, 2))));
        assert_eq!(
            section_size("11 7/8\" TJI 210"),
            Some((i(33, 16), i(95, 8)))
        );
        assert_eq!(section_size("7/16\" OSB"), None);
        assert_eq!(section_size("LTP4"), None);
    }

    #[test]
    fn sizes_read_bars_engineered_lumber_and_rounds() {
        let i = |n, d| Length::inch_fraction(n, d);
        assert_eq!(section_size("#4"), Some((i(1, 2), i(1, 2))));
        assert_eq!(
            section_size("(2) 1 3/4\" x 11 7/8\" 2.0E LVL"),
            Some((i(7, 2), i(95, 8)))
        );
        assert_eq!(
            section_size("5 1/8\" x 12\" GLB 24F-V4"),
            Some((i(41, 8), i(12, 1)))
        );
        assert_eq!(section_size("18\" round"), Some((i(18, 1), i(18, 1))));
        // Steel by its AISC name (ADR 0110): W8x18 is 5.25" wide, 8.14" deep.
        let (w, d) = section_size("W8x18").unwrap();
        assert!(
            (w.to_in_f64() - 5.25).abs() < 0.01 && (d.to_in_f64() - 8.14).abs() < 0.01,
            "{w:?} {d:?}"
        );
        assert!(section_size("HSS6x6x1/4").is_some());
        assert_eq!(
            section_size("6x6 DF-L No. 2 (treated)"),
            Some((i(11, 2), i(11, 2)))
        );
    }

    fn made(id: &str, body: Body) -> (Vec<Made>, Vec<String>) {
        let protos = ses_system::builtin_protos().unwrap();
        let r = protos.resolve(&ses_system::ProtoRef::new(id)).unwrap();
        let vals = ses_system::values_of(&r, &BTreeMap::new());
        members(&r, &vals, &body)
    }

    fn of<'a>(m: &'a [Made], maker: &str) -> Vec<&'a Made> {
        m.iter().filter(|x| x.maker == maker).collect()
    }

    /// ADR 0098: the ICF wall draws its core between two foam forms, and
    /// its bars sit in the middle of the core both ways.
    #[test]
    fn an_icf_wall_lays_out_its_core_forms_and_bars() {
        let inch = Length::from_in_f64;
        let (m, flags) = made(
            "wall/icf-6",
            Body::new_box(inch(240.0), inch(11.25), inch(109.125)),
        );
        assert!(flags.is_empty(), "{flags:?}");
        let core = of(&m, "core");
        assert_eq!(core.len(), 1);
        assert_eq!(core[0].at[1], inch(2.625));
        assert_eq!(
            core[0].body.sizes(),
            [inch(240.0), inch(6.0), inch(109.125)]
        );
        assert_eq!(of(&m, "foam_out")[0].at[1], inch(8.625));
        let v = of(&m, "verticals");
        // 8" in, then every 16" to the far end less a bar.
        assert_eq!(v[0].at, [inch(8.0), inch(5.375), Length::ZERO]);
        assert_eq!(v.last().unwrap().at[0], inch(239.5));
        assert_eq!(v[1].at[0].to_in_f64() - v[0].at[0].to_in_f64(), 16.0);
        let h = of(&m, "horizontals");
        assert_eq!(h[0].at, [Length::ZERO, inch(5.875), inch(8.0)]);
        assert_eq!(h[0].body.sizes()[0], inch(240.0));
    }

    /// ADR 0098: the deck's posts stand on the beam line under the beam,
    /// each on a footing centred under it, the last at the far end too.
    #[test]
    fn a_deck_puts_posts_under_its_beam_on_centred_footings() {
        let inch = Length::from_in_f64;
        // A 20 x 12 ft deck.
        let (m, flags) = made(
            "deck/wood-2x10-16",
            Body::new_box(inch(240.0), inch(144.0), inch(9.25)),
        );
        assert!(flags.is_empty(), "{flags:?}");
        let beam = of(&m, "beam");
        // 2 ft cantilever: beam centred 10 ft out, under the joists.
        assert_eq!(
            beam[0].at,
            [Length::ZERO, inch(144.0 - 24.0 - 2.25), inch(-9.25)]
        );
        let posts = of(&m, "posts");
        let feet = of(&m, "footings");
        assert_eq!(posts.len(), feet.len());
        assert_eq!(posts.len(), 4, "0, 8, 16 ft and the far end");
        for (p, f) in posts.iter().zip(&feet) {
            let pc = p.at[0].to_in_f64() + 2.75;
            let fc = f.at[0].to_in_f64() + 9.0;
            assert!((pc - fc).abs() < 1e-6, "post at {pc}, footing at {fc}");
            // The post stands on the footing and carries the beam.
            assert_eq!(p.at[2], f.at[2] + inch(12.0));
            assert_eq!(p.at[2] + p.body.sizes()[2], inch(-9.25));
        }
        assert_eq!(posts.last().unwrap().at[0], inch(240.0 - 5.5));
        // Top of joists 8 ft over the footings.
        assert_eq!(feet[0].at[2] + inch(12.0), inch(9.25 - 96.0));
        let joists = of(&m, "joists");
        assert_eq!(joists[0].body.sizes()[1], inch(141.0));
    }

    #[test]
    fn a_slab_and_a_beam_lay_out_their_members() {
        let inch = Length::from_in_f64;
        let (m, flags) = made(
            "floor/concrete-slab-6",
            Body::new_box(inch(240.0), inch(120.0), inch(6.0)),
        );
        assert!(flags.is_empty(), "{flags:?}");
        assert_eq!(
            of(&m, "slab")[0].body.sizes(),
            [inch(240.0), inch(120.0), inch(6.0)]
        );
        assert_eq!(of(&m, "bars_x")[0].at[2], inch(2.75));
        assert_eq!(of(&m, "chord_back")[0].at[1], inch(117.875));
        let (m, flags) = made(
            "beam/glulam-5.125x12",
            Body::new_box(inch(180.0), inch(5.125), inch(12.0)),
        );
        assert!(flags.is_empty(), "{flags:?}");
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].body.sizes(), [inch(180.0), inch(5.125), inch(12.0)]);
    }

    /// ADR 0098: the old hard-coded detail list is in the library as
    /// prototypes, word for word, until Phase 7 retires the list.
    #[test]
    fn every_old_detail_is_a_prototype_in_the_library() {
        let protos = ses_system::builtin_protos().unwrap();
        for d in ses_framing::DETAILS {
            let id = ses_system::ProtoRef::new(format!("connection/framing/{}", d.key));
            let r = protos.resolve(&id).unwrap_or_else(|e| panic!("{e}"));
            let vals = ses_system::values_of(&r, &BTreeMap::new());
            let get = |n: &str| {
                vals.iter()
                    .find(|v| v.name == n)
                    .map(|v| v.text.clone())
                    .unwrap_or_default()
            };
            assert_eq!(r.name, d.name, "{id}");
            assert_eq!(get("fastener"), d.fastener, "{id}");
            assert_eq!(get("connection"), d.connection.id(), "{id}");
            assert_eq!(protos.get(&id).unwrap().source, d.source, "{id}");
            if let ses_framing::Repeat::Along { spacing_in } = d.repeat {
                assert_eq!(
                    vals.iter()
                        .find(|v| v.name == "spacing")
                        .and_then(|v| v.number()),
                    Some(spacing_in),
                    "{id}"
                );
            }
            assert!(!r.checked, "{id} starts unchecked");
        }
        let count = protos
            .protos
            .keys()
            .filter(|k| k.as_str().starts_with("connection/framing/"))
            .count();
        assert_eq!(count, ses_framing::DETAILS.len());
    }

    /// ADR 0098: each old building type that a drawn system now covers
    /// has its checked roles in that system's prototype; the rest wait
    /// for systems of their own.
    #[test]
    fn the_old_building_types_map_onto_prototypes() {
        let protos = ses_system::builtin_protos().unwrap();
        let types = ses_system::builtin_types().unwrap();
        let covered = [
            ("wall/wood-2x6-16", "wall/wood-2x6-16"),
            ("wall/masonry", "wall/icf-6"),
            ("beam/engineered", "beam/lvl-2-1.75x11.875"),
            ("post-line", "deck/wood-2x10-16"),
            ("footing/continuous-stem", "footing/strip-20x10"),
        ];
        let waiting = [
            "roof/trusses-24",
            "roof/rafters",
            "roof/porch",
            "wall/cfs-600s-16",
            "column/concrete",
            "wall/basement",
        ];
        for t in &types {
            if waiting.contains(&t.id.as_str()) {
                continue;
            }
            let (_, proto) = covered
                .iter()
                .find(|(ty, _)| *ty == t.id)
                .unwrap_or_else(|| {
                    panic!(
                        "type {} is neither covered by a prototype nor waiting",
                        t.id
                    )
                });
            let r = protos.resolve(&ses_system::ProtoRef::new(*proto)).unwrap();
            for role in t.roles.iter().filter(|x| x.checked_by.is_some()) {
                assert!(
                    r.roles
                        .iter()
                        .any(|x| x.item.kind == role.kind && x.item.checked_by == role.checked_by),
                    "{}: {} ({:?}) is not in {proto}",
                    t.id,
                    role.name,
                    role.checked_by
                );
            }
        }
    }

    #[test]
    fn points_on_a_levels_top_come_back_from_its_corner() {
        use ses_view::lvec::LVec3;
        let ft = Length::feet;
        // A level lifted 10 ft; the window's plane has its zero at the
        // far corner and runs the other way (u = -x, v = -y).
        let pose = ses_system::Pose {
            rot: [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
            pos: [0, 0, ft(10).quanta()],
        };
        let top = ft(10).quanta() + level_thickness().quanta();
        let plane = ses_view::DrawPlane {
            zero: LVec3::from_q(glam::DVec3::new(
                ft(40).quanta() as f64,
                ft(30).quanta() as f64,
                top as f64,
            )),
            u: [-1.0, 0.0, 0.0],
            v: [0.0, -1.0, 0.0],
        };
        let got = on_level(&pose, &plane, &[[ft(4), ft(2)]]).unwrap();
        assert_eq!(got, vec![[ft(36), ft(28)]]);
        // Its side is refused.
        let side = ses_view::DrawPlane {
            u: [1.0, 0.0, 0.0],
            v: [0.0, 0.0, 1.0],
            ..plane
        };
        assert!(on_level(&pose, &side, &[[ft(1), ft(1)]]).is_err());
    }

    #[test]
    fn a_level_tops_out_at_its_elevation() {
        let ft = Length::feet;
        let m = ThingId::new("m");
        let model = Model {
            things: vec![
                model_thing(m.clone(), None, ft(40), ft(30)),
                level_thing(ThingId::new("l1"), &m, "Level 1", ft(0), ft(40), ft(30)),
                level_thing(ThingId::new("l2"), &m, "Level 2", ft(10), ft(40), ft(30)),
            ],
        };
        let lib = ses_system::builtin().unwrap();
        let solved = ses_system::solve(&model, &lib);
        assert!(solved.flags.is_empty(), "{:?}", solved.flags);
        let top = |k: usize| solved.poses[k].pos[2] + level_thickness().quanta();
        assert_eq!(top(1), 0);
        assert_eq!(top(2), ft(10).quanta());
    }
}
