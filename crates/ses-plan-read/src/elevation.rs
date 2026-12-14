//! Exterior elevations: the windows and doors drawn on each face of the
//! building, with their heads and sills, read against the level marks.
//!
//! A plan shows where an opening is along a wall and how wide; it seldom
//! says how tall. The elevation does: an opening is a rectangle in the
//! face, its bottom on a floor (a door) or above it (a window), its top at
//! the head. Matching each elevation's openings to the plan openings in the
//! walls that face the same way gives every plan opening a head, a sill and
//! a height, and so the depth a header or lintel has above it.
//!
//! Which way an elevation looks: the NORTH ELEVATION is the north face seen
//! from the north, so its left is east. Elevation x runs, left to right:
//! north face west-to-east reversed, south face west to east, east face
//! south to north, west face north to south.

use serde::Serialize;

use crate::facts::feet_inches;
use crate::pdf::Sheet;

/// One opening on a face. `x0`, `x1` are ft from the sheet's left edge at
/// the view's scale; `bottom`, `top` are elevations, ft.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ElevOpening {
    pub x0: f64,
    pub x1: f64,
    pub bottom: f64,
    pub top: f64,
}

impl ElevOpening {
    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }
    pub fn mid(&self) -> f64 {
        (self.x0 + self.x1) / 2.0
    }
}

/// One exterior elevation view.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Elevation {
    /// `N`, `S`, `E`, `W`: the face it shows.
    pub face: char,
    pub sheet: String,
    pub title: String,
    /// Finish floors marked on the view, ft, lowest first.
    pub floors: Vec<f64>,
    pub openings: Vec<ElevOpening>,
    /// The roof's sloped edges drawn on this face (a gable end shows its
    /// rakes; a shed shows its one slope).
    pub roofs: Vec<RoofEdge>,
    /// Where the building stands on the paper, ft at the view's scale: the
    /// outermost uprights that come down to the lowest floor.
    pub span: Option<[f64; 2]>,
    /// Upright lines at least 3 ft tall: (x ft, bottom, top elevation).
    /// Where walls stop going up shows where a higher roof sits.
    pub uprights: Vec<(f64, f64, f64)>,
}

/// A sloped roof edge seen on an elevation: `x0`..`x1` across the face
/// (ft at the view's scale, like an opening), `low`..`high` elevations, ft,
/// and its pitch (rise per 12, to the nearest half inch).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RoofEdge {
    pub x0: f64,
    pub x1: f64,
    pub low: f64,
    pub high: f64,
    pub pitch: f64,
    /// Rises to the right as seen.
    pub up_right: bool,
}

/// Layers that hold no part of the building's face.
fn not_face(layer: &str) -> bool {
    let u = layer.to_ascii_uppercase();
    ["DIM", "TEXT", "TITLE", "ANNO", "GRID", "HATCH", "HTCH", "PATT", "DEFPOINTS", "NOTE", "TAG", "SYMB"].iter().any(|w| u.contains(w))
}

