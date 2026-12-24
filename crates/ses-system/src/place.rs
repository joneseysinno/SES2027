//! Placement, in exact integers.
//!
//! Quarter turns only, so a chain of relationships does not drift. A face
//! frame comes from the body; the kind must offer that face name, including
//! faces inherited from a parent kind. The pose math is the drafting
//! window's, generalised: any rank, and only faces the kind offers.
//!
//! Copies of one record (a pattern) stay with the suite that draws them
//! until that suite calls this solver. What moved here is one thing's pose
//! and the flush, up-to and centered adjustments.

use ses_units::{Length, exact};

use crate::kind::Library;
use crate::thing::{Body, Constraint, Flag, Model, Place, Thing};
use crate::vocab::Meaning;

/// Integer vector, in quanta.
pub type I3 = [i64; 3];
/// Axes of a thing: where its own x, y and z point. Signed unit axes only.
pub type M3 = [I3; 3];

const ID: M3 = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];

fn add(a: I3, b: I3) -> I3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: I3, b: I3) -> I3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: I3, s: i64) -> I3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: I3, b: I3) -> i64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: I3, b: I3) -> I3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn mv(m: M3, v: I3) -> I3 {
    add(add(scale(m[0], v[0]), scale(m[1], v[1])), scale(m[2], v[2]))
}
fn mm(a: M3, b: M3) -> M3 {
    [mv(a, b[0]), mv(a, b[1]), mv(a, b[2])]
}

/// `v` turned a quarter turn `k` times about the unit axis `z`.
fn quarter(v: I3, z: I3, k: u8) -> I3 {
    let mut v = v;
    for _ in 0..(k % 4) {
        v = cross(z, v);
    }
    v
}

/// Where a thing is, relative to the thing the system starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pose {
    pub rot: M3,
    pub pos: I3,
}

impl Pose {
    pub const START: Pose = Pose {
        rot: ID,
        pos: [0; 3],
    };

    /// A point in the thing's frame, in the system's.
    pub fn apply(&self, p: I3) -> I3 {
        add(self.pos, mv(self.rot, p))
    }

    /// A point in the system's frame, in the thing's.
    pub fn local(&self, p: I3) -> I3 {
        let t = [
            [self.rot[0][0], self.rot[1][0], self.rot[2][0]],
            [self.rot[0][1], self.rot[1][1], self.rot[2][1]],
            [self.rot[0][2], self.rot[1][2], self.rot[2][2]],
        ];
        mv(t, sub(p, self.pos))
    }
}

/// A face of a sized body, in its own frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceFrame {
    pub corner: I3,
    pub u: I3,
    pub v: I3,
    /// Outward.
    pub n: I3,
}

/// A model worked out: every thing's body and pose, and the flags.
#[derive(Clone, Debug, PartialEq)]
pub struct Solved {
    pub bodies: Vec<Body>,
    pub poses: Vec<Pose>,
    pub flags: Vec<Flag>,
}

fn extents(body: &Body) -> (I3, I3) {
    ([0; 3], body.sizes().map(|l| l.quanta()))
}

/// Face `name` of `body` (`top`, `bottom`, `left`, `right`, `front`,
/// `back`) in the body's own frame: its corner, its two directions and
/// its outward normal. A thing placed on it sits at `at` along `u` and
/// `v` from the corner, `gap` along `n`.
pub fn face_frame(body: &Body, name: &str) -> Option<FaceFrame> {
    let (lo, hi) = extents(body);
    let (x, y, z) = ([1, 0, 0], [0, 1, 0], [0, 0, 1]);
    let neg = |v: I3| scale(v, -1);
    Some(match name {
        "bottom" => FaceFrame {
            corner: lo,
            u: x,
            v: y,
            n: neg(z),
        },
        "top" => FaceFrame {
            corner: [lo[0], lo[1], hi[2]],
            u: x,
            v: y,
            n: z,
        },
        "left" => FaceFrame {
            corner: lo,
            u: y,
            v: z,
            n: neg(x),
        },
        "right" => FaceFrame {
            corner: [hi[0], lo[1], lo[2]],
            u: y,
            v: z,
            n: x,
        },
        "front" => FaceFrame {
            corner: lo,
            u: x,
            v: z,
            n: neg(y),
        },
        "back" => FaceFrame {
            corner: [lo[0], hi[1], lo[2]],
            u: x,
            v: z,
            n: y,
        },
        _ => return None,
    })
}

