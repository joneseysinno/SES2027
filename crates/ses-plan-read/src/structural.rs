//! What an engineer's plan says beyond its walls (ADR 0158): the marks
//! beside footings, pads and beams, the holdowns called out at corners, the
//! beams, girders, drag trusses, posts and truss bays drawn on their own
//! layers, and the schedules that give each mark its size.
//!
//! Everything here is read, never made up: a beam is a line on a beam layer,
//! a truss bay is a run of evenly spaced lines on a joist layer, and a size
//! comes from a schedule row. A mark no schedule gives a size is said so.

use serde::Serialize;

use crate::pdf::{Sheet, Text};
use crate::takeoff::{Find, L, Shape, ViewTakeoff, ft, join, layer_is};

const BEAM_LAYERS: &[&str] = &["BEAM", "BEAMS", "S-BEAM", "S-FRAM-BEAM", "HEADER", "HEADERS", "GIRDER"];
const ROOF_LAYERS: &[&str] = &["ROOFLINE", "ROOF", "A-ROOF", "S-ROOF"];

/// A dash-dot or dashed line's widest gap, ft (a word printed over a line
/// breaks it by more than its own dashes do).
const GAP_FT: f64 = 1.6;

/// A table titled "... SCHEDULE" on a sheet.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Schedule {
    pub title: String,
    pub sheet: String,
    pub columns: Vec<String>,
    /// Each row's mark, then what each other column says.
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub mark: String,
    pub cells: Vec<(String, String)>,
}

impl Row {
    pub fn cell(&self, column: &str) -> Option<&str> {
        self.cells.iter().find(|(c, _)| c.contains(column)).map(|(_, v)| v.as_str())
    }
}

fn middle(t: &Text) -> f64 {
    t.at[0] + 0.3 * t.size * t.text.trim().chars().count() as f64
}

/// Every schedule on a sheet. One that has a title and no rows is kept: an
/// empty beam schedule is worth knowing about.
pub fn schedules(sheet: &Sheet) -> Vec<Schedule> {
    let label = sheet.number().unwrap_or_else(|| format!("Page {}", sheet.page));
    let titles: Vec<&Text> = sheet
        .texts
        .iter()
        .filter(|t| {
            let u = t.text.trim().to_ascii_uppercase();
            u.ends_with("SCHEDULE") && (2..=4).contains(&u.split_whitespace().count()) && !u.starts_with("SEE")
        })
        .collect();
    let mut out = Vec::new();
    for t in &titles {
        let mut s = Schedule { title: t.text.trim().to_ascii_uppercase(), sheet: label.clone(), columns: vec![], rows: vec![] };
        // The heading row holds the word MARK, just under the title.
        let head = sheet.texts.iter().filter(|h| h.text.trim().eq_ignore_ascii_case("MARK") && h.at[1] < t.at[1] && t.at[1] - h.at[1] < 4.0 * t.size && (h.at[0] - t.at[0]).abs() < 40.0 * t.size).max_by(|a, b| a.at[1].total_cmp(&b.at[1]));
        if let Some(h) = head {
            let mut cols: Vec<&Text> = sheet.texts.iter().filter(|c| (c.at[1] - h.at[1]).abs() < 1.2 * h.size && c.at[0] >= h.at[0] - 1.0 && c.at[0] - h.at[0] < 60.0 * h.size && c.text.trim().chars().any(|c| c.is_ascii_alphabetic())).collect();
            cols.sort_by(|a, b| a.at[0].total_cmp(&b.at[0]));
            // A column much farther off than the others is another table.
            let mut keep: Vec<&Text> = Vec::new();
            for c in cols {
                if keep.last().is_none_or(|l| c.at[0] - l.at[0] < 20.0 * h.size) {
                    keep.push(c);
                }
            }
            let mids: Vec<f64> = keep.iter().map(|c| middle(c)).collect();
            s.columns = keep.iter().map(|c| c.text.trim().to_ascii_uppercase()).collect();
            let reach = |x: f64| x > h.at[0] - 3.0 * h.size && x < mids.last().copied().unwrap_or(0.0) + 10.0 * h.size;
            let mut marks: Vec<&Text> = sheet.texts.iter().filter(|m| m.at[1] < h.at[1] - 0.5 * h.size && (middle(m) - mids[0]).abs() < 2.5 * h.size && m.text.trim().chars().count() <= 6).collect();
            marks.sort_by(|a, b| b.at[1].total_cmp(&a.at[1]));
            let mut last = h.at[1];
            for m in marks {
                if last - m.at[1] > 4.5 * h.size {
                    break;
                }
                last = m.at[1];
                let mark = m.text.trim().to_string();
                if !mark.chars().any(|c| c.is_ascii_alphanumeric()) {
                    continue;
                }
                let mut cells: Vec<(String, String)> = Vec::new();
                let mut row: Vec<&Text> = sheet.texts.iter().filter(|x| (x.at[1] - m.at[1]).abs() < 0.45 * h.size && x.at[0] > m.at[0] + 0.1 && reach(x.at[0])).collect();
                row.sort_by(|a, b| a.at[0].total_cmp(&b.at[0]));
                for x in row {
                    let i = (1..mids.len()).min_by(|a, b| (mids[*a] - middle(x)).abs().total_cmp(&(mids[*b] - middle(x)).abs()));
                    if let Some(i) = i {
                        match cells.iter_mut().find(|(c, _)| *c == s.columns[i]) {
                            Some(c) => c.1 = format!("{} {}", c.1, x.text.trim()),
                            None => cells.push((s.columns[i].clone(), x.text.trim().to_string())),
                        }
                    }
                }
                s.rows.push(Row { mark, cells });
            }
        }
        out.push(s);
    }
    out
}

