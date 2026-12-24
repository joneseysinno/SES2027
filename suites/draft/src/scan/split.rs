//! Splitting what was read (ADR 0173): a wall along its own line where its
//! plate steps, a floor or a roof where its elevation does, a beam at a
//! post, a bay of trusses where the span changes. Each piece is a find of
//! its own, with its own values; the two stay in line and share their
//! joint. Plain geometry, in the view's own frame, ft.

use ses_ports::NodeRef;

use super::pieces;
use super::{FindDto, FindPick, FindShape, Status};

/// Nothing shorter than this is left by a split, ft.
pub const LEAST: f64 = 0.5;
/// Ends this close are one joint, ft.
const JOINT: f64 = 0.1;
/// Marks a find as a piece of what was one: `true` on the first, the first's
/// id on the others.
pub const SPLIT: &str = "split";

/// One side of a split.
#[derive(Debug, Clone, PartialEq)]
pub struct Half {
    pub shape: FindShape,
    /// The typed values the side keeps: all of them, with the pieces and
    /// pitches that fall on it.
    pub set: Vec<(String, String)>,
}

/// Is a point on the second side?
pub fn past(shape: &FindShape, at: [f64; 2], across_x: bool, p: [f64; 2]) -> bool {
    match shape {
        FindShape::Line { a, b, .. } => {
            let d = [b[0] - a[0], b[1] - a[1]];
            (p[0] - at[0]) * d[0] + (p[1] - at[1]) * d[1] > 0.0
        }
        FindShape::Rect { .. } => if across_x { p[0] > at[0] } else { p[1] > at[1] },
    }
}

/// Split `shape` at `at`: a line there along it; a box by a cut that runs
/// north-south (`across_x`) or east-west.
pub fn split(shape: &FindShape, set: &[(String, String)], at: [f64; 2], across_x: bool) -> Result<[Half; 2], String> {
    let small = || format!("Split it at least {} in from its end.", (LEAST * 12.0).round());
    match shape {
        FindShape::Line { a, b, width } => {
            let d = [b[0] - a[0], b[1] - a[1]];
            let len = d[0].hypot(d[1]).max(1e-9);
            let s = ((at[0] - a[0]) * d[0] + (at[1] - a[1]) * d[1]) / len;
            if s < LEAST || s > len - LEAST {
                return Err(small());
            }
            let m = [a[0] + d[0] * s / len, a[1] + d[1] * s / len];
            let half = |a, b| Half { shape: FindShape::Line { a, b, width: *width }, set: set.to_vec() };
            Ok([half(*a, m), half(m, *b)])
        }
        FindShape::Rect { .. } => {
            let pick = FindPick { set: set.to_vec(), ..FindPick::new(NodeRef::new(0, 0), Status::Confirmed, "") };
            let own = pieces::pieces_of(Some(&pick)).unwrap_or_else(|| vec![shape.bounds()]);
            let mut pitches = pieces::pitches_of(Some(&pick));
            pitches.resize(own.len(), None);
            let (lo, hi, c) = if across_x { (0, 2, at[0]) } else { (1, 3, at[1]) };
            let mut sides: [Vec<([f64; 4], Option<f64>)>; 2] = [vec![], vec![]];
            for (r, p) in own.into_iter().zip(pitches) {
                let (mut one, mut two) = (r, r);
                one[hi] = r[hi].min(c);
                two[lo] = r[lo].max(c);
                for (side, q) in sides.iter_mut().zip([one, two]) {
                    if q[hi] - q[lo] > 0.01 {
                        side.push((q, p));
                    }
                }
            }
            let make = |side: Vec<([f64; 4], Option<f64>)>| -> Result<Half, String> {
                let rs: Vec<[f64; 4]> = side.iter().map(|s| s.0).collect();
                if rs.is_empty() {
                    return Err(small());
                }
                let b = pieces::bounds(&rs);
                if b[hi] - b[lo] < LEAST {
                    return Err(small());
                }
                let mut set: Vec<(String, String)> = set.iter().filter(|(k, _)| k != "pieces" && k != "pitches").cloned().collect();
                if rs.len() > 1 {
                    set.push(("pieces".into(), pieces::format_pieces(&rs)));
                }
                if side.iter().any(|s| s.1.is_some()) {
                    set.push(("pitches".into(), pieces::format_pitches(&side.iter().map(|s| s.1).collect::<Vec<_>>())));
                }
                Ok(Half { shape: FindShape::Rect { x0: b[0], y0: b[1], x1: b[2], y1: b[3] }, set })
            };
            let [one, two] = sides;
            Ok([make(one)?, make(two)?])
        }
    }
}