fn grow(body: &mut Body, face: &str, d: i64) -> Result<(), String> {
    let axis = match face {
        "left" | "right" => 0,
        "front" | "back" => 1,
        "bottom" | "top" => 2,
        _ => return Err(format!("this body has no face {face}")),
    };
    let size = body.sizes();
    let q = size[axis].quanta() + d;
    if q <= 0 {
        return Err(format!(
            "it would be {} long",
            exact(Length::from_quanta(q))
        ));
    }
    *body = body.resized(axis, Length::from_quanta(q))?;
    Ok(())
}

fn require_face(
    library: &Library,
    thing: &Thing,
    body: &Body,
    face: &str,
) -> Result<FaceFrame, String> {
    if library.get(&thing.kind).is_none() {
        return Err(format!("kind {} is not in the library", thing.kind));
    }
    if !library.offers(&thing.kind, face) {
        return Err(format!("kind {} does not offer face {face}", thing.kind));
    }
    face_frame(body, face).ok_or_else(|| format!("this body has no face {face}"))
}

/// Work out every thing's body and pose.
pub fn solve(model: &Model, library: &Library) -> Solved {
    let mut flags = Vec::new();
    let mut bodies: Vec<Body> = model
        .things
        .iter()
        .map(|t| match t.body.clone().checked() {
            Ok(b) => b,
            Err(message) => {
                flags.push(Flag {
                    thing: t.id.clone(),
                    message,
                });
                Body::cube(Length::inches(1))
            }
        })
        .collect();
    let n = model.things.len();
    let mut poses: Vec<Option<Pose>> = vec![None; n];
    let mut started = false;
    for (i, thing) in model.things.iter().enumerate() {
        if thing.place.is_none() {
            if started {
                flags.push(Flag {
                    thing: thing.id.clone(),
                    message: format!(
                        "{} is not related to any thing yet; it is drawn where the system starts",
                        thing.id
                    ),
                });
            }
            started = true;
            poses[i] = Some(Pose::START);
        }
    }
    loop {
        let mut moved = false;
        for i in 0..n {
            if poses[i].is_some() {
                continue;
            }
            let Some(pl) = &model.things[i].place else {
                continue;
            };
            let Some(t) = model.index(&pl.on) else {
                continue;
            };
            let Some(tp) = poses[t] else {
                continue;
            };
            let ready = model.things[i]
                .rels
                .iter()
                .filter(|r| places(r.meaning))
                .all(|r| match model.index(&r.to) {
                    Some(k) => poses[k].is_some(),
                    None => true,
                });
            if !ready {
                continue;
            }
            match pose_on(library, &model.things[t], pl, &tp, &bodies[t], &bodies[i]) {
                Ok(mut p) => {
                    relate_all(model, library, i, &mut p, &mut bodies, &poses, &mut flags);
                    poses[i] = Some(p);
                }
                Err(e) => {
                    flags.push(Flag {
                        thing: model.things[i].id.clone(),
                        message: format!("{}: {e}", model.things[i].id),
                    });
                    poses[i] = Some(tp);
                }
            }
            moved = true;
        }
        if !moved {
            break;
        }
    }
    let poses = poses
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            p.unwrap_or_else(|| {
                let thing = &model.things[i];
                let on = thing.place.as_ref().map(|pl| pl.on.as_str()).unwrap_or("");
                let missing = thing
                    .place
                    .as_ref()
                    .is_some_and(|pl| model.get(&pl.on).is_none());
                flags.push(Flag {
                    thing: thing.id.clone(),
                    message: if missing {
                        format!("{} meets {on}, which is not in this system", thing.id)
                    } else {
                        format!(
                            "{} cannot be placed: its relationships go round in a circle",
                            thing.id
                        )
                    },
                });
                Pose::START
            })
        })
        .collect();
    Solved {
        bodies,
        poses,
        flags,
    }
}

