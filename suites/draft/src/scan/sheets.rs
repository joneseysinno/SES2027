//! Structural sheets for a read drawing set (ADR 0052): a foundation plan,
//! a framing plan for each floor above the lowest, a roof framing plan,
//! and a sheet of schedules and notes, in the office style of the other
//! drafting sheets (36" x 24", 1/4" = 1'-0").
//!
//! Every line is drawn from the graph: the walls from the plans' finds as
//! checked, the structure from the proposed finds (the structural layout
//! view) with the kind a person settled on. Rejected finds are not drawn;
//! unchecked ones are drawn with a `?` after their mark, and the sheets say
//! how many are still unchecked.
//!
//! The sheets a person gets are made from the drawing (ADR 0066): with a
//! [`Drawn`], only what the takeoff built is drawn (the walls, openings,
//! footings, joists, trusses, rafters and beams in the drafting window), at
//! the sizes, spacing and pitch the built things carry. Without one (a
//! preview, the tests) they show the whole proposal.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::NodeRef;

use crate::tree::sheet::{Group, Page, Path, Text, View, page};

use super::frame::{self, FrameStorey, Proposal};
use super::{FindShape, ScanReview, ScanViewDto, SetFactsDto, Status, is_layout};

/// Paper text heights, in.
const NOTE: f64 = 0.09;
const LABEL: f64 = 0.11;

/// A structural piece as drawn: the proposal with what a person decided.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub p: Proposal,
    pub status: Status,
    /// The find it came from (none for a fresh proposal).
    pub find: Option<NodeRef>,
}

/// What the takeoff built: for each find that made things, the props of
/// each thing it made, in piece order (a split roof makes one per piece).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawn {
    pub made: BTreeMap<NodeRef, Vec<BTreeMap<String, String>>>,
}

/// What a built thing says about its framing wins over the find's own
/// read values: the sheet shows the drawing.
const DRAWN_KEYS: [&str; 7] = ["pitch", "spacing_in", "depth_in", "what", "span", "material", "rise"];

/// Keep only what was built, with the built things' sizes.
fn only_drawn(ms: Vec<Member>, drawn: &Drawn) -> Vec<Member> {
    let mut piece: BTreeMap<NodeRef, usize> = BTreeMap::new();
    ms.into_iter()
        .filter_map(|mut m| {
            let f = m.find?;
            let things = drawn.made.get(&f)?;
            let k = piece.entry(f).or_insert(0);
            if let Some(t) = things.get(*k).or(things.first()) {
                for key in DRAWN_KEYS {
                    if let Some(v) = t.get(key) {
                        m.p.props.retain(|(x, _)| x != key);
                        m.p.props.push((key.to_string(), v.clone()));
                    }
                }
            }
            *k += 1;
            m.status = Status::Confirmed;
            Some(m)
        })
        .collect()
}

/// Walls, openings, posts and stairs the takeoff did not build are left
/// off the storeys (their outlines stay: the floor is there).
fn only_drawn_storeys(st: &mut [FrameStorey], drawn: &Drawn) {
    let built: BTreeSet<NodeRef> = drawn.made.keys().copied().collect();
    for s in st.iter_mut() {
        s.walls.retain(|w| built.contains(&w.id));
        for w in s.walls.iter_mut() {
            w.openings.retain(|o| built.contains(&o.0));
        }
        s.posts.retain(|p| built.contains(&p.0));
        s.stairs.retain(|p| built.contains(&p.0));
    }
}

impl Member {
    fn mark(&self) -> String {
        if self.status == Status::Confirmed { self.p.key.clone() } else { format!("{}?", self.p.key) }
    }
}

