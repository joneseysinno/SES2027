//! What a sloped roof says about itself (ADR 0188), read from the members its
//! prototype lays out: which way it spans, how far it goes past its walls,
//! the room inside it, and the wall under the high side.
//!
//! Nothing here is stored. The roof keeps its pitch and its sizes as values,
//! and the rest follows from them each time.

use std::collections::BTreeMap;

use ses_system::{Constraint, Made, Meaning, Model, Pose, Resolved, Rule, Side, Solved, ThingId, ValueOf};
use ses_units::Length;

use super::{LEVEL, MODEL, world_box};

/// A roof whose members all run one way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Runs {
    /// The model's axis its members run along, 0 or 1.
    pub axis: usize,
    pub spacing_in: f64,
    /// How far it goes past its walls at the eaves.
    pub past_in: f64,
    /// The width of the room in the middle of its span, of attic trusses.
    pub room_in: Option<f64>,
}

const Q: f64 = ses_units::length::Q_PER_IN as f64;

fn value(values: &[ValueOf], name: &str) -> Option<f64> {
    values.iter().find(|v| v.name == name)?.number()
}

/// Whether `r` lays out members on a slope.
pub fn is_sloped(r: &Resolved) -> bool {
    r.kind.as_str().starts_with("roof") && r.gens.iter().any(|g| !g.item.starts.is_empty())
}

/// How the sloped roof made from `r` spans; `None` when it is not one, or
/// spans both ways (a hip).
pub fn runs(r: &Resolved, values: &[ValueOf], made: &[Made], pose: &Pose) -> Option<Runs> {
    if !is_sloped(r) {
        return None;
    }
    // Its rows of sloped members: one way, or two.
    let rows: Vec<&str> = r.gens.iter().map(|g| &g.item).filter(|g| g.plumb && matches!(g.rule, Rule::Repeat { .. })).map(|g| g.name.as_str()).collect();
    let mut axis = None;
    for m in made.iter().filter(|m| rows.contains(&m.maker.as_str())) {
        let way = m.upright()?.way;
        let own = usize::from(way[1].abs() > way[0].abs());
        let turned = usize::from(pose.rot[own][1] != 0);
        if axis.is_some_and(|a| a != turned) {
            return None;
        }
        axis = Some(turned);
    }
    Some(Runs {
        axis: axis?,
        spacing_in: value(values, "spacing").filter(|s| *s > 0.0)?,
        past_in: value(values, "overhang").unwrap_or(0.0).max(0.0),
        room_in: value(values, "room_width").filter(|w| *w > 0.0),
    })
}

/// A pitch as its number over 12: `6/12`, `6:12` and `6 in 12` say the same
/// as `6`. Anything else is left as typed.
pub fn pitch(text: &str) -> String {
    let parts = ["/", ":", " in "].iter().find_map(|by| text.split_once(by));
    let read = |s: &str| s.trim().parse::<f64>().ok().filter(|v| *v > 0.0);
    match parts.map(|(a, b)| (read(a), read(b))) {
        Some((Some(rise), Some(run))) => ((rise * 12.0 / run * 1000.0).round() / 1000.0).to_string(),
        _ => text.to_string(),
    }
}

/// How near a rafter's underside a wall's top is under it, inches.
const UNDER_IN: f64 = 3.0;

/// Walls and beams that come up under a sloped roof away from its plate (the
/// high wall of a shed), as links to record. Only where `new` has one of the
/// two, and they are not linked already.
pub fn rests(sub: &Model, solved: &Solved, made: &BTreeMap<String, Vec<Made>>, new: &[ThingId]) -> Vec<(ThingId, Constraint)> {
    let mut out = Vec::new();
    for (i, t) in sub.things.iter().enumerate().filter(|(_, t)| t.kind.as_str().starts_with("roof")) {
        let (Some(pose), Some(ms)) = (solved.poses.get(i), made.get(t.id.as_str())) else { continue };
        for (j, o) in sub.things.iter().enumerate() {
            let k = o.kind.as_str();
            if i == j || k == LEVEL || k == MODEL || o.parent.is_none() || !(k.starts_with("wall") || k.contains("beam")) {
                continue;
            }
            if !new.contains(&t.id) && !new.contains(&o.id) || t.rels.iter().any(|r| r.meaning == Meaning::BearsOn && r.to == o.id) {
                continue;
            }
            let (Some(op), Some(ob)) = (solved.poses.get(j), solved.bodies.get(j)) else { continue };
            let (lo, hi) = world_box(op, [0.0; 3], ob.sizes().map(|l| l.quanta() as f64));
            if ms.iter().any(|m| on_top(m, pose, &lo, &hi)) {
                out.push((
                    t.id.clone(),
                    Constraint {
                        meaning: Meaning::BearsOn,
                        own_face: "bottom".into(),
                        to: o.id.clone(),
                        face: "top".into(),
                        offset: Length::ZERO,
                        locked: false,
                        said: BTreeMap::from([("made".to_string(), "drawn".to_string())]),
                    },
                ));
            }
        }
    }
    out
}

