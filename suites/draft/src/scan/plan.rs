//! A structural plan drawn from the built things (ADR 0171): each kind of
//! member and system has one symbol, set where the thing stands in the
//! model, so a thing that moves in 3D moves on every sheet it is on.
//! [`super::holds`] says which things a plan shows.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::MemberCheck;
use ses_system::{Model, Thing, ThingId};

use crate::tree::sheet::{Group, Path, Text};

use super::frame::{self, Proposal};
use super::holds::{About, Sheet, Shown, Trace, Why, structural};
use super::sheets::{Drawn, Member, NOTE, Pen, bay, beam, dims, edge, framing_words, footing, hold_down, stair, truss_words, upper};
use super::takedown::{Plan, Takedown, any_wall, is_floor, is_header, is_member, is_post, prop};
use super::{FindShape, ScanViewDto, Status};

/// How near two line ends are when they are one corner, ft.
const JOINED: f64 = 0.1;
/// Linework bigger than this is the building, smaller than the other is a
/// tick or a letter, ft.
const PIECE: [f64; 2] = [1.0, 16.0];

/// The built set, ready to draw.
pub struct Plans<'a> {
    model: &'a Model,
    down: Takedown<'a>,
    unchecked: &'a BTreeSet<ThingId>,
    /// What analysis says of each thing.
    checks: BTreeMap<&'a ThingId, &'a [MemberCheck]>,
    /// Each floor's own plan view.
    views: BTreeMap<ThingId, &'a ScanViewDto>,
    frame: Option<[f64; 2]>,
}

fn size(r: [f64; 4]) -> [f64; 2] {
    [r[2] - r[0], r[3] - r[1]]
}