/// The structure to draw: the layout view's finds (as checked), or a
/// fresh proposal when none has been made yet.
pub fn members(views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto) -> (Vec<Member>, bool) {
    let pick = |id| review.finds.iter().find(|p| p.id == id);
    if let Some(v) = views.iter().find(|v| is_layout(&v.title)) {
        let mut out = Vec::new();
        for f in &v.finds {
            let pk = pick(f.id);
            let status = pk.map(|p| p.status).unwrap_or_default();
            if status == Status::Rejected {
                continue;
            }
            let plan = f.prop("plan").unwrap_or("").to_string();
            let shape = pk.and_then(|p| p.moved.clone()).unwrap_or_else(|| f.shape.clone());
            let kind = pk.map(|p| p.kind.clone()).unwrap_or_else(|| f.proposed.clone());
            let m = Member { p: Proposal { key: f.key.clone(), kind, confidence: f.confidence, why: f.why.clone(), shape, host: f.host, props: f.props.clone(), plan }, status, find: Some(f.id) };
            // A bay split into pieces: one member each (R1a, R1b), with
            // its own pitch where a person set one.
            match super::pieces::pieces_of(pk) {
                Some(ps) if ps.len() > 1 => {
                    let pitches = super::pieces::pitches_of(pk);
                    for (i, r) in ps.iter().enumerate() {
                        let mut one = m.clone();
                        one.p.key = format!("{}{}", f.key, (b'a' + (i as u8).min(25)) as char);
                        one.p.shape = FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] };
                        if let Some(Some(pt)) = pitches.get(i) {
                            one.p.props.retain(|(k, _)| k != "pitch");
                            one.p.props.push(("pitch".into(), format!("{pt}")));
                        }
                        out.push(one);
                    }
                }
                Some(ps) => {
                    let mut one = m;
                    let r = ps[0];
                    one.p.shape = FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] };
                    out.push(one);
                }
                None => out.push(m),
            }
        }
        (out, true)
    } else {
        let fr = frame::propose(views, review, facts);
        (fr.proposals.into_iter().map(|p| Member { p, status: Status::Unchecked, find: None }).collect(), false)
    }
}

#[derive(Default)]
struct Pen {
    g: Group,
}

impl Pen {
    fn new(node: &str) -> Self {
        Pen { g: Group { node: node.into(), ..Default::default() } }
    }
    fn line(&mut self, a: [f64; 2], b: [f64; 2], class: &str) {
        self.g.paths.push(Path { pts: vec![a, b], class: class.into(), closed: false });
    }
    fn rect(&mut self, r: [f64; 4], class: &str) {
        let [x0, y0, x1, y1] = r;
        self.g.paths.push(Path { pts: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], class: class.into(), closed: true });
    }
    fn text(&mut self, at: [f64; 2], text: impl Into<String>, size: f64, rotate: f64, anchor: &'static str) {
        self.g.texts.push(Text { at, text: text.into(), size, rotate, anchor, class: "note".into() });
    }
    fn done(self) -> Group {
        self.g
    }
}

fn ft(v: f64) -> String {
    crate::expr::ft_in(v * 12.0)
}

fn upper(s: &str) -> String {
    s.to_uppercase()
}

/// A wall's outline.
fn wall_rect(w: &frame::FrameWall) -> [f64; 4] {
    let h = w.thk_in / 24.0;
    let (a, b) = w.line();
    [a[0].min(b[0]) - if w.runs_x { 0.0 } else { h }, a[1].min(b[1]) - if w.runs_x { h } else { 0.0 }, a[0].max(b[0]) + if w.runs_x { 0.0 } else { h }, a[1].max(b[1]) + if w.runs_x { h } else { 0.0 }]
}

fn walls(st: &FrameStorey, groups: &mut Vec<Group>, only_bearing_grey: bool) {
    for w in &st.walls {
        let mut p = Pen::new(&w.key);
        let class = if w.bearing || !only_bearing_grey { "bearing" } else { "wall" };
        // Openings break the wall.
        let mut s = w.s0 - w.thk_in / 24.0;
        let end = w.s1 + w.thk_in / 24.0;
        let r = wall_rect(w);
        let piece = |s0: f64, s1: f64| if w.runs_x { [s0, r[1], s1, r[3]] } else { [r[0], s0, r[2], s1] };
        for (_, _, _, o0, o1) in &w.openings {
            if *o0 > s {
                p.rect(piece(s, *o0), class);
            }
            s = s.max(*o1);
        }
        if end > s {
            p.rect(piece(s, end), class);
        }
        if w.shear {
            // A shear wall: its line dash-dotted down the middle, tagged.
            let (a, b) = w.line();
            p.line(a, b, "beam");
            let c = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let off = w.thk_in / 24.0 + 0.45;
            let at = if w.runs_x { [c[0], c[1] - off - 0.1] } else { [c[0] + off, c[1]] };
            p.text(at, format!("SW-{}", w.key), NOTE, if w.runs_x { 0.0 } else { 90.0 }, "middle");
        }
        groups.push(p.done());
    }
}