/// A member's mark: letters, a number, and maybe a dash and a number
/// (`F18`, `S24`, `B2-11`).
pub fn is_mark(t: &str) -> bool {
    let t = t.trim();
    let letters = t.chars().take_while(|c| c.is_ascii_uppercase()).count();
    let mut parts = t[letters..].split('-');
    let number = |p: Option<&str>| p.is_some_and(|p| (1..=3).contains(&p.len()) && p.chars().all(|c| c.is_ascii_digit()));
    (1..=3).contains(&letters) && number(parts.next()) && match parts.next() {
        None => true,
        p => number(p) && parts.next().is_none(),
    }
}

/// A cast-in strap or a holdown by its maker's name (`STHD14`, `HDU5`).
pub fn is_holdown(t: &str) -> bool {
    let t = t.trim();
    ["LSTHD", "STHD", "HDUE", "HDU", "HTT", "LTT"].iter().any(|p| t.strip_prefix(p).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()) && r.len() <= 10 && !r.contains(' ')))
}

/// Sizes in inches in a schedule's words: `24" x 24" x 10"`.
fn inches(t: &str) -> Vec<f64> {
    t.split(['x', 'X']).filter_map(|p| p.trim().split('"').next().and_then(|n| n.trim().parse().ok())).filter(|v| *v > 0.0).collect()
}

/// The words on the plan, ft.
pub(crate) struct Word {
    pub text: String,
    pub at: [f64; 2],
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (p[0] - a[0] - d[0] * t).hypot(p[1] - a[1] - d[1] * t)
}

fn dist_to(p: [f64; 2], s: &Shape) -> f64 {
    match s {
        Shape::Line { a, b, .. } => seg_dist(p, *a, *b),
        Shape::Rect { x0, y0, x1, y1 } => (x0 - p[0]).max(p[0] - x1).max(0.0).hypot((y0 - p[1]).max(p[1] - y1).max(0.0)),
    }
}

