//! Two issues of one drawing set: which sheet became which, how far what is
//! drawn round a place has moved, and whether it changed there.
//!
//! It goes by the words and lines the PDF draws. A scanned sheet has
//! neither, so of one it only says that it cannot tell.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::pdf::Sheet;

/// Words alike on both, of all their words, for two sheets to be one.
const ALIKE: f64 = 0.35;
/// How far apart two moves may be and still be one, points.
const ONE_MOVE: f64 = 2.0;
/// Texts round a place that say how far it moved.
const ROUND: usize = 6;
/// How far from it they may stand, points.
const NEAR: f64 = 432.0;
/// The drawing this close to a mark is what the mark is about, points.
const ABOUT: f64 = 18.0;
/// Side of a cell in which two lines are one, points.
const CELL: f64 = 1.5;

/// Left, bottom, right, top.
pub type Rect = [f64; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Here {
    Same,
    Changed,
    /// Too little to go by.
    Unsure,
}

fn said(sheet: &Sheet) -> HashMap<&str, usize> {
    let mut out = HashMap::new();
    for t in sheet.texts.iter().map(|t| t.text.trim()).filter(|t| !t.is_empty()) {
        *out.entry(t).or_insert(0) += 1;
    }
    out
}

/// The share of their words two sheets have in common, 0 to 1.
fn alike(a: &HashMap<&str, usize>, b: &HashMap<&str, usize>) -> f64 {
    let all: usize = a.values().chain(b.values()).sum();
    let both: usize = a.iter().map(|(t, n)| b.get(t).map_or(0, |m| (*n).min(*m))).sum();
    if all == 0 { 0.0 } else { 2.0 * both as f64 / all as f64 }
}

/// Each sheet's number, where no other sheet of the set reads as the same:
/// a cover lists numbers that are not its own.
pub fn numbers(set: &[Sheet]) -> Vec<Option<String>> {
    let all: Vec<_> = set.iter().map(Sheet::number).collect();
    all.iter().map(|n| n.clone().filter(|_| all.iter().filter(|m| *m == n).count() == 1)).collect()
}

/// For each sheet of the old issue, its place in the new one: the sheet
/// with its number, or else the one that says the same.
pub fn pair(old: &[Sheet], new: &[Sheet]) -> Vec<Option<usize>> {
    let (from, to) = (numbers(old), numbers(new));
    let (old_said, new_said): (Vec<_>, Vec<_>) = (old.iter().map(said).collect(), new.iter().map(said).collect());
    let mut found = Vec::new();
    for (i, a) in old_said.iter().enumerate() {
        for (j, b) in new_said.iter().enumerate() {
            let numbered = from[i].is_some() && from[i] == to[j];
            let score = alike(a, b);
            // Two numbers that differ are two sheets, however alike.
            let other = from[i].is_some() && to[j].is_some() && !numbered;
            // Nothing to read on either: the same place in a set as long.
            let blank = a.is_empty() && b.is_empty() && i == j && old.len() == new.len();
            if numbered || blank || (score >= ALIKE && !other) {
                found.push((f64::from(u8::from(numbered)) + score, usize::abs_diff(i, j), i, j));
            }
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let (mut out, mut taken) = (vec![None; old.len()], HashSet::new());
    for (_, _, i, j) in found {
        if out[i].is_none() && taken.insert(j) {
            out[i] = Some(j);
        }
    }
    out
}

/// One sheet beside its new issue.
pub struct Beside<'a> {
    old: &'a Sheet,
    new: &'a Sheet,
    /// What each sheet says once: where it stood, and how far it moved.
    moved: Vec<([f64; 2], [f64; 2])>,
}

impl<'a> Beside<'a> {
    pub fn new(old: &'a Sheet, new: &'a Sheet) -> Self {
        let once = |s: &'a Sheet| {
            let mut at = BTreeMap::<&str, Vec<[f64; 2]>>::new();
            for t in &s.texts {
                at.entry(t.text.trim()).or_default().push(t.at);
            }
            at.into_iter().filter(|(t, at)| !t.is_empty() && at.len() == 1).map(|(t, at)| (t, at[0])).collect::<BTreeMap<_, _>>()
        };
        let there = once(new);
        let moved = once(old).into_iter().filter_map(|(t, a)| there.get(t).map(|b| (a, [b[0] - a[0], b[1] - a[1]]))).collect();
        Self { old, new, moved }
    }

    /// How far what is drawn round `place` has moved, and whether the
    /// drawing there is what it was.
    pub fn at(&self, place: Rect) -> ([f64; 2], Here) {
        let mid = [(place[0] + place[2]) / 2.0, (place[1] + place[3]) / 2.0];
        let mut round: Vec<_> = self.moved.iter().map(|(at, by)| (gap(place, *at), (at[0] - mid[0]).hypot(at[1] - mid[1]), *by)).filter(|m| m.0 <= NEAR).collect();
        round.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap_or(std::cmp::Ordering::Equal));
        round.truncate(ROUND);
        let near: Vec<_> = round.into_iter().map(|m| m.2).collect();
        let all: Vec<_> = self.moved.iter().map(|m| m.1).collect();
        let by = agreed(&near).or_else(|| agreed(&all));
        let area = [place[0] - ABOUT, place[1] - ABOUT, place[2] + ABOUT, place[3] + ABOUT];
        let same_paper = (self.old.width - self.new.width).abs() < 1.0 && (self.old.height - self.new.height).abs() < 1.0;
        match by {
            Some(by) => (by, self.changed(area, by)),
            // No words to go by, but the very same lines in the same place.
            None if same_paper => ([0.0; 2], if self.changed(area, [0.0; 2]) == Here::Same && !self.empty(area) { Here::Same } else { Here::Unsure }),
            None => ([0.0; 2], Here::Unsure),
        }
    }

    fn empty(&self, area: Rect) -> bool {
        cells(self.old, area, [0.0; 2]).is_empty() && words(self.old, area).is_empty()
    }

    fn changed(&self, area: Rect, by: [f64; 2]) -> Here {
        let to = [area[0] + by[0], area[1] + by[1], area[2] + by[0], area[3] + by[1]];
        if pictured(self.old, area) || pictured(self.new, to) {
            return Here::Unsure;
        }
        let (a, b) = (words(self.old, area), words(self.new, to));
        // One near the edge of the area may fall just outside it on the
        // other sheet, so each is looked for a little beyond.
        let lost = |some: &[(&str, [f64; 2])], sheet: &Sheet, d: [f64; 2]| {
            some.iter().any(|(t, at)| !sheet.texts.iter().any(|o| o.text.trim() == *t && (o.at[0] - at[0] - d[0]).abs() <= ONE_MOVE && (o.at[1] - at[1] - d[1]).abs() <= ONE_MOVE))
        };
        let back = [-by[0], -by[1]];
        if lost(&a, self.new, by) || lost(&b, self.old, back) {
            return Here::Changed;
        }
        let (a, b) = (cells(self.old, area, [0.0; 2]), cells(self.new, to, back));
        let gone = |a: &HashSet<[i64; 2]>, b: &HashSet<[i64; 2]>| a.iter().filter(|c| !(-1..=1).any(|x| (-1..=1).any(|y| b.contains(&[c[0] + x, c[1] + y])))).count();
        // A line redrawn a hair longer is no change; an inch-long one is.
        let few = 6 + (a.len().max(b.len())) / 100;
        if gone(&a, &b) > few || gone(&b, &a) > few { Here::Changed } else { Here::Same }
    }
}