/// A flight of stairs: its outline, an arrow up the way it climbs from its
/// foot, and its stringers.
fn stair(m: &Member, groups: &mut Vec<Group>) {
    let b = m.p.shape.bounds();
    let mut p = Pen::new(&m.p.key);
    p.rect(b, "finish");
    let along_x = m.p.prop("climbs") == Some("x");
    let at_start = m.p.prop("foot") != Some("end");
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let (lo, hi) = if along_x { ([b[0] + 0.3, c[1]], [b[2] - 0.3, c[1]]) } else { ([c[0], b[1] + 0.3], [c[0], b[3] - 0.3]) };
    let (foot, head) = if at_start { (lo, hi) } else { (hi, lo) };
    p.line(foot, head, "callout");
    let d = if along_x { [(foot[0] - head[0]).signum() * 0.5, 0.0] } else { [0.0, (foot[1] - head[1]).signum() * 0.5] };
    let side = if along_x { [0.0, 0.3] } else { [0.3, 0.0] };
    p.line(head, [head[0] + d[0] + side[0], head[1] + d[1] + side[1]], "callout");
    p.line(head, [head[0] + d[0] - side[0], head[1] + d[1] - side[1]], "callout");
    // Each stringer, as a thin line up the flight.
    let n: usize = m.p.prop("count").and_then(|v| v.parse().ok()).unwrap_or(3);
    for i in 0..n {
        let t = if n > 1 { i as f64 / (n - 1) as f64 } else { 0.5 };
        let (a, e) = if along_x {
            let y = b[1] + 0.1 + t * (b[3] - b[1] - 0.2);
            ([b[0], y], [b[2], y])
        } else {
            let x = b[0] + 0.1 + t * (b[2] - b[0] - 0.2);
            ([x, b[1]], [x, b[3]])
        };
        p.line(a, e, "hidden");
    }
    let rot = if along_x { 0.0 } else { 90.0 };
    let words = format!("{} ({}) {}", m.mark(), n, upper(m.p.prop("what").unwrap_or("stringers")));
    let at = if along_x { [c[0], b[3] + 0.45] } else { [b[0] - 0.45, c[1]] };
    p.text(at, words, NOTE, rot, "middle");
    p.text(foot, "UP", NOTE, 0.0, "middle");
    groups.push(p.done());
}

/// A flight in section: the floor it starts on, the floor it climbs to,
/// its risers and treads, the stringer under them, the header it hangs
/// from at the top and the footing at its foot.
fn stair_section(m: &Member) -> View {
    let num = |k: &str| m.p.prop(k).and_then(|v| v.parse::<f64>().ok());
    let run = num("run").unwrap_or(10.0);
    let rise = num("rise").unwrap_or(run * 0.7);
    let n = num("risers").unwrap_or((rise * 12.0 / 7.75).ceil()).max(2.0) as usize;
    let r = rise / n as f64;
    // A plan that shows less run than the risers need (a landing, a turn,
    // treads hidden under the floor above): drawn at 10" treads, and said.
    let short = run / ((n - 1) as f64) < 9.0 / 12.0;
    let t = if short { 10.0 / 12.0 } else { run / (n - 1) as f64 };
    let shown = run;
    let run = t * (n - 1) as f64;
    let mut p = Pen::new(&m.p.key);
    // Floors: the lower one under the foot, the upper one past the top.
    p.line([-3.0, 0.0], [run + 0.5, 0.0], "grade");
    p.rect([run, rise - 1.5, run + 4.0, rise], "cutthin");
    // Steps.
    let mut at = [0.0, 0.0];
    for i in 0..n {
        let up = [at[0], at[1] + r];
        p.line(at, up, "edge");
        let next = if i + 1 < n { [up[0] + t, up[1]] } else { up };
        p.line(up, next, "edge");
        at = next;
    }
    // The stringer: a 2x12 (11 1/4") under the nosings.
    let d = 11.25 / 12.0;
    let k = (rise / run).atan();
    let off = d / k.cos();
    p.line([0.0, r - off], [run, rise + r - off], "beam");
    // Header at the top, footing at the foot.
    p.rect([run - 0.25, rise - 1.5, run, rise], "cut");
    p.rect([-1.5, -1.0, 2.5, 0.0], "cut");
    p.text([run / 2.0 - 1.0, rise / 2.0 + 1.0], format!("{n} RISERS @ {:.2}\" MAX", r * 12.0), NOTE, 0.0, "end");
    p.text([run / 2.0 + 0.5, rise / 2.0 - 1.2], format!("{} TREADS @ {:.1}\"", n - 1, t * 12.0), NOTE, 0.0, "start");
    p.text([run + 2.0, rise + 0.5], "HEADER SH (HANGERS)", NOTE, 0.0, "middle");
    p.text([0.5, -1.6], "STAIR FOOTING FTG-S", NOTE, 0.0, "middle");
    p.text([run / 2.0, -2.6], format!("{} {} STRINGERS, {} FLOOR TO FLOOR", m.p.prop("count").unwrap_or("3"), upper(m.p.prop("what").unwrap_or("2x12")), ft(rise)), NOTE, 0.0, "middle");
    if short {
        p.text([run / 2.0, -3.4], format!("THE PLAN SHOWS {} OF RUN; {} RISERS NEED {} AT 10\" TREADS: A LANDING OR A TURN, CHECK THE PLAN", ft(shown), n, ft(run)), NOTE, 0.0, "middle");
    }
    View { title: format!("STAIR {} SECTION", m.p.key), scale: "1/2\" = 1'-0\"".into(), groups: vec![p.done()] }
}