fn mid_of(s: &Shape) -> [f64; 2] {
    match s {
        Shape::Line { a, b, .. } => [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
        Shape::Rect { x0, y0, x1, y1 } => [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
    }
}

/// Pair each item with the nearest thing not taken yet, nearest pairs
/// first, within `reach` ft: `(item, thing)`.
fn pair(items: usize, things: usize, reach: f64, dist: impl Fn(usize, usize) -> f64) -> Vec<(usize, usize)> {
    let mut all: Vec<(f64, usize, usize)> = (0..items).flat_map(|i| (0..things).map(move |j| (i, j))).map(|(i, j)| (dist(i, j), i, j)).filter(|x| x.0 <= reach).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    let (mut ti, mut tj) = (vec![false; items], vec![false; things]);
    let mut out = Vec::new();
    for (_, i, j) in all {
        if !ti[i] && !tj[j] {
            ti[i] = true;
            tj[j] = true;
            out.push((i, j));
        }
    }
    out
}

/// What a sheet holds near one plan, ft from the plan's corner.
pub(crate) struct Near<'a> {
    pub words: Vec<Word>,
    pub lines: &'a dyn Fn(&dyn Fn(&str) -> bool) -> Vec<L>,
}

/// The pads on a footing layer: groups of touching dashes 1 to 7 ft on a
/// side. (A pad's dashes seldom meet at its corners, so its box is taken.)
fn pad_boxes(lines: &[L]) -> Vec<[f64; 4]> {
    let mut group: Vec<usize> = (0..lines.len()).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    for i in 0..lines.len() {
        for j in i + 1..lines.len() {
            let (p, q) = (&lines[i], &lines[j]);
            let near = seg_dist(p.a, q.a, q.b).min(seg_dist(p.b, q.a, q.b)).min(seg_dist(q.a, p.a, p.b)).min(seg_dist(q.b, p.a, p.b));
            if near < 1.0 {
                let (a, b) = (root(&mut group, i), root(&mut group, j));
                group[a] = b;
            }
        }
    }
    let mut boxes: std::collections::BTreeMap<usize, ([f64; 4], usize)> = Default::default();
    for (i, l) in lines.iter().enumerate() {
        let r = root(&mut group, i);
        let e = boxes.entry(r).or_insert(([f64::MAX, f64::MAX, f64::MIN, f64::MIN], 0));
        for p in [l.a, l.b] {
            e.0 = [e.0[0].min(p[0]), e.0[1].min(p[1]), e.0[2].max(p[0]), e.0[3].max(p[1])];
        }
        e.1 += 1;
    }
    let mut out: Vec<[f64; 4]> = boxes.into_values().filter(|(b, n)| *n >= 4 && (1.0..=7.0).contains(&(b[2] - b[0])) && (1.0..=7.0).contains(&(b[3] - b[1]))).map(|(b, _)| b).collect();
    out.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    out
}

/// A foundation plan's pads, marks and holdowns.
pub(crate) fn foundation(n: &Near, footing_layers: &[&str], finds: &mut Vec<Find>) {
    let boxes = pad_boxes(&(n.lines)(&|l: &str| layer_is(l, footing_layers)));
    if !boxes.is_empty() {
        // The squares found before are the piers on the pads (and whatever
        // else is square): the pad is the footing.
        finds.retain(|f| !(f.kind == "support/footing" && f.key.starts_with('P')));
        for (i, b) in boxes.iter().enumerate() {
            let w = ((b[2] - b[0]).max(b[3] - b[1]) * 12.0).round();
            finds.push(Find {
                key: format!("P{}", i + 1),
                kind: "support/footing".into(),
                confidence: 0.8,
                why: format!("A box of footing lines {} x {} off the walls: a pad footing.", ft(b[2] - b[0]), ft(b[3] - b[1])),
                shape: Shape::Rect { x0: b[0], y0: b[1], x1: b[2], y1: b[3] },
                host: None,
                props: vec![("form".into(), "spread".into()), ("width_in".into(), format!("{w}"))],
            });
        }
    }
    // Marks: each to the nearest pad or wall footing.
    let marks: Vec<&Word> = n.words.iter().filter(|w| is_mark(&w.text)).collect();
    let pads: Vec<usize> = (0..finds.len()).filter(|&i| finds[i].kind == "support/footing" && matches!(finds[i].shape, Shape::Rect { .. })).collect();
    let mut used = vec![false; marks.len()];
    for (m, p) in pair(marks.len(), pads.len(), 3.0, |m, p| dist_to(marks[m].at, &finds[pads[p]].shape)) {
        used[m] = true;
        set(&mut finds[pads[p]], "mark", marks[m].text.trim());
    }
    let cont: Vec<usize> = (0..finds.len()).filter(|&i| finds[i].kind == "support/footing" && matches!(finds[i].shape, Shape::Line { .. })).collect();
    let mut said: Vec<String> = Vec::new();
    for (w, _) in marks.iter().zip(&used).filter(|(_, u)| !**u) {
        let near = cont.iter().map(|&i| (dist_to(w.at, &finds[i].shape), i)).filter(|x| x.0 < 5.0).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = near {
            set(&mut finds[i], "mark", w.text.trim());
            said.push(w.text.trim().to_string());
        }
    }
    // One mark on every marked wall footing: the unmarked ones are it too.
    said.sort();
    said.dedup();
    if let [one] = said.as_slice() {
        for &i in &cont {
            if finds[i].prop("mark").is_none() {
                set(&mut finds[i], "mark", one);
                set(&mut finds[i], "mark.assumed", "true");
            }
        }
    }
    // Holdowns: named at the end of a leader that runs to the wall.
    let all = (n.lines)(&|_| true);
    let walls: Vec<(String, Shape)> = finds.iter().filter(|f| f.kind == "wall" || f.kind == "support/stem-wall").map(|f| (f.key.clone(), f.shape.clone())).collect();
    let mut hd = 0;
    for w in n.words.iter().filter(|w| is_holdown(&w.text)) {
        let to_wall = |p: [f64; 2]| walls.iter().map(|(k, s)| (dist_to(p, s), k)).min_by(|a, b| a.0.total_cmp(&b.0));
        let end = all
            .iter()
            .filter(|l| (1.0..=8.0).contains(&l.len()) && !l.horizontal() && !l.vertical() && seg_dist(w.at, l.a, l.b) < 1.2)
            .flat_map(|l| [l.a, l.b])
            .filter_map(|p| to_wall(p).map(|(d, k)| (d, p, k.clone())))
            .filter(|x| x.0 < 1.5)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, p, wall)) = end else { continue };
        hd += 1;
        let r = 0.25;
        finds.push(Find {
            key: format!("HD{hd}"),
            kind: "hardware/hold-down".into(),
            confidence: 0.85,
            why: format!("{} called out by a leader that ends at {wall}.", w.text.trim()),
            shape: Shape::Rect { x0: p[0] - r, y0: p[1] - r, x1: p[0] + r, y1: p[1] + r },
            host: Some(wall),
            props: vec![("product".into(), w.text.trim().to_string())],
        });
    }
}

fn set(f: &mut Find, key: &str, value: &str) {
    match f.props.iter_mut().find(|(k, _)| k == key) {
        Some(p) => p.1 = value.to_string(),
        None => f.props.push((key.to_string(), value.to_string())),
    }
}

/// Where a run of trusses from `s0` to `s1` crosses rooflines that are not
/// its ridge: an eave where one roof stops and a lower one starts. A ridge
/// sits at the middle of what it splits.
fn eaves(s0: f64, s1: f64, crossings: &[f64]) -> Vec<f64> {
    let mut cs: Vec<f64> = crossings.iter().copied().filter(|c| *c > s0 + 1.0 && *c < s1 - 1.0).collect();
    cs.sort_by(f64::total_cmp);
    cs.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    let mut stops = vec![s0];
    stops.extend(&cs);
    stops.push(s1);
    cs.into_iter()
        .filter(|c| {
            !stops.iter().any(|a| {
                a < c && stops.iter().any(|b| b > c && ((a + b) / 2.0 - c).abs() < 0.04 * (b - a))
            })
        })
        .collect()
}

