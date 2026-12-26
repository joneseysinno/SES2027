//! Structural sheets for a read drawing set (ADR 0052): a foundation plan,
//! a framing plan for each floor that has framing, a roof framing plan,
//! stairs, and a sheet of schedules and notes, in the office style of the
//! other drafting sheets (36" x 24", 1/4" = 1'-0").
//!
//! The plans are drawn from the built things where they stand in the model
//! ([`super::plan`]), and what each shows is what holds its floor or roof up
//! ([`super::holds`], ADR 0171). The stairs and schedules read the finds,
//! with the built things' sizes over them (ADR 0066).
//!
//! [`preview`] builds a proposal nobody has checked, for the example tool
//! and the tests: its pieces have a `?` after their mark.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{MemberCheck, NodeRef};
use ses_system::{Library, Model, Solved, ThingId, builtin, solve};

use crate::tree::sheet::{Group, Page, Path, Text, View, page};

use super::frame::{self, FrameStorey, Proposal};
use super::holds::{self, Pick, Sheet};
use super::plan::Plans;
use super::{BuildFind, BuildView, FindShape, LAYOUT_TITLE, ScanReview, ScanViewDto, SetFactsDto, Status, build, is_layout, storey_of};

/// Paper text heights, in.
pub(super) const NOTE: f64 = 0.09;
const LABEL: f64 = 0.11;

/// A structural piece as drawn: the proposal with what a person decided.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub p: Proposal,
    pub status: Status,
    /// The find it came from (none for a fresh proposal).
    pub find: Option<NodeRef>,
}

/// What is drawn: for each find that made things, the props of each thing it
/// made, in piece order (a split roof makes one per piece).
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub made: BTreeMap<NodeRef, Vec<BTreeMap<String, String>>>,
    /// What the analysis sheets say of the thing each find made, as they
    /// stand when the sheets are drawn (ADR 0158).
    pub checks: BTreeMap<NodeRef, Vec<MemberCheck>>,
    /// The built things, and where each stands.
    pub model: Model,
    pub solved: Solved,
    /// The thing each find made (its first piece).
    pub things: BTreeMap<NodeRef, ThingId>,
    /// What a person shows or hides, by the sheet's key.
    pub picks: BTreeMap<String, Pick>,
    /// A proposal, not the takeoff: nobody has checked these.
    pub preview: bool,
    pub unchecked: BTreeSet<ThingId>,
    /// Members drawn in the 3D window and in no set, by their own nodes,
    /// which stand for a find in the maps above.
    pub own: Vec<NodeRef>,
    /// The floor each plan view lies on, and where the set's frame starts in
    /// the model, ft; none: each floor's corner is its view's.
    pub lies_on: BTreeMap<NodeRef, ThingId>,
    pub frame: Option<[f64; 2]>,
    /// The set's pieces that are not in the model, by key.
    pub missing: Vec<String>,
}

impl Drawn {
    /// Only where things stand.
    pub fn of(model: Model, solved: Solved) -> Self {
        Drawn { made: BTreeMap::new(), checks: BTreeMap::new(), model, solved, things: BTreeMap::new(), picks: BTreeMap::new(), preview: false, unchecked: BTreeSet::new(), own: Vec::new(), lies_on: BTreeMap::new(), frame: None, missing: Vec::new() }
    }
}

/// A sheet, and what a plan is about and shows (the stairs and the
/// schedules follow no rule).
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    pub page: Page,
    pub about: Option<Sheet>,
}