/// Draw a proposed member where it belongs on a framing plan.
fn framed(m: &Member, groups: &mut Vec<Group>) {
    if m.p.kind.ends_with("stringer") {
        stair(m, groups);
    } else if matches!(m.p.shape, FindShape::Line { .. }) {
        let what = m.p.prop("what").map(upper).unwrap_or_default();
        beam(m, groups, &what);
    } else {
        let mut lines = vec![framing_words(m)];
        lines.push(format!("SPAN {}", m.p.prop("span_ft").unwrap_or("?")));
        if m.p.prop("supported") == Some("false") {
            lines.push("CANTILEVER OR BEAM: BY ENGINEER".into());
        }
        bay(m, groups, &lines);
    }
}

/// An overall dimension along the bottom (x) or left (y) of `r`.
fn dims(r: [f64; 4], groups: &mut Vec<Group>) {
    let mut p = Pen::new("");
    let off = 4.0;
    let tick = 0.25;
    let y = r[1] - off;
    p.line([r[0], y], [r[2], y], "dim");
    for x in [r[0], r[2]] {
        p.line([x - tick, y - tick], [x + tick, y + tick], "dim tick");
        p.line([x, y - 0.5], [x, r[1] - 0.6], "dim");
    }
    p.text([(r[0] + r[2]) / 2.0, y + 0.25], ft(r[2] - r[0]), NOTE, 0.0, "middle");
    let x = r[0] - off;
    p.line([x, r[1]], [x, r[3]], "dim");
    for yy in [r[1], r[3]] {
        p.line([x - tick, yy - tick], [x + tick, yy + tick], "dim tick");
        p.line([x - 0.5, yy], [r[0] - 0.6, yy], "dim");
    }
    p.text([x - 0.25, (r[1] + r[3]) / 2.0], ft(r[3] - r[1]), NOTE, 90.0, "middle");
    groups.push(p.done());
}

fn line_of(shape: &FindShape) -> Option<([f64; 2], [f64; 2], f64)> {
    match shape {
        FindShape::Line { a, b, width } => Some((*a, *b, *width)),
        FindShape::Rect { .. } => None,
    }
}

/// A footing or pad, dashed (it is below the slab), with its mark.
fn footing(m: &Member, groups: &mut Vec<Group>) {
    let mut p = Pen::new(&m.p.key);
    let b = m.p.shape.bounds();
    p.rect(b, "hidden");
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let horizontal = b[2] - b[0] >= b[3] - b[1];
    let at = if horizontal { [c[0], b[3] + 0.5] } else { [b[2] + 0.5, c[1]] };
    p.text(at, m.mark(), NOTE, if horizontal { 0.0 } else { 90.0 }, "middle");
    groups.push(p.done());
}

/// A member drawn as a line (header, lintel, ridge beam) with its mark.
fn beam(m: &Member, groups: &mut Vec<Group>, label: &str) {
    let Some((a, b, w)) = line_of(&m.p.shape) else { return };
    let mut p = Pen::new(&m.p.key);
    p.line(a, b, "beam");
    let horizontal = (a[1] - b[1]).abs() < (a[0] - b[0]).abs();
    let c = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let at = if horizontal { [c[0], c[1] + w / 2.0 + 0.5] } else { [c[0] - w / 2.0 - 0.5, c[1]] };
    let text = if label.is_empty() { m.mark() } else { format!("{} {label}", m.mark()) };
    p.text(at, text, NOTE, if horizontal { 0.0 } else { 90.0 }, "middle");
    groups.push(p.done());
}