/// The exterior elevations on a sheet.
pub fn elevations(sheet: &Sheet) -> Vec<Elevation> {
    let label = crate::facts::sheet_label(sheet);
    // Titles: "NORTH ELEVATION", or "NORTH" and "ELEVATION" set apart.
    let mut titles: Vec<(char, String, [f64; 2], f64)> = Vec::new();
    for t in &sheet.texts {
        let u = t.text.to_ascii_uppercase();
        if !u.contains("ELEVATION") || u.contains("ELEV.") || t.size < 8.0 {
            continue;
        }
        let word = |u: &str| ["NORTH", "SOUTH", "EAST", "WEST"].iter().find(|w| u.contains(*w)).map(|w| w.chars().next().unwrap());
        let face = word(&u).or_else(|| {
            sheet
                .texts
                .iter()
                .filter(|n| (n.at[1] - t.at[1]).abs() < 0.5 * t.size && n.at[0] < t.at[0] && t.at[0] - n.at[0] < 12.0 * t.size)
                .find_map(|n| word(&n.text.to_ascii_uppercase()))
        });
        let Some(face) = face else { continue };
        let left = sheet.texts.iter().filter(|n| (n.at[1] - t.at[1]).abs() < 0.5 * t.size && n.at[0] <= t.at[0] && t.at[0] - n.at[0] < 12.0 * t.size && word(&n.text.to_ascii_uppercase()).is_some()).map(|n| n.at[0]).fold(t.at[0], f64::min);
        let name = format!("{} ELEVATION", match face {
            'N' => "NORTH",
            'S' => "SOUTH",
            'E' => "EAST",
            _ => "WEST",
        });
        if titles.iter().any(|x| x.0 == face) {
            continue;
        }
        titles.push((face, name, [left, t.at[1]], t.size));
    }
    titles.sort_by(|a, b| a.2[0].total_cmp(&b.2[0]));
    // A title sits under its drawing, about centered: a view's strip of the
    // sheet runs to the emptiest upright line between its title and the
    // next one.
    let centre = |i: usize| titles[i].2[0] + 4.5 * titles[i].3;
    let segs: Vec<([f64; 2], [f64; 2])> = sheet.segments(|l| !not_face(l)).map(|(a, b, _)| (a, b)).collect();
    let split = |a: f64, b: f64, above: f64| -> f64 {
        let mut best = ((a + b) / 2.0, usize::MAX);
        let mut x = a;
        while x < b {
            let n = segs.iter().filter(|(p, q)| p[1].min(q[1]) > above && p[0].min(q[0]) <= x && p[0].max(q[0]) >= x).count();
            if n < best.1 || (n == best.1 && (x - (a + b) / 2.0).abs() < (best.0 - (a + b) / 2.0).abs()) {
                best = (x, n);
            }
            x += 2.0;
        }
        best.0
    };
    let mut cuts = vec![0.0];
    for i in 1..titles.len() {
        cuts.push(split(centre(i - 1), centre(i), titles[i].2[1].min(titles[i - 1].2[1])));
    }
    cuts.push(sheet.width);
    let mut out = Vec::new();
    for (i, (face, title, at, size)) in titles.iter().enumerate() {
        // The view's scale, from the "SCALE:" text under its title.
        let k = sheet
            .texts
            .iter()
            .filter(|s| s.text.to_ascii_uppercase().contains("SCALE") && (s.at[0] - at[0]).abs() < 120.0 && s.at[1] < at[1] && at[1] - s.at[1] < 4.0 * size)
            .find_map(|s| crate::plan::parse_scale(&s.text))
            .unwrap_or(1.0 / 18.0);
        let (x_lo, x_hi) = (cuts[i], cuts[i + 1]);
        let inside = |p: [f64; 2]| p[0] >= x_lo && p[0] <= x_hi && p[1] > at[1];
        // Level marks in the strip: the level's line sits between its name
        // (above) and its "ELEV. 111'-0"" (below).
        let mut marks: Vec<(f64, f64, String)> = Vec::new();
        for t in sheet.texts.iter().filter(|t| inside(t.at) && t.text.to_ascii_uppercase().contains("ELEV")) {
            let Some(e) = feet_inches(&t.text) else { continue };
            let Some(n) = sheet
                .texts
                .iter()
                .filter(|n| (n.at[0] - t.at[0]).abs() < 3.0 * t.size && n.at[1] > t.at[1] && n.at[1] - t.at[1] < 2.2 * t.size && !n.text.to_ascii_uppercase().contains("ELEV"))
                .min_by(|a, b| (a.at[1] - t.at[1]).total_cmp(&(b.at[1] - t.at[1])))
            else {
                continue;
            };
            let guess = (t.at[1] + t.size + n.at[1]) / 2.0;
            let line = sheet
                .segments(|_| true)
                .filter(|(a, b, _)| (a[1] - b[1]).abs() < 0.3 && a[1] > t.at[1] && a[1] < n.at[1] + 0.5 * t.size && (a[0].min(b[0]) - t.at[0]).abs() < 6.0 * t.size)
                .map(|(a, _, _)| a[1])
                .min_by(|a, b| (a - guess).abs().total_cmp(&(b - guess).abs()))
                .unwrap_or(guess);
            marks.push((line, e, n.text.to_ascii_uppercase()));
        }
        if marks.is_empty() {
            continue;
        }
        // Elevation of a height on the paper: the scale's slope through the
        // marks (the median intercept, so one odd mark does not tilt it).
        let mut icpt: Vec<f64> = marks.iter().map(|(y, e, _)| e - y * k).collect();
        icpt.sort_by(f64::total_cmp);
        let c = icpt[icpt.len() / 2];
        let elev = |y: f64| c + y * k;
        let mut floors: Vec<f64> = marks.iter().filter(|m| m.2.contains("FLOOR") && !m.2.contains("DECK")).map(|m| m.1).collect();
        floors.sort_by(f64::total_cmp);
        floors.dedup_by(|a, b| (*a - *b).abs() < 0.1);
        let lowest = floors.first().copied().unwrap_or_else(|| marks.iter().map(|m| m.1).fold(f64::MAX, f64::min));
        let highest = marks.iter().map(|m| m.1).fold(f64::MIN, f64::max);
        // Rectangles: two level lines of the same extent with an upright at
        // each end, ending at the corners.
        let tol = 1.5;
        let mut hs: Vec<(f64, f64, f64)> = Vec::new();
        let mut vs: Vec<(f64, f64, f64)> = Vec::new();
        for (a, b, s) in sheet.segments(|l| !not_face(l)) {
            if !inside(a) || !inside(b) || s.filled && !s.stroked {
                continue;
            }
            if (a[1] - b[1]).abs() < 0.3 && (a[0] - b[0]).abs() > 1.0 / k * 0.5 {
                hs.push((a[1], a[0].min(b[0]), a[0].max(b[0])));
            } else if (a[0] - b[0]).abs() < 0.3 && (a[1] - b[1]).abs() > 1.0 / k * 0.5 {
                vs.push((a[0], a[1].min(b[1]), a[1].max(b[1])));
            }
        }
        hs.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)).then(a.0.total_cmp(&b.0)));
        hs.dedup_by(|a, b| (a.0 - b.0).abs() < 0.3 && (a.1 - b.1).abs() < 0.3 && (a.2 - b.2).abs() < 0.3);
        vs.sort_by(|a, b| a.0.total_cmp(&b.0));
        // An upright's ends, by x, to find the side that meets a corner.
        let covered = |y: f64, x0: f64, x1: f64| hs.iter().any(|h| (h.0 - y).abs() < tol && h.1 <= x0 + tol && h.2 >= x1 - tol);
        let mut rects: Vec<[f64; 4]> = Vec::new();
        // One side ends at both corners (the head, or a sill); the uprights
        // at its ends run to the other side, which may be part of a longer
        // line (the ground line under a door).
        for h in &hs {
            let (x0, x1) = (h.1, h.2);
            let w = (x1 - x0) * k;
            if !(1.3..=20.0).contains(&w) {
                continue;
            }
            let ends = |x: f64| -> Vec<f64> {
                let lo = vs.partition_point(|v| v.0 < x - tol);
                vs[lo..].iter().take_while(|v| v.0 <= x + tol).filter_map(|v| if (v.2 - h.0).abs() < tol { Some(v.1) } else if (v.1 - h.0).abs() < tol { Some(v.2) } else { None }).collect()
            };
            let left = ends(x0);
            for y in ends(x1) {
                if !left.iter().any(|l| (l - y).abs() < tol) {
                    continue;
                }
                let ht = (y - h.0).abs() * k;
                if !(1.3..=10.5).contains(&ht) || !covered(y, x0, x1) {
                    continue;
                }
                let (y0, y1) = (h.0.min(y), h.0.max(y));
                if !rects.iter().any(|r| (r[0] - x0).abs() < tol && (r[1] - y0).abs() < tol && (r[2] - x1).abs() < tol && (r[3] - y1).abs() < tol) {
                    rects.push([x0, y0, x1, y1]);
                }
            }
        }
        // Keep the outermost: a window's sashes and a garage door's panels
        // sit inside its frame.
        let inside_of = |a: &[f64; 4], b: &[f64; 4]| a != b && a[0] >= b[0] - tol && a[1] >= b[1] - tol && a[2] <= b[2] + tol && a[3] <= b[3] + tol;
        let mut keep: Vec<[f64; 4]> = rects.iter().filter(|r| !rects.iter().any(|o| inside_of(r, o))).cloned().collect();
        keep.sort_by(|a, b| a[0].total_cmp(&b[0]));
        keep.dedup_by(|a, b| a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < tol));
        let openings: Vec<ElevOpening> = keep
            .into_iter()
            .map(|r| ElevOpening { x0: r[0] * k, x1: r[2] * k, bottom: elev(r[1]), top: elev(r[3]) })
            .filter(|o| o.bottom > lowest - 0.5 && o.bottom < highest + 12.0)
            .collect();
        // Roof edges: sloped lines at least 4 ft long, 1.5:12 to 24:12,
        // their low end 6 ft or more above the lowest floor (so not a
        // stair or a brace). Lines drawn twice (fascia, trim) merge.
        let mut roofs: Vec<RoofEdge> = Vec::new();
        for (a, b, s) in sheet.segments(|l| !not_face(l)) {
            if !inside(a) || !inside(b) || s.filled && !s.stroked {
                continue;
            }
            let (dx, dy) = ((b[0] - a[0]) * k, (b[1] - a[1]) * k);
            if dx.abs() < 1.0 || dx.hypot(dy) < 4.0 {
                continue;
            }
            let pitch = (dy / dx).abs() * 12.0;
            if !(1.5..=24.0).contains(&pitch) {
                continue;
            }
            let (low, high) = (elev(a[1].min(b[1])), elev(a[1].max(b[1])));
            if low < lowest + 6.0 || low > highest + 30.0 {
                continue;
            }
            let e = RoofEdge { x0: a[0].min(b[0]) * k, x1: a[0].max(b[0]) * k, low, high, pitch: (pitch * 2.0).round() / 2.0, up_right: dy / dx > 0.0 };
            let near = roofs.iter_mut().find(|r| {
                r.up_right == e.up_right && (r.pitch - e.pitch).abs() < 0.6 && r.x1.min(e.x1) - r.x0.max(e.x0) > 0.5 * (r.x1 - r.x0).min(e.x1 - e.x0) && (r.high - e.high).abs() < 2.0
            });
            match near {
                Some(r) => {
                    r.x0 = r.x0.min(e.x0);
                    r.x1 = r.x1.max(e.x1);
                    r.low = r.low.min(e.low);
                    r.high = r.high.max(e.high);
                }
                None => roofs.push(e),
            }
        }
        roofs.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        // The building's width on the paper: uprights at least 6 ft tall
        // that come down to the lowest floor.
        let base: Vec<f64> = vs.iter().filter(|v| (elev(v.1) - lowest).abs() < 1.5 && (v.2 - v.1) * k >= 6.0).map(|v| v.0 * k).collect();
        let span = (base.len() >= 2).then(|| [base.iter().cloned().fold(f64::MAX, f64::min), base.iter().cloned().fold(f64::MIN, f64::max)]).filter(|s| s[1] - s[0] > 8.0);
        let uprights: Vec<(f64, f64, f64)> = vs.iter().filter(|v| (v.2 - v.1) * k >= 3.0).map(|v| (v.0 * k, elev(v.1), elev(v.2))).collect();
        out.push(Elevation { face: *face, sheet: label.clone(), title: title.clone(), floors, openings, roofs, span, uprights });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{Stroke, Text};

    fn t(x: f64, y: f64, s: &str, size: f64) -> Text {
        Text { layer: "0".into(), at: [x, y], size, text: s.into() }
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Stroke {
        Stroke { layer: "A-ELEV".into(), width: 0.3, pieces: vec![vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]], filled: false, stroked: true }
    }

    #[test]
    fn an_elevation_gives_heads_and_sills_against_its_levels() {
        // 1/4" = 1'-0": 18 pt a foot. Floor 100'-0" at y = 200, floor
        // 111'-0" at y = 398. A door 3 x 6'-8" on the lower floor at x =
        // 300, a window 4 x 4 with its sill at 3'-0" above the upper floor.
        let mut s = Sheet { page: 3, width: 1000.0, height: 800.0, ..Default::default() };
        s.texts.push(t(400.0, 100.0, "NORTH ELEVATION", 12.0));
        s.texts.push(t(400.0, 88.0, "SCALE: 1/4\" = 1'-0\"", 6.0));
        for (y, name, e) in [(200.0, "FINISH FLOOR", "ELEV. 100'-0\""), (398.0, "FINISH FLOOR", "ELEV. 111'-0\"")] {
            s.texts.push(t(60.0, y + 2.0, name, 5.0));
            s.texts.push(t(60.0, y - 7.0, e, 5.0));
            s.strokes.push(Stroke { layer: "0".into(), width: 0.2, pieces: vec![vec![[55.0, y], [120.0, y]]], filled: false, stroked: true });
        }
        s.strokes.push(rect(300.0, 200.0, 354.0, 320.0));
        s.strokes.push(rect(500.0, 452.0, 572.0, 524.0));
        // Sashes inside the window are not openings of their own.
        s.strokes.push(rect(502.0, 454.0, 535.0, 522.0));
        let e = elevations(&s);
        assert_eq!(e.len(), 1);
        let e = &e[0];
        assert_eq!(e.face, 'N');
        assert_eq!(e.floors, vec![100.0, 111.0]);
        assert_eq!(e.openings.len(), 2, "{:?}", e.openings);
        let door = &e.openings[0];
        assert!((door.bottom - 100.0).abs() < 0.05 && (door.top - (100.0 + 80.0 / 12.0)).abs() < 0.05, "{door:?}");
        let win = &e.openings[1];
        assert!((win.bottom - 114.0).abs() < 0.05 && (win.width() - 4.0).abs() < 0.05, "{win:?}");
    }

    #[test]
    fn a_gable_end_shows_two_rakes_with_their_pitches() {
        // Floor 100'-0" at y = 200 (18 pt a foot). Walls 24 ft wide up to
        // 109'-0"; a 6:12 gable over them, drawn twice (roof and fascia).
        let mut s = Sheet { page: 3, width: 1000.0, height: 800.0, ..Default::default() };
        s.texts.push(t(400.0, 100.0, "EAST ELEVATION", 12.0));
        s.texts.push(t(400.0, 88.0, "SCALE: 1/4\" = 1'-0\"", 6.0));
        for (y, name, e) in [(200.0, "FINISH FLOOR", "ELEV. 100'-0\""), (362.0, "T.O. WALL", "ELEV. 109'-0\"")] {
            s.texts.push(t(60.0, y + 2.0, name, 5.0));
            s.texts.push(t(60.0, y - 7.0, e, 5.0));
            s.strokes.push(Stroke { layer: "0".into(), width: 0.2, pieces: vec![vec![[55.0, y], [120.0, y]]], filled: false, stroked: true });
        }
        let line = |a: [f64; 2], b: [f64; 2]| Stroke { layer: "A-ELEV".into(), width: 0.3, pieces: vec![vec![a, b]], filled: false, stroked: true };
        s.strokes.push(line([300.0, 200.0], [300.0, 362.0]));
        s.strokes.push(line([732.0, 200.0], [732.0, 362.0]));
        // Up 6 ft over 12 ft: 108 pt over 216 pt.
        for d in [0.0, 3.0] {
            s.strokes.push(line([300.0, 362.0 + d], [516.0, 470.0 + d]));
            s.strokes.push(line([516.0, 470.0 + d], [732.0, 362.0 + d]));
        }
        let e = &elevations(&s)[0];
        assert_eq!(e.roofs.len(), 2, "{:?}", e.roofs);
        assert!(e.roofs.iter().all(|r| r.pitch == 6.0));
        assert!(e.roofs[0].up_right && !e.roofs[1].up_right);
        assert!((e.roofs[0].high - 115.0).abs() < 0.3, "{:?}", e.roofs[0]);
        let span = e.span.unwrap();
        assert!((span[1] - span[0] - 24.0).abs() < 0.1, "{span:?}");
    }
}