/// Two pieces as one again, when they still meet: lines end to end, or
/// boxes. `None` when they do not.
pub fn join(a: (&FindShape, &[(String, String)]), b: (&FindShape, &[(String, String)])) -> Option<Half> {
    let near = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < JOINT;
    match (a.0, b.0) {
        (FindShape::Line { a: a0, b: a1, width }, FindShape::Line { a: b0, b: b1, .. }) => {
            if a.0.runs_x() != b.0.runs_x() {
                return None;
            }
            let ends = [(*a0, *a1, *b0, *b1), (*a0, *a1, *b1, *b0), (*a1, *a0, *b0, *b1), (*a1, *a0, *b1, *b0)];
            let (far, _, _, other) = ends.into_iter().find(|(_, x, y, _)| near(*x, *y))?;
            // The way it ran before.
            let (p, q) = if near(far, *a0) { (far, other) } else { (other, far) };
            Some(Half { shape: FindShape::Line { a: p, b: q, width: *width }, set: a.1.to_vec() })
        }
        (FindShape::Rect { .. }, FindShape::Rect { .. }) => {
            let of = |s: &FindShape, set: &[(String, String)]| {
                let pick = FindPick { set: set.to_vec(), ..FindPick::new(NodeRef::new(0, 0), Status::Confirmed, "") };
                let rs = pieces::pieces_of(Some(&pick)).unwrap_or_else(|| vec![s.bounds()]);
                let mut ps = pieces::pitches_of(Some(&pick));
                ps.resize(rs.len(), None);
                (rs, ps)
            };
            let ((mut rs, mut ps), (r2, p2)) = (of(a.0, a.1), of(b.0, b.1));
            let touch = rs.iter().any(|x| r2.iter().any(|y| x[0].max(y[0]) < x[2].min(y[2]) + JOINT && x[1].max(y[1]) < x[3].min(y[3]) + JOINT));
            if !touch {
                return None;
            }
            rs.extend(r2);
            ps.extend(p2);
            let bx = pieces::bounds(&rs);
            let whole = (pieces::area(&rs) - (bx[2] - bx[0]) * (bx[3] - bx[1])).abs() < 0.5 && ps.iter().all(|p| *p == ps[0]);
            let mut set: Vec<(String, String)> = a.1.iter().filter(|(k, _)| k != "pieces" && k != "pitches").cloned().collect();
            if whole {
                if let Some(p) = ps[0] {
                    set.push(("pitches".into(), format!("{p}")));
                }
            } else {
                set.push(("pieces".into(), pieces::format_pieces(&rs)));
                if ps.iter().any(Option::is_some) {
                    set.push(("pitches".into(), pieces::format_pitches(&ps)));
                }
            }
            Some(Half { shape: FindShape::Rect { x0: bx[0], y0: bx[1], x1: bx[2], y1: bx[3] }, set })
        }
        _ => None,
    }
}

/// The split a find belongs to: the first piece's id.
pub fn family_of(find: &FindDto, pick: Option<&FindPick>) -> Option<NodeRef> {
    let v = pick.and_then(|p| p.value(SPLIT)).or_else(|| find.prop(SPLIT))?;
    Some(v.parse().unwrap_or(find.id))
}

fn now(f: &FindDto, p: Option<&FindPick>) -> FindShape {
    p.and_then(|p| p.moved.clone()).unwrap_or_else(|| f.shape.clone())
}

/// Dragging a piece's end or side brings the piece it shares that joint
/// with along, so no gap opens in the line: the others' new shapes.
pub fn follow(finds: &[(FindDto, FindPick)], moved: NodeRef, to: &FindShape) -> Vec<(NodeRef, FindShape)> {
    let Some((f, p)) = finds.iter().find(|(f, _)| f.id == moved) else { return Vec::new() };
    let Some(fam) = family_of(f, Some(p)) else { return Vec::new() };
    let was = now(f, Some(p));
    let near = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < JOINT;
    let mut out = Vec::new();
    for (o, op) in finds.iter().filter(|(o, op)| o.id != moved && op.status != Status::Rejected && family_of(o, Some(op)) == Some(fam)) {
        let is = now(o, Some(op));
        let new = match (&was, to, &is) {
            (FindShape::Line { a: w0, b: w1, .. }, FindShape::Line { a: t0, b: t1, .. }, FindShape::Line { a, b, width }) => {
                let go = |q: [f64; 2]| if near(q, *w0) { *t0 } else if near(q, *w1) { *t1 } else { q };
                let (a, b) = (go(*a), go(*b));
                // Moving the whole line sideways brings the neighbour's end
                // only along it, never out of square.
                let square = (a[0] - b[0]).abs() < 1e-6 || (a[1] - b[1]).abs() < 1e-6;
                (square && (a[0] - b[0]).hypot(a[1] - b[1]) >= LEAST).then_some(FindShape::Line { a, b, width: *width })
            }
            (FindShape::Rect { .. }, FindShape::Rect { .. }, FindShape::Rect { .. }) if op.value("pieces").is_none() => {
                let (w, t, mut r) = (was.bounds(), to.bounds(), is.bounds());
                for (mine, theirs) in [(2, 0), (0, 2), (3, 1), (1, 3)] {
                    let k = 1 - mine % 2;
                    let beside = r[k].max(w[k]) < r[k + 2].min(w[k + 2]) - JOINT;
                    if beside && (w[mine] - r[theirs]).abs() < JOINT {
                        r[theirs] = t[mine];
                    }
                }
                (r[2] - r[0] >= LEAST && r[3] - r[1] >= LEAST).then_some(FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] })
            }
            _ => None,
        };
        if let Some(n) = new.filter(|n| *n != is) {
            out.push((o.id, n));
        }
    }
    out
}