/// The whole proposal built as a takeoff would be, with nothing saved.
pub fn preview(views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto) -> Drawn {
    let roles = frame::wall_roles(views, review, facts);
    let pick = |id| review.finds.iter().find(|p| p.id == id);
    let mut unchecked = BTreeSet::new();
    let mut set: Vec<BuildView> = views
        .iter()
        .filter(|v| !is_layout(&v.title))
        .map(|v| {
            let finds = v.finds.iter().filter(|f| pick(f.id).is_none_or(|p| p.status != Status::Rejected)).map(|f| {
                let p = pick(f.id);
                let mut props = f.props.clone();
                props.extend(p.into_iter().flat_map(|p| p.set.clone()));
                BuildFind { id: f.id, key: f.key.clone(), kind: p.map_or(&f.proposed, |p| &p.kind).clone(), shape: p.and_then(|p| p.moved.clone()).unwrap_or_else(|| f.shape.clone()), host: f.host, props, made: None, roles: roles.get(&f.id).map(|r| r.0) }
            });
            BuildView { title: v.title.clone(), sheet: v.sheet.clone(), size: v.size, finds: finds.collect(), offset: v.offset }
        })
        .collect();
    // A proposal has no node yet; the build only tells its pieces apart.
    let free = views.iter().flat_map(|v| &v.finds).map(|f| f.id.id).max().unwrap_or(0) + 1;
    let finds = proposed(views, review, facts).0.into_iter().enumerate().map(|(i, m)| {
        let id = NodeRef::new(ses_ports::spaces::SCAN_FIND.id, free + i as u128);
        if m.status != Status::Confirmed {
            unchecked.insert(ThingId::new(format!("new:scan:{id}")));
        }
        let mut props = m.p.props;
        props.push(("plan".into(), m.p.plan));
        BuildFind { id, key: m.p.key, kind: m.p.kind, shape: m.p.shape, host: m.p.host, props, made: None, roles: None }
    });
    set.push(BuildView { title: LAYOUT_TITLE.into(), sheet: String::new(), size: [0.0; 2], finds: finds.collect(), offset: [0.0; 2] });
    let floors = set.iter().filter(|v| !is_layout(&v.title) && !v.finds.is_empty() && storey_of(&v.title).is_none_or(|s| s != 0 && s != 3)).count();
    let built = build("Preview", ThingId::new("preview"), &ThingId::new("set"), &set, &frame::heights(facts, floors));
    let mut model = Model { things: built.things };
    model.things[0].parent = None;
    let solved = solve(&model, &builtin().unwrap_or_else(|_| Library::new(Vec::new())));
    Drawn { things: built.made.into_iter().collect(), preview: true, unchecked, ..Drawn::of(model, solved) }
}

/// What a built thing says about its framing wins over the find's own
/// read values: the sheet shows the drawing.
const DRAWN_KEYS: [&str; 9] = ["pitch", "spacing_in", "depth_in", "what", "span", "material", "rise", "length_ft", "span_ft"];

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
            m.status = if drawn.things.get(&f).is_some_and(|t| drawn.unchecked.contains(t)) { Status::Unchecked } else { Status::Confirmed };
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
    /// The engineer's mark where it has one, else its key.
    fn name(&self) -> &str {
        self.p.prop("mark").unwrap_or(&self.p.key)
    }
    fn mark(&self) -> String {
        if self.status == Status::Confirmed { self.name().to_string() } else { format!("{}?", self.name()) }
    }
}

/// The structure to draw: what the set's own structural sheets show, and
/// the layout view's finds (as checked), or a fresh proposal when none has
/// been made yet.
pub fn members(views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto) -> (Vec<Member>, bool) {
    let st = frame::storeys(views, review, facts);
    let mut out: Vec<Member> = frame::read_members(views, review, &st)
        .into_iter()
        .map(|m| Member { p: m.p, status: m.status, find: Some(m.find) })
        .collect();
    let (rest, from_layout) = proposed(views, review, facts);
    out.extend(rest);
    (out, from_layout)
}

fn proposed(views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto) -> (Vec<Member>, bool) {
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
pub(super) struct Pen {
    g: Group,
}

impl Pen {
    pub(super) fn new(node: &str) -> Self {
        Pen { g: Group { node: node.into(), ..Default::default() } }
    }
    pub(super) fn line(&mut self, a: [f64; 2], b: [f64; 2], class: &str) {
        self.g.paths.push(Path { pts: vec![a, b], class: class.into(), closed: false });
    }
    pub(super) fn rect(&mut self, r: [f64; 4], class: &str) {
        let [x0, y0, x1, y1] = r;
        self.g.paths.push(Path { pts: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], class: class.into(), closed: true });
    }
    pub(super) fn text(&mut self, at: [f64; 2], text: impl Into<String>, size: f64, rotate: f64, anchor: &'static str) {
        self.g.texts.push(Text { at, text: text.into(), size, rotate, anchor, class: "note".into() });
    }
    pub(super) fn done(self) -> Group {
        self.g
    }
}

fn ft(v: f64) -> String {
    crate::expr::ft_in(v * 12.0)
}

pub(super) fn upper(s: &str) -> String {
    s.to_uppercase()
}

