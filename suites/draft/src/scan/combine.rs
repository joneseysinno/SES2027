//! One drawing from several sheets (ADR 0068): plans of the same storey
//! of the same building, from one PDF or several (an architect's floor
//! plan and an engineer's framing plan), become one plan. What both show
//! is one find; what only one shows joins it.
//!
//! This module decides, from shapes and kinds alone, which views belong
//! together and which finds are the same thing; the server does the graph
//! edits.

use super::FindShape;

/// A view as far as grouping goes.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewKey {
    /// [`super::storey_of`] its title.
    pub storey: Option<u8>,
    /// Its outline in the set's frame (lined up), ft.
    pub outline: [f64; 4],
    /// A framing plan (an engineer's sheet) rather than a floor plan.
    pub framing: bool,
    /// Its walls, in the set's frame.
    pub walls: Vec<FindShape>,
}

/// The share of `of`'s wall length that `on` shows too, 0 to 1.
fn shared(of: &[FindShape], on: &[FindShape]) -> f64 {
    let len = |s: &FindShape| {
        let b = s.bounds();
        (b[2] - b[0]).max(b[3] - b[1])
    };
    let all: f64 = of.iter().map(len).sum();
    let both: f64 = of.iter().filter(|w| on.iter().any(|o| same_place(w, o))).map(len).sum();
    if all > 0.0 { both / all } else { 0.0 }
}

/// Views to combine: groups of two or more, the first of each the one the
/// others join (a floor plan before a framing plan, then sheet order).
/// Views of one storey whose outlines barely overlap are other buildings
/// (a house and its detached garage) and stay apart. A framing plan's title
/// says which floor it frames, not whose walls it shows (a one storey
/// house's roof framing sits on the main floor), so it goes to the floor
/// plan that shows most of its walls, and by its title when none does.
pub fn groups(views: &[ViewKey]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut order: Vec<usize> = (0..views.len()).collect();
    // Floor plans first, so a group's first is one.
    order.sort_by_key(|&i| (views[i].framing, i));
    for i in order {
        if views[i].framing {
            let best = out
                .iter()
                .enumerate()
                .filter(|(_, g)| !views[g[0]].framing && views[g[0]].storey.is_some_and(|s| s != 0))
                .map(|(k, g)| (k, shared(&views[i].walls, &views[g[0]].walls)))
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((k, _)) = best.filter(|b| b.1 >= 0.6) {
                out[k].push(i);
                continue;
            }
        }
        let Some(s) = views[i].storey else { continue };
        match out.iter_mut().find(|g| views[g[0]].storey == Some(s) && overlap(views[g[0]].outline, views[i].outline) >= 0.5) {
            Some(g) => g.push(i),
            None => out.push(vec![i]),
        }
    }
    out.retain(|g| g.len() > 1);
    out
}

/// The share of the smaller box the two have in common, 0 to 1.
pub fn overlap(a: [f64; 4], b: [f64; 4]) -> f64 {
    let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let area = |r: [f64; 4]| ((r[2] - r[0]) * (r[3] - r[1])).max(1e-9);
    w * h / area(a).min(area(b))
}

/// Kinds that can be the same thing drawn twice: any wall with any wall
/// (one sheet's wall is the other's stem wall only across storeys, which
/// never meet here), any door or window with any door or window, an
/// outline with an outline.
pub fn family(kind: &str) -> &str {
    match kind {
        "wall" | "support/stem-wall" => "wall",
        "floor" | "foundation" | "roof" => "outline",
        k if k.starts_with("filler/") => "opening",
        k => k.split('/').next().unwrap_or(k),
    }
}