fn wrap(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn within(p: [f64; 2], r: [f64; 4]) -> bool {
    p[0] > r[0] - JOINED && p[0] < r[2] + JOINED && p[1] > r[1] - JOINED && p[1] < r[3] + JOINED
}

/// How a trace is named on the drawing, so a click can ask for it.
pub fn trace_name(t: &Trace) -> String {
    let [a, b, c, d] = t.at;
    format!("trace:{}:{a:.2},{b:.2},{c:.2},{d:.2}", t.view)
}

pub fn trace_of(name: &str) -> Option<Trace> {
    let (view, at) = name.strip_prefix("trace:")?.split_once(':')?;
    let at: Vec<f64> = at.split(',').map(|v| v.parse().ok().filter(|v: &f64| v.is_finite())).collect::<Option<_>>()?;
    Some(Trace { view: view.parse().ok()?, at: at.try_into().ok()? })
}

impl<'a> Plans<'a> {
    pub fn new(drawn: &'a Drawn, views: &'a [ScanViewDto]) -> Self {
        let (model, made) = (&drawn.model, &drawn.things);
        let mut on: BTreeMap<ThingId, &ScanViewDto> = BTreeMap::new();
        for v in views {
            if let Some(f) = drawn.lies_on.get(&v.id) {
                on.entry(f.clone()).or_insert(v);
            }
            for t in v.finds.iter().filter_map(|f| made.get(&f.id)) {
                if model.get(t).is_some_and(is_floor) {
                    on.entry(t.clone()).or_insert(v);
                }
            }
        }
        let checks = drawn.checks.iter().filter_map(|(f, c)| Some((made.get(f)?, c.as_slice()))).collect();
        Plans { model, down: Takedown::new(model, &drawn.solved), unchecked: &drawn.unchecked, checks, views: on, frame: drawn.frame }
    }

    /// The one sheet that sizes a thing, once it says something.
    fn sized(&self, id: &ThingId) -> Option<&MemberCheck> {
        self.checks.get(id)?.iter().find(|c| c.not_ready.is_none())
    }

    /// A footing on plan at the size its sheet settled on, about the same
    /// centre: a strip keeps the length of its wall (ADR 0175).
    fn footing_at(&self, id: &ThingId, at: &Plan) -> Plan {
        let Some((across, along)) = self.sized(id).and_then(|c| c.plan_in) else { return *at };
        let run = self.down.runs(id);
        let mut out = *at;
        for (axis, size) in [(1 - run, Some(across)), (run, along)] {
            if let Some(half) = size.map(|s| s / 24.0) {
                let mid = at.mid(axis);
                (out.lo[axis], out.hi[axis]) = (mid - half, mid + half);
            }
        }
        out
    }

    /// A built thing as the sheets' own symbols take one.
    fn member(&self, t: &Thing, at: &Plan) -> Member {
        let r = at.flat();
        let run = self.down.runs(&t.id);
        let single = is_member(t) && prop(t, "span").is_none() && !t.kind.as_str().ends_with("stringer");
        let shape = if single {
            let (mid, width) = (at.mid(1 - run), at.hi[1 - run] - at.lo[1 - run]);
            let (a, b) = if run == 0 { ([r[0], mid], [r[2], mid]) } else { ([mid, r[1]], [mid, r[3]]) };
            FindShape::Line { a, b, width }
        } else {
            FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] }
        };
        // A split bay's pieces are R1a, R1b: the thing's name has it.
        let key = prop(t, "scan.key").unwrap_or(&t.name);
        let last = t.name.rsplit(' ').next().unwrap_or(key);
        let key = if last.len() == key.len() + 1 && last.starts_with(key) { last } else { key };
        let p = Proposal { key: key.into(), kind: t.kind.as_str().into(), confidence: 1.0, why: String::new(), shape, host: None, props: t.props.iter().map(|(k, v)| (k.clone(), v.clone())).collect(), plan: String::new() };
        let status = if self.unchecked.contains(&t.id) { Status::Unchecked } else { Status::Confirmed };
        Member { p, status, find: None }
    }

    /// A wall: grey where it bears, broken at its openings, a window's glass
    /// between, and a shear wall's line and tag.
    fn wall(&self, t: &Thing, at: &Plan, shown: &Sheet) -> Group {
        let mut p = Pen::new("");
        let run = self.down.runs(&t.id);
        let across = 1 - run;
        let half = (at.hi[across] - at.lo[across]) / 2.0;
        let mid = at.mid(across);
        let shear = prop(t, "shear") == Some("true");
        // One solid length, with a shear wall's line down it.
        let solid = |p: &mut Pen, s0: f64, s1: f64, class: &str| {
            p.rect(if run == 0 { [s0, at.lo[1], s1, at.hi[1]] } else { [at.lo[0], s0, at.hi[0], s1] }, class);
            if shear {
                let (a, b) = if run == 0 { ([s0, mid], [s1, mid]) } else { ([mid, s0], [mid, s1]) };
                p.line(a, b, "beam");
            }
        };
        let class = if prop(t, "bearing") == Some("true") { "bearing" } else { "wall" };
        // Walls are built between their corners; they meet at a full one.
        let (mut s, end) = (at.lo[run] - half, at.hi[run] + half);
        let mut holes: Vec<(f64, f64, bool)> = self
            .model
            .things
            .iter()
            .filter(|o| o.parent.as_ref() == Some(&t.id) && !is_header(o) && shown.shown.iter().any(|x| x.id == o.id))
            .filter_map(|o| self.down.plan(&o.id).map(|p| (p.lo[run], p.hi[run], o.kind.as_str().ends_with("window"))))
            .collect();
        holes.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (a, b, window) in holes {
            if a > s {
                solid(&mut p, s, a, class);
            }
            if window {
                p.rect(if run == 0 { [a, at.lo[1], b, at.hi[1]] } else { [at.lo[0], a, at.hi[0], b] }, "open");
            }
            s = s.max(b);
        }
        if end > s {
            solid(&mut p, s, end, class);
        }
        if shear {
            let off = half + 0.45;
            let c = [at.mid(0), at.mid(1)];
            let place = if run == 0 { [c[0], c[1] - off - 0.1] } else { [c[0] + off, c[1]] };
            p.text(place, format!("SW-{}", prop(t, "scan.key").unwrap_or("")), NOTE, if run == 0 { 0.0 } else { 90.0 }, "middle");
        }
        p.done()
    }

    fn post(&self, t: &Thing, at: &Plan, light: bool) -> Group {
        let mut p = Pen::new("");
        let r = at.flat();
        p.rect(r, if light { "above" } else { "cut" });
        let size = self.sized(&t.id).and_then(|c| c.size.as_deref()).or(prop(t, "size")).map(|s| format!("{s} ")).unwrap_or_default();
        p.text([r[2] + 0.3, r[1] - 0.6], format!("{size}POST{}", if light { " ABOVE" } else { "" }), NOTE, 0.0, "start");
        p.done()
    }

    /// The one symbol of a thing.
    fn symbol(&self, s: &Shown, sheet: &Sheet) -> Vec<Group> {
        let Some((t, at)) = self.model.get(&s.id).zip(self.down.plan(&s.id)) else { return Vec::new() };
        let k = t.kind.as_str();
        // What stands on the floor above, or is there for reference only.
        let light = matches!(s.why, Why::Lands(_)) || (s.why == Why::Asked && !structural(t));
        let mut out = Vec::new();
        if is_post(t) {
            out.push(self.post(t, &at, light));
        } else if light {
            let mut p = Pen::new("");
            p.rect(at.flat(), "above");
            out.push(p.done());
        } else if any_wall(t) {
            out.push(self.wall(t, &at, sheet));
        } else if k == "support/footing" {
            footing(&self.member(t, &self.footing_at(&t.id, &at)), &mut out);
        } else if k == "hardware/hold-down" {
            hold_down(&self.member(t, &at), &mut out);
        } else if is_member(t) {
            self.framed(t, &self.member(t, &at), &mut out);
        }
        for g in &mut out {
            g.node = t.id.to_string();
        }
        // A line is thin to click on: a wide one nobody sees lies over it.
        if let Some(g) = out.first_mut().filter(|_| is_member(t) && prop(t, "span").is_none() || is_post(t) || matches!(k, "support/footing" | "hardware/hold-down"))
            && let Some(p) = g.paths.first().cloned()
        {
            g.paths.push(Path { class: "hit".into(), ..p });
        }
        out
    }

    fn framed(&self, t: &Thing, m: &Member, out: &mut Vec<Group>) {
        // The mark is enough for a plain beam.
        let what = || prop(t, "what").map(upper).filter(|w| w != "BEAM").unwrap_or_default();
        if t.kind.as_str().ends_with("stringer") {
            stair(m, out);
        } else if matches!(m.p.shape, FindShape::Rect { .. }) {
            let mut lines = vec![framing_words(m)];
            if let Some(pitch) = prop(t, "pitch") {
                lines.push(format!("{pitch}:12 PITCH"));
            } else if t.kind.as_str().contains("joist") {
                let drawn = || self.down.span_ft(&t.id).map(frame::ft);
                lines.push(format!("SPAN {}", prop(t, "span_ft").map(str::to_string).or_else(drawn).unwrap_or("?".into())));
            }
            if prop(t, "joist").is_some() && self.down.span_ft(&t.id).is_none() {
                lines.push("CHECK: NOTHING DRAWN HOLDS UP SOME OF THESE".into());
            }
            if prop(t, "supported") == Some("false") {
                lines.push("CANTILEVER OR BEAM: BY ENGINEER".into());
            }
            bay(m, out, &lines);
        } else if t.kind.as_str().starts_with("member/truss") {
            beam(m, out, &truss_words(m));
        } else if t.kind.as_str() == "system/beam" {
            let deep = prop(t, "depth_in").map(|d| format!("{d}\" DEEP "));
            let glulam = if prop(t, "material") == Some("glulam") { "GLULAM " } else { "" };
            beam(m, out, &format!("{}{glulam}RIDGE BEAM", deep.unwrap_or_default()));
        } else {
            beam(m, out, &what());
        }
    }

    /// The floors whose plans a sheet can borrow linework from: the space
    /// its structure stands in.
    fn floors(&self, about: &About, shown: &Sheet) -> BTreeSet<ThingId> {
        match about {
            About::Foundation(parts) => parts.iter().cloned().collect(),
            About::Floor { on, parts } => parts.iter().chain([on]).cloned().collect(),
            About::Roof => shown.shown.iter().filter_map(|s| self.down.storey(&s.id).cloned()).collect(),
        }
    }

    /// Where a view's own corner is.
    fn corner(&self, floor: &ThingId, v: &ScanViewDto) -> Option<[f64; 2]> {
        match self.frame {
            Some(f) => Some([f[0] + v.offset[0], f[1] + v.offset[1]]),
            None => self.down.plan(floor).map(|p| [p.lo[0], p.lo[1]]),
        }
    }

    /// A view's lines set where its floor is.
    fn lines(&self, floor: &ThingId, v: &ScanViewDto) -> Vec<[[f64; 2]; 2]> {
        let Some([x, y]) = self.corner(floor, v) else { return Vec::new() };
        v.lines.iter().map(|l| [[l[0] as f64 + x, l[1] as f64 + y], [l[2] as f64 + x, l[3] as f64 + y]]).collect()
    }

    /// The linework inside a trace, light.
    fn trace(&self, t: &Trace, class: &str) -> Option<Group> {
        let (floor, v) = self.views.iter().find(|(_, v)| v.id == t.view)?;
        let o = self.corner(floor, v)?;
        let r = [t.at[0] + o[0], t.at[1] + o[1], t.at[2] + o[0], t.at[3] + o[1]];
        let mut p = Pen::new(&trace_name(t));
        for [a, b] in self.lines(floor, v) {
            if within(a, r) && within(b, r) {
                p.line(a, b, class);
            }
        }
        let mut g = p.done();
        let edge = Path { pts: vec![[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]], class: format!("{class} hit"), closed: true };
        (!g.paths.is_empty()).then(|| {
            g.paths.push(edge);
            g
        })
    }

    /// What a person could still show: the pieces of these floors that are
    /// not on the sheet, and the architect's linework cut into the things it
    /// draws (an island, a tub), each ready to click.
    fn more(&self, sheet: &Sheet, traces: &[Trace]) -> Vec<Group> {
        let floors = self.floors(&sheet.about, sheet);
        let mut out = Vec::new();
        for f in &floors {
            let Some(v) = self.views.get(f) else { continue };
            let Some(o) = self.corner(f, v) else { continue };
            let mut found = pieces(&self.lines(f, v));
            found.sort_by(|a, b| (size(*b)[0] * size(*b)[1]).total_cmp(&(size(*a)[0] * size(*a)[1])));
            for r in found {
                let t = Trace { view: v.id, at: [r[0] - o[0], r[1] - o[1], r[2] - o[0], r[3] - o[1]] };
                if traces.iter().any(|x| trace_name(x) == trace_name(&t)) {
                    continue;
                }
                out.extend(self.trace(&t, "ghost"));
            }
        }
        for t in &self.model.things {
            let here = self.down.storey(&t.id).is_some_and(|s| floors.contains(s)) || sheet.hidden.iter().any(|h| h.id == t.id);
            if !here || is_floor(t) || sheet.shown.iter().any(|s| s.id == t.id) {
                continue;
            }
            let Some(at) = self.down.plan(&t.id) else { continue };
            let mut p = Pen::new(t.id.as_str());
            p.rect(at.flat(), "ghost piece");
            out.push(p.done());
        }
        out
    }

    /// The plan: every symbol, what a person traced, the overall size, and
    /// `more`, what could still be shown.
    pub fn draw(&self, sheet: &Sheet, traces: &[Trace], more: bool) -> Vec<Group> {
        let order = |s: &Shown| {
            let t = self.model.get(&s.id);
            match t {
                _ if matches!(s.why, Why::Lands(_)) => 0,
                Some(t) if any_wall(t) => 1,
                Some(t) if t.kind.as_str() == "support/footing" => 2,
                Some(t) if prop(t, "span").is_some() => 3,
                Some(t) if is_member(t) => 4,
                _ => 5,
            }
        };
        let mut shown: Vec<&Shown> = sheet.shown.iter().collect();
        shown.sort_by_key(|s| order(s));
        let mut g: Vec<Group> = traces.iter().filter_map(|t| self.trace(t, "above")).collect();
        if let About::Floor { parts, .. } = &sheet.about {
            let mut p = Pen::new("");
            for (f, at) in parts.iter().filter_map(|f| Some((f, self.down.plan(f)?))) {
                // Split on the review (an L, a pop-out), or its one box.
                let split: Vec<[f64; 4]> = self.model.get(f).and_then(|t| prop(t, "pieces")).into_iter().flat_map(|v| v.split(';')).filter_map(|r| r.split_whitespace().map(|x| x.parse().ok()).collect::<Option<Vec<f64>>>()?.try_into().ok()).collect();
                for r in &split {
                    p.rect([r[0] + at.lo[0], r[1] + at.lo[1], r[2] + at.lo[0], r[3] + at.lo[1]], "thin");
                }
                if split.is_empty() {
                    p.rect(at.flat(), "thin");
                }
            }
            g.push(p.done());
        }
        g.extend(shown.iter().flat_map(|s| self.symbol(s, sheet)));
        settle(&mut g);
        // The overall size is of the walls, or of what there is.
        let boxes = |walls: bool| shown.iter().filter(|s| !matches!(s.why, Why::Lands(_) | Why::Asked)).filter(|s| !walls || self.model.get(&s.id).is_some_and(any_wall)).filter_map(|s| self.down.plan(&s.id)).map(|p| p.flat()).reduce(wrap);
        if let Some(r) = boxes(true).or_else(|| boxes(false)) {
            // Out to the walls' faces, past the corners.
            dims(r, &mut g);
        }
        if more {
            g.splice(0..0, self.more(sheet, traces));
        }
        g
    }

    /// Notes under a plan, top down.
    pub fn notes(&self, g: &mut Vec<Group>, lines: &[String]) {
        let Some(x) = g.iter().flat_map(|g| &g.paths).filter(|p| p.class.starts_with("dim")).flat_map(|p| &p.pts).map(|p| p[0]).reduce(f64::min) else { return };
        let y = edge([x, 0.0, x, 0.0], g)[1] - 1.5;
        let mut n = Pen::new("");
        for (i, t) in lines.iter().filter(|t| !t.is_empty()).enumerate() {
            n.text([x, y - i as f64 * 0.7], t.clone(), NOTE, 0.0, "start");
        }
        g.push(n.done());
    }
}

