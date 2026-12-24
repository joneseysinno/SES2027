//! Fit the picture to a page, then find each label a clear spot.
//!
//! Text has a size on the page, the thing drawn has a size in the world.
//! So the scale is found by trying: lay out at a scale, see how much room
//! the words took round the edges, and give the rest to the thing.

use ses_calc::Sketch;
use ses_calc::sketch::{Anchor, Fill, Item, LoadKind, Stroke, Unit, normal};

use crate::style::{self, Look};
use crate::{Drawing, Mark, Shape, Text, hatch, text};

/// The room a picture has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Page {
    /// px.
    pub width: f64,
    pub height: f64,
    /// Keep this scale while the picture still fits it well, so typing in a
    /// field does not make the picture jump.
    pub hold: Option<f64>,
    /// Use standard drawing scales (1/4" = 1'-0") for real things.
    pub to_scale: bool,
}

impl Page {
    /// A pod or window `width` wide.
    pub fn screen(width: f64) -> Page {
        let width = width.max(200.0);
        Page { width, height: (width * 0.95).clamp(320.0, 460.0), hold: None, to_scale: false }
    }

    /// The report's figure column: 7.2 in wide at 96 px per inch.
    pub fn print() -> Page {
        Page { width: 690.0, height: 335.0, hold: None, to_scale: true }
    }

    /// A printed picture with much stacked in it (every load, the reactions,
    /// three dimensions) gets half a sheet instead of a third.
    pub fn print_tall() -> Page {
        Page { height: 500.0, ..Page::print() }
    }
}

/// Clear edge round the picture, px.
const PAD: f64 = 6.0;
/// Between parallel dimension lines, and off the thing they measure.
const DIM_STEP: f64 = 20.0;
const TICK: f64 = 3.5;
const HEAD: f64 = 8.0;

type P = [f64; 2];

/// Lay `sketch` out for the report: on a third of a sheet, or on half of one
/// when the words would leave the thing drawn under 70% of the height.
pub fn layout_print(sketch: &Sketch) -> Option<Drawing> {
    let page = Page::print();
    let d = layout(sketch, &page)?;
    let thing = Geometry::of(sketch)?.size[1] * d.scale;
    if thing < 0.7 * page.height && d.height > 0.75 * page.height {
        return layout(sketch, &Page::print_tall());
    }
    Some(d)
}

/// Lay `sketch` out for `page`. `None` when it draws nothing.
pub fn layout(sketch: &Sketch, page: &Page) -> Option<Drawing> {
    let geo = Geometry::of(sketch)?;
    let fits = |d: &Drawing| d.width <= page.width + 0.5 && d.height <= page.height + 0.5;
    if let Some(s) = page.hold.filter(|s| s.is_finite() && *s > 0.0) {
        let d = draw(sketch, &geo, s, page, true);
        let fills = (d.width / page.width).max(d.height / page.height);
        if fits(&d) && fills > 0.6 {
            return Some(d);
        }
    }
    // Each try tells how much the words take; the rest is the thing's.
    let mut s = f64::min(page.width / geo.size[0].max(1e-9), page.height / geo.size[1].max(1e-9)) * 0.75;
    for _ in 0..5 {
        let d = draw(sketch, &geo, s, page, false);
        let room = |k: usize, have: f64, used: f64| {
            let thing = geo.size[k] * s;
            if thing < 1e-6 { f64::INFINITY } else { (have - (used - thing)).max(thing.min(have) * 0.35) / geo.size[k] }
        };
        let next = room(0, page.width, d.width).min(room(1, page.height, d.height));
        if !next.is_finite() || (next / s - 1.0).abs() < 0.01 {
            break;
        }
        s = next;
    }
    if page.to_scale {
        s = standard(s, sketch.unit).unwrap_or(s);
    } else {
        // A little spare, so the next edit need not rescale.
        s *= 0.97;
    }
    let mut d = draw(sketch, &geo, s, page, true);
    let mut tight = *page;
    for _ in 0..14 {
        if fits(&d) {
            break;
        }
        s = if page.to_scale { standard(s * 0.97, sketch.unit).unwrap_or(s * 0.92) } else { s * 0.92 };
        // Ask the words to stay in, too.
        tight.width *= 0.96;
        d = draw(sketch, &geo, s, &tight, true);
    }
    if page.to_scale {
        d.scale_name = scale_name(s, sketch.unit);
    }
    Some(d)
}