/// The same place on plan: lines on one line (within half the thicker one
/// and 6"), sharing half the shorter one's length; boxes sharing half the
/// smaller one.
pub fn same_place(a: &FindShape, b: &FindShape) -> bool {
    match (a, b) {
        (FindShape::Line { a: a0, b: a1, width: wa }, FindShape::Line { a: b0, b: b1, width: wb }) => {
            let (ra, rb) = (a.runs_x(), b.runs_x());
            if ra.is_none() || ra != rb {
                // Angled lines: their boxes, closely.
                return overlap(a.bounds(), b.bounds()) >= 0.5;
            }
            let x = ra == Some(true);
            let across = |p: [f64; 2], q: [f64; 2]| if x { (p[1] + q[1]) / 2.0 } else { (p[0] + q[0]) / 2.0 };
            let along = |p: [f64; 2], q: [f64; 2]| if x { (p[0].min(q[0]), p[0].max(q[0])) } else { (p[1].min(q[1]), p[1].max(q[1])) };
            if (across(*a0, *a1) - across(*b0, *b1)).abs() > wa.max(*wb) / 2.0 + 0.5 {
                return false;
            }
            let (s0, s1) = along(*a0, *a1);
            let (t0, t1) = along(*b0, *b1);
            let common = s1.min(t1) - s0.max(t0);
            common > 0.0 && common >= 0.5 * (s1 - s0).min(t1 - t0)
        }
        (FindShape::Rect { .. }, FindShape::Rect { .. }) => overlap(a.bounds(), b.bounds()) >= 0.5,
        _ => false,
    }
}

/// `s` moved by `d`, ft.
pub fn shifted(s: &FindShape, d: [f64; 2]) -> FindShape {
    match s {
        FindShape::Line { a, b, width } => FindShape::Line { a: [a[0] + d[0], a[1] + d[1]], b: [b[0] + d[0], b[1] + d[1]], width: *width },
        FindShape::Rect { x0, y0, x1, y1 } => FindShape::Rect { x0: x0 + d[0], y0: y0 + d[1], x1: x1 + d[0], y1: y1 + d[1] },
    }
}

/// A find, as far as matching goes. `host` is its host's index in the
/// same list.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub kind: String,
    pub shape: FindShape,
    pub host: Option<usize>,
}

/// What happens to each of the joining view's finds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fate {
    /// It is this find of the base view.
    Same(usize),
    /// It is new: it joins the base view.
    New,
}

/// Match the joining view's finds (`other`, already moved into the base
/// view's frame) to the base view's. An opening is the same as one only in
/// the wall it was matched to; one diaphragm outline per plan.
pub fn match_finds(base: &[Piece], other: &[Piece]) -> Vec<Fate> {
    let mut fate = vec![Fate::New; other.len()];
    let mut taken = vec![false; base.len()];
    // Hosts first, so an opening knows where its wall went.
    let mut order: Vec<usize> = (0..other.len()).collect();
    order.sort_by_key(|&i| other[i].host.is_some());
    for i in order {
        let o = &other[i];
        let fam = family(&o.kind);
        let host_in_base = o.host.map(|h| match fate.get(h) {
            Some(Fate::Same(b)) => Some(*b),
            _ => None,
        });
        let hit = base.iter().enumerate().find(|(j, b)| {
            if taken[*j] || family(&b.kind) != fam {
                return false;
            }
            match host_in_base {
                // An opening in a wall both show: the same only in it.
                Some(Some(h)) => b.host == Some(h) && same_place(&b.shape, &o.shape),
                // In a wall only this sheet shows: new with it.
                Some(None) => false,
                None => b.host.is_none() && (fam == "outline" || same_place(&b.shape, &o.shape)),
            }
        });
        if let Some((j, _)) = hit {
            taken[j] = true;
            fate[i] = Fate::Same(j);
        }
    }
    fate
}