/// A bay of joists, trusses or rafters: its outline dashed, an arrow the
/// way they span, and the callout.
fn bay(m: &Member, groups: &mut Vec<Group>, lines: &[String]) {
    let b = m.p.shape.bounds();
    let mut p = Pen::new(&m.p.key);
    p.rect(b, "finish");
    let along_x = m.p.prop("span") == Some("x");
    // Every member, single line, at its spacing.
    let what = m.p.prop("what").unwrap_or("joist").to_ascii_lowercase();
    let class = if what.contains("truss") || m.p.kind.contains("truss") { "truss" } else if m.p.kind.contains("rafter") { "rafter" } else { "joist" };
    if let Some(sp) = m.p.prop("spacing_in").and_then(|v| v.parse::<f64>().ok()) {
        for (a, e) in frame::member_lines(b, along_x, sp) {
            p.line(a, e, class);
        }
    }
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let (a, e) = if along_x { ([b[0] + 0.4, c[1]], [b[2] - 0.4, c[1]]) } else { ([c[0], b[1] + 0.4], [c[0], b[3] - 0.4]) };
    p.line(a, e, "callout");
    for (q, s) in [(a, 1.0), (e, -1.0)] {
        let d = 0.6 * s;
        if along_x {
            p.line(q, [q[0] + d, q[1] + 0.35], "callout");
            p.line(q, [q[0] + d, q[1] - 0.35], "callout");
        } else {
            p.line(q, [q[0] + 0.35, q[1] + d], "callout");
            p.line(q, [q[0] - 0.35, q[1] + d], "callout");
        }
    }
    let rot = if along_x { 0.0 } else { 90.0 };
    let mut all = vec![m.mark()];
    all.extend(lines.iter().cloned());
    for (i, t) in all.iter().enumerate() {
        let off = 0.55 + i as f64 * 0.55;
        let at = if along_x { [c[0], c[1] + off] } else { [c[0] - off, c[1]] };
        p.text(at, t.clone(), NOTE, rot, "middle");
    }
    groups.push(p.done());
}

fn framing_words(m: &Member) -> String {
    let what = m.p.prop("what").unwrap_or("joist");
    let depth = m.p.prop("depth_in").unwrap_or("?");
    let spacing = m.p.prop("spacing_in").unwrap_or("?");
    let noun = match what {
        "floor truss" => "FLOOR TRUSSES",
        "truss" => "TRUSSES",
        "TJI" if m.p.kind.contains("rafter") => "TJI RAFTERS",
        "TJI" => "TJI JOISTS",
        _ if m.p.kind.contains("rafter") => "RAFTERS",
        _ => "JOISTS",
    };
    format!("{depth}\" {noun} @ {spacing}\" O.C.")
}

/// A view of notes: rows of text, top down, at the paper's note size. A
/// row's cells are split on `|` and set in columns at `cols` (ft).
fn notes_view(title: &str, rows: &[(bool, String)], cols: &[f64]) -> View {
    let mut p = Pen::new("");
    let mut y = 0.0;
    for (head, t) in rows {
        for (i, cell) in t.split('|').enumerate() {
            let x = cols.get(i).copied().unwrap_or(0.0);
            p.text([x, y], cell.trim().to_string(), if *head { LABEL } else { NOTE }, 0.0, "start");
        }
        y -= if *head { 0.8 } else { 0.6 };
    }
    View { title: title.into(), scale: "NONE".into(), groups: vec![p.done()] }
}