/// One evenly spaced run of joist or truss lines.
#[derive(Debug, Clone, PartialEq)]
struct Bay {
    /// The members run along x.
    along_x: bool,
    spacing: f64,
    rect: [f64; 4],
    count: usize,
}

fn bays(members: &[L], roof: &[L]) -> (Vec<Bay>, usize) {
    let mut out = Vec::new();
    let mut alone = 0;
    for along_x in [true, false] {
        // (across, from, to)
        let mut row: Vec<(f64, f64, f64)> = Vec::new();
        for l in members.iter().filter(|l| if along_x { l.horizontal() } else { l.vertical() }) {
            let (c, s0, s1) = if along_x { (l.a[1], l.a[0].min(l.b[0]), l.a[0].max(l.b[0])) } else { (l.a[0], l.a[1].min(l.b[1]), l.a[1].max(l.b[1])) };
            let crossing: Vec<f64> = roof
                .iter()
                .filter(|r| if along_x { r.vertical() } else { r.horizontal() })
                .filter_map(|r| {
                    let (rc, r0, r1) = if along_x { ((r.a[0] + r.b[0]) / 2.0, r.a[1].min(r.b[1]), r.a[1].max(r.b[1])) } else { ((r.a[1] + r.b[1]) / 2.0, r.a[0].min(r.b[0]), r.a[0].max(r.b[0])) };
                    (c > r0 - 0.3 && c < r1 + 0.3).then_some(rc)
                })
                .collect();
            let mut from = s0;
            for e in eaves(s0, s1, &crossing) {
                row.push((c, from, e));
                from = e;
            }
            row.push((c, from, s1));
        }
        row.retain(|r| r.2 - r.1 >= 2.0);
        row.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut open: Vec<(Vec<(f64, f64, f64)>, f64)> = Vec::new();
        for m in row {
            let fits = |(run, sp): &(Vec<(f64, f64, f64)>, f64)| {
                let l = run.last().expect("never empty");
                let step = m.0 - l.0;
                let (e0, e1) = ((m.1 - l.1).abs(), (m.2 - l.2).abs());
                // Short runs step along a hip: one end holds.
                let ends = (e0 < 1.6 && e1 < 1.6) || (e0.min(e1) < 0.5 && (m.2 - m.1).min(l.2 - l.1) < 9.0);
                (0.9..=4.1).contains(&step) && (*sp == 0.0 || (step - sp).abs() < 0.08) && ends
            };
            match open.iter_mut().filter(|o| fits(o)).min_by(|a, b| {
                let off = |o: &(Vec<(f64, f64, f64)>, f64)| { let l = o.0.last().unwrap(); (m.1 - l.1).abs() + (m.2 - l.2).abs() };
                off(a).total_cmp(&off(b))
            }) {
                Some(o) => {
                    if o.1 == 0.0 {
                        o.1 = m.0 - o.0.last().unwrap().0;
                    }
                    o.0.push(m);
                }
                None => open.push((vec![m], 0.0)),
            }
        }
        for (run, sp) in open {
            if run.len() < 2 {
                alone += 1;
                continue;
            }
            let (c0, c1) = (run[0].0, run.last().unwrap().0);
            let (s0, s1) = run.iter().fold((f64::MAX, f64::MIN), |b, m| (b.0.min(m.1), b.1.max(m.2)));
            let rect = if along_x { [s0, c0, s1, c1] } else { [c0, s0, c1, s1] };
            out.push(Bay { along_x, spacing: sp, rect, count: run.len() });
        }
    }
    (out, alone)
}

/// `@ 24" O.C.` in a label, inches.
fn on_center(t: &str) -> Option<f64> {
    let u = t.to_ascii_uppercase();
    let at = u.find('@')?;
    u.contains("O.C").then(|| u[at + 1..].trim().split('"').next().and_then(|n| n.trim().parse().ok()))?
}

