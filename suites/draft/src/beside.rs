//! What is next to what is picked (ADR 0200): the nearest other one, and the
//! one beside it to the left, right, above or below. Plain boxes, `[x0, y0,
//! x1, y1]`, in feet on a plan or pixels in the 3D window.

/// Which way from what is picked. `Up` is toward greater `y`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

impl Way {
    /// An arrow key's name.
    pub fn key(key: &str) -> Option<Self> {
        Some(match key {
            "ArrowLeft" => Self::Left,
            "ArrowRight" => Self::Right,
            "ArrowUp" => Self::Up,
            "ArrowDown" => Self::Down,
            _ => return None,
        })
    }
}

/// How far apart `a` and `b` are along axis `k`; 0 where they overlap.
fn gap(a: &[f64; 4], b: &[f64; 4], k: usize) -> f64 {
    (b[k] - a[k + 2]).max(a[k] - b[k + 2]).max(0.0)
}

fn middle(b: &[f64; 4], k: usize) -> f64 {
    (b[k] + b[k + 2]) / 2.0
}

/// How far apart two boxes are, and then their middles: what touches at a
/// corner is as near as what touches along a side, so the middles decide.
pub fn apart(a: &[f64; 4], b: &[f64; 4]) -> (f64, f64) {
    ((0..2).map(|k| gap(a, b, k)).fold(0.0, f64::hypot), (0..2).map(|k| middle(a, k) - middle(b, k)).fold(0.0, f64::hypot))
}

/// The nearest of `others` to `from`.
pub fn nearest<T: Copy>(from: &[f64; 4], others: impl IntoIterator<Item = (T, [f64; 4])>) -> Option<T> {
    others.into_iter().map(|(id, b)| (id, apart(from, &b))).min_by(|a, b| a.1.0.total_cmp(&b.1.0).then(a.1.1.total_cmp(&b.1.1))).map(|x| x.0)
}

/// The one of `others` that lies that `way` from `from`: near, and more
/// straight ahead than off to the side.
pub fn toward<T: Copy>(from: &[f64; 4], way: Way, others: impl IntoIterator<Item = (T, [f64; 4])>) -> Option<T> {
    let (k, sign) = match way {
        Way::Left => (0, -1.0),
        Way::Right => (0, 1.0),
        Way::Down => (1, -1.0),
        Way::Up => (1, 1.0),
    };
    let score = |b: &[f64; 4]| {
        let ahead = (middle(b, k) - middle(from, k)) * sign;
        let side = (middle(b, 1 - k) - middle(from, 1 - k)).abs();
        // What lies more to the side than ahead is not that way, unless it
        // stands across the way.
        let across = gap(from, b, 1 - k);
        (ahead > 1e-6 && across <= ahead).then(|| gap(from, b, k) + 2.0 * across + 0.1 * (ahead + side))
    };
    others.into_iter().filter_map(|(id, b)| Some((id, score(&b)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
}

/// Where a `size` (width, height) goes beside `about`, `off` from it, so
/// that it lies over as little of `others` as can be. Answers its middle.
/// Of places as clear, the
/// one nearest its middle, on the side away from `inside`: outside the building.
pub fn clear_spot(about: &[f64; 4], size: [f64; 2], off: f64, inside: [f64; 2], others: &[[f64; 4]]) -> [f64; 2] {
    let [w, h] = [size[0] / 2.0, size[1] / 2.0];
    let along = |k: usize, t: f64| about[k] + (about[k + 2] - about[k]) * t;
    let middle = [along(0, 0.5), along(1, 0.5)];
    let far = |at: [f64; 2], from: [f64; 2]| (at[0] - from[0]).hypot(at[1] - from[1]);
    let places = [0.5, 0.25, 0.75, 0.0, 1.0].into_iter().flat_map(|t| [[along(0, t), about[3] + off + h], [along(0, t), about[1] - off - h], [about[2] + off + w, along(1, t)], [about[0] - off - w, along(1, t)]]);
    let score = |at: [f64; 2]| {
        let me = [at[0] - w, at[1] - h, at[0] + w, at[1] + h];
        let over: f64 = others.iter().map(|o| (0..2).map(|k| (me[k + 2].min(o[k + 2]) - me[k].max(o[k])).max(0.0)).product::<f64>()).sum();
        // Clear first, then near its middle, then outside.
        [over, far(at, middle), -far(at, inside)].map(|v| (v * 1e6).round())
    };
    places.map(|at| (at, score(at))).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)).map_or(middle, |b| b.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four rooms' walls: 1 south-west, 2 south-east, 3 east, 4 north, 5 far.
    const WALLS: [(u8, [f64; 4]); 5] = [(1, [0.0, 0.0, 10.0, 0.5]), (2, [10.0, 0.0, 20.0, 0.5]), (3, [19.5, 0.0, 20.0, 15.0]), (4, [0.0, 14.5, 20.0, 15.0]), (5, [40.0, 0.0, 50.0, 0.5])];

    fn others(not: u8) -> impl Iterator<Item = (u8, [f64; 4])> {
        WALLS.into_iter().filter(move |w| w.0 != not)
    }

    #[test]
    fn the_nearest_touches_it_and_has_its_middle_near() {
        assert_eq!(nearest(&WALLS[0].1, others(1)), Some(2));
        assert_eq!(nearest(&WALLS[1].1, others(2)), Some(3));
        assert_eq!(nearest::<u8>(&WALLS[0].1, []), None);
    }

    #[test]
    fn an_arrow_goes_to_what_lies_that_way() {
        let go = |n: u8, w| toward(&WALLS[usize::from(n) - 1].1, w, others(n));
        assert_eq!(go(1, Way::Right), Some(2));
        assert_eq!(go(1, Way::Up), Some(4));
        assert_eq!(go(1, Way::Left), None);
        assert_eq!(go(1, Way::Down), None);
        assert_eq!(go(4, Way::Down), Some(3), "it touches its end");
        assert_eq!(go(3, Way::Right), Some(5));
        assert_eq!(Way::key("ArrowUp"), Some(Way::Up));
        assert_eq!(Way::key("a"), None);
    }

    #[test]
    fn buttons_go_where_nothing_else_is() {
        // Outside the building when that is clear.
        let south = [0.0, 0.0, 10.0, 0.5];
        let at = clear_spot(&south, [2.0, 1.0], 0.5, [5.0, 7.0], &[]);
        assert_eq!(at, [5.0, -1.0]);
        // A porch post there: the other side.
        let at = clear_spot(&south, [2.0, 1.0], 0.5, [5.0, 7.0], &[[4.5, -1.5, 5.5, -0.5]]);
        assert!(at[1] > 0.5 || (at[0] - 5.0).abs() > 1.5, "{at:?}");
        // Taken on both sides of its middle: along it, or past its end.
        let taken = [[4.0, -2.0, 6.0, -0.4], [4.0, 0.9, 6.0, 2.0]];
        let at = clear_spot(&south, [2.0, 1.0], 0.5, [5.0, 7.0], &taken);
        let me = [at[0] - 1.0, at[1] - 0.5, at[0] + 1.0, at[1] + 0.5];
        assert!(taken.iter().all(|t| gap(&me, t, 0) > 0.0 || gap(&me, t, 1) > 0.0), "{at:?}");
    }
}