/// The sheets.
pub fn structural_sheets(project: &str, views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto, drawn: Option<&Drawn>) -> Vec<Page> {
    let mut st = frame::storeys(views, review, facts);
    frame::mark_bearing(&mut st);
    let h = frame::heights(facts, st.iter().filter(|s| !s.foundation).count());
    let (mut ms, from_layout) = members(views, review, facts);
    if let Some(d) = drawn {
        only_drawn_storeys(&mut st, d);
        ms = only_drawn(ms, d);
    }
    let unchecked = ms.iter().filter(|m| m.status != Status::Confirmed).count();
    let status_line = if drawn.is_some() {
        format!("DRAWN FROM THE BUILT TAKEOFF: {} STRUCTURAL MEMBERS, AS IN THE DRAWING; SIZES BY THE ENGINEER OF RECORD", ms.len())
    } else if !from_layout {
        "PRELIMINARY: THE STRUCTURE IS PROPOSED AND NOT CHECKED YET (PROPOSE IT ON THE REVIEW SCREEN TO CHECK EACH PIECE)".to_string()
    } else if unchecked > 0 {
        format!("PRELIMINARY: {unchecked} OF {} MEMBERS NOT CHECKED YET (MARKED ?)", ms.len())
    } else {
        format!("ALL {} MEMBERS CHECKED; SIZES BY THE ENGINEER OF RECORD", ms.len())
    };
    let mut pages = Vec::new();
    if st.is_empty() {
        return pages;
    }

    // S-1 Foundation plan: the lowest storey's walls, footings, pads.
    {
        let low = &st[0];
        let mut g = Vec::new();
        walls(low, &mut g, true);
        let pads_and_ftgs: Vec<&Member> = ms.iter().filter(|m| m.p.kind == "support/footing").collect();
        for m in &pads_and_ftgs {
            footing(m, &mut g);
        }
        for m in ms.iter().filter(|m| m.p.plan == "foundation" && m.p.kind.starts_with("member/beam")) {
            framed(m, &mut g);
        }
        dims(low.outline, &mut g);
        let mut n = Pen::new("");
        let x = low.outline[0];
        let y = low.outline[1] - 6.5;
        let ftop = h.footing_top.map(|t| format!("T.O. FOOTING ELEV. {}", ft(t))).unwrap_or_else(|| "T.O. FOOTING: SEE SECTIONS".into());
        let floor = h.floors.first().map(|f| format!("FINISH FLOOR ELEV. {}", ft(*f))).unwrap_or_default();
        for (i, t) in [ftop, floor, "GREY: BEARING WALLS. WHITE: NOT STRUCTURAL. SW: SHEAR WALL. DASHED: FOOTINGS (SEE SCHEDULE).".to_string()].iter().filter(|t| !t.is_empty()).enumerate() {
            n.text([x, y - i as f64 * 0.7], t.clone(), NOTE, 0.0, "start");
        }
        g.push(n.done());
        let title = if low.foundation { "FOUNDATION PLAN".to_string() } else { format!("FOUNDATION PLAN (UNDER {})", upper(&low.title)) };
        let mut p = page("S-1", "FOUNDATION PLAN", project, vec![View { title, scale: "1/4\" = 1'-0\"".into(), groups: g }], (1, 1));
        p.subtitle = status_line.clone();
        pages.push(p);
    }

    // S-2...: a framing plan for each floor above the lowest.
    let mut sheet_no = 2;
    for k in 1..st.len() {
        let name = frame::floor_name(&st, k);
        let mut g = Vec::new();
        walls(&st[k - 1], &mut g, true);
        let mut o = Pen::new("");
        if st[k].pieces.is_empty() {
            o.rect(st[k].outline, "thin");
        } else {
            for r in &st[k].pieces {
                o.rect(*r, "thin");
            }
        }
        g.push(o.done());
        for m in ms.iter().filter(|m| m.p.plan == format!("floor:{name}")) {
            framed(m, &mut g);
        }
        let below_title = st[k - 1].title.clone();
        for m in ms.iter().filter(|m| m.p.plan == format!("walls:{below_title}")) {
            beam(m, &mut g, "");
        }
        dims(st[k].outline, &mut g);
        let floor = st[k].floor_ft.map(|f| format!(" (FINISH FLOOR ELEV. {})", ft(f))).unwrap_or_default();
        let base = upper(&name).replace(" PLAN", "").trim().to_string();
        let mut p = page(&format!("S-{sheet_no}"), "FLOOR FRAMING", project, vec![View { title: format!("{base} FRAMING PLAN{floor}"), scale: "1/4\" = 1'-0\"".into(), groups: g }], (1, 1));
        p.subtitle = status_line.clone();
        pages.push(p);
        sheet_no += 1;
    }

    // Roof framing over the top storey.
    {
        let top = st.last().unwrap();
        let mut g = Vec::new();
        walls(top, &mut g, true);
        for m in ms.iter().filter(|m| m.p.plan == "roof") {
            if matches!(m.p.shape, FindShape::Rect { .. }) {
                let mut lines = vec![framing_words(m)];
                if let Some(pt) = m.p.prop("pitch") {
                    lines.push(format!("{pt}:12 PITCH"));
                }
                let mut e = Pen::new("");
                e.rect(m.p.shape.bounds(), "roof");
                g.push(e.done());
                bay(m, &mut g, &lines);
            } else {
                let mut words = Vec::new();
                if let Some(d) = m.p.prop("depth_in") {
                    words.push(format!("{d}\" DEEP"));
                }
                if m.p.prop("material") == Some("glulam") {
                    words.push("GLULAM".into());
                }
                words.push("RIDGE BEAM".into());
                beam(m, &mut g, &words.join(" "));
            }
        }
        let top_title = top.title.clone();
        for m in ms.iter().filter(|m| m.p.plan == format!("walls:{top_title}")) {
            beam(m, &mut g, "");
        }
        dims(top.outline, &mut g);
        let wt = h.wall_top.map(|t| format!(" (TOP OF WALL ELEV. {})", ft(t))).unwrap_or_default();
        let mut p = page(&format!("S-{sheet_no}"), "ROOF FRAMING", project, vec![View { title: format!("ROOF FRAMING PLAN{wt}"), scale: "1/4\" = 1'-0\"".into(), groups: g }], (1, 1));
        p.subtitle = status_line.clone();
        pages.push(p);
        sheet_no += 1;
    }

    // Stair framing: each flight in plan with what frames round it, and
    // in section with its risers.
    let flights: Vec<&Member> = ms.iter().filter(|m| m.p.kind.ends_with("stringer")).collect();
    if !flights.is_empty() {
        let mut views = Vec::new();
        for f in &flights {
            let n = f.p.key.trim_start_matches("STR");
            let mut g = Vec::new();
            let b = f.p.shape.bounds();
            let near = |m: &&Member| {
                let r = m.p.shape.bounds();
                r[0] < b[2] + 6.0 && r[2] > b[0] - 6.0 && r[1] < b[3] + 6.0 && r[3] > b[1] - 6.0
            };
            // The walls round it, from the storey it stands on.
            if let Some(s) = st.iter().find(|s| s.stairs.iter().any(|(_, _, r)| (r[0] - b[0]).abs() < 0.1 && (r[1] - b[1]).abs() < 0.1)) {
                // Only the walls within 4 ft, cut off at that window.
                let mut cut = s.clone();
                let win = [b[0] - 4.0, b[1] - 4.0, b[2] + 4.0, b[3] + 4.0];
                cut.walls.retain_mut(|w| {
                    let r = wall_rect(w);
                    if !(r[0] < win[2] && r[2] > win[0] && r[1] < win[3] && r[3] > win[1]) {
                        return false;
                    }
                    let (lo, hi) = if w.runs_x { (win[0], win[2]) } else { (win[1], win[3]) };
                    w.s0 = w.s0.max(lo);
                    w.s1 = w.s1.min(hi);
                    w.shear = false;
                    w.openings.retain(|o| o.4 > w.s0 && o.3 < w.s1);
                    w.s1 > w.s0
                });
                walls(&cut, &mut g, true);
            }
            stair(f, &mut g);
            for m in ms.iter().filter(|m| near(m) && (m.p.key == format!("SH{n}") || m.p.key.starts_with(&format!("ST{n}.")) || m.p.key == format!("FTG-S{n}"))) {
                if m.p.kind == "support/footing" {
                    footing(m, &mut g);
                } else {
                    beam(m, &mut g, &m.p.prop("what").map(upper).unwrap_or_default());
                }
            }
            views.push(View { title: format!("STAIR {} FRAMING PLAN", f.p.key), scale: "1/2\" = 1'-0\"".into(), groups: g });
            views.push(stair_section(f));
        }
        let rows = flights.len();
        let mut p = page(&format!("S-{sheet_no}"), "STAIR FRAMING", project, views, (2, rows));
        p.subtitle = status_line.clone();
        pages.push(p);
        sheet_no += 1;
    }

    // Schedules and notes.
    {
        let mut hdr: Vec<(bool, String)> = vec![(true, "HEADER AND LINTEL SCHEDULE".into()), (false, "MARK|WALL / STOREY|CLEAR SPAN|HEAD / ROOM ABOVE|TYPE|SIZE".into())];
        for m in ms.iter().filter(|m| m.p.kind.contains("header") || m.p.kind.contains("lintel")) {
            let ty = if m.p.kind.contains("lintel") { "CONCRETE LINTEL" } else { "HEADER" };
            let head = match (m.p.prop("head_ft").and_then(|v| v.parse::<f64>().ok()), m.p.prop("room_in")) {
                (Some(h), Some(r)) => format!("{} / {r}\"", ft(h)),
                (Some(h), None) => ft(h),
                _ => "-".into(),
            };
            hdr.push((false, format!("{}|{} / {}|{}|{head}|{ty}|BY ENGINEER", m.mark(), m.p.prop("wall").unwrap_or("?"), upper(m.p.prop("storey").unwrap_or("")), m.p.prop("span_ft").unwrap_or("?"))));
        }
        hdr.push((false, String::new()));
        hdr.push((true, "FOOTING SCHEDULE".into()));
        for m in ms.iter().filter(|m| m.p.kind == "support/footing") {
            let form = m.p.prop("form").unwrap_or("continuous");
            let w = m.p.prop("width_in").unwrap_or("?");
            let d = m.p.prop("depth_in").unwrap_or("?");
            let size = if form == "spread" { format!("{w}\" x {w}\" x {d}\" DEEP PAD") } else { format!("{w}\" WIDE x {d}\" DEEP CONTINUOUS") };
            let assumed = if m.p.prop("size.assumed") == Some("true") { " (STARTING SIZE, ENGINEER TO CONFIRM)" } else { "" };
            hdr.push((false, format!("{}|{size}{assumed}", m.mark())));
        }
        let mut lv: Vec<(bool, String)> = vec![(true, "LEVELS READ FROM THE ELEVATIONS AND SECTIONS".into())];
        for l in &facts.levels {
            lv.push((false, format!("{}|ELEV. {}|SHOWN {}x", l.name, ft(l.elev_ft), l.seen)));
        }
        if let Some(pt) = h.pitch {
            lv.push((false, format!("MAIN ROOF PITCH {pt}:12 (MOST OFTEN DRAWN, SECTIONS COUNT TWICE)")));
        }
        let mut shape: Vec<(bool, String)> = Vec::new();
        for s in st.iter().filter(|s| !s.foundation && !s.pieces.is_empty()) {
            let open: f64 = s.stairs.iter().map(|(_, _, r)| (r[2] - r[0]) * (r[3] - r[1])).sum();
            for w in super::pieces::shape_words(&s.pieces, open) {
                shape.push((false, format!("{}|{}", upper(&s.title), upper(&w))));
            }
        }
        if !shape.is_empty() {
            lv.push((false, String::new()));
            lv.push((true, "DIAPHRAGM SHAPE (ASCE 7 TABLE 12.3-1)".into()));
            lv.extend(shape);
        }
        lv.push((false, String::new()));
        lv.push((true, "NOTES READ FROM THE SET".into()));
        for n in &facts.notes {
            lv.push((false, format!("\"{}\" - {}{}", n.text, n.sheet, if n.markup { " (REVIEWER MARKUP)" } else { "" })));
        }
        lv.push((false, String::new()));
        lv.push((true, "GENERAL".into()));
        lv.push((false, "1. THIS STRUCTURE WAS PROPOSED FROM THE ARCHITECTURAL SET BY SES AND CHECKED PIECE BY PIECE.".into()));
        lv.push((false, "2. SIZES MARKED AS STARTING SIZES ARE TYPICAL VALUES; THE ENGINEER OF RECORD SIZES EVERY MEMBER.".into()));
        lv.push((false, format!("3. {status_line}.")));
        let mut p = page(&format!("S-{sheet_no}"), "SCHEDULES & NOTES", project, vec![notes_view("SCHEDULES", &hdr, &[0.0, 3.0, 15.0, 20.0, 27.0, 33.0]), notes_view("LEVELS AND NOTES", &lv, &[0.0, 9.0, 15.0])], (2, 1));
        p.subtitle = status_line;
        pages.push(p);
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_gets_foundation_framing_roof_and_schedule_sheets() {
        let (views, facts) = super::super::frame::tests_support::set();
        let pages = structural_sheets("Test", &views, &ScanReview::default(), &facts, None);
        let titles: Vec<String> = pages.iter().map(|p| format!("{} {}", p.number, p.title)).collect();
        assert_eq!(titles, vec!["S-1 FOUNDATION PLAN", "S-2 FLOOR FRAMING", "S-3 ROOF FRAMING", "S-4 SCHEDULES & NOTES"]);
        let svg = crate::tree::svg::page_svg(&pages[0], None);
        assert!(svg.contains("FTG1"), "footings are marked");
        assert!(pages[0].subtitle.contains("PRELIMINARY"));
        let s2 = crate::tree::svg::page_svg(&pages[1], None);
        assert!(s2.contains("18&quot; FLOOR TRUSSES @ 19.2&quot; O.C."));
        let s3 = crate::tree::svg::page_svg(&pages[2], None);
        assert!(s3.contains("30&quot; DEEP GLULAM RIDGE BEAM"));
        assert!(s3.contains("10:12 PITCH"));
    }
}
