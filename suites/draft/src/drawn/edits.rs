//! Where the usual CAD edits leave a drawn thing (ADR 0202): mirrored,
//! repeated, lined up, cut back or stretched to another. Everything here is
//! in the model's frame, in quanta; [`seat`] turns the answer back into a
//! place on a face, so what is stored is still a relationship.

use ses_system::{Body, Place, Pose, ThingId};
use ses_units::Length;

use crate::dto::Stop;

pub type I3 = [i64; 3];

const UP: I3 = [0, 0, 1];

fn dot(a: I3, b: I3) -> i64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn neg(a: I3) -> I3 {
    a.map(|v| -v)
}

/// A quarter turn to the left of `x`, seen from above.
fn left(x: I3) -> I3 {
    [-x[1], x[0], 0]
}

/// A body standing upright: its low corner in the model, and which way its
/// own x runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Stand {
    pub lo: I3,
    pub way: I3,
    pub body: Body,
}

impl Stand {
    /// `None`: it does not stand upright, square to the model.
    pub fn of(pose: &Pose, body: &Body) -> Option<Stand> {
        if pose.rot[2] != UP {
            return None;
        }
        let s = Stand { lo: pose.pos, way: pose.rot[0], body: body.clone() };
        let size = s.across();
        let back = |k: usize| if s.way[k] + left(s.way)[k] < 0 { size[k] } else { 0 };
        Some(Stand { lo: [pose.pos[0] - back(0), pose.pos[1] - back(1), pose.pos[2]], ..s })
    }

    /// The model's axis it runs along, 0 or 1.
    pub fn axis(&self) -> usize {
        usize::from(self.way[1] != 0)
    }

    /// Its size along the model's axes.
    pub fn across(&self) -> I3 {
        let [x, y, z] = self.body.sizes().map(|l| l.quanta());
        if self.axis() == 0 { [x, y, z] } else { [y, x, z] }
    }

    pub fn hi(&self) -> I3 {
        let s = self.across();
        [0, 1, 2].map(|k| self.lo[k] + s[k])
    }

    pub fn pose(&self) -> Pose {
        let s = self.across();
        let y = left(self.way);
        let from = |k: usize| if self.way[k] + y[k] < 0 { s[k] } else { 0 };
        Pose { rot: [self.way, y, UP], pos: [self.lo[0] + from(0), self.lo[1] + from(1), self.lo[2]] }
    }

    pub fn moved(&self, by: I3) -> Stand {
        Stand { lo: [0, 1, 2].map(|k| self.lo[k] + by[k]), ..self.clone() }
    }

    /// Its mirror image across `at` on the model's axis `k` (twice `at`, so
    /// that a middle is never rounded). What has a front keeps it facing as
    /// a mirror would show it: a run mirrored across its own line, and a
    /// roof (`slopes` along that axis) mirrored along its slope, turn half
    /// way round.
    pub fn mirrored(&self, k: usize, twice: i64, slopes: Option<usize>) -> Stand {
        let mut lo = self.lo;
        lo[k] = twice - self.hi()[k];
        let along = self.axis() == k;
        let round = match (&self.body, slopes) {
            (Body::Prism { .. }, s) => s == Some(k),
            (Body::Box { .. }, _) => !along,
            (Body::Section { .. }, _) => false,
        };
        let body = match &self.body {
            Body::Prism { outline, depth } => {
                // Its own axis to reverse. Half a turn reverses both.
                let own = usize::from(along == round);
                let full = self.body.sizes()[own];
                let mut l: Vec<[Length; 2]> = outline.clone();
                for p in &mut l {
                    p[own] = full - p[own];
                }
                // The other way round now: put it back.
                l.reverse();
                Body::Prism { outline: l, depth: *depth }
            }
            b => b.clone(),
        };
        Stand { lo, way: if round { neg(self.way) } else { self.way }, body }
    }
}

/// The place on `face` of `on` (as solved) that stands `s` where it is.
/// `None`: that face is not level.
pub fn seat(id: &ThingId, face: &str, on: (&Pose, &Body), s: &Stand) -> Option<Place> {
    let f = super::face_pose(on.0, on.1, face)?;
    if f.rot[2] != UP {
        return None;
    }
    let turn = [f.rot[0], left(f.rot[0]), neg(f.rot[0]), neg(left(f.rot[0]))].iter().position(|w| *w == s.way)? as u8;
    let at = s.pose().pos;
    let d = [0, 1, 2].map(|k| at[k] - f.pos[k]);
    let along = |k: usize| Length::from_quanta(dot(d, f.rot[k]));
    Some(Place { on: id.clone(), face: face.into(), at: [along(0), along(1)], gap: along(2), turn, flip: false, locked: false })
}