/// Linework cut into the things it draws: lines that touch end to end are
/// one, and what lies inside one is part of it.
fn pieces(lines: &[[[f64; 2]; 2]]) -> Vec<[f64; 4]> {
    let mut group: Vec<usize> = (0..lines.len()).collect();
    fn top(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    // Ends by the square of paper they are on, so near ones are found fast.
    let mut ends: BTreeMap<(i64, i64), Vec<(usize, [f64; 2])>> = BTreeMap::new();
    for (i, l) in lines.iter().enumerate() {
        for e in l {
            let (cx, cy) = ((e[0] / JOINED).floor() as i64, (e[1] / JOINED).floor() as i64);
            for (dx, dy) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))) {
                for (j, o) in ends.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                    if (o[0] - e[0]).hypot(o[1] - e[1]) < JOINED {
                        let (a, b) = (top(&mut group, i), top(&mut group, *j));
                        group[a] = b;
                    }
                }
            }
            ends.entry((cx, cy)).or_default().push((i, *e));
        }
    }
    let mut boxes: BTreeMap<usize, [f64; 4]> = BTreeMap::new();
    for (i, [a, b]) in lines.iter().enumerate() {
        let r = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
        let k = top(&mut group, i);
        boxes.entry(k).and_modify(|x| *x = wrap(*x, r)).or_insert(r);
    }
    let all: Vec<[f64; 4]> = boxes.into_values().filter(|r| size(*r).iter().all(|s| *s >= PIECE[0] && *s <= PIECE[1])).collect();
    let inside = |a: &[f64; 4], b: &[f64; 4]| a != b && within([a[0], a[1]], *b) && within([a[2], a[3]], *b);
    all.iter().enumerate().filter(|(i, r)| !all.iter().any(|o| inside(r, o)) && !all[..*i].contains(r)).map(|(_, r)| *r).collect()
}

