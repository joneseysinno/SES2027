//! A diaphragm or a roof as **pieces** (ADR 0058): rectangles that
//! together make its shape in plan. The reader sees one box; a person
//! splits it and drags each piece's sides to cover a pop-out, cut an L, or
//! give part of a roof its own pitch.
//!
//! The pieces are kept on the review as two values on the find:
//! `pieces` ("x0 y0 x1 y1; ...", ft) and, for a roof, `pitches` ("10;6",
//! one per piece, empty for the find's own pitch).
//!
//! From the shape: **re-entrant corners** (ASCE 7-16 and 7-22 Table
//! 12.3-1, horizontal irregularity Type 2: both projections beyond the
//! corner more than 15% of the plan dimension that way) and **openings**
//! (Type 3, diaphragm discontinuity: open area more than half the gross
//! enclosed area).

use super::{FindDto, FindPick, FindShape};

/// The pieces a person made, else none.
pub fn pieces_of(pick: Option<&FindPick>) -> Option<Vec<[f64; 4]>> {
    let out = parse(pick?.value("pieces")?);
    (!out.is_empty()).then_some(out)
}

/// The pieces as they are kept: "x0 y0 x1 y1; ...".
pub fn parse(v: &str) -> Vec<[f64; 4]> {
    v
        .split(';')
        .filter_map(|p| {
            let n: Vec<f64> = p.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            (n.len() == 4).then(|| norm([n[0], n[1], n[2], n[3]]))
        })
        .collect()
}

/// The find's pieces: as split, else its one box (moved or as read).
pub fn shape_pieces(find: &FindDto, pick: Option<&FindPick>) -> Vec<[f64; 4]> {
    pieces_of(pick).unwrap_or_else(|| vec![pick.and_then(|p| p.moved.clone()).unwrap_or_else(|| find.shape.clone()).bounds()])
}

/// Each piece's own pitch, where a person set one.
pub fn pitches_of(pick: Option<&FindPick>) -> Vec<Option<f64>> {
    pick.and_then(|p| p.value("pitches")).map(|v| v.split(';').map(|x| x.trim().parse().ok()).collect()).unwrap_or_default()
}

pub fn format_pieces(p: &[[f64; 4]]) -> String {
    p.iter().map(|r| format!("{:.3} {:.3} {:.3} {:.3}", r[0], r[1], r[2], r[3])).collect::<Vec<_>>().join("; ")
}

pub fn format_pitches(p: &[Option<f64>]) -> String {
    p.iter().map(|v| v.map(|v| format!("{v}")).unwrap_or_default()).collect::<Vec<_>>().join(";")
}

fn norm(r: [f64; 4]) -> [f64; 4] {
    [r[0].min(r[2]), r[1].min(r[3]), r[0].max(r[2]), r[1].max(r[3])]
}

/// Split piece `i` in two at its middle, across x (`across_x`: a cut
/// running along y) or across y.
pub fn split(p: &mut Vec<[f64; 4]>, i: usize, across_x: bool) {
    let Some(r) = p.get(i).copied() else { return };
    let (a, b) = if across_x {
        let m = (r[0] + r[2]) / 2.0;
        ([r[0], r[1], m, r[3]], [m, r[1], r[2], r[3]])
    } else {
        let m = (r[1] + r[3]) / 2.0;
        ([r[0], r[1], r[2], m], [r[0], m, r[2], r[3]])
    };
    p[i] = a;
    p.insert(i + 1, b);
}

/// The box round all pieces.
pub fn bounds(p: &[[f64; 4]]) -> [f64; 4] {
    p.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, r| [b[0].min(r[0]), b[1].min(r[1]), b[2].max(r[2]), b[3].max(r[3])])
}

/// The pieces as a grid of cells: the distinct x and y lines, and which
/// cells some piece covers.
struct Cells {
    xs: Vec<f64>,
    ys: Vec<f64>,
    on: Vec<bool>,
}

impl Cells {
    fn of(p: &[[f64; 4]]) -> Self {
        let mut xs: Vec<f64> = p.iter().flat_map(|r| [r[0], r[2]]).collect();
        let mut ys: Vec<f64> = p.iter().flat_map(|r| [r[1], r[3]]).collect();
        for v in [&mut xs, &mut ys] {
            v.sort_by(f64::total_cmp);
            v.dedup_by(|a, b| (*a - *b).abs() < 0.05);
        }
        let (nx, ny) = (xs.len().saturating_sub(1), ys.len().saturating_sub(1));
        let mut on = vec![false; nx * ny];
        for j in 0..ny {
            for i in 0..nx {
                let (cx, cy) = ((xs[i] + xs[i + 1]) / 2.0, (ys[j] + ys[j + 1]) / 2.0);
                on[j * nx + i] = p.iter().any(|r| cx > r[0] && cx < r[2] && cy > r[1] && cy < r[3]);
            }
        }
        Cells { xs, ys, on }
    }
    fn get(&self, i: isize, j: isize) -> bool {
        let (nx, ny) = (self.xs.len() as isize - 1, self.ys.len() as isize - 1);
        i >= 0 && j >= 0 && i < nx && j < ny && self.on[(j * nx + i) as usize]
    }
    fn area(&self) -> f64 {
        let nx = self.xs.len().saturating_sub(1);
        self.on.iter().enumerate().filter(|(_, v)| **v).map(|(k, _)| (self.xs[k % nx + 1] - self.xs[k % nx]) * (self.ys[k / nx + 1] - self.ys[k / nx])).sum()
    }
}