/// The axis two boxes are lined up on: across a run, or else the one that
/// moves it less.
pub fn line_up_axis(run: Option<usize>, a: ([i64; 2], [i64; 2]), b: ([i64; 2], [i64; 2]), to: Stop) -> usize {
    match run {
        Some(k) => 1 - k,
        None => usize::from(line_up([a.0[1], a.1[1]], [b.0[1], b.1[1]], to).abs() < line_up([a.0[0], a.1[0]], [b.0[0], b.1[0]], to).abs()),
    }
}

/// How far `a` (low, high) goes to line up with `b`: the sides facing the
/// same way that are nearest to each other, the middles, or the other sides.
pub fn line_up(a: [i64; 2], b: [i64; 2], to: Stop) -> i64 {
    line_up_each(&[a], b, to)[0]
}

/// How far each of `l` goes to line up with `b`. All of them by the same
/// side, the one that is nearest in all.
pub fn line_up_each(l: &[[i64; 2]], b: [i64; 2], to: Stop) -> Vec<i64> {
    let by = |k: usize| l.iter().map(|a| b[k] - a[k]).collect::<Vec<i64>>();
    let (lo, hi) = (by(0), by(1));
    let far = |d: &[i64]| d.iter().map(|v| v.abs()).sum::<i64>();
    let low = far(&lo) <= far(&hi);
    match to {
        Stop::Middle => l.iter().map(|a| (b[0] + b[1] - a[0] - a[1]).div_euclid(2)).collect(),
        Stop::Near => if low { lo } else { hi },
        Stop::Far => if low { hi } else { lo },
    }
}

/// `run` (low, high) taken on to `to`: only the end nearer it moves. The
/// same as it was when it ends there already; `None` when it goes past.
pub fn extend(run: [i64; 2], to: [i64; 2], stop: Stop) -> Option<[i64; 2]> {
    let mid = |r: [i64; 2]| r[0] + r[1];
    let out = if mid(to) >= mid(run) {
        [run[0], face(to, stop, true)]
    } else {
        [face(to, stop, false), run[1]]
    };
    (out[0] <= run[0] && out[1] >= run[1]).then_some(out)
}

/// Why some runs cannot all be cut at one thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoCut {
    /// This one has nothing to cut, or would be gone.
    One(usize),
    /// Each can be cut, but not all with the same side left.
    Sides,
}

/// A run, what it is cut at, and where on that.
pub type Cut = ([i64; 2], [i64; 2], Stop);

/// Runs side by side, each cut at its `to`. The same side of all of them
/// stays: the one that is longer in all, or the shorter one. A run that
/// ends there already comes back as it was, but not when all of them do.
pub fn trim(l: &[Cut], shorter: bool) -> Result<Vec<[i64; 2]>, NoCut> {
    let long = |r: [i64; 2]| r[1] - r[0];
    // Only what the cut leaves shorter than it was, and not gone.
    let left = |low: bool| {
        l.iter().map(move |(run, to, stop)| {
            let r = if low { [run[0], face(*to, *stop, true)] } else { [face(*to, *stop, false), run[1]] };
            (long(r) > 0 && r[0] >= run[0] && r[1] <= run[1]).then_some(r)
        })
    };
    let cuts = |r: &Option<[i64; 2]>, i: usize| r.is_some_and(|r| r != l[i].0);
    let (low, high): (Vec<_>, Vec<_>) = (left(true).collect(), left(false).collect());
    let mut sides: Vec<Vec<[i64; 2]>> = [&low, &high]
        .into_iter()
        .filter(|s| s.iter().enumerate().any(|(i, r)| cuts(r, i)))
        .filter_map(|s| s.iter().copied().collect())
        .collect();
    let total = |s: &[[i64; 2]]| s.iter().map(|r| long(*r)).sum::<i64>();
    sides.sort_by_key(|s| if shorter { total(s) } else { -total(s) });
    if sides.is_empty() {
        let none = (0..l.len()).find(|i| low[*i].is_none() && high[*i].is_none());
        let stays = || (0..l.len()).all(|i| !cuts(&low[i], i) && !cuts(&high[i], i)).then_some(0);
        return Err(none.or_else(stays).map_or(NoCut::Sides, NoCut::One));
    }
    Ok(sides.swap_remove(0))
}