/// What a cut drawn from `a` to `b` (the same point: a click) splits, and
/// where: the find picked, when the cut is on it; else the line it crosses;
/// else the smallest area it is in. An area is cut the way the cut was
/// drawn, or across its longer side from a click. `finds` as drawn on the
/// plan.
pub fn cut(finds: &[(FindDto, FindPick)], picked: Option<NodeRef>, a: [f64; 2], b: [f64; 2]) -> Result<(NodeRef, [f64; 2], bool), String> {
    let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let splits = |k: &str| matches!(k, "wall" | "support/stem-wall" | "support/footing" | "floor" | "foundation" | "roof" | "floor/deck") || (k.starts_with("member/") && !k.starts_with("member/column") && !k.contains("header"));
    let (dx, dy) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
    let drawn = dx.max(dy) >= 0.5;
    let on: Vec<(NodeRef, FindShape, f64)> = finds
        .iter()
        .filter(|(_, p)| p.status != Status::Rejected && splits(&p.kind))
        .filter_map(|(f, p)| {
            let s = now(f, Some(p));
            let r = s.bounds();
            let line = matches!(s, FindShape::Line { .. });
            // A cut drawn along a wall divides the floor there, not the wall.
            if drawn && s.runs_x() == Some(dx > dy) {
                return None;
            }
            let reach = if line { 1.0 } else { 0.0 };
            let has = |q: [f64; 2]| q[0] > r[0] - reach && q[0] < r[2] + reach && q[1] > r[1] - reach && q[1] < r[3] + reach;
            // A cut drawn right across a line is on it wherever its middle is.
            let crosses = line && drawn && a[0].min(b[0]) < r[2] && a[0].max(b[0]) > r[0] && a[1].min(b[1]) < r[3] && a[1].max(b[1]) > r[1];
            let size = if line { 0.0 } else { (r[2] - r[0]) * (r[3] - r[1]) };
            // Walls before the footings under them.
            (has(m) || crosses).then_some((f.id, s, size + f64::from(u8::from(p.kind == "support/footing"))))
        })
        .collect();
    let (id, s, _) = on
        .iter()
        .find(|x| Some(x.0) == picked)
        .or_else(|| on.iter().min_by(|x, y| x.2.total_cmp(&y.2)))
        .ok_or("Click on a wall, a beam, a floor, a roof or a framing bay to split it there.")?;
    let r = s.bounds();
    let across_x = if !drawn { r[2] - r[0] >= r[3] - r[1] } else { dy > dx };
    Ok((*id, m, across_x))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: [f64; 2], b: [f64; 2]) -> FindShape {
        FindShape::Line { a, b, width: 0.5 }
    }
    fn rect(r: [f64; 4]) -> FindShape {
        FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] }
    }
    fn find(i: u128, shape: FindShape, split: &str) -> (FindDto, FindPick) {
        let id = NodeRef::new(54, i);
        let f = FindDto { id, key: format!("W{i}"), proposed: "wall".into(), confidence: 1.0, why: String::new(), shape, host: None, props: vec![(SPLIT.into(), split.into())], made: None };
        (f, FindPick::new(id, Status::Confirmed, "wall"))
    }

    #[test]
    fn a_wall_splits_on_its_own_line_and_joins_back() {
        let w = line([0.0, 4.0], [30.0, 4.0]);
        let set = vec![("plate_ft".to_string(), "9".to_string())];
        // Clicked a little off the line: the split is on it.
        let [a, b] = split(&w, &set, [12.0, 4.4], false).unwrap();
        assert_eq!((&a.shape, &b.shape), (&line([0.0, 4.0], [12.0, 4.0]), &line([12.0, 4.0], [30.0, 4.0])));
        assert_eq!((&a.set, &b.set), (&set, &set));
        assert!(split(&w, &set, [29.8, 4.0], false).is_err());
        assert!(past(&w, [12.0, 4.0], false, [13.0, 4.0]) && !past(&w, [12.0, 4.0], false, [11.0, 4.0]));
        assert_eq!(join((&a.shape, &a.set), (&b.shape, &b.set)).unwrap().shape, w);
        assert_eq!(join((&a.shape, &a.set), (&line([14.0, 4.0], [30.0, 4.0]), &b.set)), None);
    }

    #[test]
    fn a_floor_splits_with_its_pieces_and_a_roof_with_its_pitches() {
        let set = vec![("pieces".to_string(), "0 0 20 10; 0 10 10 20".to_string()), ("pitches".to_string(), "6;10".to_string())];
        let [w, e] = split(&rect([0.0, 0.0, 20.0, 20.0]), &set, [5.0, 3.0], true).unwrap();
        assert_eq!(w.shape, rect([0.0, 0.0, 5.0, 20.0]));
        assert_eq!(e.shape, rect([5.0, 0.0, 20.0, 20.0]));
        assert_eq!(e.set[0].1, "5.000 0.000 20.000 10.000; 5.000 10.000 10.000 20.000");
        assert_eq!(e.set[1].1, "6;10");
        // The far arm of the L is one box.
        let [_, far] = split(&rect([0.0, 0.0, 20.0, 20.0]), &set, [12.0, 3.0], true).unwrap();
        assert_eq!((far.shape, far.set), (rect([12.0, 0.0, 20.0, 10.0]), vec![("pitches".to_string(), "6".to_string())]));
        let [a, b] = split(&rect([0.0, 0.0, 20.0, 20.0]), &[], [0.0, 8.0], false).unwrap();
        assert_eq!(join((&a.shape, &a.set), (&b.shape, &b.set)).unwrap(), Half { shape: rect([0.0, 0.0, 20.0, 20.0]), set: vec![] });
    }

    #[test]
    fn a_cut_finds_what_it_is_on() {
        let kind = |mut f: (FindDto, FindPick), k: &str| { f.1.kind = k.into(); f };
        let fs = [
            kind(find(1, rect([0.0, 0.0, 40.0, 20.0]), "true"), "floor"),
            find(2, line([0.0, 10.0], [40.0, 10.0]), "true"),
            kind(find(3, line([0.0, 10.0], [40.0, 10.0]), "true"), "support/footing"),
            kind(find(4, rect([20.0, 10.0, 40.0, 20.0]), "true"), "member/truss"),
            kind(find(5, rect([5.0, 5.0, 5.5, 5.5]), "true"), "member/column/post"),
        ];
        let at = |a, b, picked: Option<u128>| cut(&fs, picked.map(|i| NodeRef::new(54, i)), a, b).map(|(id, m, x)| (id.id, m, x));
        assert_eq!(at([12.0, 10.3], [12.0, 10.3], None).unwrap().0, 2, "the wall before its footing and the floor");
        assert_eq!(at([12.0, 10.3], [12.0, 10.3], Some(3)).unwrap().0, 3);
        assert_eq!(at([12.0, 4.0], [12.0, 11.0], None).unwrap(), (2, [12.0, 7.5], true), "a cut drawn across the wall");
        assert_eq!(at([30.0, 15.0], [30.0, 15.0], None).unwrap(), (4, [30.0, 15.0], true), "the bay before the floor");
        assert_eq!(at([22.0, 15.0], [30.0, 15.0], Some(1)).unwrap(), (1, [26.0, 15.0], false), "the one picked, cut as drawn");
        assert_eq!(at([5.2, 5.2], [5.2, 5.2], None).unwrap().0, 1, "a post does not split");
        assert_eq!(at([2.0, 10.0], [15.0, 10.0], None).unwrap(), (1, [8.5, 10.0], false), "drawn along a wall, it cuts the floor");
        assert!(at([90.0, 5.0], [90.0, 5.0], None).is_err());
    }

    #[test]
    fn dragging_a_joint_moves_both_pieces() {
        let one = NodeRef::new(54, 1).to_string();
        let walls = [find(1, line([0.0, 4.0], [12.0, 4.0]), "true"), find(2, line([12.0, 4.0], [30.0, 4.0]), &one), find(3, line([12.0, 4.0], [12.0, 20.0]), "true")];
        let got = follow(&walls, walls[0].0.id, &line([0.0, 4.0], [14.0, 4.0]));
        assert_eq!(got, vec![(walls[1].0.id, line([14.0, 4.0], [30.0, 4.0]))], "the wall that only meets it there stays");
        // The outside end moves nothing else.
        assert!(follow(&walls, walls[0].0.id, &line([1.0, 4.0], [12.0, 4.0])).is_empty());
        let floors = [find(1, rect([0.0, 0.0, 10.0, 20.0]), "true"), find(2, rect([10.0, 0.0, 30.0, 20.0]), &one)];
        assert_eq!(follow(&floors, floors[1].0.id, &rect([12.0, 0.0, 30.0, 20.0])), vec![(floors[0].0.id, rect([0.0, 0.0, 12.0, 20.0]))]);
    }
}
