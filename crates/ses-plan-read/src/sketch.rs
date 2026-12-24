//! A plan drawn by hand, traced into straight wall lines (ADR 0178).
//!
//! The scan tracer ([`crate::raster`]) follows lines that stay on their row
//! of pixels. A pen line wanders, stops short of the corner and runs past
//! it. Here a line is followed from column to column wherever it goes, kept
//! if it is straight on the whole, and drawn again straight and square.
//!
//! Many sketches show a wall as one line. When few lines have a partner a
//! wall's thickness away, each line is taken as the middle of a 2x6 wall.

use image::GrayImage;

use crate::plan::{MAX_WALL_THK, MIN_WALL_THK};

/// Shorter strokes are lettering, ticks and fixtures, ft.
const SHORT: f64 = 1.5;
/// A stroke this long is a pier when it is in line with a wall, ft.
const STUB: f64 = 0.5;
/// A line may lean this much and still be meant square.
const LEAN: f64 = 0.10;
/// Lifts of the pen along one line, ft. A door is wider.
const LIFT: f64 = 0.6;
/// A line drawn once stands for a wall this thick, ft (2x6).
pub(crate) const DRAWN_ONCE: f64 = 5.5 / 12.0;
/// How far a wall's end may miss the wall it meets, ft.
const MISS: f64 = 1.0;

/// A straight line, ft from the picture's top left corner, down positive.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Line {
    /// Runs across the picture.
    pub x: bool,
    pub c: f64,
    pub s: [f64; 2],
}

impl Line {
    fn len(&self) -> f64 {
        self.s[1] - self.s[0]
    }
}

/// What was traced: the walls' faces, and whether walls were drawn once.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Traced {
    pub faces: Vec<Line>,
    pub once: bool,
}

/// Trace `g`, whose pixels are `ft` feet across and down.
pub(crate) fn trace(g: &GrayImage, ft: [f64; 2]) -> Traced {
    let ink = crate::raster::Ink::from_gray(&crate::raster::Gray { width: g.width() as usize, height: g.height() as usize, px: g.as_raw().clone() });
    let pen = pen(&ink);
    let mut ls: Vec<Line> = Vec::new();
    for x in [true, false] {
        ls.extend(mend(follow(&ink, x, pen, if x { ft } else { [ft[1], ft[0]] })));
    }
    let long: Vec<Line> = ls.iter().filter(|l| l.len() >= SHORT).copied().collect();
    ls.retain(|l| l.len() >= SHORT || (l.len() >= STUB && long.iter().any(|o| in_line(l, o))));
    let all: f64 = ls.iter().map(Line::len).sum();
    let paired: f64 = ls.iter().filter(|l| ls.iter().any(|o| partner(l, o))).map(Line::len).sum();
    if all <= 0.0 {
        return Traced::default();
    }
    if paired >= 0.5 * all {
        square(&mut ls, 0.1);
        return Traced { faces: ls, once: false };
    }
    square(&mut ls, 0.5);
    let walls = meet(ls);
    let half = DRAWN_ONCE / 2.0;
    let faces = walls.iter().flat_map(|l| [Line { c: l.c - half, ..*l }, Line { c: l.c + half, ..*l }]).collect();
    Traced { faces, once: true }
}

/// A bit of the same wall, between two of its openings.
fn in_line(l: &Line, o: &Line) -> bool {
    l.x == o.x && (l.c - o.c).abs() <= 0.35 && l.s[0].max(o.s[0]) - l.s[1].min(o.s[1]) <= crate::plan::MAX_GAP
}

/// The other face of a wall, for most of the line's length.
fn partner(l: &Line, o: &Line) -> bool {
    l.x == o.x && (MIN_WALL_THK..=MAX_WALL_THK).contains(&(l.c - o.c).abs()) && l.s[1].min(o.s[1]) - l.s[0].max(o.s[0]) >= 0.5 * l.len()
}

/// How thick the pen is, px: the middle of the ink's runs down the picture.
fn pen(ink: &crate::raster::Ink) -> usize {
    let mut count = [0usize; 64];
    for a in (0..ink.w).step_by(3) {
        let mut run = 0;
        for b in 0..=ink.h {
            if b < ink.h && ink.on[b * ink.w + a] {
                run += 1;
            } else if run > 0 {
                if run < count.len() {
                    count[run] += 1;
                }
                run = 0;
            }
        }
    }
    let half = count.iter().sum::<usize>() / 2;
    let mut seen = 0;
    count.iter().position(|n| { seen += n; seen > half }).unwrap_or(2).max(2)
}