/// Inches on paper for one foot, and how a drawing names it.
const SCALES: [(f64, &str); 13] = [
    (3.0, "3\" = 1'-0\""),
    (1.5, "1 1/2\" = 1'-0\""),
    (1.0, "1\" = 1'-0\""),
    (0.75, "3/4\" = 1'-0\""),
    (0.5, "1/2\" = 1'-0\""),
    (0.375, "3/8\" = 1'-0\""),
    (0.25, "1/4\" = 1'-0\""),
    (0.1875, "3/16\" = 1'-0\""),
    (0.125, "1/8\" = 1'-0\""),
    (0.09375, "3/32\" = 1'-0\""),
    (0.0625, "1/16\" = 1'-0\""),
    (0.05, "1\" = 20'"),
    (0.025, "1\" = 40'"),
];

fn per_foot(unit: Unit) -> Option<f64> {
    match unit {
        Unit::Feet => Some(1.0),
        Unit::Inches => Some(12.0),
        Unit::None => None,
    }
}

/// The largest standard scale no larger than `s` px per model unit.
fn standard(s: f64, unit: Unit) -> Option<f64> {
    let k = 96.0 / per_foot(unit)?;
    SCALES.iter().map(|(v, _)| v * k).find(|v| *v <= s * 1.0001)
}

fn scale_name(s: f64, unit: Unit) -> Option<String> {
    let k = 96.0 / per_foot(unit)?;
    SCALES.iter().find(|(v, _)| (v * k / s - 1.0).abs() < 1e-6).map(|(_, n)| n.to_string())
}

/// The thing drawn, without its words: where it is and how large.
struct Geometry {
    lo: P,
    hi: P,
    size: P,
}

fn ok(p: &P) -> bool {
    p[0].is_finite() && p[1].is_finite()
}

impl Geometry {
    fn of(sketch: &Sketch) -> Option<Geometry> {
        let mut pts: Vec<P> = Vec::new();
        for i in &sketch.items {
            match i {
                Item::Region { points, .. } => pts.extend(points),
                Item::Line { a, b, .. } => pts.extend([*a, *b]),
                Item::Arrow { at, dir, .. } => pts.extend([*at, [at[0] - dir[0], at[1] - dir[1]]]),
                Item::Dim { a, b, offset, .. } if *offset != 0.0 => pts.extend([*a, *b]),
                _ => {}
            }
        }
        if !pts.iter().any(ok) {
            // Words only: they still have places.
            for i in &sketch.items {
                match i {
                    Item::Label { at, .. } | Item::Note { at, .. } => pts.push(*at),
                    Item::Dim { a, b, .. } => pts.extend([*a, *b]),
                    _ => {}
                }
            }
        }
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in pts.iter().filter(|p| ok(p)) {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if !lo[0].is_finite() {
            return None;
        }
        let mut size = [hi[0] - lo[0], hi[1] - lo[1]];
        // A flat thing still needs a scale.
        let most = size[0].max(size[1]);
        if most < 1e-9 {
            size = [1.0, 1.0];
        }
        Some(Geometry { lo, hi, size })
    }
}

/// A box on the page: middle and half sizes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Area {
    pub c: P,
    pub h: P,
}

impl Area {
    fn overlap(&self, o: &Area) -> f64 {
        let w = |k: usize| self.h[k] + o.h[k] - (self.c[k] - o.c[k]).abs();
        if w(0) > 0.0 && w(1) > 0.0 { w(0) * w(1) } else { 0.0 }
    }

    fn holds(&self, p: P) -> bool {
        (0..2).all(|k| (p[k] - self.c[k]).abs() <= self.h[k] + 1.0)
    }

    /// Whether the segment runs through the box.
    pub(crate) fn cut_by(&self, a: P, b: P) -> bool {
        let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
        for k in 0..2 {
            let d = b[k] - a[k];
            let (lo, hi) = (self.c[k] - self.h[k] - a[k], self.c[k] + self.h[k] - a[k]);
            if d.abs() < 1e-12 {
                if lo > 0.0 || hi < 0.0 {
                    return false;
                }
            } else {
                let (u, v) = (lo / d, hi / d);
                t0 = t0.max(u.min(v));
                t1 = t1.min(u.max(v));
            }
        }
        t0 < t1
    }