fn pose_on(
    library: &Library,
    on_thing: &Thing,
    pl: &Place,
    target: &Pose,
    on_body: &Body,
    own: &Body,
) -> Result<Pose, String> {
    let f = require_face(library, on_thing, on_body, &pl.face)?;
    let z = if pl.flip { scale(f.n, -1) } else { f.n };
    let x = quarter(f.u, z, pl.turn);
    let y = cross(z, x);
    let rel = [x, y, z];
    let (lo, _) = extents(own);
    let spot = add(
        add(f.corner, scale(f.u, pl.at[0].quanta())),
        add(scale(f.v, pl.at[1].quanta()), scale(f.n, pl.gap.quanta())),
    );
    let pos_rel = sub(spot, mv(rel, lo));
    Ok(Pose {
        rot: mm(target.rot, rel),
        pos: target.apply(pos_rel),
    })
}

/// Only flush, centered and up-to move a thing; the rest (bears on,
/// braces) say how load goes, not where it sits.
pub fn places(m: Meaning) -> bool {
    matches!(m, Meaning::Flush | Meaning::Centered | Meaning::UpTo)
}

fn relate_all(
    model: &Model,
    library: &Library,
    i: usize,
    pose: &mut Pose,
    bodies: &mut [Body],
    poses: &[Option<Pose>],
    flags: &mut Vec<Flag>,
) {
    let sits = mv(pose.rot, [0, 0, 1]);
    let id = model.things[i].id.clone();
    let rels = model.things[i].rels.clone();
    for r in rels.iter().filter(|r| places(r.meaning)) {
        let res = match model.index(&r.to) {
            None => Err(format!("{} is not in this system", r.to)),
            Some(t) if t == i => Err("a thing cannot relate to itself".into()),
            Some(t) => match poses[t] {
                Some(tp) => {
                    let ts = bodies[t].clone();
                    relate(
                        library,
                        &model.things[i],
                        r,
                        pose,
                        &mut bodies[i],
                        &model.things[t],
                        &tp,
                        &ts,
                        sits,
                    )
                }
                None => Err(format!("{} is not placed yet", r.to)),
            },
        };
        if let Err(e) = res {
            flags.push(Flag {
                thing: id.clone(),
                message: format!(
                    "{id}: its {} {} the {} of {}: {e}",
                    r.own_face,
                    r.meaning.word(),
                    r.face,
                    r.to
                ),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn relate(
    library: &Library,
    own_thing: &Thing,
    r: &Constraint,
    pose: &mut Pose,
    own: &mut Body,
    target_thing: &Thing,
    tp: &Pose,
    ts: &Body,
    sits: I3,
) -> Result<(), String> {
    match r.meaning {
        Meaning::Flush | Meaning::Centered | Meaning::UpTo => {}
        other => return Err(format!("placement does not apply {}", other.word())),
    }
    let fo = require_face(library, own_thing, own, &r.own_face)?;
    let ft = require_face(library, target_thing, ts, &r.face)?;
    let n_o = mv(pose.rot, fo.n);
    let n_t = mv(tp.rot, ft.n);
    if dot(n_o, n_t).abs() != 1 {
        return Err("those faces are not parallel".into());
    }
    let along_sits = dot(n_o, sits) != 0;
    let off = r.offset.quanta();
    let goal = add(tp.apply(ft.corner), scale(n_t, off));
    let d = dot(sub(goal, pose.apply(fo.corner)), n_o);
    match r.meaning {
        Meaning::Flush | Meaning::Centered if along_sits => {
            return Err("that would lift it off the face it meets (use the place's gap)".into());
        }
        Meaning::Flush => pose.pos = add(pose.pos, scale(n_o, d)),
        Meaning::Centered => {
            let mid = |p: &Pose, body: &Body| {
                let (lo, hi) = extents(body);
                let (mut lo_d, mut hi_d) = (i64::MAX, i64::MIN);
                for c in 0..8 {
                    let pt = [
                        if c & 1 == 0 { lo[0] } else { hi[0] },
                        if c & 2 == 0 { lo[1] } else { hi[1] },
                        if c & 4 == 0 { lo[2] } else { hi[2] },
                    ];
                    let v = dot(p.apply(pt), n_o);
                    lo_d = lo_d.min(v);
                    hi_d = hi_d.max(v);
                }
                lo_d + hi_d
            };
            let twice = mid(tp, ts) - mid(pose, own) + 2 * off * dot(n_t, n_o);
            pose.pos = add(pose.pos, scale(n_o, twice.div_euclid(2)));
        }
        Meaning::UpTo => {
            if dot(n_o, sits) == -1 {
                return Err("that is the face it meets; name its far face".into());
            }
            let low = fo.n.iter().sum::<i64>() < 0;
            grow(own, &r.own_face, d)?;
            if low {
                pose.pos = add(pose.pos, scale(n_o, d));
            }
        }
        _ => return Err(format!("placement does not apply {}", r.meaning.word())),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::{Kind, KindRef};
    use crate::level::Level;
    use crate::thing::{Thing, ThingId};

    fn boxes() -> Library {
        Library::new(vec![Kind::rectangular("box")])
    }

    fn seat(face: &str, at: [Length; 2], gap: Length) -> Place {
        Place {
            on: ThingId::new("base"),
            face: face.into(),
            at,
            gap,
            turn: 0,
            flip: false,
            locked: false,
        }
    }

    fn box_thing(id: &str, size: [Length; 3], place: Option<Place>) -> Thing {
        let mut t = Thing::new(id, "box", Level::Part);
        t.body = Body::new_box(size[0], size[1], size[2]);
        t.place = place;
        t
    }

    fn base() -> Thing {
        box_thing(
            "base",
            [Length::feet(4), Length::feet(2), Length::feet(1)],
            None,
        )
    }

    #[test]
    fn a_box_on_a_box_sits_on_the_top_face() {
        // The drafting window's case: 12" x 6" x 3/4" meeting the top at
        // (6", 3"). Its pose is the corner of that rectangle.
        let upper = box_thing(
            "upper",
            [
                Length::inches(12),
                Length::inches(6),
                Length::inch_fraction(3, 4),
            ],
            Some(seat(
                "top",
                [Length::inches(6), Length::inches(3)],
                Length::ZERO,
            )),
        );
        let model = Model {
            things: vec![base(), upper],
        };
        let solved = solve(&model, &boxes());
        assert!(solved.flags.is_empty(), "{:?}", solved.flags);
        assert_eq!(solved.poses[0], Pose::START);
        assert_eq!(
            solved.poses[1].pos,
            [
                Length::inches(6).quanta(),
                Length::inches(3).quanta(),
                Length::feet(1).quanta(),
            ]
        );
        assert_eq!(solved.poses[1].rot, ID);

        let mut taller = model;
        taller.things[0].body = Body::new_box(Length::feet(4), Length::feet(2), Length::inches(18));
        assert_eq!(
            solve(&taller, &boxes()).poses[1].pos[2],
            Length::inches(18).quanta()
        );
    }

    #[test]
    fn a_box_pulled_into_a_side_face_ends_on_that_face() {
        let upper = box_thing(
            "upper",
            [Length::feet(1), Length::feet(1), Length::inches(2)],
            Some(seat(
                "right",
                [Length::ZERO, Length::ZERO],
                -Length::inches(2),
            )),
        );
        let solved = solve(
            &Model {
                things: vec![base(), upper],
            },
            &boxes(),
        );
        assert!(solved.flags.is_empty(), "{:?}", solved.flags);
        assert_eq!(
            solved.poses[1].pos[0],
            (Length::feet(4) - Length::inches(2)).quanta()
        );
        let pose = solved.poses[1];
        let (_, hi) = extents(&solved.bodies[1]);
        let mut far = pose.pos[0];
        for c in 0..8 {
            let pt = [
                if c & 1 == 0 { 0 } else { hi[0] },
                if c & 2 == 0 { 0 } else { hi[1] },
                if c & 4 == 0 { 0 } else { hi[2] },
            ];
            far = far.max(pose.apply(pt)[0]);
        }
        assert_eq!(far, Length::feet(4).quanta());
    }

    #[test]
    fn flush_slides_along_the_face_and_up_to_grows_the_far_side() {
        let mut upper = box_thing(
            "upper",
            [Length::feet(1), Length::feet(1), Length::feet(1)],
            Some(seat("top", [Length::inches(6), Length::ZERO], Length::ZERO)),
        );
        upper.rels.push(Constraint {
            meaning: Meaning::Flush,
            own_face: "left".into(),
            to: ThingId::new("base"),
            face: "left".into(),
            offset: Length::ZERO,
            locked: false,
            said: Default::default(),
        });
        let solved = solve(
            &Model {
                things: vec![base(), upper],
            },
            &boxes(),
        );
        assert!(solved.flags.is_empty(), "{:?}", solved.flags);
        assert_eq!(solved.poses[1].pos[0], 0);
        assert_eq!(solved.poses[1].pos[2], Length::feet(1).quanta());

        let mut grown = box_thing(
            "upper",
            [Length::feet(1), Length::feet(1), Length::feet(1)],
            Some(seat("top", [Length::ZERO, Length::ZERO], Length::ZERO)),
        );
        grown.rels.push(Constraint {
            meaning: Meaning::UpTo,
            own_face: "right".into(),
            to: ThingId::new("base"),
            face: "right".into(),
            offset: Length::ZERO,
            locked: false,
            said: Default::default(),
        });
        let solved = solve(
            &Model {
                things: vec![base(), grown],
            },
            &boxes(),
        );
        assert!(solved.flags.is_empty(), "{:?}", solved.flags);
        assert_eq!(solved.poses[1].pos[0], 0);
        assert_eq!(solved.bodies[1].sizes()[0], Length::feet(4));
    }

    #[test]
    fn centered_lines_up_the_middles() {
        let mut upper = box_thing(
            "upper",
            [Length::feet(1), Length::feet(1), Length::feet(1)],
            Some(seat("top", [Length::ZERO, Length::ZERO], Length::ZERO)),
        );
        upper.rels.push(Constraint {
            meaning: Meaning::Centered,
            own_face: "right".into(),
            to: ThingId::new("base"),
            face: "right".into(),
            offset: Length::ZERO,
            locked: false,
            said: Default::default(),
        });
        let solved = solve(
            &Model {
                things: vec![base(), upper],
            },
            &boxes(),
        );
        assert!(solved.flags.is_empty(), "{:?}", solved.flags);
        // Base is 4' wide; a 1' box centered on it starts at 1'-6".
        assert_eq!(solved.poses[1].pos[0], Length::ft_in(1, 6, 0, 1).quanta());
    }

    #[test]
    fn a_circle_of_places_is_flagged() {
        let mut a = box_thing("a", [Length::inches(1); 3], None);
        let mut b = box_thing("b", [Length::inches(1); 3], None);
        a.place = Some(Place {
            on: ThingId::new("b"),
            face: "top".into(),
            at: [Length::ZERO; 2],
            gap: Length::ZERO,
            turn: 0,
            flip: false,
            locked: false,
        });
        b.place = Some(Place {
            on: ThingId::new("a"),
            face: "top".into(),
            at: [Length::ZERO; 2],
            gap: Length::ZERO,
            turn: 0,
            flip: false,
            locked: false,
        });
        let solved = solve(&Model { things: vec![a, b] }, &boxes());
        assert!(
            solved.flags.iter().all(|f| f.message.contains("circle")),
            "{:?}",
            solved.flags
        );
        assert_eq!(solved.flags.len(), 2);
    }

    #[test]
    fn a_kind_must_offer_the_face_and_a_child_inherits_it() {
        let mut bare_kind = Kind::of("box");
        bare_kind.faces.push("top".into());
        let bare = Library::new(vec![bare_kind]);
        let upper = box_thing(
            "upper",
            [Length::inches(1); 3],
            Some(seat("left", [Length::ZERO, Length::ZERO], Length::ZERO)),
        );
        let solved = solve(
            &Model {
                things: vec![base(), upper],
            },
            &bare,
        );
        assert!(
            solved
                .flags
                .iter()
                .any(|f| f.message.contains("does not offer")),
            "{:?}",
            solved.flags
        );

        let mut child = Kind::of("child");
        child.parents.push(KindRef::new("box"));
        let inherited = Library::new(vec![Kind::rectangular("box"), child]);
        let mut upper = box_thing(
            "upper",
            [Length::inches(1); 3],
            Some(seat("top", [Length::ZERO, Length::ZERO], Length::ZERO)),
        );
        upper.kind = KindRef::new("child");
        let solved = solve(
            &Model {
                things: vec![base(), upper],
            },
            &inherited,
        );
        assert!(solved.flags.is_empty(), "{:?}", solved.flags);
        assert_eq!(solved.poses[1].pos[2], Length::feet(1).quanta());
    }
}
