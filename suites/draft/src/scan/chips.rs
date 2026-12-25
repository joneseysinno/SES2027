//! Checking on the drawing itself (ADR 0081, 0200): what is next to check,
//! what lies beside or under what is picked, what a dragged box takes in,
//! and which openings go with a wall. Plain geometry in the view's own frame (ft, y up), so the review
//! screen only draws what these say.

use super::{FindDto, FindPick, Status};
use crate::beside::{self, Way};
use ses_ports::NodeRef;

/// What a find is, for what goes with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// A wall or stem wall.
    Wall,
    /// A door, window or hole.
    Opening,
    /// A floor, roof, foundation or deck outline.
    Outline,
    /// A framing bay, footing, beam or anything else.
    Other,
}

pub fn sort_of(kind: &str) -> Sort {
    match kind.split('/').next().unwrap_or("") {
        "wall" => Sort::Wall,
        "support" if kind == "support/stem-wall" => Sort::Wall,
        "void" | "filler" => Sort::Opening,
        "floor" | "roof" | "foundation" => Sort::Outline,
        _ => Sort::Other,
    }
}

/// The next find to check after `now`: in `order` (least sure first, as
/// the learner ranks them), the first unchecked one after `now`, going
/// round to the start.
pub fn next_to_check(order: &[NodeRef], picks: &[FindPick], now: Option<NodeRef>) -> Option<NodeRef> {
    let open = |id: &NodeRef| picks.iter().any(|p| p.id == *id && p.status == Status::Unchecked);
    let from = now.and_then(|n| order.iter().position(|x| *x == n)).map(|i| i + 1).unwrap_or(0);
    order[from.min(order.len())..].iter().chain(order[..from.min(order.len())].iter()).find(|id| open(id)).copied()
}

/// What a find goes with when they are gone along one by one: walls with
/// walls, posts with posts, doors with windows.
pub fn like(kind: &str) -> String {
    match sort_of(kind) {
        Sort::Wall => "wall".into(),
        Sort::Opening => "opening".into(),
        _ => kind.split('/').take(2).collect::<Vec<_>>().join("/"),
    }
}

/// The unchecked find nearest to `now` once it is judged: one like it
/// while there is one, so a run of walls is gone along wall by wall.
pub fn next_beside(places: &[(NodeRef, String, [f64; 4])], picks: &[FindPick], now: NodeRef) -> Option<NodeRef> {
    let (_, like, from) = places.iter().find(|p| p.0 == now)?;
    let open = |id: NodeRef| id != now && picks.iter().any(|p| p.id == id && p.status == Status::Unchecked);
    let of = |same: bool| beside::nearest(from, places.iter().filter(|p| open(p.0) && (p.1 == *like) == same).map(|p| (p.0, p.2)));
    of(true).or_else(|| of(false))
}

/// The find like it that lies that `way` from `now`.
pub fn toward(places: &[(NodeRef, String, [f64; 4])], now: NodeRef, way: Way) -> Option<NodeRef> {
    let (_, like, from) = places.iter().find(|p| p.0 == now)?;
    beside::toward(from, way, places.iter().filter(|p| p.0 != now && p.1 == *like).map(|p| (p.0, p.2)))
}

/// Least sure first, then by mark: the order Tab walks.
pub fn check_order(finds: &[FindDto], learned: &[NodeRef]) -> Vec<NodeRef> {
    let mut v: Vec<&FindDto> = finds.iter().collect();
    v.sort_by(|a, b| {
        let la = learned.iter().position(|x| *x == a.id).unwrap_or(usize::MAX);
        let lb = learned.iter().position(|x| *x == b.id).unwrap_or(usize::MAX);
        la.cmp(&lb).then(a.confidence.total_cmp(&b.confidence)).then(a.key.cmp(&b.key))
    });
    v.into_iter().map(|f| f.id).collect()
}

/// A dragged box takes in a find when the find lies wholly inside it.
/// `bx` and `g` are [x0, y0, x1, y1] in either order.
pub fn inside(bx: [f64; 4], g: [f64; 4]) -> bool {
    let (x0, x1) = (bx[0].min(bx[2]), bx[0].max(bx[2]));
    let (y0, y1) = (bx[1].min(bx[3]), bx[1].max(bx[3]));
    g[0].min(g[2]) >= x0 && g[0].max(g[2]) <= x1 && g[1].min(g[3]) >= y0 && g[1].max(g[3]) <= y1
}

/// The wall and the openings in it: Shift with accept takes them all
/// (aj, 2026-12-15); a plain accept takes the wall alone.
pub fn with_openings(wall: NodeRef, finds: &[FindDto]) -> Vec<NodeRef> {
    let mut v = vec![wall];
    v.extend(finds.iter().filter(|f| f.host == Some(wall) && sort_of(&f.proposed) == Sort::Opening).map(|f| f.id));
    v
}

/// "12 left to check" over the finds shown.
pub fn left(picks: &[FindPick], shown: &[NodeRef]) -> usize {
    picks.iter().filter(|p| p.status == Status::Unchecked && shown.contains(&p.id)).count()
}

