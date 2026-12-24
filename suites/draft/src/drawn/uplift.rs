//! The uplift at the bottom of a wall (ADR 0143): its own shear wall
//! check's holdown tension, and that of each wall standing on it, which its
//! end posts carry down, at each place the checks hold it (ADR 0162).
//! Nothing here is saved.

use super::hardware::Spot;

/// A wall as a box in the frame of the one whose uplift is wanted: x along
/// it from its start, z up from its bottom. Inches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stands {
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

/// A wall over the one asked about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Over {
    /// Its place in the list, and that of the wall it stands on.
    pub wall: usize,
    pub on: usize,
    /// It reaches past the wall asked about, so what its ends pull up with
    /// is not simply passed to that wall's ends.
    pub past: bool,
}

/// The deepest floor between two stories, inches.
const FLOOR: f64 = 36.0;
/// Touching, not standing on: less shared length or width than this.
const SHARE: f64 = 1.0;
/// Ends this near are over each other, as end posts are framed.
const LINED_UP: f64 = 6.0;

/// The walls stacked over `walls[base]`, story by story. A wall that crosses
/// it stands on it at one point only and is not one of them.
pub fn over(base: usize, walls: &[Stands]) -> Vec<Over> {
    let mut out: Vec<Over> = Vec::new();
    let mut from = vec![base];
    while let Some(on) = from.pop() {
        let low = walls[on];
        for (i, w) in walls.iter().enumerate() {
            let shared = |k: usize| w.hi[k].min(low.hi[k]) - w.lo[k].max(low.lo[k]);
            let gap = w.lo[2] - low.hi[2];
            let along = w.hi[0] - w.lo[0] >= w.hi[1] - w.lo[1];
            if i == base || out.iter().any(|o| o.wall == i) || !along || !(-SHARE..=FLOOR).contains(&gap) || shared(0) < SHARE || shared(1) < SHARE {
                continue;
            }
            let past = w.lo[0] < walls[base].lo[0] - LINED_UP || w.hi[0] > walls[base].hi[0] + LINED_UP;
            out.push(Over { wall: i, on, past });
            from.push(i);
        }
    }
    out.sort_by(|a, b| walls[a.wall].lo[2].total_cmp(&walls[b.wall].lo[2]));
    out
}

/// What a wall's shear adds to the pull below it by crossing the floor
/// under it, pounds. The two sheets' stories count only their own walls'
/// heights; `rise` is from the lower wall's bottom to this one's, inches,
/// and `height_ft` what the lower sheet counts of it.
pub fn through_floor(shear_plf: f64, rise: f64, height_ft: f64) -> f64 {
    shear_plf * (rise / 12.0 - height_ft).max(0.0)
}

/// One place a wall is held down, in inches along the wall asked about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub at: Spot,
    pub lb: f64,
}

/// What a wall above adds at each of `under`, pounds. Its pull comes down
/// its end posts, so a place it pulls at with nothing under it is given
/// back instead: how that pull gets down is the engineer's to say.
pub fn carried(above: &[Place], under: &[Spot]) -> Result<Vec<f64>, Place> {
    let mut out = vec![0.0; under.len()];
    for p in above.iter().filter(|p| p.lb >= 0.5) {
        let near = |s: &Spot| (s.x - p.at.x).abs();
        let k = (0..under.len()).filter(|k| under[*k].ends == p.at.ends && near(&under[*k]) <= LINED_UP).min_by(|a, b| near(&under[*a]).total_cmp(&near(&under[*b])));
        out[k.ok_or(*p)?] += p.lb;
    }
    Ok(out)
}

/// How a sheet's openings sit against the drawn ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    Same,
    /// The sheet looks at the wall from its other side.
    Turned,
    Differ,
}

/// Openings this near are the same one: rough or finished size.
const SAME: f64 = 3.0;

/// Both in order along the wall, inches; `long` is the sheet's wall.
pub fn openings_fit(sheet: &[[f64; 2]], drawn: &[[f64; 2]], long: f64) -> Fit {
    let same = |s: &[[f64; 2]]| s.len() == drawn.len() && s.iter().zip(drawn).all(|(a, b)| (a[0] - b[0]).abs() <= SAME && (a[1] - b[1]).abs() <= SAME);
    let turned: Vec<[f64; 2]> = sheet.iter().rev().map(|o| [long - o[1], long - o[0]]).collect();
    if same(sheet) {
        Fit::Same
    } else if same(&turned) {
        Fit::Turned
    } else {
        Fit::Differ
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(x: [f64; 2], z: [f64; 2]) -> Stands {
        Stands { lo: [x[0], 0.0, z[0]], hi: [x[1], 5.5, z[1]] }
    }

    #[test]
    fn walls_stack_story_by_story() {
        let one = wall([0.0, 144.0], [0.0, 109.0]);
        let two = wall([0.0, 144.0], [121.0, 230.0]);
        let three = wall([24.0, 100.0], [242.0, 351.0]);
        let crossing = Stands { lo: [40.0, -50.0, 121.0], hi: [45.5, 80.0, 230.0] };
        let beside = Stands { lo: [0.0, 40.0, 121.0], hi: [144.0, 45.5, 230.0] };
        let all = [three, one, crossing, two, beside];
        assert_eq!(over(1, &all), [Over { wall: 3, on: 1, past: false }, Over { wall: 0, on: 3, past: false }]);
        assert_eq!(over(3, &all), [Over { wall: 0, on: 3, past: false }]);
        assert!(over(0, &all).is_empty());
        // A longer wall above pulls somewhere else than this one's ends.
        assert!(over(0, &[one, wall([0.0, 200.0], [121.0, 230.0])])[0].past);
    }

    #[test]
    fn a_pull_comes_down_where_something_under_it_holds() {
        let at = |x: f64, ends: bool| Spot { x, ends };
        let ends = [at(0.0, false), at(144.0, true)];
        let up = |x: f64, ends: bool, lb: f64| Place { at: at(x, ends), lb };
        assert_eq!(carried(&[up(2.0, false, 900.0), up(144.0, true, 700.0)], &ends), Ok(vec![900.0, 700.0]));
        // Beside an opening above, over the middle of the wall below.
        let door = up(48.0, true, 400.0);
        assert_eq!(carried(&[up(0.0, false, 900.0), door], &ends), Err(door));
        // No pull there is nothing to carry.
        assert_eq!(carried(&[up(48.0, true, 0.0)], &ends), Ok(vec![0.0, 0.0]));
    }

    #[test]
    fn openings_are_matched_from_either_side() {
        let sheet = [[48.0, 96.0]];
        assert_eq!(openings_fit(&sheet, &[[49.0, 97.0]], 240.0), Fit::Same);
        assert_eq!(openings_fit(&sheet, &[[144.0, 192.0]], 240.0), Fit::Turned);
        assert_eq!(openings_fit(&sheet, &[[100.0, 148.0]], 240.0), Fit::Differ);
        assert_eq!(openings_fit(&sheet, &[], 240.0), Fit::Differ);
        assert_eq!(openings_fit(&[], &[], 240.0), Fit::Same);
    }

    #[test]
    fn the_floor_is_part_of_the_arm() {
        assert_eq!(through_floor(200.0, 121.0, 9.0833333).round(), 200.0);
        assert_eq!(through_floor(200.0, 121.0, 11.0), 0.0);
    }
}