/// How far a point is outside a rectangle.
fn gap(r: Rect, p: [f64; 2]) -> f64 {
    let d = |lo: f64, hi: f64, v: f64| (lo - v).max(v - hi).max(0.0);
    d(r[0], r[2], p[0]).hypot(d(r[1], r[3], p[1]))
}

/// The move more than half of them made, if at least three did.
fn agreed(moves: &[[f64; 2]]) -> Option<[f64; 2]> {
    let with = |m: &[f64; 2]| moves.iter().filter(|o| (o[0] - m[0]).hypot(o[1] - m[1]) <= ONE_MOVE).count();
    let best = moves.iter().max_by_key(|m| with(m))?;
    let n = with(best);
    if n < 3 || n * 2 <= moves.len() {
        return None;
    }
    // Printing moves words by hundredths: that is no move.
    Some(if best[0].hypot(best[1]) < 0.5 { [0.0; 2] } else { *best })
}

/// Whether a picture, such as a scan, covers any of the area.
fn pictured(sheet: &Sheet, area: Rect) -> bool {
    sheet.images.iter().any(|i| {
        let m = i.ctm;
        let at = |x: f64, y: f64| [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
        let c = [at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), at(1.0, 1.0)];
        let (lo, hi) = (|k: usize| c.iter().map(|p| p[k]).fold(f64::MAX, f64::min), |k: usize| c.iter().map(|p| p[k]).fold(f64::MIN, f64::max));
        lo(0) < area[2] && hi(0) > area[0] && lo(1) < area[3] && hi(1) > area[1]
    })
}

fn words(sheet: &Sheet, area: Rect) -> Vec<(&str, [f64; 2])> {
    let texts = sheet.texts.iter().filter(|t| gap(area, t.at) == 0.0 && !t.text.trim().is_empty());
    texts.map(|t| (t.text.trim(), t.at)).collect()
}

/// The cells of the area that lines run through, moved by `by`. How a line
/// is cut in pieces does not matter so.
fn cells(sheet: &Sheet, area: Rect, by: [f64; 2]) -> HashSet<[i64; 2]> {
    let mut out = HashSet::new();
    for (a, b, _) in sheet.segments(|_| true) {
        let Some((a, b)) = clip(a, b, area) else { continue };
        let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) / CELL).ceil().max(1.0);
        for i in 0..=steps as usize {
            let t = i as f64 / steps;
            let at = |k: usize| ((a[k] + (b[k] - a[k]) * t + by[k]) / CELL).floor() as i64;
            out.insert([at(0), at(1)]);
        }
    }
    out
}