/// Whether sloped member `m` of a thing at `pose` crosses the box `lo` to
/// `hi` with its underside at the box's top.
fn on_top(m: &Made, pose: &Pose, lo: &[f64; 3], hi: &[f64; 3]) -> bool {
    let Some(line) = m.line.as_ref().filter(|l| l.plumb && l.side == Side::Below) else { return false };
    let Some(u) = m.upright() else { return false };
    let at = |p: &[Length; 3]| world_box(pose, p.map(|v| v.quanta() as f64), p.map(|v| v.quanta() as f64)).0;
    let (a, b) = (at(&line.from), at(&line.to));
    let k = usize::from((b[1] - a[1]).abs() > (b[0] - a[0]).abs());
    // It has to cross what it sits on, not run along it.
    if hi[k] - lo[k] > hi[1 - k] - lo[1 - k] || (b[k] - a[k]).abs() < 1.0 {
        return false;
    }
    let c = (lo[k] + hi[k]) / 2.0;
    let part = (c - a[k]) / (b[k] - a[k]);
    let deep = u.outline[3][1] - u.outline[0][1];
    let under = a[2] + (b[2] - a[2]) * part - deep;
    (0.0..=1.0).contains(&part) && lo[1 - k] <= a[1 - k] && a[1 - k] <= hi[1 - k] && (under - hi[2]).abs() <= UNDER_IN * Q
}

/// What an engineer should know about a sloped roof as it is set, for its
/// panel: what does not fit, and what it comes to.
pub fn notes(r: &Resolved, values: &[ValueOf], body: &ses_system::Body) -> (Vec<String>, Vec<String>) {
    let (mut wrong, mut facts) = (Vec::new(), Vec::new());
    if !is_sloped(r) {
        return (wrong, facts);
    }
    let v = |n: &str| value(values, n);
    let ft = ft_in;
    if let ses_system::Body::Prism { outline, .. } = body {
        let s = body.sizes();
        let corner = |p: &[Length; 2]| (0..2).all(|k| p[k] == Length::ZERO || p[k] == s[k]);
        if !outline.iter().all(corner) {
            wrong.push("Its outline is not a rectangle, so it covers the rectangle around it. Draw each wing as a roof of its own.".into());
        }
    }
    let (Some(pitch), Some(heel)) = (v("pitch"), v("heel")) else { return (wrong, facts) };
    let size = |n: &str| values.iter().find(|x| x.name == n).and_then(|x| super::section_size(&x.text)).map(|(_, d)| d.to_in_f64());
    let sizes = body.sizes().map(|l| l.to_in_f64());
    let across = if ses_system::along_is_y(values, body.sizes()) { sizes[0] } else { sizes[1] };
    let hip = r.gens.iter().any(|g| g.item.role == "$hip");
    let board = r.gens.iter().any(|g| g.item.role == "$ridge");
    if hip && across > sizes[0].min(sizes[1]) + 0.1 {
        wrong.push("A hip roof's ridge runs the longer way. Set along to longer.".into());
    }
    if board && pitch < 3.0 {
        wrong.push("Under 3 in 12 a ridge board does not hold the rafters up (IRC R802.4.4): it needs a ridge beam.".into());
    }
    let shed = !board && r.gens.iter().any(|g| g.item.role == "$rafter");
    let slope = pitch / 12.0;
    let secant = slope.hypot(1.0);
    if shed {
        if let Some(d) = size("rafter") {
            // At the middle of a 2x6 wall.
            facts.push(format!("The high wall is about {} taller than the low one", ft((across - 5.5) * slope + (heel + 2.75 * slope - d * secant).max(0.0))));
        }
    }
    if let (Some(w), Some(h), Some(floor)) = (v("room_width"), v("room_height"), size("floor_chord")) {
        let (chord, tie) = (size("top_chord").unwrap_or(3.5), size("ceiling_tie").unwrap_or(3.5));
        let knee = (across - w) / 2.0;
        // From the floor chord to the underside of the top chord.
        let clear = |y: f64| heel + y * slope - chord * secant - floor;
        let flat = across - 2.0 * (floor + h + chord * secant - heel) / slope;
        if w <= 0.0 || knee < 12.0 {
            wrong.push(format!("A room {} wide does not fit in a {} span", ft(w), ft(across)));
        } else if floor + h + tie >= heel + across / 2.0 * slope {
            wrong.push(format!("A room {} high does not fit under this roof: raise the pitch or the heel, or lower the room", ft(h)));
        } else {
            let side = clear(knee).min(h);
            facts.push(format!("Room {} wide by {} high, with {} at its side walls and {} of flat ceiling", ft(w), ft(h), ft(side.max(0.0)), ft(flat.clamp(0.0, w))));
            if side < 12.0 {
                wrong.push("The room is so wide that its side walls have no height left: narrow it, or raise the pitch".into());
            }
        }
        // The usual depth of the floor chord is its span over 22 (SBCA).
        if w / floor > 22.0 {
            wrong.push(format!("The floor chord is shallow for a room {} wide: span over depth is {:.0}, and 22 is the usual most", ft(w), w / floor));
        }
    }
    if let (Some(d), true) = (size("rafter").or(size("top_chord")), pitch > 0.0) {
        // Under the chord at the outside of the wall: a deep seat cut.
        if d * secant - heel > d / 2.0 {
            wrong.push(format!("At a {} heel the seat cut takes more than half of it: raise the heel", ft(heel)));
        }
    }
    (wrong, facts)
}

fn ft_in(inches: f64) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial).format(Length::from_in_f64((inches * 4.0).round() / 4.0))
}