/// Two values for one prop really differ: numbers by more than a
/// sixteenth, words when they are not the same words.
pub fn differs(a: &str, b: &str) -> bool {
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) => (x - y).abs() > 1.0 / 16.0 / 12.0,
        _ => !a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: [f64; 2], b: [f64; 2], w: f64) -> FindShape {
        FindShape::Line { a, b, width: w }
    }

    #[test]
    fn plans_of_one_storey_of_one_building_go_together() {
        let v = |storey, outline, framing| ViewKey { storey, outline, framing, walls: vec![] };
        let views = vec![
            v(Some(1), [0.0, 0.0, 53.0, 32.0], false),  // main floor plan
            v(Some(2), [-4.5, 0.0, 59.0, 32.0], false), // second floor plan
            v(Some(0), [0.0, 0.0, 53.0, 32.0], true),   // foundation
            v(Some(1), [0.0, 0.0, 53.0, 32.0], true),   // second floor framing
            v(Some(2), [-4.5, 0.0, 59.0, 32.0], true),  // roof framing
            v(Some(1), [80.0, 0.0, 104.0, 24.0], false), // the garage, apart
            v(None, [0.0, 0.0, 53.0, 32.0], false),     // untitled: alone
        ];
        assert_eq!(groups(&views), vec![vec![0, 3], vec![1, 4]]);
        // A framing plan listed first still joins the floor plan.
        let views = vec![v(Some(1), [0.0, 0.0, 53.0, 32.0], true), v(Some(1), [0.0, 0.0, 53.0, 32.0], false)];
        assert_eq!(groups(&views), vec![vec![1, 0]]);
    }

    /// A one storey house with a loft: the roof framing plan shows the main
    /// floor's walls, so it joins that plan and not the loft's.
    #[test]
    fn a_roof_framing_plan_joins_the_plan_whose_walls_it_shows() {
        let house = vec![line([0.0, 0.2], [80.0, 0.2], 0.46), line([0.2, 0.0], [0.2, 50.0], 0.46)];
        let loft = vec![line([7.0, 1.5], [20.0, 1.5], 0.46), line([7.0, 1.5], [7.0, 24.0], 0.29)];
        let views = vec![
            ViewKey { storey: Some(1), outline: [0.0, 0.0, 80.0, 50.0], framing: false, walls: house.clone() },
            ViewKey { storey: Some(2), outline: [7.0, 1.0, 20.0, 27.0], framing: false, walls: loft },
            ViewKey { storey: Some(2), outline: [0.0, 0.0, 80.0, 50.0], framing: true, walls: house },
        ];
        assert_eq!(groups(&views), vec![vec![0, 2]]);
    }

    #[test]
    fn the_same_wall_and_opening_on_two_sheets_are_one() {
        let p = |kind: &str, shape, host| Piece { kind: kind.into(), shape, host };
        let base = vec![
            p("floor", FindShape::Rect { x0: 0.0, y0: 0.0, x1: 53.0, y1: 32.0 }, None),
            p("wall", line([0.0, 0.5], [53.0, 0.5], 1.0), None),
            p("filler/window", line([10.0, 0.5], [13.0, 0.5], 1.0), Some(1)),
        ];
        let other = vec![
            p("floor", FindShape::Rect { x0: 0.0, y0: 0.0, x1: 53.0, y1: 32.0 }, None),
            // The same wall, drawn 1" over and 2 ft shorter.
            p("wall", line([2.0, 0.58], [53.0, 0.58], 1.0), None),
            // The same opening (a door here: the swing is drawn).
            p("filler/door", line([10.1, 0.58], [13.1, 0.58], 1.0), Some(1)),
            // A second opening in it only this sheet shows.
            p("filler/window", line([30.0, 0.58], [33.0, 0.58], 1.0), Some(1)),
            // A wall only this sheet shows, with its door.
            p("wall", line([20.0, 0.0], [20.0, 32.0], 5.5 / 12.0), None),
            p("filler/door", line([20.0, 5.0], [20.0, 8.0], 5.5 / 12.0), Some(4)),
            // A parallel wall 3 ft away is another wall.
            p("wall", line([0.0, 3.5], [53.0, 3.5], 1.0), None),
        ];
        let f = match_finds(&base, &other);
        assert_eq!(f, vec![Fate::Same(0), Fate::Same(1), Fate::Same(2), Fate::New, Fate::New, Fate::New, Fate::New]);
    }

    #[test]
    fn values_differ_by_more_than_a_sixteenth_or_by_words() {
        assert!(!differs("9", "9.0"));
        assert!(!differs("9", "9.004"));
        assert!(differs("9", "10"));
        assert!(!differs("2x6 @ 16", "2X6 @ 16 "));
        assert!(differs("2x6", "2x4"));
    }
}