/// Where a text's letters are, ft (a plan is 4 ft to the inch).
fn letters(t: &Text, at: [f64; 2]) -> [f64; 4] {
    let (high, long) = (t.size * 4.0, t.text.chars().count() as f64 * t.size * 4.0 * 0.5);
    let back = match t.anchor {
        "start" => 0.0,
        "end" => long,
        _ => long / 2.0,
    };
    // A little air round them.
    let r = if t.rotate.abs() < 45.0 { [at[0] - back, at[1], at[0] - back + long, at[1] + high] } else { [at[0] - high, at[1] - back, at[0], at[1] - back + long] };
    [r[0] - 0.08, r[1] - 0.08, r[2] + 0.08, r[3] + 0.08]
}

fn shared(a: [f64; 4], b: [f64; 4]) -> f64 {
    (a[2].min(b[2]) - a[0].max(b[0])).max(0.0) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.0)
}

/// Slide the labels off each other and off the line work. Each stays by its
/// own piece: it takes the nearest place that is clear, or the clearest.
fn settle(groups: &mut [Group]) {
    let lines: Vec<([f64; 4], f64)> = groups
        .iter()
        .flat_map(|g| &g.paths)
        .filter(|p| !p.class.ends_with("hit"))
        .flat_map(|p| {
            // Letters over a wall's grey or a beam are worse than over a
            // joist.
            let weight = match p.class.as_str() {
                "bearing" | "wall" | "cut" | "beam" => 3.0,
                "joist" | "truss" | "rafter" | "above" => 0.3,
                _ => 1.0,
            };
            let n = p.pts.len();
            (0..if p.closed { n } else { n - 1 }).map(move |i| {
                let (a, b) = (p.pts[i], p.pts[(i + 1) % n]);
                ([a[0].min(b[0]) - 0.02, a[1].min(b[1]) - 0.02, a[0].max(b[0]) + 0.02, a[1].max(b[1]) + 0.02], weight)
            })
        })
        .collect();
    let mut set: Vec<[f64; 4]> = Vec::new();
    for g in groups.iter_mut() {
        // Lines of words set one under the other move as one.
        let mut blocks: Vec<Vec<usize>> = Vec::new();
        for (i, t) in g.texts.iter().enumerate() {
            let along = |t: &Text| (t.rotate, t.at[usize::from(t.rotate.abs() >= 45.0)]);
            match blocks.iter_mut().find(|b| along(&g.texts[b[0]]) == along(t)) {
                Some(b) => b.push(i),
                None => blocks.push(vec![i]),
            }
        }
        for b in blocks {
            let flat = g.texts[b[0]].rotate.abs() < 45.0;
            let to = |t: &Text, along: f64, off: f64| if flat { [t.at[0] + along, t.at[1] + off] } else { [t.at[0] + off, t.at[1] + along] };
            let mut best = (f64::MAX, 0.0, 0.0);
            for along in [0.0, 1.0, -1.0, 2.0, -2.0, 3.5, -3.5] {
                for off in [0.0, 0.35, -0.35, 0.7, -0.7, 1.1, -1.1, 1.6, -1.6] {
                    let mut cost = f64::abs(off) * 1.2 + f64::abs(along) * 0.5;
                    for t in b.iter().map(|i| &g.texts[*i]) {
                        let r = letters(t, to(t, along, off));
                        cost += set.iter().map(|s| shared(r, *s)).sum::<f64>() * 40.0;
                        cost += lines.iter().filter(|(l, _)| shared(r, *l) > 0.0).map(|l| l.1).sum::<f64>();
                    }
                    if cost < best.0 {
                        best = (cost, along, off);
                    }
                }
            }
            for i in b {
                let t = &mut g.texts[i];
                t.at = to(t, best.1, best.2);
                t.class = "note label".into();
                set.push(letters(t, t.at));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_ports::NodeRef;

    #[test]
    fn linework_is_cut_into_the_things_it_draws() {
        let rect = |x: f64, y: f64, w: f64, h: f64| [[[x, y], [x + w, y]], [[x + w, y], [x + w, y + h]], [[x + w, y + h], [x, y + h]], [[x, y + h], [x, y]]];
        let mut lines = Vec::new();
        lines.extend(rect(0.0, 0.0, 60.0, 40.0)); // the building
        lines.extend(rect(10.0, 10.0, 7.0, 3.0)); // an island
        lines.extend(rect(12.0, 11.0, 2.0, 1.5)); // the sink in it
        lines.extend(rect(30.0, 10.0, 5.0, 2.5)); // a tub
        lines.extend(rect(40.0, 10.0, 0.2, 0.2)); // a tick
        let mut found = pieces(&lines);
        found.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(found, [[10.0, 10.0, 17.0, 13.0], [30.0, 10.0, 35.0, 12.5]]);
    }

    /// A pad and a strip are drawn at the size their sheets settled on, and
    /// a post says its sheet's section (ADR 0175).
    #[test]
    fn analysis_sizes_show_on_the_plan() {
        use ses_system::{Body, Level, Model, Place, Thing};
        use ses_units::Length;
        let l = |v: f64| Length::from_in_f64(v * 12.0);
        let thing = |id: &str, kind: &str, on: Option<&str>, at: [f64; 4], z: [f64; 2]| {
            let mut t = Thing::new(id, kind, Level::Element);
            t.body = Body::new_box(l(at[2] - at[0]), l(at[3] - at[1]), l(z[1] - z[0]));
            t.parent = on.map(ThingId::new);
            t.place = on.map(|on| Place { on: ThingId::new(on), face: "top".into(), at: [l(at[0]), l(at[1])], gap: l(z[0]), turn: 0, flip: false, locked: false });
            t
        };
        let mut post = thing("post", "member/column/post", Some("f"), [9.75, 9.75, 10.25, 10.25], [0.0, 8.0]);
        post.props.insert("size".into(), "6x6 DF#2".into());
        let model = Model {
            things: vec![
                thing("f", "floor", None, [0.0, 0.0, 20.0, 20.0], [0.0, 1.0]),
                thing("pad", "support/footing", Some("f"), [9.0, 9.0, 11.0, 11.0], [-2.0, -1.0]),
                thing("strip", "support/footing", Some("f"), [0.0, 0.0, 20.0, 1.5], [-2.0, -1.0]),
                post,
            ],
        };
        let solved = ses_system::solve(&model, &ses_system::builtin().unwrap());
        let check = |size: &str, plan_in| MemberCheck { sheet: NodeRef::new(1, 1), title: String::new(), size: Some(size.into()), ratio: Some(0.5), passes: Some(true), stale: false, not_ready: None, plan_in, section_in: None, thick_in: None };
        let of = |n: u128, id: &str, c: MemberCheck| ((NodeRef::new(2, n), ThingId::new(id)), (NodeRef::new(2, n), vec![c]));
        let (things, checks) = [of(1, "pad", check("", Some((36.0, Some(36.0))))), of(2, "strip", check("", Some((24.0, None)))), of(3, "post", check("6x8 DF-L No.2", None))].into_iter().unzip();
        let drawn = Drawn { checks, things, ..Drawn::of(model, solved) };
        let plans = Plans::new(&drawn, &[]);
        let flat = |id: &str| plans.footing_at(&ThingId::new(id), &plans.down.plan(&ThingId::new(id)).unwrap()).flat();
        let near = |a: [f64; 4], b: [f64; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
        assert!(near(flat("pad"), [8.5, 8.5, 11.5, 11.5]), "{:?}", flat("pad"));
        assert!(near(flat("strip"), [0.0, -0.25, 20.0, 1.75]), "{:?}", flat("strip"));
        let id = ThingId::new("post");
        let post = plans.post(plans.model.get(&id).unwrap(), &plans.down.plan(&id).unwrap(), false);
        assert_eq!(post.texts[0].text, "6x8 DF-L No.2 POST");
    }

    #[test]
    fn a_trace_reads_back_from_its_name() {
        let t = Trace { view: NodeRef::new(44, 7), at: [1.25, 2.5, 8.0, 5.75] };
        assert_eq!(trace_of(&trace_name(&t)), Some(t));
        assert_eq!(trace_of("trace:nowhere:1,2,3,4"), None);
        assert_eq!(trace_of(&trace_name(&t).replace("8.00", "NaN")), None);
    }

    #[test]
    fn labels_slide_apart_and_stay_near() {
        let label = |x: f64| {
            let mut p = Pen::new("");
            p.text([x, 0.0], "2-2X10", NOTE, 0.0, "middle");
            p.done()
        };
        let mut g = vec![label(0.0), label(0.4)];
        settle(&mut g);
        let at = |i: usize| letters(&g[i].texts[0], g[i].texts[0].at);
        assert_eq!(shared(at(0), at(1)), 0.0);
        assert!(g[1].texts[0].at[1].abs() < 2.0);
    }
}