/// The piece of a line inside a rectangle.
fn clip(a: [f64; 2], b: [f64; 2], r: Rect) -> Option<([f64; 2], [f64; 2])> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for k in 0..2 {
        if d[k].abs() < 1e-9 {
            if a[k] < r[k] || a[k] > r[k + 2] {
                return None;
            }
            continue;
        }
        let (x, y) = ((r[k] - a[k]) / d[k], (r[k + 2] - a[k]) / d[k]);
        (from, to) = (from.max(x.min(y)), to.min(x.max(y)));
    }
    let at = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
    (from <= to && from.is_finite() && to.is_finite()).then(|| (at(from), at(to)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{Stroke, Text};

    fn sheet(number: &str, texts: &[(&str, f64, f64)], lines: &[[f64; 4]]) -> Sheet {
        let text = |t: &str, x, y, size| Text { layer: String::new(), at: [x, y], size, text: t.into() };
        let mut all: Vec<Text> = texts.iter().map(|(t, x, y)| text(t, *x, *y, 8.0)).collect();
        if !number.is_empty() {
            all.push(text(number, 1100.0, 20.0, 30.0));
        }
        let strokes = lines.iter().map(|l| Stroke { layer: String::new(), width: 1.0, pieces: vec![vec![[l[0], l[1]], [l[2], l[3]]]], filled: false, stroked: true }).collect();
        Sheet { width: 1200.0, height: 800.0, texts: all, strokes, ..Default::default() }
    }

    const PLAN: [(&str, f64, f64); 4] = [("BEAM ONE", 100.0, 100.0), ("BEAM TWO", 200.0, 100.0), ("POST", 100.0, 200.0), ("HEADER", 200.0, 200.0)];

    #[test]
    fn sheets_are_found_by_number_then_by_what_they_say() {
        let roof = [("RIDGE", 1.0, 1.0), ("HIP", 2.0, 2.0)];
        let notes = [("GENERAL NOTES", 1.0, 1.0), ("CONCRETE", 2.0, 2.0)];
        let old = [sheet("S-1", &PLAN, &[]), sheet("S-2", &roof, &[]), sheet("", &notes, &[]), sheet("S-9", &[], &[])];
        // One put in front, S-1 redrawn, the notes moved up, S-9 left out.
        let new = [sheet("S-0", &PLAN, &[]), sheet("", &notes, &[]), sheet("S-1", &[("ALL NEW", 5.0, 5.0)], &[]), sheet("S-2", &roof, &[])];
        assert_eq!(pair(&old, &new), [Some(2), Some(3), Some(1), None]);
        // A cover that lists a sheet is not that sheet.
        assert_eq!(numbers(&[sheet("S-1", &[], &[]), sheet("S-1", &[], &[])]), [None, None]);
        let scans = [Sheet::default(), Sheet::default()];
        assert_eq!(pair(&scans, &scans), [Some(0), Some(1)]);
        assert_eq!(pair(&scans, &scans[..1]), [None, None], "one is gone, nobody knows which");
    }

    #[test]
    fn a_place_moves_with_its_drawing() {
        let far = |dx: f64| PLAN.map(|(t, x, y)| (t, x + dx, y + 10.0));
        let old = sheet("S-1", &PLAN, &[[90.0, 150.0, 300.0, 150.0]]);
        // The line in two pieces is the same line.
        let new = sheet("S-1", &far(50.0), &[[140.0, 160.0, 200.0, 160.0], [200.0, 160.0, 350.0, 160.0]]);
        assert_eq!(Beside::new(&old, &new).at([120.0, 120.0, 180.0, 180.0]), ([50.0, 10.0], Here::Same));
    }

    #[test]
    fn a_change_counts_only_where_it_is() {
        let old = sheet("S-1", &PLAN, &[[90.0, 150.0, 300.0, 150.0]]);
        let spot = [90.0, 130.0, 150.0, 170.0];
        let mut words = PLAN;
        words[1].0 = "BEAM 2";
        let elsewhere = sheet("S-1", &words, &[[90.0, 150.0, 300.0, 150.0]]);
        assert_eq!(Beside::new(&old, &elsewhere).at(spot).1, Here::Same);
        assert_eq!(Beside::new(&old, &elsewhere).at([190.0, 90.0, 210.0, 110.0]).1, Here::Changed);
        let no_line = sheet("S-1", &PLAN, &[]);
        assert_eq!(Beside::new(&old, &no_line).at(spot).1, Here::Changed);
        let (a, b) = (sheet("", &[], &[]), sheet("", &[], &[]));
        assert_eq!(Beside::new(&a, &b).at(spot), ([0.0; 2], Here::Unsure));
    }
}