    /// The nearest point of the box edge to `p`.
    fn edge(&self, p: P) -> P {
        [p[0].clamp(self.c[0] - self.h[0], self.c[0] + self.h[0]), p[1].clamp(self.c[1] - self.h[1], self.c[1] + self.h[1])]
    }
}

pub(crate) fn area(t: &Text) -> Area {
    let [w, h] = t.size_px();
    let (s, c) = t.angle.to_radians().sin_cos();
    Area { c: t.at, h: [(w * c.abs() + h * s.abs()) / 2.0, (w * s.abs() + h * c.abs()) / 2.0] }
}

/// A label looking for its place.
struct Word {
    item: usize,
    text: Text,
    /// Spots to try with what each costs, best first.
    spots: Vec<(P, f64)>,
    /// What it speaks of, for a leader when it ends up far away.
    target: Option<P>,
    color: &'static str,
    /// Takes its place before the others.
    first: bool,
}

fn draw(sketch: &Sketch, geo: &Geometry, s: f64, page: &Page, careful: bool) -> Drawing {
    let at = |p: P| [(p[0] - geo.lo[0]) * s, (geo.hi[1] - p[1]) * s];
    let mut marks: Vec<(u8, Mark)> = Vec::new();
    let mut lines: Vec<[P; 2]> = Vec::new();
    let mut words: Vec<Word> = Vec::new();
    let mut rooms: Vec<Vec<P>> = Vec::new();
    let wrap_to = (page.width - 2.0 * PAD).min((geo.size[0] * s).max(page.width * 0.6)).max(120.0);
    let thing = Area { c: [geo.size[0] * s / 2.0, geo.size[1] * s / 2.0], h: [geo.size[0] * s / 2.0, geo.size[1] * s / 2.0] };

    let kind_of = |i: &Item| i.id().and_then(|id| sketch.loads.get(id)).copied();
    for (k, item) in sketch.items.iter().enumerate() {
        let input = item.input().map(str::to_string);
        let tip = item.id().and_then(|id| sketch.tips.get(id)).cloned();
        let mark = |shape: Shape| Mark { shape, stroke: None, width: 0.0, dash: None, fill: None, opacity: 1.0, item: k, input: input.clone(), tip: tip.clone() };
        match item {
            Item::Region { points, fill, .. } => {
                let pts: Vec<P> = points.iter().filter(|p| ok(p)).map(|p| at(*p)).collect();
                if pts.len() < 2 {
                    continue;
                }
                let look: Look = style::fill(*fill);
                let load = kind_of(item).map(style::load);
                let z = if *fill == Fill::Soil { 0 } else { 1 };
                // A load's own color, lightly; anything else as the table says.
                let (body, edge, opacity) = match load {
                    Some(c) => (c, Some(c), 0.16),
                    None => (look.fill, look.stroke, look.opacity),
                };
                marks.push((z, Mark { fill: Some(body), opacity, ..mark(Shape::Polygon(pts.clone())) }));
                let specks = hatch::strokes(look.hatch, &pts);
                if !specks.is_empty() {
                    marks.push((z, Mark { stroke: Some("#8d8778"), width: 0.9, ..mark(Shape::Strokes(specks)) }));
                }
                if *fill != Fill::Soil {
                    rooms.push(pts.clone());
                }
                if let Some(c) = edge {
                    marks.push((z, Mark { stroke: Some(c), width: look.width, dash: look.dash, ..mark(Shape::Polygon(pts.clone())) }));
                    for j in 0..pts.len() {
                        lines.push([pts[j], pts[(j + 1) % pts.len()]]);
                    }
                }
            }
            Item::Line { a, b, stroke } => {
                if !(ok(a) && ok(b)) {
                    continue;
                }
                let (c, w, dash) = style::stroke(*stroke);
                let z = if *stroke == Stroke::Rebar { 3 } else { 2 };
                marks.push((z, Mark { stroke: Some(c), width: w, dash, ..mark(Shape::Line(at(*a), at(*b))) }));
                lines.push([at(*a), at(*b)]);
            }
            Item::Arrow { at: tip_at, dir, text, .. } => {
                let len = dir[0].hypot(dir[1]);
                if !ok(tip_at) || !(len > 0.0 && len.is_finite()) {
                    continue;
                }
                let head_at = at(*tip_at);
                let u = [dir[0] / len, -dir[1] / len];
                let px = (len * s).max(11.0);
                let tail = [head_at[0] - u[0] * px, head_at[1] - u[1] * px];
                let h = HEAD.min(px * 0.5);
                let neck = [head_at[0] - u[0] * h, head_at[1] - u[1] * h];
                let color = kind_of(item).map(style::load).unwrap_or(style::INK);
                marks.push((4, Mark { stroke: Some(color), width: 1.7, ..mark(Shape::Line(tail, neck)) }));
                let wing = [-u[1] * h * 0.4, u[0] * h * 0.4];
                marks.push((4, Mark { fill: Some(color), ..mark(Shape::Polygon(vec![head_at, [neck[0] + wing[0], neck[1] + wing[1]], [neck[0] - wing[0], neck[1] - wing[1]]])) }));
                lines.push([tail, head_at]);
                if !text.trim().is_empty() {
                    let t = Text { at: tail, size: style::TEXT, lines: text::wrap(text, style::TEXT, wrap_to.min(if u[0].abs() > 0.7 { (page.width * 0.27).clamp(90.0, 140.0) } else { 210.0 })), angle: 0.0 };
                    let [w, hgt] = t.size_px();
                    let reach = |d: P| (d[0].abs() * w + d[1].abs() * hgt) / 2.0 + 4.0;
                    // Behind the tail, then beside the shaft.
                    let mut spots = Vec::new();
                    let back = [-u[0], -u[1]];
                    let sides = [[-u[1], u[0]], [u[1], -u[0]]];
                    spots.push(([tail[0] + back[0] * reach(back), tail[1] + back[1] * reach(back)], 0.0));
                    for (n, d) in sides.iter().enumerate() {
                        for (f, c) in [(0.1, 3.0), (0.35, 5.0), (0.6, 7.0)] {
                            let q = [tail[0] + u[0] * px * f, tail[1] + u[1] * px * f];
                            spots.push(([q[0] + d[0] * reach(*d), q[1] + d[1] * reach(*d)], c + n as f64 * 0.5));
                        }
                    }
                    around(&mut spots, spots_first(&tail, &back, reach(back)), 120.0, 6.0);
                    words.push(Word { item: k, text: t, spots, target: Some(tail), color, first: false });
                }
            }
            Item::Label { at: p, text, .. } if ok(p) && !text.trim().is_empty() => {
                let t = Text { at: at(*p), size: style::TEXT, lines: text::wrap(text, style::TEXT, wrap_to), angle: 0.0 };
                words.push(word(k, t, at(*p), 120.0));
            }
            Item::Note { at: p, text, anchor, .. } if ok(p) && !text.trim().is_empty() => {
                // Numbers on an axis belong where they are.
                let tick = text.chars().count() <= 5;
                let size = if tick { style::SMALL } else { style::TEXT };
                let t = Text { at: at(*p), size, lines: text::wrap(text, size, wrap_to), angle: 0.0 };
                let w = t.size_px()[0];
                let q = at(*p);
                let q = match anchor {
                    Anchor::Start => [q[0] + w / 2.0, q[1]],
                    Anchor::Middle => q,
                    Anchor::End => [q[0] - w / 2.0, q[1]],
                };
                // Words set far outside the thing only need to be outside.
                let q = near(q, &thing, &t);
                let mut w = word(k, t, q, if tick { 34.0 } else { 120.0 });
                if tick {
                    w.first = true;
                    w.spots.iter_mut().skip(1).for_each(|s| s.1 *= 2.0);
                }
                w.color = kind_of(item).map(style::load).unwrap_or(style::INK);
                w.target = Some(at(*p)).filter(|p| !tick && thing.holds(*p));
                words.push(w);
            }
            _ => {}
        }
    }

    // Dimensions stack outward, nearest first: the ones on the thing, then
    // (once the words have their places) the ones that stand under it all.
    let dims: Vec<Dim> = sketch.items.iter().enumerate().filter_map(|(k, i)| Dim::of(k, i, &at, &thing, s)).collect();
    let (mut under, mut on): (Vec<Dim>, Vec<Dim>) = dims.into_iter().partition(|d| d.floating);
    on.sort_by(|a, b| a.off.total_cmp(&b.off));
    under.sort_by(|a, b| a.off.total_cmp(&b.off));
    let mut set: Vec<Dim> = Vec::new();
    let mut dimension = |list: Vec<Dim>, words: &mut Vec<Word>, lines: &mut Vec<[P; 2]>| {
        for mut d in list {
            for _ in 0..24 {
                if !set.iter().any(|o| o.meets(&d)) {
                    break;
                }
                d.off += DIM_STEP * 0.5;
            }
            words.extend(d.draw(sketch, wrap_to, &mut marks, lines));
            set.push(d);
        }
    };
    dimension(on, &mut words, &mut lines);
    words.sort_by_key(|w| !w.first);
    if !under.is_empty() {
        place(&mut words, &lines, &rooms, page, &thing, false);
        for d in &mut under {
            d.clear(&words, &lines);
        }
        dimension(under, &mut words, &mut lines);
    }
    place(&mut words, &lines, &rooms, page, &thing, careful);
    for w in &words {
        let Some(item) = sketch.items.get(w.item) else { continue };
        let box_ = area(&w.text);
        let input = item.input().map(str::to_string);
        if let Some([a, b]) = leader(&box_, w.target) {
            marks.push((4, Mark { shape: Shape::Line(a, b), stroke: Some(style::DIM), width: 0.7, dash: None, fill: None, opacity: 0.8, item: w.item, input: input.clone(), tip: None }));
        }
        let tip = item.id().and_then(|id| sketch.tips.get(id)).cloned();
        marks.push((5, Mark { shape: Shape::Text(w.text.clone()), stroke: None, width: 0.0, dash: None, fill: Some(w.color), opacity: 1.0, item: w.item, input, tip }));
    }
    marks.sort_by_key(|m| m.0);
    frame(marks.into_iter().map(|m| m.1).collect(), geo, s)
}