/// Plan area covered by the pieces, sq ft (overlaps counted once).
pub fn area(p: &[[f64; 4]]) -> f64 {
    if p.is_empty() { 0.0 } else { Cells::of(p).area() }
}

/// A re-entrant corner of the shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Corner {
    pub at: [f64; 2],
    /// How far the shape reaches past the corner along x and along y, ft.
    pub past: [f64; 2],
    /// As a share of the plan's size that way.
    pub ratio: [f64; 2],
    /// Both shares over 15%: Table 12.3-1 Type 2.
    pub irregular: bool,
}

/// Re-entrant corners: a point where three of the four cells round it
/// are inside. The shape reaches past it, along each axis, to its far
/// side away from the missing cell (ASCE 7 measures "both plan
/// projections of the structure beyond a re-entrant corner").
pub fn reentrant(p: &[[f64; 4]]) -> Vec<Corner> {
    if p.len() < 2 {
        return Vec::new();
    }
    let c = Cells::of(p);
    let b = bounds(p);
    let (lx, ly) = (b[2] - b[0], b[3] - b[1]);
    let mut out = Vec::new();
    for j in 1..c.ys.len() as isize - 1 {
        for i in 1..c.xs.len() as isize - 1 {
            // Cells round point (xs[i], ys[j]): (i-1, j-1) (i, j-1) (i-1, j) (i, j).
            let q = [c.get(i - 1, j - 1), c.get(i, j - 1), c.get(i - 1, j), c.get(i, j)];
            if q.iter().filter(|v| **v).count() != 3 {
                continue;
            }
            let missing = q.iter().position(|v| !*v).unwrap();
            // The missing cell's direction: +x when it is on the right.
            let right = missing == 1 || missing == 3;
            let up = missing >= 2;
            let (x, y) = (c.xs[i as usize], c.ys[j as usize]);
            let past = [if right { b[2] - x } else { x - b[0] }, if up { b[3] - y } else { y - b[1] }];
            let ratio = [past[0] / lx.max(1e-9), past[1] / ly.max(1e-9)];
            out.push(Corner { at: [x, y], past, ratio, irregular: ratio[0] > 0.15 && ratio[1] > 0.15 });
        }
    }
    out
}

/// What the shape means for the lateral design, in a sentence or two;
/// `open` is the area of openings (stairs, two-storey spaces), sq ft.
pub fn shape_words(p: &[[f64; 4]], open: f64) -> Vec<String> {
    let mut out = Vec::new();
    let cs = reentrant(p);
    let pct = |v: f64| format!("{:.0}%", v * 100.0);
    for c in &cs {
        out.push(format!(
            "Re-entrant corner at ({:.1}, {:.1}) ft: it reaches {} past it one way and {} the other ({} and {} of the plan).{}",
            c.at[0],
            c.at[1],
            crate::expr::ft_in(c.past[0] * 12.0),
            crate::expr::ft_in(c.past[1] * 12.0),
            pct(c.ratio[0]),
            pct(c.ratio[1]),
            if c.irregular {
                " Both over 15%: a re-entrant corner irregularity (ASCE 7 Table 12.3-1, Type 2). In Seismic Design Category D to F, diaphragm and collector connection forces go up 25% (12.3.3.4) and the corner needs a drag strut or chord to tie the wings together."
            } else {
                " Not over 15% both ways, so not an irregularity, but the wings still need their chords tied at the corner."
            }
        ));
    }
    let a = area(p);
    if open > 0.0 && a > 0.0 {
        let r = open / a;
        out.push(if r > 0.5 {
            format!("Openings take {} of the diaphragm: a diaphragm discontinuity irregularity (Table 12.3-1, Type 3).", pct(r))
        } else {
            format!("Openings take {} of the diaphragm (Type 3 starts past 50%).", pct(r))
        });
    }
    out
}

/// The pieces as a closed shape to draw: one rectangle each (their
/// shared edges draw over each other).
pub fn as_rects(find: &FindDto, pick: Option<&FindPick>) -> Vec<FindShape> {
    shape_pieces(find, pick).into_iter().map(|r| FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_l_has_one_reentrant_corner_and_a_box_split_in_two_has_none() {
        // Two halves of a 40 x 30 box: no corner.
        let mut p = vec![[0.0, 0.0, 40.0, 30.0]];
        split(&mut p, 0, true);
        assert_eq!(p.len(), 2);
        assert!(reentrant(&p).is_empty());
        assert!((area(&p) - 1200.0).abs() < 1e-6);
        // Drag the right half's top down to 18: an L; the corner at
        // (20, 18), 20 ft past it along x (50%) and 12 ft along y (40%).
        p[1][3] = 18.0;
        let c = reentrant(&p);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(c[0].at, [20.0, 18.0]);
        assert!((c[0].ratio[0] - 0.5).abs() < 1e-6 && (c[0].ratio[1] - 0.4).abs() < 1e-6);
        assert!(c[0].irregular);
        // A small pop-out (2 ft out of 40) is a corner but not irregular.
        let pop = vec![[0.0, 0.0, 40.0, 30.0], [10.0, 30.0, 16.0, 32.0]];
        let c = reentrant(&pop);
        assert_eq!(c.len(), 2);
        assert!(c.iter().all(|c| !c.irregular), "{c:?}");
        assert!(shape_words(&p, 700.0)[1].contains("Type 3"));
    }
}
