//! What a sloped roof says about itself (ADR 0189), read from the members its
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
    /// How far in from each end a girder truss stands, with jacks from the
    /// end wall hung on it (ADR 0194).
    pub girder_in: Option<f64>,
}

const Q: f64 = ses_units::length::Q_PER_IN as f64;

fn value(values: &[ValueOf], name: &str) -> Option<f64> {
    values.iter().find(|v| v.name == name)?.number()
}

/// Whether `r` lays out members on a slope.
pub fn is_sloped(r: &Resolved) -> bool {
    r.kind.as_str().starts_with("roof") && r.gens.iter().any(|g| !g.item.starts.is_empty())
}

const GIRDER: &str = "$girder";

fn has_girders(r: &Resolved) -> bool {
    r.gens.iter().any(|g| g.item.role == GIRDER)
}

/// How the sloped roof made from `r` spans; `None` when it is not one, or
/// spans both ways (a hip on rafters). One with girder trusses spans the way
/// they do.
pub fn runs(r: &Resolved, values: &[ValueOf], made: &[Made], pose: &Pose) -> Option<Runs> {
    if !is_sloped(r) {
        return None;
    }
    // Its rows of sloped members: one way, or two.
    let girders = has_girders(r);
    let rows: Vec<&str> = r.gens.iter().map(|g| &g.item).filter(|g| g.plumb && matches!(g.rule, Rule::Repeat { .. }) && (!girders || g.role == GIRDER)).map(|g| g.name.as_str()).collect();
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
        girder_in: value(values, "girder_in").filter(|w| girders && *w > 0.0),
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

/// How near a click has to be to a corner, or to the outside of a wall, to
/// mean it, inches.
const NEAR_IN: f64 = 12.0;

/// The outline of a sloped roof as it was meant: `points` clicked by hand on
/// `plane` (inches), made square, with each side on the outside of the wall
/// it was drawn along. `walls`: the boxes of what it could sit on. An outline
/// that is no rectangle is left as drawn.
pub fn squared(points: Vec<[f64; 2]>, plane: Option<&ses_view::DrawPlane>, walls: &[([f64; 3], [f64; 3])]) -> Vec<[f64; 2]> {
    let end = |k: usize, high: bool| points.iter().map(|p| p[k]).fold(if high { f64::NEG_INFINITY } else { f64::INFINITY }, if high { f64::max } else { f64::min });
    let (mut lo, mut hi) = ([end(0, false), end(1, false)], [end(0, true), end(1, true)]);
    let close = |p: &[f64; 2]| (0..2).all(|k| (p[k] - lo[k]).min(hi[k] - p[k]) <= NEAR_IN);
    // One click or more by each of the four corners, and none elsewhere.
    let corner = |p: &[f64; 2]| [0, 1].map(|k| p[k] - lo[k] > hi[k] - p[k]);
    let all = [[false, false], [true, false], [true, true], [false, true]];
    if !points.iter().all(close) || !all.iter().all(|c| points.iter().any(|p| corner(p) == *c)) {
        return points;
    }
    if let Some(plane) = plane {
        let zero = [plane.zero.x, plane.zero.y, plane.zero.z].map(|v| v.to_in_f64());
        for (k, way) in [plane.u, plane.v].into_iter().enumerate() {
            // Which of the model's axes this side is square to.
            let Some(m) = (0..2).find(|m| way[*m].abs() > 0.999) else { continue };
            let sides = [lo[k], hi[k]].map(|at| {
                let here = zero[m] + way[m] * at;
                // The low side sits on a wall's low face, the high on its high one.
                let up = (at == hi[k]) == (way[m] > 0.0);
                let faces = walls.iter().filter(|(a, b)| (b[2] / Q - zero[2]).abs() <= UNDER_IN && b[m] - a[m] < b[1 - m] - a[1 - m]);
                let face = faces.map(|(a, b)| if up { b[m] / Q } else { a[m] / Q }).min_by(|a, b| (a - here).abs().total_cmp(&(b - here).abs()));
                face.filter(|f| (f - here).abs() <= NEAR_IN).map_or(at, |f| (f - zero[m]) * way[m])
            });
            (lo[k], hi[k]) = (sides[0], sides[1]);
        }
    }
    vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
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
    let slope = pitch / 12.0;
    let secant = slope.hypot(1.0);
    if let (true, Some(g)) = (has_girders(r), v("girder_in")) {
        let long = sizes[0].max(sizes[1]);
        if g < 24.0 || g > across / 2.0 - 12.0 {
            wrong.push(format!("A girder {} in does not fit a hip {} wide: put it between 2' and {}", ft(g), ft(across), ft(across / 2.0 - 12.0)));
        } else if long - 2.0 * g < 24.0 {
            wrong.push(format!("The girders are {} apart: move them out, or frame it as one", ft(long - 2.0 * g)));
        } else {
            facts.push(format!("Girder trusses {} in from each end, each holding {} jacks up and the tops of two hip rafters", ft(g), ft(g)));
            facts.push(format!("Each end of a girder brings {:.0} sf of the hip end to its wall", girder_sf(g, across) / 2.0));
        }
        if let Some(d) = size("corner_rafter") {
            let gap = heel - d * secant;
            if gap > 1.0 {
                facts.push(format!("The corner rafters are {} over the plate at the outside of the wall: block them up to the trusses' heel", ft(gap)));
            }
        }
    }
    let shed = !board && r.gens.iter().any(|g| g.item.role == "$rafter");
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

/// What of a hip end one girder truss holds up, square feet: half of each
/// jack hung on it, and from each hand framed corner two thirds of what its
/// hip rafter carries. That is half the corner, and grows toward the girder.
pub fn girder_sf(girder_in: f64, across: f64) -> f64 {
    let (g, w) = (girder_in / 12.0, across / 12.0);
    g / 2.0 * (w - 2.0 * g).max(0.0) + 2.0 * (g * g / 3.0)
}

fn ft_in(inches: f64) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial).format(Length::from_in_f64((inches * 4.0).round() / 4.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pitch_reads_the_way_it_is_said() {
        for said in ["6", "6/12", "6:12", "6 in 12", "3/6"] {
            assert_eq!(pitch(said), "6", "{said}");
        }
        assert_eq!(pitch("5.5/12"), "5.5");
        assert_eq!(pitch("= heel / 2"), "= heel / 2");
        assert_eq!(pitch("steep"), "steep");
    }

    #[test]
    fn a_girder_holds_half_its_jacks_and_most_of_the_hips() {
        // 8 ft in on 28 ft: 12 ft of jacks half on it, and 21.3 sf a corner.
        assert!((girder_sf(96.0, 336.0) - (4.0 * 12.0 + 2.0 * 64.0 / 3.0)).abs() < 1e-9);
    }

    #[test]
    fn corners_clicked_by_hand_come_out_square_on_the_walls() {
        let plane = ses_view::DrawPlane { zero: ses_view::lvec::LVec3 { x: Length::ZERO, y: Length::ZERO, z: Length::from_in_f64(108.0) }, u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
        let wall = |lo: [f64; 2], hi: [f64; 2]| ([lo[0], lo[1], 0.0].map(|v| v * Q), [hi[0], hi[1], 109.0].map(|v| v * Q));
        let walls = [wall([0.0, 0.0], [5.5, 240.0]), wall([294.5, 0.0], [300.0, 240.0]), wall([0.0, 0.0], [300.0, 5.5]), wall([140.0, 0.0], [145.5, 240.0])];
        // One wall is not drawn yet: that side stays as clicked.
        let by_hand = vec![[4.0, -1.0], [297.0, 3.0], [301.0, 239.0], [1.0, 236.0]];
        assert_eq!(squared(by_hand.clone(), Some(&plane), &walls), [[0.0, 0.0], [300.0, 0.0], [300.0, 239.0], [0.0, 239.0]]);
        // Below the plane, the walls are another floor's.
        let up = ses_view::DrawPlane { zero: ses_view::lvec::LVec3 { z: Length::from_in_f64(220.0), ..plane.zero }, ..plane };
        assert_eq!(squared(by_hand, Some(&up), &walls)[0], [1.0, -1.0]);
        // An L is left for its flag to speak of.
        let l = vec![[0.0, 0.0], [300.0, 0.0], [300.0, 120.0], [150.0, 120.0], [150.0, 240.0], [0.0, 240.0]];
        assert_eq!(squared(l.clone(), Some(&plane), &walls), l);
    }
}