/// The thin line from a label that ended up far away to what it speaks of.
fn leader(label: &Area, target: Option<P>) -> Option<[P; 2]> {
    let t = target?;
    let e = label.edge(t);
    let gone = (t[0] - e[0]).hypot(t[1] - e[1]);
    if gone <= 22.0 {
        return None;
    }
    let u = [(t[0] - e[0]) / gone, (t[1] - e[1]) / gone];
    Some([[e[0] + u[0] * 2.0, e[1] + u[1] * 2.0], [t[0] - u[0] * 2.0, t[1] - u[1] * 2.0]])
}

fn spots_first(tail: &P, back: &P, reach: f64) -> P {
    [tail[0] + back[0] * reach, tail[1] + back[1] * reach]
}

fn slide(p: P, u: P, n: P, along: f64, out: f64) -> P {
    [p[0] + u[0] * along + n[0] * out, p[1] + u[1] * along + n[1] * out]
}

/// A label that would sit far off the thing comes in to its edge.
fn near(q: P, thing: &Area, t: &Text) -> P {
    let [w, h] = t.size_px();
    let far = |k: usize, half: f64| {
        let room = thing.h[k] + half + 30.0;
        q[k].clamp(thing.c[k] - room, thing.c[k] + room)
    };
    [far(0, w / 2.0), far(1, h / 2.0)]
}