/// A wall's outline.
fn wall_rect(w: &frame::FrameWall) -> [f64; 4] {
    let h = w.thk_in / 24.0;
    let (a, b) = w.line();
    [a[0].min(b[0]) - if w.runs_x { 0.0 } else { h }, a[1].min(b[1]) - if w.runs_x { h } else { 0.0 }, a[0].max(b[0]) + if w.runs_x { 0.0 } else { h }, a[1].max(b[1]) + if w.runs_x { h } else { 0.0 }]
}

fn walls(st: &FrameStorey, groups: &mut Vec<Group>) {
    for w in &st.walls {
        let mut p = Pen::new(&w.key);
        let class = if w.bearing { "bearing" } else { "wall" };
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
        groups.push(p.done());
    }
}

/// A flight of stairs: its outline, an arrow up the way it climbs from its
/// foot, and its stringers.
pub(super) fn stair(m: &Member, groups: &mut Vec<Group>) {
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

/// The lowest and leftmost thing drawn so far: what goes round the plan
/// goes outside it.
pub(super) fn edge(r: [f64; 4], groups: &[Group]) -> [f64; 2] {
    groups.iter().flat_map(|g| &g.paths).flat_map(|p| &p.pts).fold([r[0], r[1]], |m, p| [m[0].min(p[0]), m[1].min(p[1])])
}

/// An overall dimension along the bottom (x) or left (y) of `r`, clear of
/// everything drawn.
pub(super) fn dims(r: [f64; 4], groups: &mut Vec<Group>) {
    // A plan read from a PDF is good to a sixteenth or so; its overall size
    // is said to the quarter inch.
    let ft = |v: f64| ft((v * 48.0).round() / 48.0);
    let clear = edge(r, groups);
    let mut p = Pen::new("");
    let off = 3.0;
    let tick = 0.25;
    let y = clear[1] - off;
    p.line([r[0], y], [r[2], y], "dim");
    for x in [r[0], r[2]] {
        p.line([x - tick, y - tick], [x + tick, y + tick], "dim tick");
        p.line([x, y - 0.5], [x, r[1] - 0.6], "dim");
    }
    p.text([(r[0] + r[2]) / 2.0, y + 0.25], ft(r[2] - r[0]), NOTE, 0.0, "middle");
    let x = clear[0] - off;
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
pub(super) fn footing(m: &Member, groups: &mut Vec<Group>) {
    let mut p = Pen::new(&m.p.key);
    let b = m.p.shape.bounds();
    p.rect(b, "hidden");
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let horizontal = b[2] - b[0] >= b[3] - b[1];
    let at = if horizontal { [c[0], b[3] + 0.5] } else { [b[0] - 0.35, c[1]] };
    p.text(at, m.mark(), NOTE, if horizontal { 0.0 } else { 90.0 }, "middle");
    groups.push(p.done());
}

/// A member drawn as a line (header, lintel, ridge beam) with its mark.
pub(super) fn beam(m: &Member, groups: &mut Vec<Group>, label: &str) {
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
pub(super) fn bay(m: &Member, groups: &mut Vec<Group>, lines: &[String]) {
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

pub(super) fn framing_words(m: &Member) -> String {
    let what = m.p.prop("what").unwrap_or("joist");
    let spacing = m.p.prop("spacing_in").unwrap_or("?");
    let noun = match what {
        "floor truss" => "FLOOR TRUSSES",
        "truss" => "TRUSSES",
        "attic truss" => "ATTIC TRUSSES",
        "jack truss" => "JACK TRUSSES",
        "TJI" if m.p.kind.contains("rafter") => "TJI RAFTERS",
        "TJI" => "TJI JOISTS",
        _ if m.p.kind.contains("rafter") => "RAFTERS",
        _ => "JOISTS",
    };
    // A floor's own joists are called by their size (ADR 0209).
    if let Some(size) = m.p.prop("joist") {
        return format!("{} {noun} @ {spacing}\" O.C.", upper(size));
    }
    // Trusses whose depth no note gives are the truss maker's to size.
    match m.p.prop("depth_in") {
        Some(depth) => format!("{depth}\" {noun} @ {spacing}\" O.C."),
        None if m.p.kind == "member/truss" => format!("{noun} @ {spacing}\" O.C. (BY MFR)"),
        None => format!("?\" {noun} @ {spacing}\" O.C."),
    }
}

/// A hold-down: a filled mark at the wall's end, and the product.
pub(super) fn hold_down(m: &Member, groups: &mut Vec<Group>) {
    let mut p = Pen::new(&m.p.key);
    let b = m.p.shape.bounds();
    p.rect(b, "cut");
    p.text([b[2] + 0.3, b[3] + 0.3], m.p.prop("product").unwrap_or("HOLD-DOWN"), NOTE, 0.0, "start");
    groups.push(p.done());
}

/// The words beside a single truss: what it is, and the force it drags.
pub(super) fn truss_words(m: &Member) -> String {
    let what = m.p.prop("what").map(upper).unwrap_or_else(|| "TRUSS".into());
    match m.p.prop("drag_k") {
        Some(k) => format!("{what} (\u{00b1}{k} K)"),
        None => what,
    }
}

/// Beams, headers and footings by their mark, in the order the marks count.
fn by_mark<'a>(ms: impl Iterator<Item = &'a Member>) -> Vec<(String, Vec<&'a Member>)> {
    let mut out: BTreeMap<Vec<(u64, String)>, (String, Vec<&'a Member>)> = BTreeMap::new();
    for m in ms {
        let mark = m.name().to_string();
        // "B2-11" after "B2-2": numbers count as numbers.
        let mut order: Vec<(u64, String)> = Vec::new();
        for c in mark.chars() {
            match (c.to_digit(10), order.last_mut()) {
                (Some(d), Some((n, w))) if w.is_empty() => *n = n.saturating_mul(10).saturating_add(d.into()),
                (Some(d), _) => order.push((d.into(), String::new())),
                (None, Some((_, w))) if !w.is_empty() => w.push(c),
                (None, _) => order.push((0, c.to_string())),
            }
        }
        out.entry(order).or_insert_with(|| (mark, Vec::new())).1.push(m);
    }
    out.into_values().collect()
}

/// Whether a group's sheets say it works.
fn state(checks: &[&MemberCheck]) -> String {
    if checks.is_empty() {
        return "NO CHECK LINKED".into();
    }
    if let Some(why) = checks.iter().find_map(|c| c.not_ready.as_ref()) {
        return format!("ITS SHEET {}", upper(why));
    }
    let worst = checks.iter().filter_map(|c| c.ratio).reduce(f64::max);
    let ratio = worst.map(|r| format!(" {r:.2}")).unwrap_or_default();
    if checks.iter().any(|c| c.stale) {
        "OUT OF DATE: RUN IT AGAIN".to_string()
    } else if checks.iter().any(|c| c.passes == Some(false)) {
        format!("DOES NOT WORK{ratio}")
    } else if checks.iter().all(|c| c.passes == Some(true)) {
        format!("OK{ratio}")
    } else {
        format!("NOT DECIDED{ratio}")
    }
}

/// A thing's own checks, for the card beside a sheet: the size they give
/// and whether it works.
pub fn check_words(checks: &[MemberCheck]) -> String {
    let all: Vec<&MemberCheck> = checks.iter().collect();
    let sizes: BTreeSet<&str> = checks.iter().filter_map(|c| c.size.as_deref()).collect();
    let size: String = sizes.iter().map(|s| format!("{s}: ")).collect();
    format!("{size}{}", state(&all))
}

/// What sizes a mark and whether it works. One mark is one size wherever
/// it is used, so its worst sheet speaks for it; the set's own schedule
/// stands when no sheet does.
fn sized(ms: &[&Member], drawn: &Drawn) -> (String, String) {
    let checks: Vec<&MemberCheck> = ms.iter().filter_map(|m| drawn.checks.get(&m.find?)).flatten().collect();
    let scheduled = ms.iter().find_map(|m| m.p.prop("size"));
    if checks.is_empty() {
        return (scheduled.unwrap_or("NOT SIZED").to_string(), "NO CHECK LINKED".into());
    }
    if checks.iter().any(|c| c.not_ready.is_some()) {
        return (scheduled.unwrap_or("NOT SIZED").to_string(), state(&checks));
    }
    let sizes: BTreeSet<&str> = checks.iter().filter_map(|c| c.size.as_deref()).collect();
    let size = match sizes.len() {
        0 => scheduled.unwrap_or("SEE SHEET").to_string(),
        1 => sizes.iter().next().unwrap().to_string(),
        _ => format!("SHEETS DIFFER: {}", sizes.iter().copied().collect::<Vec<_>>().join(" / ")),
    };
    let state = state(&checks);
    // The longest of the mark is the one a check must cover.
    let long = |m: &Member| m.p.prop("span_ft").or(m.p.prop("length_ft")).and_then(feet).unwrap_or(0.0);
    let checked = |m: &&&Member| m.find.is_some_and(|f| drawn.checks.contains_key(&f));
    let most = ms.iter().map(|m| long(m)).fold(0.0, f64::max);
    let covered = ms.iter().filter(checked).map(|m| long(m)).fold(0.0, f64::max);
    let short = if covered + 0.05 < most { format!("; LONGEST ({}) NOT CHECKED", ft(most)) } else { String::new() };
    (size, format!("{state}{short}"))
}

/// `11'-2 3/4"` in ft.
pub(super) fn feet(t: &str) -> Option<f64> {
    let (f, rest) = t.trim().split_once('\'')?;
    let mut inches = 0.0;
    for w in rest.trim_start_matches('-').trim_end_matches('"').split_whitespace() {
        inches += match w.split_once('/') {
            Some((a, b)) => a.parse::<f64>().ok()? / b.parse::<f64>().ok()?,
            None => w.parse::<f64>().ok()?,
        };
    }
    Some(f.parse::<f64>().ok()? + inches / 12.0)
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
/// `more` also draws, faintly, what a person could still show.
pub fn structural_sheets(project: &str, views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto, drawn: &Drawn, more: bool) -> Vec<Drawing> {
    let mut st = frame::storeys(views, review, facts);
    frame::mark_bearing(&mut st);
    let h = frame::heights(facts, st.iter().filter(|s| !s.foundation).count());
    let (mut ms, from_layout) = members(views, review, facts);
    if !drawn.preview {
        only_drawn_storeys(&mut st, drawn);
        ms = only_drawn(ms, drawn);
    }
    let unchecked = ms.iter().filter(|m| m.status != Status::Confirmed).count();
    let status_line = if !drawn.preview {
        let left = if unchecked > 0 { format!("PRELIMINARY: {unchecked} NOT CHECKED YET (MARKED ?); ") } else { String::new() };
        let from = if drawn.frame.is_some() { "THE 3D MODEL" } else { "AN OLDER COPY, NOT THE 3D MODEL" };
        format!("{left}DRAWN FROM {from}: {} MEMBERS; SIZES BY THE ENGINEER OF RECORD", ms.len() + drawn.own.len())
    } else if !from_layout {
        "PRELIMINARY: THE STRUCTURE IS PROPOSED AND NOT CHECKED YET (PROPOSE IT ON THE REVIEW SCREEN TO CHECK EACH PIECE)".to_string()
    } else if unchecked > 0 {
        format!("PRELIMINARY: {unchecked} OF {} MEMBERS NOT CHECKED YET (MARKED ?)", ms.len())
    } else {
        format!("ALL {} MEMBERS CHECKED; SIZES BY THE ENGINEER OF RECORD", ms.len())
    };
    // The title block has room for the one thing that has to be seen there.
    let subtitle = if !drawn.preview && unchecked > 0 { format!("PRELIMINARY: {unchecked} NOT CHECKED YET (MARKED ?)") } else { status_line.clone() };
    let mut pages = Vec::new();
    if st.is_empty() {
        return pages;
    }

    // A plan for each floor and the roof: what holds it up (ADR 0171).
    let plans = Plans::new(drawn, views);
    let down = super::takedown::Takedown::new(&drawn.model, &drawn.solved);
    let mut sheet_no = 1;
    for sheet in holds::sheets(&drawn.model, &drawn.solved, &drawn.picks) {
        let key = sheet.about.key();
        let traces = drawn.picks.get(&key).map(|p| p.trace.as_slice()).unwrap_or_default();
        let mut g = plans.draw(&sheet, traces, more);
        let storey = |f: &ThingId| st.iter().find(|s| s.views.iter().any(|v| views.iter().any(|x| x.id == *v && x.finds.iter().any(|d| drawn.things.get(&d.id) == Some(f)))));
        let name = |f: &ThingId| storey(f).map(|s| s.title.clone()).or_else(|| drawn.model.get(f).map(|t| t.name.clone())).unwrap_or_default();
        let (title, head, mut notes): (&str, String, Vec<String>) = match &sheet.about {
            holds::About::Foundation(parts) => {
                let f = &parts[0];
                let footing = h.footing_top.map(|t| format!("T.O. FOOTING ELEV. {}", ft(t))).unwrap_or_else(|| "T.O. FOOTING: SEE SECTIONS".into());
                let floor = h.floors.first().map(|f| format!("FINISH FLOOR ELEV. {}", ft(*f))).unwrap_or_default();
                let title = if st[0].foundation { "FOUNDATION PLAN".to_string() } else { format!("FOUNDATION PLAN (UNDER {})", upper(&name(f))) };
                ("FOUNDATION PLAN", title, vec![footing, floor, "GREY: BEARING WALLS. SW: SHEAR WALL. DASHED: FOOTINGS (SEE SCHEDULE).".to_string()])
            }
            holds::About::Floor { parts, .. } => {
                let f = &parts[0];
                let at = storey(f).and_then(|s| s.floor_ft).map(|f| format!(" (FINISH FLOOR ELEV. {})", ft(f))).unwrap_or_default();
                let base = upper(&name(f)).replace(" PLAN", "").trim().to_string();
                ("FLOOR FRAMING", format!("{base} FRAMING PLAN{at}"), vec!["SHOWN: WHAT HOLDS UP OR BRACES THIS FLOOR.".to_string()])
            }
            holds::About::Roof => {
                let top = h.wall_top.map(|t| format!(" (TOP OF WALL ELEV. {})", ft(t))).unwrap_or_default();
                ("ROOF FRAMING", format!("ROOF FRAMING PLAN{top}"), vec!["SHOWN: WHAT HOLDS UP OR BRACES THE ROOF.".to_string()])
            }
        };
        let named = |why: fn(&holds::Why) -> bool| sheet.shown.iter().filter(|s| why(&s.why)).filter_map(|s| drawn.model.get(&s.id)).map(|t| upper(&t.name)).collect::<Vec<_>>().join(", ");
        if sheet.shown.iter().any(|s| matches!(s.why, holds::Why::Lands(_) | holds::Why::Asked)) || !traces.is_empty() {
            notes.push("LIGHT: STANDS ON THE FLOOR ABOVE, OR SHOWN FOR REFERENCE.".into());
        }
        let loose = named(|w| *w == holds::Why::Loose);
        if !loose.is_empty() {
            notes.push(format!("CHECK: NOTHING DRAWN BEARS ON {loose}."));
        }
        // Framing over inside walls nobody marked bearing (ADR 0208).
        let floats = |s: &&holds::Shown| s.why == holds::Why::Frames && drawn.model.get(&s.id).is_some_and(|t| t.props.contains_key("span")) && down.under(&s.id).is_empty();
        let floating = sheet.shown.iter().filter(floats).filter_map(|s| drawn.model.get(&s.id)).map(|t| upper(&t.name)).collect::<Vec<_>>().join(", ");
        if !floating.is_empty() {
            notes.push(format!("CHECK: NO WALL OR BEAM IS MARKED BEARING UNDER {floating}."));
        }
        plans.notes(&mut g, &notes);
        let mut p = page(&format!("S-{sheet_no}"), title, project, vec![View { title: head, scale: "1/4\" = 1'-0\"".into(), groups: g }], (1, 1));
        p.subtitle = subtitle.clone();
        pages.push(Drawing { page: p, about: Some(sheet) });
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
                    w.openings.retain(|o| o.4 > w.s0 && o.3 < w.s1);
                    w.s1 > w.s0
                });
                walls(&cut, &mut g);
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
        p.subtitle = subtitle.clone();
        pages.push(Drawing { page: p, about: None });
        sheet_no += 1;
    }

    // Schedules and notes.
    {
        let mut hdr: Vec<(bool, String)> = Vec::new();
        // Marked beams: a row a mark, sized by the sheets that check them.
        let beams = by_mark(ms.iter().filter(|m| m.p.kind.starts_with("member/beam") && m.p.prop("mark").is_some()));
        if !beams.is_empty() {
            hdr.push((true, "BEAM AND HEADER SCHEDULE".into()));
            hdr.push((false, "MARK|USED|LONGEST|SIZE||CHECK".into()));
            for (mark, list) in &beams {
                let headers = list.iter().filter(|m| m.p.kind.contains("header")).count();
                let used = match (headers, list.len() - headers) {
                    (h, 0) => format!("{h} HEADERS"),
                    (0, b) => format!("{b} BEAMS"),
                    (h, b) => format!("{h} HEADERS, {b} BEAMS"),
                };
                let long = list.iter().filter_map(|m| m.p.prop("span_ft").or(m.p.prop("length_ft"))).max_by(|a, b| feet(a).unwrap_or(0.0).total_cmp(&feet(b).unwrap_or(0.0))).unwrap_or("?");
                let (size, check) = sized(list, drawn);
                hdr.push((false, format!("{mark}|{used}|{long}|{}||{check}", upper(&size))));
            }
            hdr.push((false, String::new()));
        }
        // Posts by their size, each group one sheet.
        let mut posts: BTreeMap<&str, Vec<NodeRef>> = BTreeMap::new();
        for (id, _, _) in st.iter().flat_map(|s| &s.posts) {
            if let Some(size) = views.iter().flat_map(|v| &v.finds).find(|f| f.id == *id).and_then(|f| f.prop("size")) {
                posts.entry(size).or_default().push(*id);
            }
        }
        if !posts.is_empty() {
            hdr.push((true, "POST SCHEDULE".into()));
            for (size, ids) in &posts {
                let checks: Vec<&MemberCheck> = ids.iter().filter_map(|i| drawn.checks.get(i)).flatten().collect();
                hdr.push((false, format!("{}|{} PLACES||||{}", upper(size), ids.len(), state(&checks))));
            }
            hdr.push((false, String::new()));
        }
        let loose = ms.iter().any(|m| (m.p.kind.contains("header") || m.p.kind.contains("lintel")) && m.p.prop("mark").is_none());
        if loose || beams.is_empty() {
            hdr.push((true, "HEADER AND LINTEL SCHEDULE".into()));
            hdr.push((false, "MARK|WALL / STOREY|CLEAR SPAN|HEAD / ROOM ABOVE|TYPE|SIZE".into()));
        }
        for m in ms.iter().filter(|m| m.p.kind.contains("header") || m.p.kind.contains("lintel")).filter(|m| m.p.prop("mark").is_none()) {
            let ty = if m.p.kind.contains("lintel") { "CONCRETE LINTEL" } else { "HEADER" };
            let head = match (m.p.prop("head_ft").and_then(|v| v.parse::<f64>().ok()), m.p.prop("room_in")) {
                (Some(h), Some(r)) => format!("{} / {r}\"", ft(h)),
                (Some(h), None) => ft(h),
                _ => "-".into(),
            };
            hdr.push((false, format!("{}|{} / {}|{}|{head}|{ty}|BY ENGINEER", m.mark(), m.p.prop("wall").unwrap_or("?"), upper(m.p.prop("storey").unwrap_or("")), m.p.prop("span_ft").unwrap_or("?"))));
        }
        hdr.push((false, String::new()));
        if !drawn.own.is_empty() {
            hdr.push((true, "ALSO DRAWN IN THE 3D MODEL".into()));
            hdr.push((false, "PIECE||LENGTH|SIZE||CHECK".into()));
            for id in &drawn.own {
                let props = drawn.made.get(id).and_then(|m| m.first());
                let prop = |k: &str| props.and_then(|p| p.get(k)).map(String::as_str);
                let name = drawn.things.get(id).and_then(|t| drawn.model.get(t)).map(|t| upper(&t.name)).unwrap_or_default();
                let checks: Vec<&MemberCheck> = drawn.checks.get(id).into_iter().flatten().collect();
                let size = checks.iter().find_map(|c| c.size.as_deref()).unwrap_or("NOT SIZED");
                hdr.push((false, format!("{name}||{}|{}||{}", prop("span_ft").or(prop("length_ft")).unwrap_or("-"), upper(size), state(&checks))));
            }
            hdr.push((false, String::new()));
        }
        hdr.push((true, "FOOTING SCHEDULE".into()));
        for (mark, list) in by_mark(ms.iter().filter(|m| m.p.kind == "support/footing" && m.p.prop("mark").is_some())) {
            let (size, check) = sized(&list, drawn);
            let bars = list.iter().find_map(|m| m.p.prop("reinforcement")).unwrap_or("-");
            // A sheet's size has its bars in it.
            let size = upper(&size);
            let (size, bars) = size.split_once(" WITH ").unwrap_or((&size, bars));
            hdr.push((false, format!("{mark}|{} PLACES|{size}|{bars}||{check}", list.len())));
        }
        for m in ms.iter().filter(|m| m.p.kind == "support/footing" && m.p.prop("mark").is_none()) {
            let form = m.p.prop("form").unwrap_or("continuous");
            let w = m.p.prop("width_in").unwrap_or("?");
            let d = m.p.prop("depth_in").unwrap_or("?");
            let size = if form == "spread" { format!("{w}\" x {w}\" x {d}\" DEEP PAD") } else { format!("{w}\" WIDE x {d}\" DEEP CONTINUOUS") };
            let assumed = if m.p.prop("size.assumed") == Some("true") { " (STARTING SIZE, ENGINEER TO CONFIRM)" } else { "" };
            hdr.push((false, format!("{}|{size}{assumed}", m.mark())));
        }
        let mut hold: BTreeMap<&str, usize> = BTreeMap::new();
        for m in ms.iter().filter(|m| m.p.kind == "hardware/hold-down") {
            *hold.entry(m.p.prop("product").unwrap_or("?")).or_default() += 1;
        }
        if !hold.is_empty() {
            hdr.push((false, String::new()));
            hdr.push((true, "HOLD-DOWN SCHEDULE".into()));
            hdr.extend(hold.iter().map(|(k, n)| (false, format!("{k}|{n} PLACES"))));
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
        // What fits the sheet: the rest is on the review.
        const ROWS: usize = 60;
        const WIDE: usize = 90;
        for n in facts.notes.iter().take(ROWS) {
            let mut text: String = n.text.chars().take(WIDE).collect();
            if n.text.chars().count() > WIDE {
                text.push_str("...");
            }
            lv.push((false, format!("\"{text}\" - {}{}", n.sheet, if n.markup { " (REVIEWER MARKUP)" } else { "" })));
        }
        if facts.notes.len() > ROWS {
            lv.push((false, format!("AND {} MORE, ON THE REVIEW SCREEN", facts.notes.len() - ROWS)));
        }
        lv.push((false, String::new()));
        lv.push((true, "GENERAL".into()));
        lv.push((false, "1. THIS STRUCTURE WAS READ FROM THE SET, OR PROPOSED BY SES WHERE THE SET SHOWS NONE, AND CHECKED PIECE BY PIECE.".into()));
        lv.push((false, "2. SIZES MARKED AS STARTING SIZES ARE TYPICAL VALUES; THE ENGINEER OF RECORD SIZES EVERY MEMBER.".into()));
        lv.push((false, format!("3. {status_line}.")));
        if !drawn.missing.is_empty() {
            lv.push((false, "NOT ON THESE SHEETS, BECAUSE THEY ARE NOT IN THE 3D MODEL (DELETED THERE, OR NOT DRAWN YET):".into()));
            lv.extend(drawn.missing.chunks(12).map(|c| (false, format!("    {}", c.join(", ")))));
        }
        if !drawn.checks.is_empty() {
            lv.push((false, "4. LOADS ON THE CHECKS ARE READ FROM THE FRAMING DRAWN: DEAD, LIVE AND BALANCED SNOW. DRIFTING, SLIDING AND UNBALANCED SNOW,".into()));
            lv.push((false, "    WIND UPLIFT AND TRUSS MAKER REACTIONS COUNT ONLY WHERE THE ENGINEER ADDED THEM TO THE SHEET.".into()));
        }
        let mut p = page(&format!("S-{sheet_no}"), "SCHEDULES & NOTES", project, vec![notes_view("SCHEDULES", &hdr, &[0.0, 3.0, 15.0, 20.0, 27.0, 33.0]), notes_view("LEVELS AND NOTES", &lv, &[0.0, 9.0, 15.0])], (2, 1));
        p.subtitle = subtitle;
        pages.push(Drawing { page: p, about: None });
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_gets_foundation_framing_roof_and_schedule_sheets() {
        let (views, facts) = super::super::frame::tests_support::set();
        let pages = structural_sheets("Test", &views, &ScanReview::default(), &facts, &preview(&views, &ScanReview::default(), &facts), false);
        let pages: Vec<Page> = pages.into_iter().map(|d| d.page).collect();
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