/// Follow every line that runs mostly along (`x`: across the picture).
/// `ft`: feet a pixel is along and across.
fn follow(ink: &crate::raster::Ink, x: bool, pen: usize, ft: [f64; 2]) -> Vec<Line> {
    let (along, across) = if x { (ink.w, ink.h) } else { (ink.h, ink.w) };
    let on = |a: usize, c: usize| if x { ink.on[c * ink.w + a] } else { ink.on[a * ink.w + c] };
    // Where another line crosses there is no middle to follow.
    let (thick, jump) = (3 * pen, 5 * pen + 3);
    let mut open: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut done: Vec<Vec<[f64; 2]>> = Vec::new();
    for a in 0..along {
        let mut mids: Vec<f64> = Vec::new();
        let mut c = 0;
        while c < across {
            let from = c;
            while c < across && on(a, c) {
                c += 1;
            }
            if c > from && c - from <= thick {
                mids.push((from + c) as f64 / 2.0);
            }
            c += 1;
        }
        let (go, stop): (Vec<_>, Vec<_>) = open.into_iter().partition(|t: &Vec<[f64; 2]>| a as f64 - t[t.len() - 1][0] <= jump as f64);
        done.extend(stop);
        open = go;
        // Nearest first, each middle to one line.
        let mut near: Vec<(f64, usize, usize)> = Vec::new();
        for (i, t) in open.iter().enumerate() {
            let last = t[t.len() - 1];
            let reach = 1.5 + 0.3 * (a as f64 - last[0]);
            near.extend(mids.iter().enumerate().map(|(j, m)| ((m - last[1]).abs(), i, j)).filter(|n| n.0 <= reach));
        }
        near.sort_by(|p, q| p.0.total_cmp(&q.0));
        let (mut line_used, mut mid_used) = (vec![false; open.len()], vec![false; mids.len()]);
        for (_, i, j) in near {
            if !line_used[i] && !mid_used[j] {
                line_used[i] = true;
                mid_used[j] = true;
                open[i].push([a as f64, mids[j]]);
            }
        }
        open.extend(mids.iter().zip(&mid_used).filter(|(_, u)| !**u).map(|(m, _)| vec![[a as f64, *m]]));
    }
    done.extend(open);
    done.into_iter().filter_map(|t| straight(&t, pen, ft).map(|(c, s)| Line { x, c, s })).collect()
}

/// The line through a followed track, if it is straight and nearly square.
fn straight(t: &[[f64; 2]], pen: usize, ft: [f64; 2]) -> Option<(f64, [f64; 2])> {
    let n = t.len() as f64;
    let (first, last) = (t[0][0], t[t.len() - 1][0]);
    // Bits of lettering, before any arithmetic.
    if (last - first) * ft[0] < 0.4 || t.len() < 6 {
        return None;
    }
    let (ma, mc) = (t.iter().map(|p| p[0]).sum::<f64>() / n, t.iter().map(|p| p[1]).sum::<f64>() / n);
    let lean = t.iter().map(|p| (p[0] - ma) * (p[1] - mc)).sum::<f64>() / t.iter().map(|p| (p[0] - ma).powi(2)).sum::<f64>().max(1e-9);
    // A short bit of a wavering line may lean more.
    let most = LEAN.max(0.2 / ((last - first) * ft[0]));
    if (lean * ft[1] / ft[0]).abs() > most {
        return None;
    }
    // Waver: a door's swing bows, a wall's line does not.
    let off = (t.iter().map(|p| (p[1] - mc - lean * (p[0] - ma)).powi(2)).sum::<f64>() / n).sqrt();
    if off > 1.5 * pen as f64 + 0.01 * (last - first) {
        return None;
    }
    Some((mc * ft[1], [first * ft[0], (last + 1.0) * ft[0]]))
}

/// Join the pieces of a line the pen lifted from, or that was drawn over.
fn mend(mut ls: Vec<Line>) -> Vec<Line> {
    ls.sort_by(|a, b| a.s[0].total_cmp(&b.s[0]));
    let mut out: Vec<Line> = Vec::new();
    for l in ls {
        let to = out.iter_mut().filter(|o| (o.c - l.c).abs() <= 0.18 && l.s[0] - o.s[1] <= LIFT).min_by(|a, b| (a.c - l.c).abs().total_cmp(&(b.c - l.c).abs()));
        match to {
            Some(o) => {
                let (a, b) = (o.len(), l.len());
                o.c = (o.c * a + l.c * b) / (a + b);
                o.s[1] = o.s[1].max(l.s[1]);
            }
            None => out.push(l),
        }
    }
    out
}

/// Lines meant to be in line are put in line: those within `tol` of each
/// other across take their middle, weighed by length.
fn square(ls: &mut [Line], tol: f64) {
    for x in [true, false] {
        let mut order: Vec<usize> = (0..ls.len()).filter(|i| ls[*i].x == x).collect();
        order.sort_by(|a, b| ls[*a].c.total_cmp(&ls[*b].c));
        let mut from = 0;
        while from < order.len() {
            let mut to = from + 1;
            while to < order.len() && ls[order[to]].c - ls[order[from]].c <= tol {
                to += 1;
            }
            let group = &order[from..to];
            let all: f64 = group.iter().map(|i| ls[*i].len()).sum();
            let c = group.iter().map(|i| ls[*i].c * ls[*i].len()).sum::<f64>() / all;
            group.iter().for_each(|i| ls[*i].c = c);
            from = to;
        }
    }
}

/// Ends that stop short of a crossing wall, or run a little past it, end at
/// its far face.
fn meet(ls: Vec<Line>) -> Vec<Line> {
    let half = DRAWN_ONCE / 2.0;
    ls.iter()
        .map(|l| {
            let near = |end: f64| {
                ls.iter().filter(|o| o.x != l.x && (o.c - end).abs() <= MISS && l.c >= o.s[0] - MISS && l.c <= o.s[1] + MISS).map(|o| o.c).min_by(|a, b| (a - end).abs().total_cmp(&(b - end).abs()))
            };
            Line { s: [near(l.s[0]).map_or(l.s[0], |c| c - half), near(l.s[1]).map_or(l.s[1], |c| c + half)], ..*l }
        })
        .collect()
}