/// Where a run coming from the low side (`up`), or the high, stops at `to`.
fn face(to: [i64; 2], stop: Stop, up: bool) -> i64 {
    match (stop, up) {
        (Stop::Near, true) | (Stop::Far, false) => to[0],
        (Stop::Near, false) | (Stop::Far, true) => to[1],
        (Stop::Middle, _) => (to[0] + to[1]).div_euclid(2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(x: i64, y: i64, z: i64) -> Body {
        Body::new_box(Length::from_quanta(x), Length::from_quanta(y), Length::from_quanta(z))
    }

    fn boxes() -> ses_system::Library {
        ses_system::Library::new(vec![ses_system::Kind::rectangular("box")])
    }

    #[test]
    fn a_stand_reads_and_seats_the_same_whichever_way_it_runs() {
        let slab = boxed(1000, 800, 10);
        for on_way in [[1, 0, 0], [0, 1, 0], [-1, 0, 0], [0, -1, 0]] {
            let on = Stand { lo: [50, 60, 5], way: on_way, body: slab.clone() }.pose();
            for way in [[1, 0, 0], [0, 1, 0], [-1, 0, 0], [0, -1, 0]] {
                let s = Stand { lo: [130, 240, 15], way, body: boxed(300, 20, 90) };
                assert_eq!(Stand::of(&s.pose(), &s.body).unwrap(), s);
                assert_eq!(s.axis(), usize::from(way[0] == 0));
                let p = seat(&"slab".into(), "top", (&on, &slab), &s).unwrap();
                assert_eq!(p.gap, Length::ZERO);
                // The solver stands it in the same spot.
                let mut m = ses_system::Model::default();
                let mut t = ses_system::Thing::new("slab", "box", ses_system::Level::Element);
                t.body = slab.clone();
                m.things.push(t);
                let mut t = ses_system::Thing::new("run", "box", ses_system::Level::Element);
                (t.body, t.place) = (s.body.clone(), Some(p));
                m.things.push(t);
                let solved = ses_system::solve(&m, &boxes());
                let there = solved.poses[1].pos;
                let f = super::super::face_pose(&on, &slab, "bottom").unwrap();
                let back = [0, 1, 2].map(|k| on.pos[k] + (0..3).map(|j| on.rot[j][k] * (there[j] - solved.poses[0].pos[j])).sum::<i64>());
                assert_eq!((back, f.pos[2]), (s.pose().pos, 5));
            }
        }
        assert!(seat(&"slab".into(), "front", (&Pose::START, &slab), &Stand { lo: [0; 3], way: [1, 0, 0], body: slab.clone() }).is_none());
    }

    #[test]
    fn a_mirror_image_keeps_what_a_mirror_keeps() {
        let wall = Stand { lo: [100, 0, 0], way: [1, 0, 0], body: boxed(200, 10, 90) };
        // Across a line square to it: the same front, on the other side.
        let m = wall.mirrored(0, 100, None);
        assert_eq!((m.lo, m.way), ([-200, 0, 0], [1, 0, 0]));
        // Across a line beside it: its front faces the other way.
        let m = wall.mirrored(1, 100, None);
        assert_eq!((m.lo, m.way), ([100, 90, 0], [-1, 0, 0]));
        assert_eq!(m.mirrored(1, 100, None), wall);

        // An L: the leg changes sides, and it still turns the same way round.
        let q = Length::from_quanta;
        let l = |p: &[[i64; 2]]| Body::Prism { outline: p.iter().map(|[x, y]| [q(*x), q(*y)]).collect(), depth: q(10) };
        let corners = |s: &Stand| {
            let Body::Prism { outline, .. } = &s.body else { panic!() };
            let p = s.pose();
            let mut out: Vec<[i64; 2]> = outline.iter().map(|[x, y]| [0, 1].map(|k| p.pos[k] + p.rot[0][k] * x.quanta() + p.rot[1][k] * y.quanta())).collect();
            out.sort();
            out
        };
        let area = |s: &Stand| {
            let Body::Prism { outline: o, .. } = &s.body else { panic!() };
            (0..o.len()).map(|i| (o[i], o[(i + 1) % o.len()])).map(|(a, b)| a[0].quanta() * b[1].quanta() - b[0].quanta() * a[1].quanta()).sum::<i64>()
        };
        for way in [[1, 0, 0], [0, 1, 0], [-1, 0, 0], [0, -1, 0]] {
            let s = Stand { lo: [100, 40, 0], way, body: l(&[[0, 0], [60, 0], [60, 10], [10, 10], [10, 30], [0, 30]]) };
            for k in [0, 1] {
                for slopes in [None, Some(0), Some(1)] {
                    let m = s.mirrored(k, 0, slopes);
                    let mut want: Vec<[i64; 2]> = corners(&s).into_iter().map(|mut c| { c[k] = -c[k]; c }).collect();
                    want.sort();
                    assert_eq!(corners(&m), want, "{way:?} across {k}, slope {slopes:?}");
                    assert_eq!(area(&m), area(&s));
                }
            }
        }
    }

    #[test]
    fn an_end_stops_at_what_it_is_taken_to() {
        let at = [100, 110];
        assert_eq!(extend([0, 60], at, Stop::Near), Some([0, 100]));
        assert_eq!(extend([0, 60], at, Stop::Middle), Some([0, 105]));
        assert_eq!(extend([0, 60], at, Stop::Far), Some([0, 110]));
        assert_eq!(extend([150, 200], at, Stop::Near), Some([110, 200]));
        assert_eq!(extend([150, 200], at, Stop::Far), Some([100, 200]));
        assert_eq!(extend([0, 200], at, Stop::Near), None, "it goes past");
        assert_eq!(extend([0, 100], at, Stop::Near), Some([0, 100]), "it is there already");

        assert_eq!(trim(&[([0, 200], at, Stop::Near)], false), Ok(vec![[0, 100]]));
        assert_eq!(trim(&[([0, 200], at, Stop::Near)], true), Ok(vec![[110, 200]]));
        assert_eq!(trim(&[([0, 200], at, Stop::Far)], false), Ok(vec![[0, 110]]));
        assert_eq!(trim(&[([0, 104], at, Stop::Near)], false), Ok(vec![[0, 100]]), "only its end is past it");
        assert_eq!(trim(&[([0, 104], at, Stop::Near)], true), Ok(vec![[0, 100]]));
        assert_eq!(trim(&[([0, 60], at, Stop::Near)], false), Err(NoCut::One(0)), "it does not reach");
        assert_eq!(trim(&[([0, 100], at, Stop::Near)], false), Err(NoCut::One(0)), "it is there already");
    }

    #[test]
    fn several_are_cut_with_the_same_side_left() {
        let at = [100, 110];
        let cut = |l: &[[i64; 2]], shorter| trim(&l.iter().map(|r| (*r, at, Stop::Near)).collect::<Vec<_>>(), shorter);
        // The second is longer past it, but the low side is longer in all.
        assert_eq!(cut(&[[0, 150], [40, 180]], false), Ok(vec![[0, 100], [40, 100]]));
        assert_eq!(cut(&[[0, 150], [40, 180]], true), Ok(vec![[110, 150], [110, 180]]));
        // One is cut there already, so the others are cut on its side.
        assert_eq!(cut(&[[60, 100], [90, 300]], false), Ok(vec![[60, 100], [90, 100]]));
        assert_eq!(cut(&[[0, 150], [0, 60]], false), Err(NoCut::One(1)));
        assert_eq!(cut(&[[0, 105], [104, 200]], false), Err(NoCut::Sides));
    }

    #[test]
    fn like_sides_line_up() {
        assert_eq!(line_up([0, 10], [30, 36], Stop::Near), 26);
        assert_eq!(line_up([0, 10], [30, 36], Stop::Far), 30);
        assert_eq!(line_up([0, 10], [30, 36], Stop::Middle), 28);
        // Nearest by itself, the second would go by its other side.
        assert_eq!(line_up_each(&[[0, 10], [31, 35], [10, 20]], [30, 36], Stop::Near), [26, 1, 16]);
        let (a, b) = (([0, 0], [10, 10]), ([50, 4], [60, 14]));
        assert_eq!(line_up_axis(None, a, b, Stop::Near), 1);
        assert_eq!(line_up_axis(Some(1), a, b, Stop::Near), 0);
    }
}