fn word(item: usize, text: Text, at: P, reach: f64) -> Word {
    let mut spots = vec![(at, 0.0)];
    around(&mut spots, at, reach, 0.0);
    Word { item, text, spots, target: Some(at), color: style::INK, first: false }
}

/// Rings of spots round `c`, dearer with distance. Sideways moves reach
/// further, because words are wide.
fn around(spots: &mut Vec<(P, f64)>, c: P, reach: f64, extra: f64) {
    let mut r = 7.0;
    while r <= reach {
        for k in 0..24 {
            let (sin, cos) = (std::f64::consts::TAU * k as f64 / 24.0).sin_cos();
            spots.push(([c[0] + r * 1.35 * cos, c[1] + r * sin], extra + 2.0 + r * 0.22));
        }
        r *= 1.25;
    }
}

/// Greedy, then each label once more now that it can see the others.
fn place(words: &mut [Word], lines: &[[P; 2]], rooms: &[Vec<P>], page: &Page, thing: &Area, careful: bool) {
    let mut done: Vec<Option<Area>> = vec![None; words.len()];
    let passes = if careful { 3 } else { 1 };
    for _ in 0..passes {
        for k in 0..words.len() {
            let mut best: Option<(f64, P)> = None;
            let w = &words[k];
            let half = area(&w.text).h;
            // Only the lines and labels it could reach.
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for (p, _) in &w.spots {
                for j in 0..2 {
                    lo[j] = lo[j].min(p[j] - half[j] - 2.0);
                    hi[j] = hi[j].max(p[j] + half[j] + 2.0);
                }
            }
            let zone = Area { c: [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0], h: [(hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0] };
            let close: Vec<[P; 2]> = lines.iter().filter(|l| zone.cut_by(l[0], l[1])).copied().collect();
            // A label that belongs outside a shape must not land in it, where
            // it would read as that shape's own.
            let home = w.spots.first().map(|s| s.0).unwrap_or(w.text.at);
            let others: Vec<&Vec<P>> = rooms.iter().filter(|r| !hatch::inside(home, r)).collect();
            for (p, cost) in &w.spots {
                if best.is_some_and(|b| *cost >= b.0) {
                    continue;
                }
                let a = Area { c: *p, h: [half[0] + 2.0, half[1] + 1.5] };
                let mut c = *cost;
                let own = leader(&Area { c: *p, h: half }, w.target);
                for (j, o) in done.iter().enumerate() {
                    if let Some(o) = o.filter(|_| j != k) {
                        // Two labels side by side need a gap, or they read as one.
                        let hit = Area { c: a.c, h: [a.h[0] + 5.0, a.h[1]] }.overlap(&o);
                        if hit > 0.0 {
                            c += 200.0 + hit;
                        }
                        // Neither label's leader may strike through the other.
                        let theirs = leader(&o, words[j].target);
                        if own.is_some_and(|l| o.cut_by(l[0], l[1])) || theirs.is_some_and(|l| a.cut_by(l[0], l[1])) {
                            c += 34.0;
                        }
                    }
                }
                let cuts = close.iter().filter(|l| a.cut_by(l[0], l[1])).count();
                if cuts > 0 {
                    c += 30.0 + 4.0 * cuts as f64;
                }
                if others.iter().any(|r| hatch::inside(*p, r)) {
                    c += 16.0;
                }
                // Room taken past the thing is room the thing loses.
                for j in 0..2 {
                    let past = (a.c[j] - thing.c[j]).abs() + a.h[j] - thing.h[j];
                    c += past.max(0.0) * 0.06;
                }
                let over = (a.h[0] + (a.c[0] - thing.c[0]).abs()) - page.width / 2.0;
                c += over.max(0.0) * 0.4;
                if best.is_none_or(|b| c < b.0) {
                    best = Some((c, *p));
                }
            }
            if let Some((_, p)) = best {
                words[k].text.at = p;
                done[k] = Some(area(&words[k].text));
            }
        }
    }
}

/// A dimension on the page.
struct Dim {
    item: usize,
    a: P,
    b: P,
    /// Along a→b, and the way it is moved off the thing.
    u: P,
    n: P,
    off: f64,
    /// Given at its own place, with no extension lines to the thing.
    floating: bool,
}

impl Dim {
    fn of(k: usize, item: &Item, at: &impl Fn(P) -> P, thing: &Area, s: f64) -> Option<Dim> {
        let Item::Dim { a, b, offset, .. } = item else { return None };
        if !(ok(a) && ok(b) && offset.is_finite()) {
            return None;
        }
        let (nx, ny) = normal(*a, *b);
        let (pa, pb) = (at(*a), at(*b));
        let len = (pb[0] - pa[0]).hypot(pb[1] - pa[1]);
        if len < 1e-9 {
            return None;
        }
        let u = [(pb[0] - pa[0]) / len, (pb[1] - pa[1]) / len];
        let floating = *offset == 0.0;
        let sign = if floating {
            // Away from the middle of the thing.
            let m = [(pa[0] + pb[0]) / 2.0 - thing.c[0], (pa[1] + pb[1]) / 2.0 - thing.c[1]];
            if nx * m[0] - ny * m[1] >= 0.0 { 1.0 } else { -1.0 }
        } else {
            offset.signum()
        };
        let mut n = [nx * sign, -ny * sign];
        // Along the thing's own edge, a dimension goes outside it.
        let from = |p: P| (p[0] - thing.c[0]) * n[0] + (p[1] - thing.c[1]) * n[1];
        let half = thing.h[0] * n[0].abs() + thing.h[1] * n[1].abs();
        if !floating && half > 1.0 && (from(pa) + half).abs() < 1.0 && (from(pb) + half).abs() < 1.0 {
            n = [-n[0], -n[1]];
        }
        let mut d = Dim { item: k, a: pa, b: pb, u, n, off: 0.0, floating };
        if floating {
            // Its place in the world is only an order: come in to the edge.
            let edge = thing.c[0] * n[0] + thing.c[1] * n[1] + thing.h[0] * n[0].abs() + thing.h[1] * n[1].abs();
            let here = pa[0] * n[0] + pa[1] * n[1];
            if here > edge {
                let back = here - edge;
                d.a = [pa[0] - n[0] * back, pa[1] - n[1] * back];
                d.b = [pb[0] - n[0] * back, pb[1] - n[1] * back];
                d.off = DIM_STEP + back * 0.001;
            }
        } else {
            d.off = (offset.abs() * s).clamp(DIM_STEP * 0.8, 46.0 + 0.05 * offset.abs() * s);
        }
        Some(d)
    }

    fn line(&self) -> (P, P) {
        (slide(self.a, self.u, self.n, 0.0, self.off), slide(self.b, self.u, self.n, 0.0, self.off))
    }

    /// Move out past the words and lines that already stand on this side.
    fn clear(&mut self, words: &[Word], lines: &[[P; 2]]) {
        let (a, _) = self.line();
        let along = |p: P| p[0] * self.u[0] + p[1] * self.u[1];
        let out = |p: P| (p[0] - self.a[0]) * self.n[0] + (p[1] - self.a[1]) * self.n[1];
        let (t0, t1) = (along(self.a).min(along(self.b)), along(self.a).max(along(self.b)));
        let mut far = out(a) - DIM_STEP;
        for w in words {
            let b = area(&w.text);
            let half = b.h[0] * self.u[0].abs() + b.h[1] * self.u[1].abs();
            if along(b.c) + half > t0 && along(b.c) - half < t1 {
                far = far.max(out(b.c) + b.h[0] * self.n[0].abs() + b.h[1] * self.n[1].abs());
            }
        }
        for l in lines {
            far = far.max(out(l[0])).max(out(l[1]));
        }
        self.off = self.off.fract() + far + DIM_STEP;
    }

    /// Its lines, and its text looking for a place.
    fn draw(&self, sketch: &Sketch, wrap_to: f64, marks: &mut Vec<(u8, Mark)>, lines: &mut Vec<[P; 2]>) -> Option<Word> {
        let d = self;
        let Item::Dim { text, input, id, .. } = &sketch.items[d.item] else { return None };
        let mark = |shape: Shape, width: f64| Mark {
            shape,
            stroke: Some(style::DIM),
            width,
            dash: None,
            fill: None,
            opacity: 1.0,
            item: d.item,
            input: input.clone(),
            tip: sketch.tips.get(id).cloned(),
        };
        let (pa, pb) = d.line();
        let n = d.n;
        for (from, to) in [(d.a, pa), (d.b, pb)] {
            // Extension lines start a little off the thing.
            if d.off > 7.0 && !d.floating {
                let line = [[from[0] + n[0] * 3.0, from[1] + n[1] * 3.0], [to[0] + n[0] * 3.5, to[1] + n[1] * 3.5]];
                marks.push((4, mark(Shape::Line(line[0], line[1]), 0.8)));
                lines.push(line);
            }
            let t = [(d.u[0] + n[0]) * TICK, (d.u[1] + n[1]) * TICK];
            marks.push((4, mark(Shape::Line([to[0] - t[0], to[1] - t[1]], [to[0] + t[0], to[1] + t[1]]), 1.6)));
        }
        marks.push((4, mark(Shape::Line(pa, pb), 0.9)));
        lines.push([pa, pb]);
        if text.trim().is_empty() {
            return None;
        }
        let mut angle = d.u[1].atan2(d.u[0]).to_degrees();
        if angle > 89.0 {
            angle -= 180.0;
        } else if angle <= -91.0 {
            angle += 180.0;
        }
        let long = (pb[0] - pa[0]).hypot(pb[1] - pa[1]);
        let lines_of = text::wrap(text, style::TEXT, wrap_to.min(long.max(150.0)));
        let t = Text { at: pa, size: style::TEXT, lines: lines_of, angle };
        let [w, h] = t.size_px();
        let mid = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
        let gap = h / 2.0 + 3.5;
        // Above a level line, left of an upright one; then the other side.
        let up = if n[1] < -0.3 || (n[1].abs() <= 0.3 && n[0] < 0.0) { 1.0 } else { -1.0 };
        let mut spots = Vec::new();
        for (side, c) in [(up, 0.0), (-up, 3.0)] {
            for (along, c2) in [(0.0, 0.0), (0.2, 3.0), (-0.2, 3.0), (0.35, 5.0), (-0.35, 5.0)] {
                if along != 0.0 && w > long {
                    continue;
                }
                spots.push((slide(mid, d.u, n, along * long, gap * side), c + c2));
            }
            // Too long for its line: past either end.
            for e in [1.0, -1.0] {
                spots.push((slide(mid, d.u, n, e * (long / 2.0 + w / 2.0 + 5.0), 0.0), 9.0 + c));
            }
            for far in [1.0, 2.0] {
                spots.push((slide(mid, d.u, n, 0.0, (gap + far * 14.0) * side), 12.0 + 8.0 * far + c));
            }
        }
        Some(Word { item: d.item, text: t, spots, target: None, color: style::DIM, first: true })
    }

    /// Whether two parallel dimensions would crowd each other.
    fn meets(&self, o: &Dim) -> bool {
        if (self.u[0] * o.u[1] - self.u[1] * o.u[0]).abs() > 0.05 {
            return false;
        }
        let ((a, b), (c, d)) = (self.line(), o.line());
        let gap = ((c[0] - a[0]) * self.n[0] + (c[1] - a[1]) * self.n[1]).abs();
        let t = |p: P| p[0] * self.u[0] + p[1] * self.u[1];
        let (a0, a1) = (t(a).min(t(b)), t(a).max(t(b)));
        let (c0, c1) = (t(c).min(t(d)), t(c).max(t(d)));
        gap < DIM_STEP - 0.01 && a0.max(c0) < a1.min(c1) - 1.0
    }
}

/// Move everything so the picture starts at 0,0 with a clear edge.
fn frame(mut marks: Vec<Mark>, geo: &Geometry, s: f64) -> Drawing {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let mut take = |p: P, r: P| {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k] - r[k]);
            hi[k] = hi[k].max(p[k] + r[k]);
        }
    };
    for m in &marks {
        let r = [m.width / 2.0; 2];
        match &m.shape {
            Shape::Polygon(p) => p.iter().for_each(|p| take(*p, r)),
            Shape::Line(a, b) => {
                take(*a, r);
                take(*b, r);
            }
            Shape::Strokes(_) => {}
            Shape::Text(t) => take(t.at, area(t).h),
        }
    }
    if !lo[0].is_finite() {
        return Drawing::default();
    }
    let by = [PAD - lo[0], PAD - lo[1]];
    let mv = |p: &mut P| {
        p[0] += by[0];
        p[1] += by[1];
    };
    for m in &mut marks {
        match &mut m.shape {
            Shape::Polygon(p) => p.iter_mut().for_each(mv),
            Shape::Line(a, b) => {
                mv(a);
                mv(b);
            }
            Shape::Strokes(all) => all.iter_mut().flatten().for_each(mv),
            Shape::Text(t) => mv(&mut t.at),
        }
    }
    Drawing {
        width: hi[0] - lo[0] + 2.0 * PAD,
        height: hi[1] - lo[1] + 2.0 * PAD,
        scale: s,
        origin: [by[0] - geo.lo[0] * s, by[1] + geo.hi[1] * s],
        scale_name: None,
        marks,
    }
}

/// Which color a legend shows for each load in the sketch.
pub fn load_kinds(sketch: &Sketch) -> Vec<LoadKind> {
    LoadKind::ALL.into_iter().filter(|k| sketch.loads.values().any(|v| v == k)).collect()
}