/// What to pick when `now` is clicked again at `p` (ADR 0173): the next
/// thing lying there, smallest first, then round again. A floor under its
/// trusses is two clicks away.
pub fn next_under(boxes: &[(NodeRef, [f64; 4])], now: NodeRef, p: [f64; 2], reach: f64) -> NodeRef {
    let area = |b: &[f64; 4]| (b[2] - b[0]) * (b[3] - b[1]);
    let mut here: Vec<&(NodeRef, [f64; 4])> = boxes.iter().filter(|(_, b)| p[0] > b[0] - reach && p[0] < b[2] + reach && p[1] > b[1] - reach && p[1] < b[3] + reach).collect();
    here.sort_by(|a, b| area(&a.1).total_cmp(&area(&b.1)));
    let at = here.iter().position(|x| x.0 == now).map_or(0, |i| i + 1);
    here.get(at).or(here.first()).map_or(now, |x| x.0)
}

#[cfg(test)]
mod tests {
    use super::super::FindShape;
    use super::*;

    fn n(i: u128) -> NodeRef {
        NodeRef::new(54, i)
    }

    fn line(a: [f64; 2], b: [f64; 2]) -> FindShape {
        FindShape::Line { a, b, width: 0.5 }
    }

    fn find(i: u128, kind: &str, host: Option<NodeRef>, sure: f64) -> FindDto {
        FindDto { id: n(i), key: format!("K{i}"), proposed: kind.into(), confidence: sure, why: String::new(), shape: line([0.0, 0.0], [10.0, 0.0]), host, props: vec![], made: None }
    }

    #[test]
    fn tab_walks_unchecked_least_sure_first_and_goes_round() {
        let finds = vec![find(1, "wall", None, 0.9), find(2, "wall", None, 0.4), find(3, "wall", None, 0.6)];
        let order = check_order(&finds, &[]);
        assert_eq!(order, vec![n(2), n(3), n(1)]);
        let mut picks: Vec<FindPick> = finds.iter().map(|f| FindPick::new(f.id, Status::Unchecked, "wall")).collect();
        assert_eq!(next_to_check(&order, &picks, None), Some(n(2)));
        assert_eq!(next_to_check(&order, &picks, Some(n(2))), Some(n(3)));
        picks[2].status = Status::Confirmed;
        assert_eq!(next_to_check(&order, &picks, Some(n(2))), Some(n(1)));
        assert_eq!(next_to_check(&order, &picks, Some(n(1))), Some(n(2)));
        for p in &mut picks {
            p.status = Status::Rejected;
        }
        assert_eq!(next_to_check(&order, &picks, Some(n(1))), None);
        // The learner's order comes first.
        assert_eq!(check_order(&finds, &[n(1)])[0], n(1));
    }

    #[test]
    fn after_a_wall_comes_the_wall_beside_it() {
        // Walls 1, 2, 3 in a row, a window in 1, wall 4 far off.
        let places = [(n(1), like("wall"), [0.0, 0.0, 10.0, 0.5]), (n(2), like("wall"), [10.0, 0.0, 20.0, 0.5]), (n(3), like("wall"), [20.0, 0.0, 30.0, 0.5]), (n(4), like("wall"), [90.0, 0.0, 99.0, 0.5]), (n(5), like("filler/window"), [3.0, 0.0, 6.0, 0.5])];
        let mut picks: Vec<FindPick> = places.iter().map(|p| FindPick::new(p.0, Status::Unchecked, "wall")).collect();
        assert_eq!(next_beside(&places, &picks, n(1)), Some(n(2)));
        picks[1].status = Status::Confirmed;
        assert_eq!(next_beside(&places, &picks, n(1)), Some(n(3)));
        for p in &mut picks[..4] {
            p.status = Status::Confirmed;
        }
        assert_eq!(next_beside(&places, &picks, n(4)), Some(n(5)), "no wall is left, so the window");
        assert_eq!(toward(&places, n(1), Way::Right), Some(n(2)), "checked or not");
        assert_eq!(toward(&places, n(1), Way::Left), None);
        assert_ne!(like("member/column/post"), like("member/truss"));
        assert_eq!(like("filler/door"), like("void/opening"));
    }

    #[test]
    fn a_box_takes_what_lies_wholly_inside() {
        assert!(inside([10.0, 10.0, 0.0, 0.0], [1.0, 1.0, 9.0, 2.0]));
        assert!(!inside([0.0, 0.0, 10.0, 10.0], [1.0, 1.0, 11.0, 2.0]));
    }

    #[test]
    fn shift_accept_takes_the_openings_in_the_wall() {
        let finds = vec![find(1, "wall", None, 0.9), find(2, "filler/door", Some(n(1)), 0.9), find(3, "filler/window", Some(n(9)), 0.9), find(4, "wall", Some(n(1)), 0.9)];
        assert_eq!(with_openings(n(1), &finds), vec![n(1), n(2)]);
        let picks: Vec<FindPick> = finds.iter().map(|f| FindPick::new(f.id, Status::Unchecked, "wall")).collect();
        assert_eq!(left(&picks, &[n(1), n(2)]), 2);
    }

    #[test]
    fn a_second_click_goes_to_what_lies_under() {
        let id = |i: u128| NodeRef::new(54, i);
        let boxes = [(id(1), [0.0, 0.0, 40.0, 30.0]), (id(2), [0.0, 0.0, 20.0, 30.0]), (id(3), [0.0, 9.8, 20.0, 10.2]), (id(4), [30.0, 0.0, 40.0, 30.0])];
        let next = |now| next_under(&boxes, id(now), [5.0, 10.0], 0.3);
        assert_eq!([next(3), next(2), next(1), next(4)], [id(2), id(1), id(3), id(3)]);
        assert_eq!(next_under(&boxes, id(1), [90.0, 90.0], 0.3), id(1));
    }
}