/// A framing plan's posts, beams, girders and drag trusses, and truss bays.
pub(crate) fn framing(sheet: &Sheet, to_ft: &dyn Fn([f64; 2]) -> [f64; 2], near: &dyn Fn([f64; 2]) -> bool, n: &Near, joist_layers: &[&str], finds: &mut Vec<Find>, notes: &mut Vec<String>) {
    // Posts: small squares, each named by a "6x6 ... " over "POST".
    let mut squares: Vec<[f64; 4]> = Vec::new();
    for s in &sheet.strokes {
        let ps: Vec<[f64; 2]> = s.pieces.iter().flatten().map(|p| to_ft(*p)).collect();
        if ps.len() < 4 || !ps.iter().all(|p| near(*p)) {
            continue;
        }
        let b = ps.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        let corners = ps.iter().all(|p| ((p[0] - b[0]).abs() < 0.02 || (p[0] - b[2]).abs() < 0.02) && ((p[1] - b[1]).abs() < 0.02 || (p[1] - b[3]).abs() < 0.02));
        if corners && (0.25..=1.0).contains(&w) && (w - h).abs() < 0.05 && !squares.iter().any(|q| (q[0] - b[0]).abs() < 0.1 && (q[1] - b[1]).abs() < 0.1) {
            squares.push(b);
        }
    }
    let names: Vec<(&Word, String)> = n
        .words
        .iter()
        .filter_map(|w| {
            let t = w.text.trim();
            let size = t.split_whitespace().next()?;
            let (a, b) = size.split_once(['x', 'X'])?;
            let whole = |s: &str| (1..=2).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit());
            let post = t.to_ascii_uppercase().contains("POST") || n.words.iter().any(|p| p.text.trim().eq_ignore_ascii_case("POST") && (p.at[0] - w.at[0]).hypot(p.at[1] - w.at[1]) < 2.0);
            (whole(a) && whole(b) && post).then(|| (w, t.trim_end_matches("POST").trim().to_string()))
        })
        .collect();
    let center = |b: &[f64; 4]| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let mut posts: Vec<[f64; 4]> = Vec::new();
    // Squares on the sheet's own layers before an attached plan's.
    let paired = pair(names.len(), squares.len(), 9.0, |i, j| {
        let c = center(&squares[j]);
        (c[0] - names[i].0.at[0]).hypot(c[1] - names[i].0.at[1]) + if squares[j][2] - squares[j][0] > 0.7 { 2.0 } else { 0.0 }
    });
    if !paired.is_empty() {
        let mut named: Vec<([f64; 4], String)> = paired.into_iter().map(|(i, j)| (squares[j], names[i].1.clone())).collect();
        named.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]).then(a.0[0].total_cmp(&b.0[0])));
        // Named posts are what the sheet says; the guesses from squares go.
        finds.retain(|f| !(f.kind == "member/column/post" && f.prop("size").is_none()));
        for (i, (b, size)) in named.into_iter().enumerate() {
            finds.push(Find {
                key: format!("P{}", i + 1),
                kind: "member/column/post".into(),
                confidence: 0.9,
                why: format!("A post drawn here and called {size}."),
                shape: Shape::Rect { x0: b[0], y0: b[1], x1: b[2], y1: b[3] },
                host: None,
                props: vec![("size".into(), size), ("width_in".into(), format!("{}", ((b[2] - b[0]) * 48.0).round() / 4.0))],
            });
            posts.push(b);
        }
    }

    // Beams: the lines on a beam layer, cut at the posts under them.
    let mut lines: Vec<L> = Vec::new();
    for l in join((n.lines)(&|l: &str| layer_is(l, BEAM_LAYERS)), GAP_FT).into_iter().filter(|l| l.len() >= 1.5) {
        let x = l.horizontal();
        let (c, s0, s1) = if x { (l.a[1], l.a[0], l.b[0]) } else { (l.a[0], l.a[1], l.b[1]) };
        let mut cuts: Vec<f64> = posts.iter().map(center).filter(|p| (if x { p[1] } else { p[0] } - c).abs() < 0.75).map(|p| if x { p[0] } else { p[1] }).filter(|s| *s > s0 + 1.0 && *s < s1 - 1.0).collect();
        cuts.sort_by(f64::total_cmp);
        let mut from = s0;
        for e in cuts.into_iter().chain([s1]) {
            lines.push(if x { L { a: [from, c], b: [e, c] } } else { L { a: [c, from], b: [c, e] } });
            from = e;
        }
    }
    if !lines.is_empty() {
        let shape = |l: &L| Shape::Line { a: l.a, b: l.b, width: 0.3 };
        let mut taken = vec![false; lines.len()];
        let mut k = 0;
        // Girders and drag trusses are drawn with the beams and named along
        // their line.
        for w in &n.words {
            let u = w.text.trim().to_ascii_uppercase();
            let girder = u.contains("GIRDER TRUSS");
            let drag = u.contains("DRAG TRUSS") && !u.contains("CONNECT");
            if !(girder || drag) || u.split_whitespace().count() > 5 {
                continue;
            }
            let hit = (0..lines.len()).filter(|i| !taken[*i] && lines[*i].len() > 8.0).map(|i| (seg_dist(w.at, lines[i].a, lines[i].b), i)).filter(|x| x.0 < 2.0).min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, i)) = hit else { continue };
            taken[i] = true;
            k += 1;
            let mut props = vec![("what".to_string(), if drag { "drag truss" } else { "girder truss" }.to_string()), ("length_ft".to_string(), ft(lines[i].len()))];
            if let Some(f) = u.split('±').nth(1).map(|x| x.trim().trim_end_matches('K').to_string()).filter(|x| x.parse::<f64>().is_ok()) {
                props.push(("drag_k".into(), f));
            }
            finds.push(Find { key: format!("GT{k}"), kind: "member/truss".into(), confidence: 0.9, why: format!("Drawn on the beam layer and called \"{}\", {} long.", w.text.trim(), ft(lines[i].len())), shape: shape(&lines[i]), host: None, props });
        }
        // Marks: a beam over an opening is that opening's header; three
        // windows side by side share one drawn line and have three marks.
        let marks: Vec<&Word> = n.words.iter().filter(|w| is_mark(&w.text) && w.text.trim().starts_with(['B', 'H'])).collect();
        let along = |o: &Shape| -> Option<usize> {
            let Shape::Line { a, b, .. } = o else { return None };
            let m = mid_of(o);
            (0..lines.len()).find(|&i| !taken[i] && (lines[i].horizontal() == ((a[1] - b[1]).abs() < (a[0] - b[0]).abs())) && seg_dist(m, lines[i].a, lines[i].b) < 0.6 && lines[i].len() > 0.7 * (a[0] - b[0]).hypot(a[1] - b[1]))
        };
        let open: Vec<(usize, usize)> = (0..finds.len()).filter(|&i| finds[i].kind.starts_with("filler/") || finds[i].kind == "void/opening").filter_map(|i| along(&finds[i].shape).map(|l| (i, l))).collect();
        let mut over: Vec<bool> = vec![false; lines.len()];
        for (_, l) in &open {
            over[*l] = true;
        }
        // One pairing for both, so a mark between a window and a beam beside
        // it goes to the nearer and leaves the other for the other mark.
        enum On {
            Opening(usize),
            Line(usize),
        }
        let mut ons: Vec<On> = open.iter().map(|(f, _)| On::Opening(*f)).collect();
        ons.extend((0..lines.len()).filter(|i| !taken[*i] && !over[*i]).map(On::Line));
        let places: Vec<Shape> = ons.iter().map(|o| match o { On::Opening(f) => finds[*f].shape.clone(), On::Line(l) => shape(&lines[*l]) }).collect();
        let mut used = vec![false; marks.len()];
        let mut made: Vec<Find> = Vec::new();
        for (m, o) in pair(marks.len(), ons.len(), 5.0, |m, o| {
            let (p, c) = (marks[m].at, mid_of(&places[o]));
            dist_to(p, &places[o]) + 0.02 * (p[0] - c[0]).hypot(p[1] - c[1])
        }) {
            used[m] = true;
            let mark = marks[m].text.trim().to_string();
            made.push(match ons[o] {
                On::Opening(fi) => {
                    let f = &finds[fi];
                    Find {
                        key: String::new(),
                        kind: "member/beam/header".into(),
                        confidence: 0.9,
                        why: format!("Marked {mark} over {}.", f.key),
                        shape: f.shape.clone(),
                        host: Some(f.key.clone()),
                        props: vec![("mark".into(), mark), ("span_ft".into(), f.prop("width_ft").unwrap_or("").to_string())],
                    }
                }
                On::Line(li) => {
                    taken[li] = true;
                    let len = ft(lines[li].len());
                    Find { key: String::new(), kind: "member/beam".into(), confidence: 0.9, why: format!("A line on the beam layer, {len} long, marked {mark}."), shape: shape(&lines[li]), host: None, props: vec![("mark".into(), mark), ("length_ft".into(), len)] }
                }
            });
        }
        let bare = (0..lines.len()).filter(|i| !taken[*i] && !over[*i]).count();
        for (i, mut f) in made.into_iter().enumerate() {
            f.key = format!("B{}", i + 1);
            finds.push(f);
        }
        if bare > 0 {
            notes.push(format!("{bare} line{} on the beam layer {} no mark near {}: check them.", if bare == 1 { "" } else { "s" }, if bare == 1 { "has" } else { "have" }, if bare == 1 { "it" } else { "them" }));
        }
        let lost: Vec<&str> = marks.iter().zip(&used).filter(|(_, u)| !**u).map(|(m, _)| m.text.trim()).collect();
        if !lost.is_empty() {
            notes.push(format!("No beam line was found for {}.", lost.join(", ")));
        }
    }

    // Truss and joist bays.
    let members = join((n.lines)(&|l: &str| layer_is(l, joist_layers)), GAP_FT);
    let roof = join((n.lines)(&|l: &str| layer_is(l, ROOF_LAYERS)), 0.2);
    let (found, alone) = bays(&members, &roof);
    let labels: Vec<(&Word, &'static str, f64)> = n
        .words
        .iter()
        .filter_map(|w| {
            let u = w.text.to_ascii_uppercase();
            let kind = if u.contains("TRUSS") { "truss" } else if u.contains("RAFTER") { "rafter" } else if u.contains("JOIST") || u.contains("TJI") { "joist" } else { return None };
            Some((w, kind, on_center(&w.text)?))
        })
        .collect();
    let all_one = labels.first().map(|l| l.1).filter(|k| labels.iter().all(|l| l.1 == *k));
    for (i, b) in found.iter().enumerate() {
        let r = Shape::Rect { x0: b.rect[0], y0: b.rect[1], x1: b.rect[2], y1: b.rect[3] };
        let area = |b: &Bay| (b.rect[2] - b.rect[0]) * (b.rect[3] - b.rect[1]);
        // A label belongs to the smallest bay it sits in.
        let mine = labels.iter().find(|l| {
            let inside = |b: &Bay| l.0.at[0] >= b.rect[0] && l.0.at[0] <= b.rect[2] && l.0.at[1] >= b.rect[1] && l.0.at[1] <= b.rect[3];
            inside(b) && !found.iter().any(|o| o != b && inside(o) && area(o) < area(b))
        });
        let word = mine.map(|l| l.1).or(all_one).unwrap_or("joist");
        let what = match mine.map(|l| l.0.text.to_ascii_uppercase()) {
            Some(u) if u.contains("ATTIC") => "attic truss",
            Some(u) if u.contains("JACK") => "jack truss",
            _ => word,
        };
        let sp = (b.spacing * 12.0 * 2.0).round() / 2.0;
        let mut props = vec![
            ("span".to_string(), if b.along_x { "x" } else { "y" }.to_string()),
            ("span_ft".to_string(), ft(if b.along_x { b.rect[2] - b.rect[0] } else { b.rect[3] - b.rect[1] })),
            ("spacing_in".to_string(), format!("{sp}")),
            ("what".to_string(), what.to_string()),
            ("count".to_string(), b.count.to_string()),
        ];
        if let Some(l) = mine
            && (l.2 - sp).abs() > 0.5
        {
            props.push(("spacing_in.other".into(), format!("{} (its label)", l.2)));
        }
        finds.push(Find {
            key: format!("T{}", i + 1),
            kind: match word { "truss" => "member/truss", "rafter" => "member/beam/rafter", _ => "member/beam/joist" }.into(),
            confidence: if mine.is_some() { 0.9 } else { 0.75 },
            why: match mine {
                Some(l) => format!("{} lines {sp}\" apart, called \"{}\".", b.count, l.0.text.trim()),
                None => format!("{} lines {sp}\" apart on the joist layer; no label of its own.", b.count),
            },
            shape: r,
            host: None,
            props,
        });
    }
    if alone > 0 && !found.is_empty() {
        notes.push(format!("{alone} joist or truss line{} not part of an evenly spaced bay; {} left out.", if alone == 1 { " is" } else { "s are" }, if alone == 1 { "it is" } else { "they are" }));
    }
}

