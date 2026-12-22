//! What a drafter would mark up on a drawing: words too small, words on
//! words, lines through words, words off the sheet.

use crate::layout::area;
use crate::{Drawing, Shape, Text};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Faults {
    /// Smallest text, px. Infinite when there is none.
    pub smallest: f64,
    /// Pairs of labels that lie on each other.
    pub overlaps: usize,
    /// Labels with a line through them.
    pub crossed: usize,
    /// Labels that run off the picture, or a picture wider than its room.
    pub cut_off: usize,
}

pub fn faults(d: &Drawing, room: f64) -> Faults {
    let texts: Vec<&Text> = d.marks.iter().filter_map(|m| if let Shape::Text(t) = &m.shape { Some(t) } else { None }).collect();
    let mut f = Faults { smallest: texts.iter().map(|t| t.size).fold(f64::INFINITY, f64::min), ..Default::default() };
    // Letters fill most of their box, not all.
    let inner = |t: &Text| {
        let mut a = area(t);
        a.h = [(a.h[0] - 1.0).max(0.5), (a.h[1] - 1.0).max(0.5)];
        a
    };
    for (k, t) in texts.iter().enumerate() {
        let a = inner(t);
        if texts[..k].iter().any(|o| {
            let b = inner(o);
            (0..2).all(|j| (a.c[j] - b.c[j]).abs() < a.h[j] + b.h[j])
        }) {
            f.overlaps += 1;
        }
        if (0..2).any(|j| a.c[j] - a.h[j] < 0.0 || a.c[j] + a.h[j] > [d.width, d.height][j]) {
            f.cut_off += 1;
        }
        let cut = d.marks.iter().any(|m| match &m.shape {
            Shape::Line(p, q) => a.cut_by(*p, *q),
            Shape::Polygon(p) => m.stroke.is_some() && (0..p.len()).any(|j| a.cut_by(p[j], p[(j + 1) % p.len()])),
            _ => false,
        });
        if cut {
            f.crossed += 1;
        }
    }
    if d.width > room + 1.0 {
        f.cut_off += 1;
    }
    f
}
