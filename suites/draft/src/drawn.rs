//! A model drawn from prototypes (ADR 0086): levels to draw on, things
//! drawn on them, and the members each thing's prototype lays out.
//!
//! The drawn model is one thing (kind [`MODEL`]) in the project's system.
//! Its levels (kind [`LEVEL`]) sit on its top face, each lifted to its
//! elevation; walls and floors are drawn on a level's top face
//! (`ses_system_store::protos::draw`). Members (studs, plates, joists) are
//! never stored: [`members`] works them out from the thing's prototype and
//! values each time the scene is drawn.

use std::collections::BTreeMap;

use ses_system::{Body, Level, Made, Model, Place, Resolved, Thing, ThingId, ValueOf};
use ses_units::Length;

/// The kind of the thing that holds a drawn model.
pub const MODEL: &str = "model";
/// The kind of a level: a datum whose top face is at its elevation.
pub const LEVEL: &str = "level";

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
    t.props.insert("elevation".into(), elevation.quanta().to_string());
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
/// the one thing that sits where the system starts.
pub fn sub_model(model: &Model, root: &ThingId) -> Model {
    let mut keep: Vec<ThingId> = vec![root.clone()];
    let mut i = 0;
    while i < keep.len() {
        let at = keep[i].clone();
        for t in &model.things {
            if t.parent.as_ref() == Some(&at) && !keep.contains(&t.id) {
                keep.push(t.id.clone());
            }
        }
        i += 1;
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
    let (a, b) = word.to_ascii_lowercase().split_once('x').map(|(a, b)| (a.to_string(), b.to_string()))?;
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
pub fn members(r: &Resolved, values: &[ValueOf], host: &Body) -> (Vec<Made>, Vec<String>) {
    let (made, mut flags) = ses_system::generate(r, values, host, &BTreeMap::new(), &section_size);
    let mut kept = Vec::new();
    for m in made {
        match &m.body {
            Body::Section { shape, .. } if section_size(shape).is_none() => {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_dress_like_lumber_and_read_i_joists() {
        let i = |n, d| Length::inch_fraction(n, d);
        assert_eq!(section_size("2x6 DF-L No. 2"), Some((i(3, 2), i(11, 2))));
        assert_eq!(section_size("(2) 2x10"), Some((i(3, 1), i(37, 4))));
        assert_eq!(section_size("4x4"), Some((i(7, 2), i(7, 2))));
        assert_eq!(section_size("11 7/8\" TJI 210"), Some((i(33, 16), i(95, 8))));
        assert_eq!(section_size("7/16\" OSB"), None);
        assert_eq!(section_size("LTP4"), None);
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
        let side = ses_view::DrawPlane { u: [1.0, 0.0, 0.0], v: [0.0, 0.0, 1.0], ..plane };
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