/// Give each marked find the size its schedule says. A printed size wins
/// over a scaled one (the usual general note), and the drawn one is kept
/// beside it as `<key>.other` when they differ.
pub fn apply_schedules(views: &mut [ViewTakeoff], schedules: &[Schedule]) {
    for v in views.iter_mut() {
        let mut none: std::collections::BTreeMap<String, usize> = Default::default();
        let mut off: std::collections::BTreeMap<String, (f64, f64, usize)> = Default::default();
        for f in v.finds.iter_mut() {
            let Some(mark) = f.prop("mark").map(str::to_string) else { continue };
            // A window schedule's "3" is no beam: the schedule must be about
            // this kind of member.
            let about: &[&str] = if f.kind.starts_with("support/") { &["FOUNDATION", "FOOTING"] } else { &["BEAM", "HEADER", "LINTEL"] };
            let row = schedules.iter().filter(|s| about.iter().any(|a| s.title.contains(a))).find_map(|s| s.rows.iter().find(|r| r.mark == mark).map(|r| (s, r)));
            let Some((s, r)) = row else {
                *none.entry(mark).or_default() += 1;
                continue;
            };
            let Some(size) = r.cell("SIZE").map(str::to_string) else { continue };
            set(f, "size", &size);
            set(f, "size.from", &format!("{} on {}", s.title, s.sheet));
            if let Some(re) = r.cell("REINF") {
                set(f, "reinforcement", re);
            }
            if !f.kind.starts_with("support/") {
                continue;
            }
            let n = inches(&size);
            let (Some(&w), Some(&d)) = (n.first(), n.last()) else { continue };
            if n.len() < 2 {
                continue;
            }
            set(f, "depth_in", &format!("{d}"));
            let drawn = f.prop("width_in").and_then(|x| x.parse::<f64>().ok()).unwrap_or(w);
            // A pad's dashes overrun its corners by an inch or two.
            if (drawn - w).abs() > 2.5 {
                set(f, "width_in.other", &format!("{drawn} (as drawn on {})", v.sheet));
                let e = off.entry(mark.clone()).or_insert((w, drawn, 0));
                e.2 += 1;
            }
            set(f, "width_in", &format!("{w}"));
            match &mut f.shape {
                Shape::Line { width, .. } => *width = w / 12.0,
                Shape::Rect { x0, y0, x1, y1 } => {
                    let (cx, cy, h, l) = ((*x0 + *x1) / 2.0, (*y0 + *y1) / 2.0, w / 24.0, n[1] / 24.0);
                    (*x0, *x1) = (cx - h, cx + h);
                    let l = if n.len() >= 3 { l } else { h };
                    (*y0, *y1) = (cy - l, cy + l);
                }
            }
        }
        for (m, (w, d, k)) in off {
            v.notes.push(format!("{m} is {w}\" wide in the schedule and drawn {d}\" wide in {k} place{}: the schedule's size is used.", if k == 1 { "" } else { "s" }));
        }
        if !none.is_empty() {
            let n: usize = none.values().sum();
            v.notes.push(format!("{n} members have a mark no schedule gives a size for: {}.", none.iter().map(|(m, k)| format!("{m} ({k})")).collect::<Vec<_>>().join(", ")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(x: f64, y: f64, s: &str) -> Text {
        Text { layer: "0".into(), at: [x, y], size: 10.0, text: s.into() }
    }

    #[test]
    fn marks_and_holdowns_by_their_shape() {
        for yes in ["F18", "S24", "B2-11", "B2-1", "H3"] {
            assert!(is_mark(yes), "{yes}");
        }
        for no in ["B2-", "SCALE", "24", "6x6 DF#2", "B2-1-3", "STEP IN PLATE", "(2) #4", "B2-x"] {
            assert!(!is_mark(no), "{no}");
        }
        assert!(is_holdown("STHD14") && is_holdown("HDU5-SDS2.5") && !is_holdown("STHD") && !is_holdown("B2-1"));
    }

    #[test]
    fn a_schedule_reads_by_its_columns_and_an_empty_one_is_kept() {
        let sheet = Sheet {
            page: 1,
            texts: vec![
                word(100.0, 500.0, "Foundation Schedule"),
                word(20.0, 482.0, "Mark"), word(95.0, 482.0, "Size"), word(180.0, 482.0, "Reinforcement"),
                word(25.0, 464.0, "F18"), word(72.0, 464.0, "18\" x 10\" Cont."), word(200.0, 464.2, "(2) #4"),
                word(31.0, 446.0, "-"), word(102.0, 446.0, "0"),
                word(24.0, 428.0, "S24"), word(72.0, 428.0, "24\" x 24\" x 10\""), word(190.0, 428.0, "(3) #4 EW"),
                word(25.0, 200.0, "F99"),
                word(900.0, 500.0, "BEAM SCHEDULE"),
                word(300.0, 300.0, "SEE SHEAR WALL SCHEDULE"),
            ],
            ..Default::default()
        };
        let s = schedules(&sheet);
        assert_eq!(s.len(), 2, "{s:#?}");
        assert_eq!(s[0].rows.iter().map(|r| r.mark.as_str()).collect::<Vec<_>>(), ["F18", "S24"]);
        assert_eq!(s[0].rows[1].cell("SIZE"), Some("24\" x 24\" x 10\""));
        assert_eq!(s[0].rows[0].cell("REINF"), Some("(2) #4"));
        assert!(s[1].rows.is_empty());
        assert_eq!(inches("18\" x 10\" Cont."), vec![18.0, 10.0]);
    }

    #[test]
    fn trusses_run_through_their_ridge_and_stop_at_an_eave() {
        assert!(eaves(0.0, 40.0, &[20.0]).is_empty());
        assert_eq!(eaves(0.0, 48.0, &[8.0, 28.0]), vec![8.0]);
    }

    #[test]
    fn evenly_spaced_lines_are_a_bay() {
        let v = |x: f64, y0: f64, y1: f64| L { a: [x, y0], b: [x, y1] };
        // Seven at 2 ft over a ridge, one stray.
        let mut ls: Vec<L> = (0..7).map(|i| v(10.0 + 2.0 * i as f64, 0.0, 40.0)).collect();
        ls.push(v(60.0, 5.0, 25.0));
        let ridge = [L { a: [0.0, 20.0], b: [50.0, 20.0] }];
        let (b, alone) = bays(&ls, &ridge);
        assert_eq!((b.len(), alone), (1, 1), "{b:?}");
        assert_eq!((b[0].count, b[0].along_x), (7, false));
        assert!((b[0].spacing - 2.0).abs() < 1e-9);
        // A lower roof's eave across them makes two bays.
        let eave = [ridge[0], L { a: [0.0, 8.0], b: [50.0, 8.0] }, L { a: [0.0, 24.0], b: [50.0, 24.0] }];
        let (b, _) = bays(&ls[..7], &eave[1..]);
        assert_eq!(b.len(), 2, "{b:?}");
    }

    fn find(key: &str, kind: &str, shape: Shape, props: &[(&str, &str)]) -> Find {
        Find { key: key.into(), kind: kind.into(), confidence: 0.8, why: String::new(), shape, host: None, props: props.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
    }

    #[test]
    fn the_schedule_sizes_a_mark_and_keeps_what_was_drawn() {
        let mut v = [ViewTakeoff {
            sheet: "S-1".into(), page: 1, title: "FOUNDATION PLAN".into(), scale_text: String::new(), source: crate::takeoff::Source::Cad, size: [40.0, 30.0],
            finds: vec![
                find("F1", "support/footing", Shape::Line { a: [0.0, 0.0], b: [20.0, 0.0], width: 2.0 }, &[("mark", "F18"), ("width_in", "24")]),
                find("P1", "support/footing", Shape::Rect { x0: 9.0, y0: 9.0, x1: 11.1, y1: 11.1 }, &[("mark", "S24"), ("width_in", "25")]),
                find("B1", "member/beam", Shape::Line { a: [0.0, 0.0], b: [9.0, 0.0], width: 0.3 }, &[("mark", "B2-1")]),
            ],
            lines: vec![], notes: vec![], offset: [0.0, 0.0], file: String::new(), labels: vec![], at_pt: [0.0; 2], ft_per_pt: 0.0,
        }];
        let row = |m: &str, s: &str| Row { mark: m.into(), cells: vec![("SIZE".into(), s.into())] };
        let s = [Schedule { title: "FOUNDATION SCHEDULE".into(), sheet: "S-1".into(), columns: vec![], rows: vec![row("F18", "18\" x 10\" Cont."), row("S24", "24\" x 24\" x 10\"")] }];
        apply_schedules(&mut v, &s);
        let f = &v[0].finds;
        assert_eq!((f[0].prop("width_in"), f[0].prop("depth_in"), f[0].prop("width_in.other")), (Some("18"), Some("10"), Some("24 (as drawn on S-1)")));
        assert!(matches!(f[0].shape, Shape::Line { width, .. } if width == 1.5));
        assert_eq!((f[1].prop("width_in"), f[1].prop("width_in.other")), (Some("24"), None));
        assert!(v[0].notes.iter().any(|n| n.contains("B2-1 (1)")), "{:?}", v[0].notes);
    }
}
