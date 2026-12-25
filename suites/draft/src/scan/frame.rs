//! A proposed structure for a read drawing set (ADR 0052).
//!
//! An architect's set shows rooms, walls, doors and windows, and on its
//! sections the levels and a few framing notes. It seldom shows the
//! structure: no foundation plan, no framing plans, no headers. This
//! module proposes one from what was read, the way an engineer starts a
//! set:
//!
//! 1. **Bearing walls**: exterior walls, concrete or ICF walls (7" and
//!    thicker), and interior walls with a wall standing on them above.
//! 2. **Footings** under every bearing wall of the lowest storey, a pad
//!    under every post with nothing under it.
//! 3. **Floor framing** for each floor above the lowest: the joists run
//!    the way that makes the longest span shortest, between the bearing
//!    walls below. Bays are strips between the same supports.
//! 4. **Headers** over every opening in a bearing wall (a lintel in a
//!    concrete or ICF wall).
//! 5. **The roof**: the ridge along the long side of the top storey, a
//!    ridge beam where a section shows one (a "B.O. BEAM" level or a
//!    ridge beam note), rafters both sides at the drawn pitch.
//!
//! Sizes and spacings come from the set's notes where it has them (the
//! note is quoted) and are otherwise typical starting values, marked as
//! assumed. Everything proposed is a find like any other: a person ticks
//! it, changes its kind or rejects it, and the engineer sizes it.
//!
//! All coordinates are ft in the set's frame (the lowest plan's corner).

use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;

use super::{FindShape, Roles, ScanReview, ScanViewDto, SetFactsDto, Status};

/// One proposed piece of structure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    /// `FTG1`, `PAD1`, `J2.1`, `H3`, `RB1`, `R1`.
    pub key: String,
    pub kind: String,
    pub confidence: f64,
    pub why: String,
    /// Set frame, ft.
    pub shape: FindShape,
    /// The read find it belongs to (a header's wall, a footing's wall).
    pub host: Option<NodeRef>,
    pub props: Vec<(String, String)>,
    /// Which drawing it goes on: `foundation`, `floor:<storey title>`,
    /// `roof`.
    pub plan: String,
}

impl Proposal {
    pub fn prop(&self, key: &str) -> Option<&str> {
        self.props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// A wall as the proposal sees it, set frame.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameWall {
    pub id: NodeRef,
    pub key: String,
    pub storey: usize,
    pub runs_x: bool,
    /// Centerline position across the run.
    pub at: f64,
    pub s0: f64,
    pub s1: f64,
    pub thk_in: f64,
    pub exterior: bool,
    pub bearing: bool,
    /// Why it bears.
    pub bears_why: String,
    /// It resists wind and earthquake along its length.
    pub shear: bool,
    /// The wall it was split from, as one: where that starts and ends. Its
    /// own ends when it was never split (ADR 0173).
    pub whole: [f64; 2],
    pub shear_why: String,
    /// What a person said it does, over the guess.
    pub said: Option<Roles>,
    /// Openings: (find id, key, kind, start, end) along the run.
    pub openings: Vec<(NodeRef, String, String, f64, f64)>,
}

impl FrameWall {
    /// `s` along the run falls on the wall (its ends count out to the
    /// corners of the walls it meets).
    pub fn covers(&self, s: f64) -> bool {
        let h = self.thk_in / 24.0 + 0.1;
        s >= self.s0 - h && s <= self.s1 + h
    }
    pub fn line(&self) -> ([f64; 2], [f64; 2]) {
        if self.runs_x { ([self.s0, self.at], [self.s1, self.at]) } else { ([self.at, self.s0], [self.at, self.s1]) }
    }
}

/// A storey: its plan's outline and walls, and its floor's elevation.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameStorey {
    pub title: String,
    pub outline: [f64; 4],
    pub floor_ft: Option<f64>,
    pub walls: Vec<FrameWall>,
    /// Posts: (find id, key, rect).
    pub posts: Vec<(NodeRef, String, [f64; 4])>,
    /// Stairs drawn on this plan (a run of treads, a hole in its floor):
    /// (find id, key, rect).
    pub stairs: Vec<(NodeRef, String, [f64; 4])>,
    pub foundation: bool,
    /// The floor's shape as pieces, where a person split its outline (an
    /// L, a pop-out); empty when it is the one box.
    pub pieces: Vec<[f64; 4]>,
    /// The plan views it was read from.
    pub views: Vec<NodeRef>,
}

/// A piece of structure an engineer's own sheet shows (ADR 0158): its
/// proposal is only where it goes; nothing about it is proposed.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadMember {
    pub find: NodeRef,
    pub p: Proposal,
    pub status: Status,
    /// The storey whose walls carry it.
    pub storey: usize,
}

impl ReadMember {
    fn is_bay(&self) -> bool {
        matches!(self.p.shape, FindShape::Rect { .. }) && self.p.kind.starts_with("member/")
    }
}

/// The structure the set's own structural sheets show: footings, pads and
/// hold-downs, headers and beams, bays of joists and trusses. Rejected
/// finds are left out.
pub fn read_members(views: &[ScanViewDto], review: &ScanReview, st: &[FrameStorey]) -> Vec<ReadMember> {
    let mut out = Vec::new();
    for v in views.iter().filter(|v| !super::is_layout(&v.title)) {
        let Some(k) = st.iter().position(|s| s.views.contains(&v.id)) else { continue };
        for f in &v.finds {
            let pick = review.finds.iter().find(|p| p.id == f.id);
            let status = pick.map(|p| p.status).unwrap_or_default();
            let kind = pick.map(|p| p.kind.clone()).unwrap_or_else(|| f.proposed.clone());
            let below = matches!(kind.as_str(), "support/footing" | "hardware/hold-down");
            let framing = kind.starts_with("member/") && !kind.starts_with("member/column");
            if status == Status::Rejected || !(below || framing) {
                continue;
            }
            let shape = super::combine::shifted(&pick.and_then(|p| p.moved.clone()).unwrap_or_else(|| f.shape.clone()), v.offset);
            // The sheet it came from names what it frames; a plan combined
            // with a floor plan keeps that name on the find (ADR 0068).
            let sheet = f.prop("from_sheet").unwrap_or(&v.title).to_ascii_uppercase();
            let truss = kind == "member/truss" || kind.ends_with("rafter");
            let plan = if below {
                "foundation".to_string()
            } else if sheet.contains("ROOF") && (truss || matches!(shape, FindShape::Rect { .. })) {
                "roof".into()
            } else if truss || matches!(shape, FindShape::Rect { .. }) {
                if k + 1 < st.len() { format!("floor:{}", floor_name(st, k + 1)) } else { "roof".into() }
            } else {
                format!("walls:{}", st[k].title)
            };
            out.push(ReadMember { find: f.id, p: Proposal { key: f.key.clone(), kind, confidence: f.confidence, why: f.why.clone(), shape, host: f.host, props: f.props.clone(), plan }, status, storey: k });
        }
    }
    out
}

/// The share of box `a` that `b` covers.
fn covered(a: [f64; 4], b: [f64; 4]) -> f64 {
    let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    w * h / ((a[2] - a[0]) * (a[3] - a[1])).max(1e-9)
}

/// The heights the proposal uses, ft, each with where it came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Heights {
    pub footing_top: Option<f64>,
    pub floors: Vec<f64>,
    pub wall_top: Option<f64>,
    pub ridge_beam_bottom: Option<f64>,
    pub pitch: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub storeys: Vec<FrameStorey>,
    pub heights: Heights,
    pub proposals: Vec<Proposal>,
    pub notes: Vec<String>,
}

/// Typical footing for a concrete or ICF wall and for a stud wall, in.
const FTG_CONCRETE: (f64, f64) = (24.0, 12.0);
const FTG_STUD: (f64, f64) = (20.0, 10.0);
const PAD: (f64, f64) = (24.0, 12.0);
const OVERHANG_FT: f64 = 1.5;

pub(super) fn ft(v: f64) -> String {
    let neg = v < 0.0;
    let q = (v.abs() * 48.0).round() as i64;
    let (f, rest) = (q / 48, q % 48);
    let (i, frac) = (rest / 4, rest % 4);
    let frac = ["", " 1/4", " 1/2", " 3/4"][frac as usize];
    format!("{}{f}'-{i}{frac}\"", if neg { "-" } else { "" })
}

/// A length as a person types it: `1.5` (ft), `1'-6"`, `18"`.
pub fn length_ft(t: &str) -> Option<f64> {
    let t = t.trim();
    if t.contains('\'') || t.contains('"') {
        let (f, rest) = match t.split_once('\'') {
            Some((f, r)) => (f.trim().parse::<f64>().ok()?, r),
            None => (0.0, t),
        };
        let i = rest.trim().trim_start_matches('-').trim().trim_end_matches('"').trim();
        let i = if i.is_empty() { 0.0 } else { i.parse::<f64>().ok()? };
        Some(f + i / 12.0)
    } else {
        t.parse::<f64>().ok()
    }
    .filter(|v| v.is_finite() && (0.0..=20.0).contains(v))
}

fn num(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if (r - r.round()).abs() < 1e-9 { format!("{}", r.round() as i64) } else { format!("{r}") }
}

/// The storeys, lowest first, from the views and what a person decided:
/// rejected finds are left out, a changed kind is used.
pub fn storeys(views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto) -> Vec<FrameStorey> {
    let pick = |id: &NodeRef| review.finds.iter().find(|p| p.id == *id);
    let mut order: Vec<(u32, usize)> = views.iter().enumerate().filter(|(_, v)| v.storey() != Some(3) && !super::is_layout(&v.title)).map(|(i, v)| (v.storey().map(u32::from).unwrap_or(10 + i as u32), i)).collect();
    order.sort();
    let floors = facts.floors();
    let mut out: Vec<FrameStorey> = Vec::new();
    let mut last: Option<u32> = None;
    for (s, i) in order {
        let v = &views[i];
        let new = last != Some(s);
        last = Some(s);
        if new {
            out.push(FrameStorey { title: v.title.clone(), outline: [f64::MAX, f64::MAX, f64::MIN, f64::MIN], floor_ft: None, walls: vec![], posts: vec![], stairs: vec![], foundation: s == 0, pieces: vec![], views: vec![] });
        }
        let k = out.len() - 1;
        let st = out.last_mut().unwrap();
        st.views.push(v.id);
        let off = v.offset;
        let shift = |b: [f64; 4]| [b[0] + off[0], b[1] + off[1], b[2] + off[0], b[3] + off[1]];
        let kind_of = |f: &super::FindDto| pick(&f.id).map(|p| p.kind.clone()).unwrap_or_else(|| f.proposed.clone());
        let live = |f: &super::FindDto| pick(&f.id).is_none_or(|p| p.status != Status::Rejected);
        let shape_of = |f: &super::FindDto| pick(&f.id).and_then(|p| p.moved.clone()).unwrap_or_else(|| f.shape.clone());
        for f in v.finds.iter().filter(|f| live(f)) {
            let kind = kind_of(f);
            let fshape = shape_of(f);
            let b = shift(fshape.bounds());
            if matches!(kind.as_str(), "floor" | "foundation") {
                st.outline = [st.outline[0].min(b[0]), st.outline[1].min(b[1]), st.outline[2].max(b[2]), st.outline[3].max(b[3])];
                if let Some(ps) = super::pieces::pieces_of(pick(&f.id)) {
                    st.pieces.extend(ps.into_iter().map(shift));
                }
            } else if kind == "wall" || kind == "support/stem-wall" {
                let Some(runs_x) = fshape.runs_x() else { continue };
                let FindShape::Line { a, b: e, width } = &fshape else { continue };
                let (a, e) = ([a[0] + off[0], a[1] + off[1]], [e[0] + off[0], e[1] + off[1]]);
                let (at, s0, s1) = if runs_x { (a[1], a[0].min(e[0]), a[0].max(e[0])) } else { (a[0], a[1].min(e[1]), a[1].max(e[1])) };
                if st.walls.iter().any(|w| w.runs_x == runs_x && (w.at - at).abs() < 0.25 && w.s1.min(s1) - w.s0.max(s0) > 0.8 * (s1 - s0).min(w.s1 - w.s0)) {
                    continue;
                }
                let thk_in = f.prop("thickness_in").and_then(|t| t.parse().ok()).unwrap_or(width * 12.0);
                let exterior = f.prop("exterior") == Some("true");
                let mut openings = Vec::new();
                for o in v.finds.iter().filter(|o| o.host == Some(f.id) && live(o)) {
                    let ob = shift(shape_of(o).bounds());
                    let (o0, o1) = if runs_x { (ob[0], ob[2]) } else { (ob[1], ob[3]) };
                    let ok = kind_of(o);
                    if ok.starts_with("filler") || ok.starts_with("void") {
                        openings.push((o.id, o.key.clone(), ok, o0, o1));
                    }
                }
                openings.sort_by(|a, b| a.3.total_cmp(&b.3));
                st.walls.push(FrameWall { id: f.id, key: f.key.clone(), storey: k, runs_x, at, s0, s1, thk_in, exterior, bearing: false, bears_why: String::new(), shear: false, shear_why: String::new(), whole: [s0, s1], said: pick(&f.id).and_then(|p| p.roles), openings });
            } else if kind.starts_with("member/column") {
                st.posts.push((f.id, f.key.clone(), b));
            } else if kind.starts_with("void") && matches!(fshape, FindShape::Rect { .. }) && b[2] - b[0] > 1.0 && b[3] - b[1] > 1.0 {
                st.stairs.push((f.id, f.key.clone(), b));
            }
        }
        // The pieces of a split wall that still stand end to end are judged
        // as the one wall they are.
        let family = |id: &NodeRef| v.finds.iter().find(|f| f.id == *id).and_then(|f| super::split::family_of(f, pick(id)));
        let ends: Vec<(Option<NodeRef>, bool, f64, f64, f64)> = st.walls.iter().map(|w| (family(&w.id), w.runs_x, w.at, w.s0, w.s1)).collect();
        for (w, own) in st.walls.iter_mut().zip(&ends) {
            let Some(of) = own.0 else { continue };
            let kin: Vec<_> = ends.iter().filter(|e| e.0 == Some(of) && e.1 == w.runs_x && (e.2 - w.at).abs() < 0.1).collect();
            for _ in 0..kin.len() {
                for e in &kin {
                    if e.3 < w.whole[1] + 0.1 && e.4 > w.whole[0] - 0.1 {
                        w.whole = [w.whole[0].min(e.3), w.whole[1].max(e.4)];
                    }
                }
            }
        }
        if st.outline[0] == f64::MAX {
            // No outline checked: the walls' extent, else the view's.
            st.outline = [off[0], off[1], off[0] + v.size[0], off[1] + v.size[1]];
            let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for w in &st.walls {
                let h = w.thk_in / 24.0;
                let (a, e) = w.line();
                b = [b[0].min(a[0].min(e[0]) - h), b[1].min(a[1].min(e[1]) - h), b[2].max(a[0].max(e[0]) + h), b[3].max(a[1].max(e[1]) + h)];
            }
            if b[0] < b[2] {
                st.outline = b;
            }
        }
    }
    // Finish floors go to the storeys that are floors, lowest first.
    let mut fi = floors.iter();
    for st in out.iter_mut().filter(|s| !s.foundation) {
        st.floor_ft = fi.next().copied();
    }
    out
}

/// Shortest shear wall counted, ft (a 9 ft wall at the 2:1 aspect ratio
/// wood structural panels allow without a reduction).
pub const SHEAR_MIN_FT: f64 = 4.5;

/// Decide which walls bear: exterior, concrete or ICF, or carrying a wall
/// above. A wall under 3 1/2" is a rail or a pony wall, not bearing. Shear
/// walls: exterior and concrete or ICF walls at least
/// [`SHEAR_MIN_FT`] long. What a person ticked wins over both guesses.
pub fn mark_bearing(storeys: &mut [FrameStorey]) {
    for k in 0..storeys.len() {
        // An engineer puts a stem wall under a wall that bears.
        let stems: Vec<FrameWall> = k.checked_sub(1).filter(|b| storeys[*b].foundation).map(|b| storeys[b].walls.iter().filter(|w| w.thk_in >= 6.0).cloned().collect()).unwrap_or_default();
        let above: Vec<FrameWall> = storeys.get(k + 1).map(|s| s.walls.clone()).unwrap_or_default();
        for w in &mut storeys[k].walls {
            let carried: f64 = above.iter().filter(|a| a.runs_x == w.runs_x && (a.at - w.at).abs() < 0.5).map(|a| (a.s1.min(w.whole[1]) - a.s0.max(w.whole[0])).max(0.0)).sum();
            let len = w.whole[1] - w.whole[0];
            let (b, why) = if w.thk_in < 3.5 {
                (false, String::new())
            } else if w.exterior {
                (true, "an exterior wall".to_string())
            } else if w.thk_in >= 7.0 {
                (true, format!("a {}\" concrete or ICF wall", num(w.thk_in)))
            } else if stems.iter().filter(|a| a.runs_x == w.runs_x && (a.at - w.at).abs() < 0.5).map(|a| (a.s1.min(w.whole[1]) - a.s0.max(w.whole[0])).max(0.0)).sum::<f64>() >= 0.6 * len {
                (true, "a stem wall stands under it".to_string())
            } else if carried >= 4.0 {
                (true, format!("it carries {} of wall above", ft(carried)))
            } else {
                (false, String::new())
            };
            w.bearing = b;
            w.bears_why = why;
            let long = len >= SHEAR_MIN_FT;
            (w.shear, w.shear_why) = if w.thk_in < 3.5 || !long {
                (false, String::new())
            } else if w.thk_in >= 7.0 {
                (true, format!("a {}\" concrete or ICF wall {} long", num(w.thk_in), ft(len)))
            } else if w.exterior {
                (true, format!("a sheathed exterior wall {} long", ft(len)))
            } else {
                (false, String::new())
            };
            if let Some(r) = w.said {
                if r.bearing != w.bearing {
                    w.bears_why = if r.bearing { "you marked it bearing".into() } else { String::new() };
                }
                if r.shear != w.shear {
                    w.shear_why = if r.shear { "you marked it a shear wall".into() } else { String::new() };
                }
                w.bearing = r.bearing;
                w.shear = r.shear;
            }
        }
    }
}

/// Each wall's roles as the proposal sees them (a person's, else the
/// guess), with why: (bearing, shear, why).
pub fn wall_roles(views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto) -> std::collections::BTreeMap<NodeRef, (Roles, String)> {
    let mut st = storeys(views, review, facts);
    mark_bearing(&mut st);
    let mut out = std::collections::BTreeMap::new();
    for w in st.iter().flat_map(|s| &s.walls) {
        let why = match (w.bearing, w.shear) {
            (true, true) => format!("Bearing ({}) and shear ({}).", w.bears_why, w.shear_why),
            (true, false) => format!("Bearing ({}).", w.bears_why),
            (false, true) => format!("Shear ({}).", w.shear_why),
            (false, false) => if w.said.is_some() { "You marked it not structural.".to_string() } else { "Not structural: an interior partition with nothing above it.".to_string() },
        };
        out.insert(w.id, (Roles { bearing: w.bearing, shear: w.shear }, why));
    }
    out
}

/// Read the set's heights for a building of `floors` floor plans: the
/// lowest finish floors go to them (an elevation may mark a level no plan
/// shows), and the top of wall and ridge are read above the top one.
pub fn heights(facts: &SetFactsDto, floors: usize) -> Heights {
    let mut floors: Vec<f64> = facts.floors().into_iter().take(floors.max(1)).collect();
    if floors.is_empty() {
        floors = Vec::new();
    }
    let top = floors.last().copied();
    let wall_top = top.and_then(|t| facts.usual(&["T.O. ICF", "T.O. WALL", "T.O. PLATE", "TOP OF WALL", "T.O. CONC"], t, t + 20.0));
    let ridge = top.and_then(|t| facts.usual(&["B.O. BEAM", "B.O. RIDGE"], t, t + 40.0));
    Heights { footing_top: facts.named(&["T.O. FOOTING", "T.O. FTG", "TOP OF FOOTING"]).first().map(|p| p.0), floors, wall_top, ridge_beam_bottom: ridge, pitch: facts.main_pitch() }
}

/// A floor or roof framing spec read from the notes: depth (in), what
/// (`floor truss`, `TJI`, `joist`), spacing (in), and the notes it came
/// from.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Spec {
    pub depth_in: Option<f64>,
    pub what: Option<String>,
    pub spacing_in: Option<f64>,
    pub from: Vec<String>,
}

fn inches_before(text: &str, words: &[&str]) -> Option<f64> {
    let u = text.to_ascii_uppercase();
    for w in words {
        if let Some(i) = u.find(w) {
            let head = u[..i].trim_end();
            let head = head.trim_end_matches(['"', '\u{201d}', ' ']);
            let n: String = head.chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ' ' || *c == '/').collect::<Vec<_>>().into_iter().rev().collect();
            let n = n.trim();
            let mut total = 0.0;
            let mut ok = false;
            for part in n.split_whitespace() {
                if let Some((a, b)) = part.split_once('/') {
                    if let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>()) {
                        total += a / b;
                        ok = true;
                    }
                } else if let Ok(v) = part.parse::<f64>() {
                    total += v;
                    ok = true;
                }
            }
            if ok && total > 0.0 {
                return Some(total);
            }
        }
    }
    None
}

/// The framing notes for floors (`roof` false) or the roof.
pub fn spec(facts: &SetFactsDto, roof: bool, h: &Heights) -> Spec {
    let top = h.floors.last().copied();
    let mut s = Spec::default();
    for n in &facts.notes {
        let u = n.text.to_ascii_uppercase();
        let says_roof = u.contains("ROOF") || u.contains("RAFTER") || n.elev_ft.zip(h.wall_top.or(top.map(|t| t + 4.0))).is_some_and(|(e, t)| e > t);
        let says_floor = u.contains("FLOOR") || (!says_roof && n.elev_ft.is_some());
        if !matches!(n.about.as_str(), "joist" | "truss" | "rafter") || (roof && !says_roof) || (!roof && !says_floor) {
            continue;
        }
        let mut used = false;
        if s.spacing_in.is_none()
            && let Some(v) = inches_before(&n.text, &["O.C.", "OC"])
        {
            s.spacing_in = Some(v);
            used = true;
        }
        if s.depth_in.is_none() {
            for (words, what) in [(&["FLOOR TRUSS", "TRUSS"][..], "floor truss"), (&["TJI", "I-JOIST"][..], "TJI"), (&["JOIST", "RAFTER"][..], "joist")] {
                if let Some(v) = inches_before(&n.text, words) {
                    s.depth_in = Some(v);
                    s.what = Some(if roof && what == "floor truss" { "truss".into() } else { what.into() });
                    used = true;
                    break;
                }
            }
        }
        if used {
            s.from.push(format!("\"{}\" ({}{})", n.text, n.sheet, if n.markup { ", reviewer markup" } else { "" }));
        }
    }
    s
}

/// The joist size a span calls for, as a starting point (depth in,
/// what): I-joists to 21 ft, floor trusses past it.
pub(super) fn typical_floor(span: f64) -> (f64, &'static str) {
    if span <= 15.0 {
        (11.875, "TJI")
    } else if span <= 18.5 {
        (14.0, "TJI")
    } else if span <= 21.0 {
        (16.0, "TJI")
    } else {
        (18.0, "floor truss")
    }
}

/// Spans along one direction: for joists running along x (`along_x`),
/// sample rows across y; each row's supports are the bearing walls running
/// across it. Returns per row: (y, supports x sorted).
fn rows(region: [f64; 4], walls: &[&FrameWall], along_x: bool) -> Vec<(f64, Vec<f64>)> {
    let (c0, c1, s0, s1) = if along_x { (region[1], region[3], region[0], region[2]) } else { (region[0], region[2], region[1], region[3]) };
    let mut out = Vec::new();
    let step = 0.5;
    let mut c = c0 + step / 2.0;
    while c < c1 {
        let mut sup: Vec<f64> = walls.iter().filter(|w| w.runs_x != along_x && w.covers(c) && w.at > s0 - 1.0 && w.at < s1 + 1.0).map(|w| (w.at * 4.0).round() / 4.0).collect();
        sup.sort_by(f64::total_cmp);
        sup.dedup_by(|a, b| (*a - *b).abs() < 0.3);
        out.push((c, sup));
        c += step;
    }
    out
}

/// The worst span and cantilever of a direction.
fn worst(region: [f64; 4], rows: &[(f64, Vec<f64>)], along_x: bool) -> (f64, f64) {
    let (s0, s1) = if along_x { (region[0], region[2]) } else { (region[1], region[3]) };
    let mut span: f64 = 0.0;
    let mut cant: f64 = 0.0;
    for (_, sup) in rows {
        if sup.is_empty() {
            // Nothing bears across this row this way (a bump-out or a
            // balcony): it is framed the other way or on a beam.
            continue;
        }
        for w in sup.windows(2) {
            span = span.max(w[1] - w[0]);
        }
        cant = cant.max(sup[0] - s0).max(s1 - sup[sup.len() - 1]);
    }
    (span, cant)
}

/// The longest clear span of members that run along x (`along_x`) or y over
/// `region` on these walls; `None` where the walls do not hold them up from
/// end to end.
pub(super) fn clear_span(region: [f64; 4], walls: &[&FrameWall], along_x: bool) -> Option<f64> {
    let rows = rows(region, walls, along_x);
    let (span, past) = worst(region, &rows, along_x);
    let held = rows.iter().filter(|r| r.1.len() > 1).count();
    (span > 1.0 && past <= 2.0 && held * 5 >= rows.len() * 4).then_some(span)
}

/// Whether the floor of storey `k` is a slab on the ground: the foundation
/// plan's own, or the first over a foundation in a set whose engineer drew
/// the framing above and none for it.
pub(super) fn on_ground(views: &[ScanViewDto], review: &ScanReview, st: &[FrameStorey], k: usize) -> bool {
    if st[k].foundation {
        return true;
    }
    let read = read_members(views, review, st);
    k == 1 && st[0].foundation && !st[0].title.to_ascii_uppercase().contains("BASEMENT") && read.iter().any(|m| m.p.kind == "support/footing") && read.iter().any(ReadMember::is_bay) && !read.iter().any(|m| m.p.plan == format!("floor:{}", floor_name(st, k)))
}

/// Propose the structure.
pub fn propose(views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto) -> Frame {
    let mut st = storeys(views, review, facts);
    mark_bearing(&mut st);
    let h = heights(facts, st.iter().filter(|s| !s.foundation).count());
    let mut props: Vec<Proposal> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    if st.is_empty() {
        notes.push("No plan was read, so there is nothing to frame.".into());
        return Frame { storeys: st, heights: h, proposals: props, notes };
    }

    // What the set's own structural sheets show is used as drawn; only what
    // they leave out is proposed (ADR 0158).
    let read = read_members(views, review, &st);

    // 1. Footings under the lowest storey's bearing walls.
    let low = &st[0];
    let has_footings = read.iter().any(|m| m.p.kind == "support/footing");
    if has_footings {
        notes.push("The set has a foundation plan with footings; they are used as drawn and none are added.".into());
    } else {
        let ftop = h.footing_top.map(|t| format!(", top at elevation {}", ft(t))).unwrap_or_default();
        for (i, w) in low.walls.iter().filter(|w| w.bearing).enumerate() {
            let (wd, dp) = if w.thk_in >= 7.0 { FTG_CONCRETE } else { FTG_STUD };
            let (a, b) = w.line();
            let ext = wd / 24.0;
            let (a, b) = if w.runs_x { ([a[0] - ext, a[1]], [b[0] + ext, b[1]]) } else { ([a[0], a[1] - ext], [b[0], b[1] + ext]) };
            props.push(Proposal {
                key: format!("FTG{}", i + 1),
                kind: "support/footing".into(),
                confidence: 0.7,
                why: format!("Under {} ({}){ftop}. {}\" wide x {}\" deep is a typical start for this wall; the engineer sizes it for the soil and the load.", w.key, w.bears_why, num(wd), num(dp)),
                shape: FindShape::Line { a, b, width: wd / 12.0 },
                host: Some(w.id),
                props: vec![("form".into(), "continuous".into()), ("width_in".into(), num(wd)), ("depth_in".into(), num(dp)), ("size.assumed".into(), "true".into())],
                plan: "foundation".into(),
            });
        }
    }
    // Pads under posts with nothing below them.
    let mut pad = 0;
    for (k, s) in st.iter().enumerate() {
        for (pid, pkey, r) in &s.posts {
            let c = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
            let on_wall = st[..k].iter().flat_map(|b| &b.walls).any(|w| w.covers(if w.runs_x { c[0] } else { c[1] }) && (if w.runs_x { c[1] } else { c[0] } - w.at).abs() < w.thk_in / 24.0 + 0.5);
            if on_wall {
                continue;
            }
            if has_footings {
                // The engineer's plan says what is under it, or that
                // nothing is.
                let held = read.iter().filter(|m| m.p.kind == "support/footing").any(|m| {
                    let b = m.p.shape.bounds();
                    c[0] > b[0] - 0.5 && c[0] < b[2] + 0.5 && c[1] > b[1] - 0.5 && c[1] < b[3] + 0.5
                });
                if !held {
                    notes.push(format!("Post {pkey} ({}) has no footing under it on the foundation plan.", s.title));
                }
                continue;
            }
            pad += 1;
            let half = PAD.0 / 24.0;
            props.push(Proposal {
                key: format!("PAD{pad}"),
                kind: "support/footing".into(),
                confidence: 0.6,
                why: format!("Post {pkey} ({}) has no wall under it, so it comes down to a pad. {}\" square x {}\" deep is a starting size.", s.title, num(PAD.0), num(PAD.1)),
                shape: FindShape::Rect { x0: c[0] - half, y0: c[1] - half, x1: c[0] + half, y1: c[1] + half },
                host: Some(*pid),
                props: vec![("form".into(), "spread".into()), ("width_in".into(), num(PAD.0)), ("depth_in".into(), num(PAD.1)), ("size.assumed".into(), "true".into())],
                plan: "foundation".into(),
            });
        }
    }

    // 2. Floor framing for each floor above the lowest.
    let fspec = spec(facts, false, &h);
    for k in 1..st.len() {
        let region = st[k].outline;
        let name = floor_name(&st, k);
        if read.iter().any(|m| m.p.plan == format!("floor:{name}")) {
            notes.push(format!("{name}: its framing is read from the set and used as drawn."));
            continue;
        }
        if has_footings && k == 1 && st[0].foundation && !st[0].title.to_ascii_uppercase().contains("BASEMENT") && read.iter().any(ReadMember::is_bay) {
            notes.push(format!("{name}: the engineer drew the foundation and the framing above but no framing for this floor, so it is taken as a slab on grade and no joists are proposed."));
            continue;
        }
        if let Some(m) = read.iter().find(|m| m.is_bay() && m.p.prop("what").is_some_and(|w| w.contains("attic")) && covered(region, m.p.shape.bounds()) >= 0.5) {
            notes.push(format!("{name}: the attic trusses ({}) are its floor, so no joists are proposed.", m.p.key));
            continue;
        }
        let below: Vec<&FrameWall> = st[k - 1].walls.iter().filter(|w| w.bearing).collect();
        let rx = rows(region, &below, true);
        let ry = rows(region, &below, false);
        let (sx, cx) = worst(region, &rx, true);
        let (sy, cy) = worst(region, &ry, false);
        // The longest span between supports decides; what runs past the
        // last support (a bump-out, a balcony) is flagged either way.
        let score = |s: f64, _c: f64| s;
        let along_x = score(sx, cx) < score(sy, cy);
        let (rws, span, cant) = if along_x { (rx, sx, cx) } else { (ry, sy, cy) };
        let (depth, what, depth_from) = match (fspec.depth_in, fspec.what.clone()) {
            (Some(d), Some(w)) => (d, w, "from the set's notes"),
            _ => {
                let (d, w) = typical_floor(span);
                (d, w.to_string(), "typical for the span (assumed)")
            }
        };
        let spacing = fspec.spacing_in.unwrap_or(16.0);
        let floor_name = floor_name(&st, k);
        // Strips: runs of rows with the same supports.
        let mut strips: Vec<(f64, f64, Vec<f64>)> = Vec::new();
        for (c, sup) in &rws {
            match strips.last_mut() {
                Some(s) if s.2 == *sup => s.1 = c + 0.25,
                _ => strips.push((c - 0.25, c + 0.25, sup.clone())),
            }
        }
        let (r0, r1) = if along_x { (region[0], region[2]) } else { (region[1], region[3]) };
        // Bays: between consecutive supports, merged across strips.
        // (from, to, across from, across to, a wall under the from end,
        // a wall under the to end)
        let mut bays: Vec<(f64, f64, f64, f64, bool, bool)> = Vec::new();
        for (c0, c1, sup) in &strips {
            let mut stations: Vec<(f64, bool)> = Vec::new();
            if sup.first().is_none_or(|f| f - r0 > 0.5) {
                stations.push((r0, false));
            }
            stations.extend(sup.iter().map(|s| (*s, true)));
            if sup.last().is_none_or(|l| r1 - l > 0.5) {
                stations.push((r1, false));
            }
            for w in stations.windows(2) {
                let (a, b) = (w[0].0, w[1].0);
                if b - a < 1.0 {
                    continue;
                }
                match bays.iter_mut().find(|x| (x.0 - a).abs() < 0.05 && (x.1 - b).abs() < 0.05 && (x.3 - c0).abs() < 0.3) {
                    Some(x) => x.3 = *c1,
                    None => bays.push((a, b, *c0, *c1, w[0].1, w[1].1)),
                }
            }
        }
        bays.retain(|b| b.3 - b.2 >= 1.0);
        for (i, (a, b, c0, c1, sa, sb)) in bays.iter().enumerate() {
            let supported = &(*sa && *sb);
            let rect = if along_x { [*a, *c0, *b, *c1] } else { [*c0, *a, *c1, *b] };
            let len = b - a;
            let why = if *supported {
                format!("{} span {} {} between bearing walls of the storey below; this way the longest span is {} (the other way {}). {}\" {} at {}\" o.c., {}.", title_word(&plural(&what)), ft(len), facts.compass(along_x), ft(span), ft(if along_x { sy } else { sx }), num(depth), what, num(spacing), depth_from)
            } else {
                format!("Past the last bearing wall below by {}: a cantilever or a beam is needed here; the engineer decides.", ft(len))
            };
            props.push(Proposal {
                key: format!("J{}.{}", k + 1, i + 1),
                kind: if what.contains("truss") { "member/truss".into() } else { "member/beam/joist".into() },
                confidence: if *supported { 0.7 } else { 0.4 },
                why,
                shape: FindShape::Rect { x0: rect[0], y0: rect[1], x1: rect[2], y1: rect[3] },
                host: None,
                props: vec![
                    ("span".into(), if along_x { "x".into() } else { "y".into() }),
                    ("span_ft".into(), ft(len)),
                    ("depth_in".into(), num(depth)),
                    ("spacing_in".into(), num(spacing)),
                    ("what".into(), what.clone()),
                    ("supported".into(), supported.to_string()),
                ],
                plan: format!("floor:{floor_name}"),
            });
            // The beams that hold it up (ADR 0066): where an end of the bay
            // has no bearing wall under it, a beam on posts takes the
            // joists there (or they cantilever, the engineer's call).
            for (end, walled) in [(*a, *sa), (*b, *sb)] {
                if walled || c1 - c0 < 2.0 {
                    continue;
                }
                let (pa, pb) = if along_x { ([end, *c0], [end, *c1]) } else { ([*c0, end], [*c1, end]) };
                let n = props.iter().filter(|p| p.key.starts_with(&format!("B{}.", k + 1))).count() + 1;
                props.push(Proposal {
                    key: format!("B{}.{n}", k + 1),
                    kind: "member/beam".into(),
                    confidence: 0.4,
                    why: format!("The {} of J{}.{} end here with no bearing wall under them: a beam on posts carries them along this {} line, unless they cantilever past the wall before it; the engineer decides and sizes it.", plural(&what), k + 1, i + 1, ft(c1 - c0)),
                    shape: FindShape::Line { a: pa, b: pb, width: BEAM_WIDTH_FT },
                    host: None,
                    props: vec![("length_ft".into(), ft(c1 - c0)), ("what".into(), "beam".into()), ("carries".into(), format!("J{}.{}", k + 1, i + 1))],
                    plan: format!("walls:{}", st[k - 1].title),
                });
            }
        }
        if cant > 0.5 {
            notes.push(format!("{floor_name}: the floor runs {} past the bearing walls below; a cantilever or beam is needed there.", ft(cant)));
        }
        if !fspec.from.is_empty() {
            notes.push(format!("Floor framing read from {}.", fspec.from.join("; ")));
        }
    }

    // 2b. Stairs: a footing at the foot of each flight on the lowest
    // storey, stringers for every flight, and the hole each flight leaves
    // in the floor above framed with headers and trimmers.
    stairs(&st, &facts.floors(), &mut props, &mut notes);

    // 3. Headers over openings in bearing walls, with the room the
    // elevations leave above each head.
    let head_of = |id: &NodeRef| views.iter().flat_map(|v| &v.finds).find(|f| f.id == *id).and_then(|f| Some((f.prop("head_ft")?.parse::<f64>().ok()?, f.prop("elevation").unwrap_or("").to_string())));
    let mut hn = 0;
    let mut bare: Vec<String> = Vec::new();
    for (k, s) in st.iter().enumerate() {
        // An engineer's plan of these walls marks its own headers.
        let marked: Vec<&ReadMember> = read.iter().filter(|m| m.storey == k && m.p.plan.starts_with("walls:")).collect();
        // What stops a header going higher: the floor framing of the
        // storey above (its depth from the notes, else typical, plus the
        // subfloor), or the top of the wall on the top storey.
        let ceiling = match (s.floor_ft, st.get(k + 1).and_then(|u| u.floor_ft)) {
            (Some(_), Some(up)) => Some((up - (fspec.depth_in.unwrap_or(18.0) + 1.5) / 12.0, format!("the floor framing above ({}\" deep plus the subfloor, under {})", num(fspec.depth_in.unwrap_or(18.0)), ft(up)))),
            (Some(_), None) => h.wall_top.map(|t| (t, format!("the top of wall at {}", ft(t)))),
            _ => None,
        };
        for w in s.walls.iter().filter(|w| w.bearing) {
            for (oid, okey, okind, o0, o1) in &w.openings {
                if !marked.is_empty() {
                    let mid = (o0 + o1) / 2.0;
                    let c = if w.runs_x { [mid, w.at] } else { [w.at, mid] };
                    let over = marked.iter().any(|m| {
                        let b = m.p.shape.bounds();
                        m.p.host == Some(*oid) || (c[0] > b[0] - 1.0 && c[0] < b[2] + 1.0 && c[1] > b[1] - 1.0 && c[1] < b[3] + 1.0)
                    });
                    if !over {
                        bare.push(format!("{okey} ({})", ft(o1 - o0)));
                    }
                    continue;
                }
                hn += 1;
                // (room in, words for the why)
                let room: Option<(Option<f64>, String)> = match (head_of(oid), s.floor_ft, &ceiling) {
                    (Some((head, from)), Some(fl), Some((top, what))) => {
                        let r = (top - (fl + head)) * 12.0;
                        if r < 0.0 {
                            Some((None, format!(" Its head reads {} above the floor ({from}), which is above {what}; check the levels.", ft(head))))
                        } else {
                            Some((Some(r), format!(" Room for it: {}\" from the head ({} above the floor, {}) to {}.", num((r * 4.0).round() / 4.0), ft(head), from, what)))
                        }
                    }
                    (Some((head, from)), _, _) => Some((None, format!(" Its head is {} above the floor ({from}).", ft(head)))),
                    _ => None,
                };
                let concrete = w.thk_in >= 7.0;
                let (a, b) = if w.runs_x { ([*o0, w.at], [*o1, w.at]) } else { ([w.at, *o0], [w.at, *o1]) };
                let span = o1 - o0;
                props.push(Proposal {
                    key: format!("H{hn}"),
                    kind: if concrete { "member/beam/lintel".into() } else { "member/beam/header".into() },
                    confidence: 0.75,
                    why: format!("Over {okey} ({}, {}) in {} ({}), {}: a {} the engineer sizes.{}", okind.rsplit('/').next().unwrap_or(okind), ft(span), w.key, w.bears_why, s.title, if concrete { "concrete lintel" } else { "header" }, room.as_ref().map(|r| r.1.as_str()).unwrap_or(" No elevation shows its head, so the room above it is not known.")),
                    shape: FindShape::Line { a, b, width: w.thk_in / 12.0 },
                    host: Some(*oid),
                    props: {
                        let mut p = vec![("span_ft".into(), ft(span)), ("wall".into(), w.key.clone()), ("storey".into(), s.title.clone())];
                        if let Some(hd) = head_of(oid) {
                            p.push(("head_ft".into(), num(hd.0)));
                        }
                        if let Some((Some(r), _)) = &room {
                            p.push(("room_in".into(), num((r * 4.0).round() / 4.0)));
                        }
                        p
                    },
                    plan: if s.foundation { "foundation".into() } else { format!("walls:{}", s.title) },
                });
            }
        }
    }

    if !bare.is_empty() {
        notes.push(format!("The framing plan marks no header over these openings in bearing walls: {}.", bare.join(", ")));
    }

    // The floors' shapes: re-entrant corners and big openings (ASCE 7
    // Table 12.3-1 Types 2 and 3).
    for s in st.iter().filter(|s| !s.foundation) {
        let shape = if s.pieces.is_empty() { vec![s.outline] } else { s.pieces.clone() };
        let open: f64 = s.stairs.iter().map(|(_, _, r)| (r[2] - r[0]) * (r[3] - r[1])).sum();
        let words = super::pieces::shape_words(&shape, open);
        let a = super::pieces::area(&shape);
        for w in words.into_iter().filter(|w| !w.starts_with("Openings take") || open / a.max(1.0) > 0.25) {
            notes.push(format!("{}: {w}", s.title));
        }
    }

    // 4. The roof over the top storey.
    let bays = read.iter().filter(|m| m.is_bay() && m.p.plan == "roof").count();
    if bays > 0 {
        notes.push(format!("The set has a roof framing plan ({bays} bays of trusses or rafters); it is used as drawn and no ridge or rafters are added."));
        return Frame { storeys: st, heights: h, proposals: props, notes };
    }
    let top = st.last().unwrap();
    // The roof covers the top storey's bearing walls (rails and decks out).
    let o = {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for w in top.walls.iter().filter(|w| w.bearing) {
            let h = w.thk_in / 24.0;
            let (a, e) = w.line();
            b = [b[0].min(a[0].min(e[0]) - h), b[1].min(a[1].min(e[1]) - h), b[2].max(a[0].max(e[0]) + h), b[3].max(a[1].max(e[1]) + h)];
        }
        if b[0] < b[2] { b } else { top.outline }
    };
    let along_x = o[2] - o[0] >= o[3] - o[1];
    let rspec = spec(facts, true, &h);
    let pitch = h.pitch.unwrap_or(6.0);
    let mid = if along_x { (o[1] + o[3]) / 2.0 } else { (o[0] + o[2]) / 2.0 };
    let (r0, r1) = if along_x { (o[0], o[2]) } else { (o[1], o[3]) };
    let beam_note = facts.notes.iter().find(|n| n.about == "beam" && n.text.to_ascii_uppercase().contains("RIDGE"));
    let ridge_beam = h.ridge_beam_bottom.is_some() || beam_note.is_some();
    let (ra, rb) = if along_x { ([r0, mid], [r1, mid]) } else { ([mid, r0], [mid, r1]) };
    if ridge_beam {
        let depth = beam_note.and_then(|n| inches_before(&n.text, &["DEEP"]));
        let mut why = format!("A ridge beam along the long side ({} long) at the middle", ft(r1 - r0));
        if let Some(b) = h.ridge_beam_bottom {
            why.push_str(&format!("; the section marks its bottom at {}", ft(b)));
        }
        if let Some(n) = beam_note {
            why.push_str(&format!("; note \"{}\" ({}{})", n.text, n.sheet, if n.markup { ", reviewer markup" } else { "" }));
        }
        why.push_str(". It bears on the gable walls; posts under any splice are the engineer's call.");
        let mut p = vec![("length_ft".to_string(), ft(r1 - r0))];
        if let Some(d) = depth {
            p.push(("depth_in".into(), num(d)));
        }
        let u = beam_note.map(|n| n.text.to_ascii_uppercase()).unwrap_or_default();
        if u.contains("GLB") || u.contains("GLULAM") {
            p.push(("material".into(), "glulam".into()));
        }
        props.push(Proposal { key: "RB1".into(), kind: "system/beam".into(), confidence: 0.75, why, shape: FindShape::Line { a: ra, b: rb, width: 0.5 }, host: None, props: p, plan: "roof".into() });
    } else {
        notes.push("No ridge beam is shown; the rafters meet at a ridge board (rafters tied by ceiling joists or a structural ridge is the engineer's call).".into());
    }
    let (rdepth, rwhat, rfrom) = match (rspec.depth_in, rspec.what.clone()) {
        (Some(d), Some(w)) => (d, w, "from the set's notes"),
        _ => (if (o[3] - o[1]).min(o[2] - o[0]) / 2.0 > 14.0 { 11.875 } else { 9.25 }, "joist".to_string(), "typical (assumed)"),
    };
    let rspacing = rspec.spacing_in.unwrap_or(24.0);
    // Overhangs: what a person typed on a rafter bay, else typical.
    let typed = |name: &str| {
        views.iter().filter(|v| super::is_layout(&v.title)).flat_map(|v| &v.finds).filter(|f| f.key == "R1" || f.key == "R2").find_map(|f| review.finds.iter().find(|p| p.id == f.id).and_then(|p| p.value(name)).and_then(length_ft))
    };
    let (eave, eave_said) = typed("eave_ft").map(|v| (v, true)).unwrap_or((OVERHANG_FT, false));
    let (rake, rake_said) = typed("rake_ft").map(|v| (v, true)).unwrap_or((OVERHANG_FT, false));
    let run = (if along_x { o[3] - o[1] } else { o[2] - o[0] }) / 2.0 + eave;
    let slope_len = run * (1.0 + (pitch / 12.0).powi(2)).sqrt();
    let said = |v: f64, by: bool| format!("{}{}", ft(v), if by { " as you set it" } else { ", assumed" });
    for (i, (c0, c1)) in [(if along_x { o[1] } else { o[0] } - eave, mid), (mid, if along_x { o[3] } else { o[2] } + eave)].into_iter().enumerate() {
        let rect = if along_x { [o[0] - rake, c0, o[2] + rake, c1] } else { [c0, o[1] - rake, c1, o[3] + rake] };
        props.push(Proposal {
            key: format!("R{}", i + 1),
            kind: if rwhat.contains("truss") { "member/truss".into() } else { "member/beam/rafter".into() },
            confidence: 0.65,
            why: format!(
                "Rafters from the {} to the eave at {}:12 ({} along the slope; eave overhang {}, rake overhang {}). {}\" {} at {}\" o.c., {}.",
                if ridge_beam { "ridge beam" } else { "ridge" },
                num(pitch),
                ft(slope_len),
                said(eave, eave_said),
                said(rake, rake_said),
                num(rdepth),
                if rwhat == "joist" { "rafters" } else { &rwhat },
                num(rspacing),
                rfrom
            ),
            shape: FindShape::Rect { x0: rect[0], y0: rect[1], x1: rect[2], y1: rect[3] },
            host: None,
            props: vec![
                ("span".into(), if along_x { "y".into() } else { "x".into() }),
                ("pitch".into(), num(pitch)),
                ("depth_in".into(), num(rdepth)),
                ("spacing_in".into(), num(rspacing)),
                ("what".into(), rwhat.clone()),
                ("eave_ft".into(), num(eave)),
                ("rake_ft".into(), num(rake)),
                // Which way it climbs to the ridge: the first bay up toward
                // its far side, the second toward its near side.
                ("rise".into(), if i == 0 { "+".into() } else { "-".into() }),
            ],
            plan: "roof".into(),
        });
    }
    // Other roofs the elevations show: a tower's own gable, a part of the
    // roof at another pitch.
    let planes = roof_planes(facts, o, pitch);
    for (k, pl) in planes.iter().enumerate() {
        let [x0, y0, x1, y1] = pl.rect;
        let along = match &pl.along {
            Some(f) => format!("its walls rise to its eave on the {}, which sets how far it runs", f.to_lowercase()),
            None => "how far it runs the other way is not shown, so it is drawn the full length: drag its sides to where it stops".to_string(),
        };
        props.push(Proposal {
            key: format!("R{}", k + 3),
            kind: if rwhat.contains("truss") { "member/truss".into() } else { "member/beam/rafter".into() },
            confidence: 0.55,
            why: format!(
                "A roof at {}:12, not the main {}:12: seen on the {} from {} up to {}. Placed across the plan where those elevations draw it; {}. {}\" {} at {}\" o.c. like the main roof until the engineer says otherwise.",
                num(pl.pitch),
                num(pitch),
                pl.seen_on.join(" and the ").to_lowercase(),
                ft(pl.low),
                ft(pl.high),
                along,
                num(rdepth),
                if rwhat == "joist" { "rafters" } else { &rwhat },
                num(rspacing),
            ),
            shape: FindShape::Rect { x0, y0, x1, y1 },
            host: None,
            props: vec![
                ("span".into(), if pl.slope_x { "x".into() } else { "y".into() }),
                ("pitch".into(), num(pl.pitch)),
                ("depth_in".into(), num(rdepth)),
                ("spacing_in".into(), num(rspacing)),
                ("what".into(), rwhat.clone()),
                ("high_ft".into(), num(pl.high)),
                ("low_ft".into(), num(pl.low)),
            ],
            plan: "roof".into(),
        });
    }
    if !planes.is_empty() {
        notes.push(format!(
            "The elevations show {} roof{} besides the main {}:12 one ({}): each is its own piece on the roof plan to check, resize or split.",
            planes.len(),
            if planes.len() == 1 { "" } else { "s" },
            num(pitch),
            planes.iter().enumerate().map(|(k, p)| format!("R{} at {}:12", k + 3, num(p.pitch))).collect::<Vec<_>>().join(", ")
        ));
    }
    if !rspec.from.is_empty() {
        notes.push(format!("Roof framing read from {}.", rspec.from.join("; ")));
    }
    Frame { storeys: st, heights: h, proposals: props, notes }
}

/// A roof seen on the elevations that is not the main roof.
#[derive(Debug, Clone, PartialEq)]
pub struct RoofPlane {
    /// In plan, ft.
    pub rect: [f64; 4],
    pub pitch: f64,
    pub low: f64,
    pub high: f64,
    /// The roof slopes along x (its rafters run along x).
    pub slope_x: bool,
    pub seen_on: Vec<String>,
    /// The elevation that showed how far it runs, when one did.
    pub along: Option<String>,
}

/// Which side of the plan (as drawn) a face is on when north points
/// `north` degrees clockwise from up: 0 top, 1 right, 2 bottom, 3 left.
pub fn side_of(face: char, north: u16) -> u8 {
    let f: u16 = match face {
        'N' => 0,
        'E' => 1,
        'S' => 2,
        _ => 3,
    };
    ((f + north / 90) % 4) as u8
}

/// Where a fraction across a face (0 at the left as seen from outside)
/// lands in plan: (along x?, coordinate). Seen from outside the right
/// side, its left is the plan's bottom, and so on round.
pub fn across_face(side: u8, f: f64, o: [f64; 4]) -> (bool, f64) {
    let (w, h) = (o[2] - o[0], o[3] - o[1]);
    match side {
        0 => (true, o[2] - f * w),
        1 => (false, o[1] + f * h),
        2 => (true, o[0] + f * w),
        _ => (false, o[3] - f * h),
    }
}

/// The roofs the elevations show besides the main one (`main` pitch over
/// outline `o`): the slopes seen, grouped by pitch and height, placed
/// across the plan where the elevation draws them, and along it where a
/// face at right angles shows walls rising to their eave (else the full
/// length). The main roof is the main pitch seen with no such walls.
pub fn roof_planes(facts: &SetFactsDto, o: [f64; 4], main: f64) -> Vec<RoofPlane> {
    let mut groups: Vec<Vec<&super::RoofSeenDto>> = Vec::new();
    for r in &facts.roofs {
        match groups.iter_mut().find(|g| (g[0].pitch - r.pitch).abs() < 0.6 && (g[0].high - r.high).abs() < 1.5) {
            Some(g) => g.push(r),
            None => groups.push(vec![r]),
        }
    }
    let mut out = Vec::new();
    for g in groups {
        let along = g.iter().find_map(|r| r.along);
        if (g[0].pitch - main).abs() < 0.6 && along.is_none() {
            continue;
        }
        let (mut lo, mut hi, mut on_x) = (f64::MAX, f64::MIN, None);
        for r in &g {
            let side = side_of(r.face, facts.north_deg);
            let (ax, a) = across_face(side, r.from, o);
            let (_, b) = across_face(side, r.to, o);
            on_x.get_or_insert(ax);
            if on_x == Some(ax) {
                lo = lo.min(a.min(b));
                hi = hi.max(a.max(b));
            }
        }
        let Some(on_x) = on_x else { continue };
        let (alo, ahi) = match along {
            Some((c, f0, f1)) => {
                let side = side_of(c, facts.north_deg);
                let (_, a) = across_face(side, f0, o);
                let (_, b) = across_face(side, f1, o);
                (a.min(b), a.max(b))
            }
            None => if on_x { (o[1], o[3]) } else { (o[0], o[2]) },
        };
        if hi - lo < 1.0 || ahi - alo < 1.0 {
            continue;
        }
        let rect = if on_x { [lo, alo, hi, ahi] } else { [alo, lo, ahi, hi] };
        let mut seen_on: Vec<String> = g.iter().map(|r| r.seen_on.clone()).collect();
        seen_on.dedup();
        out.push(RoofPlane {
            rect,
            pitch: g[0].pitch,
            low: g.iter().map(|r| r.low).fold(f64::MAX, f64::min),
            high: g.iter().map(|r| r.high).fold(f64::MIN, f64::max),
            slope_x: on_x,
            seen_on,
            along: along.map(|(c, _, _)| format!("{} ELEVATION", match c { 'N' => "NORTH", 'S' => "SOUTH", 'E' => "EAST", _ => "WEST" })),
        });
    }
    out
}

/// Riser height a stair is laid out to, in (IRC R311.7.5.1 allows 7 3/4).
const RISER_IN: f64 = 7.75;

/// A flight: which way it climbs (along x?), its run's ends, its width's
/// ends.
fn flight(r: [f64; 4]) -> (bool, f64, f64, f64, f64) {
    // Treads are the short way across a flight; a run longer than it is
    // wide climbs along its long side, a square one along x.
    let (w, l) = (r[2] - r[0], r[3] - r[1]);
    if w >= l { (true, r[0], r[2], r[1], r[3]) } else { (false, r[1], r[3], r[0], r[2]) }
}

/// The name a storey's framing plan goes by.
/// Each joist, truss or rafter of a bay as a single line, the way framing
/// plans draw them: running along x (`span_x`) or y, `spacing_in` apart,
/// the first and last on the bay's edges. At most 400.
pub fn member_lines(r: [f64; 4], span_x: bool, spacing_in: f64) -> Vec<([f64; 2], [f64; 2])> {
    let s = (spacing_in / 12.0).max(0.25);
    let (lo, hi) = if span_x { (r[1], r[3]) } else { (r[0], r[2]) };
    let n = (((hi - lo) / s).floor() as usize).min(399);
    let mut at: Vec<f64> = (0..=n).map(|i| lo + i as f64 * s).collect();
    if hi - at.last().copied().unwrap_or(lo) > 0.05 {
        at.push(hi);
    }
    at.into_iter().map(|v| if span_x { ([r[0], v], [r[2], v]) } else { ([v, r[1]], [v, r[3]]) }).collect()
}

/// Which plan view's framing-above a proposal belongs to: the storey whose
/// walls carry it. A plan read as a structural plan shows its own walls,
/// the headers in them and the floor (or roof) framing they hold up: the
/// main floor plan is the second floor framing plan, the top plan is the
/// roof framing plan. `None` for footings (the foundation plan, under the
/// lowest).
pub fn carried_by(st: &[FrameStorey], plan: &str) -> Option<usize> {
    if plan == "roof" {
        return st.len().checked_sub(1);
    }
    if let Some(t) = plan.strip_prefix("walls:") {
        return st.iter().position(|s| s.title == t);
    }
    if let Some(t) = plan.strip_prefix("floor:") {
        return (1..st.len()).find(|&k| floor_name(st, k) == t).map(|k| k - 1);
    }
    None
}

/// A beam's width on plan, ft (a 5 1/4" glulam or 3-ply).
pub const BEAM_WIDTH_FT: f64 = 5.25 / 12.0;

/// The starting props of framing a person draws on a plan (ADR 0066):
/// members span the short way of the bay, at typical spacing and depth
/// for their kind, rafters and roof trusses at the set's pitch. `plan` is
/// last, so it is the one read.
pub fn drawn_framing(kind: &str, plan: &str, shape: &FindShape, pitch: f64) -> Vec<(String, String)> {
    let roof = plan == "roof";
    let mut p: Vec<(String, String)> = Vec::new();
    match shape {
        FindShape::Rect { x0, y0, x1, y1 } => {
            let (dx, dy) = ((x1 - x0).abs(), (y1 - y0).abs());
            let along_x = dx <= dy;
            let (what, spacing, depth) = if kind.contains("truss") {
                if roof { ("truss", 24.0, 3.5) } else { ("floor truss", 19.2, 18.0) }
            } else if kind.contains("rafter") {
                ("joist", 24.0, 9.25)
            } else {
                ("joist", 16.0, 11.875)
            };
            p.push(("span".into(), if along_x { "x".into() } else { "y".into() }));
            p.push(("span_ft".into(), ft(if along_x { dx } else { dy })));
            p.push(("depth_in".into(), num(depth)));
            p.push(("spacing_in".into(), num(spacing)));
            p.push(("what".into(), what.into()));
            if roof || kind.contains("rafter") {
                p.push(("pitch".into(), num(pitch)));
                p.push(("rise".into(), "+".into()));
            }
        }
        FindShape::Line { a, b, .. } => {
            p.push(("length_ft".into(), ft(((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt())));
            p.push(("what".into(), "beam".into()));
        }
    }
    p.push(("plan".into(), plan.into()));
    p
}

pub fn floor_name(st: &[FrameStorey], k: usize) -> String {
    if st[k].title.is_empty() { format!("Storey {}", k + 1) } else { st[k].title.clone() }
}

fn stairs(st: &[FrameStorey], all_floors: &[f64], props: &mut Vec<Proposal>, notes: &mut Vec<String>) {
    let mut sn = 0;
    for (k, s) in st.iter().enumerate() {
        let floor = s.floor_ft;
        // The floor it climbs to: the next storey's, else the next finish
        // floor the set marks (a loft no plan shows).
        let next = st.get(k + 1).and_then(|n| n.floor_ft).or_else(|| floor.and_then(|f| all_floors.iter().copied().find(|x| *x > f + 2.0)));
        let rise = floor.zip(next).map(|(a, b)| b - a).filter(|r| *r > 2.0);
        for (sid, skey, r) in &s.stairs {
            // The top plan shows the flight from below coming up through its
            // floor: that is the same flight, not one more.
            if k > 0 && k + 1 == st.len() && next.is_none() && st[k - 1].stairs.iter().any(|(_, _, b)| covered(*r, *b) >= 0.5) {
                continue;
            }
            sn += 1;
            let (along_x, a, b, c0, c1) = flight(*r);
            let width = c1 - c0;
            // Where it starts: toward the middle of the plan (a flight
            // usually climbs to a landing against an outside wall).
            let mid = if along_x { (s.outline[0] + s.outline[2]) / 2.0 } else { (s.outline[1] + s.outline[3]) / 2.0 };
            let foot_at_a = (a - mid).abs() < (b - mid).abs();
            let foot = if foot_at_a { a } else { b };
            let risers = rise.map(|r| (r * 12.0 / RISER_IN).ceil());
            let count = if width <= 3.0 + 1e-6 { 3 } else { 4 };
            let rise_words = match (rise, risers) {
                (Some(r), Some(n)) => format!("{} floor to floor is {} risers at {}\" or less", ft(r), num(n), num((r * 12.0 / n * 100.0).round() / 100.0)),
                _ => "the floor-to-floor rise is not read, so the riser count is the engineer's".into(),
            };
            // Treads 10" deep; the flight climbs one riser more than it has
            // treads, never more than floor to floor.
            let slope_len = {
                let run = b - a;
                let treads = (run * 12.0 / 10.0).round().max(1.0);
                let up = ((treads + 1.0) * RISER_IN / 12.0).min(rise.unwrap_or(f64::MAX));
                run.hypot(up)
            };
            let ends = |x: f64| if along_x { ([x, c0], [x, c1]) } else { ([c0, x], [c1, x]) };
            props.push(Proposal {
                key: format!("STR{sn}"),
                kind: "member/beam/stringer".into(),
                confidence: 0.6,
                why: format!(
                    "Stair {skey} on {} is {} wide: {count} stringers about {} along the slope; {rise_words}. 2x12 stringers (or LVL past about 12 ft) bear on the floor at the foot and hang from a header at the top.",
                    s.title,
                    ft(width),
                    ft(slope_len)
                ),
                shape: FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] },
                host: Some(*sid),
                props: vec![
                    ("count".into(), count.to_string()),
                    ("climbs".into(), if along_x { "x".into() } else { "y".into() }),
                    ("foot".into(), if foot_at_a { "start".into() } else { "end".into() }),
                    ("width_ft".into(), ft(width)),
                    ("length_ft".into(), ft(slope_len)),
                    ("run".into(), num(b - a)),
                    ("rise".into(), rise.map(num).unwrap_or_default()),
                    ("risers".into(), risers.map(num).unwrap_or_default()),
                    ("what".into(), "2x12 stringers".into()),
                    ("size.assumed".into(), "true".into()),
                ],
                // Drawn with the floor it climbs to (where its header is),
                // or its own floor's framing on the top storey.
                plan: match (st.get(k + 1), k) {
                    (Some(_), _) => format!("floor:{}", floor_name(st, k + 1)),
                    (None, 0) => "foundation".into(),
                    (None, _) => format!("floor:{}", floor_name(st, k)),
                },
            });
            // The foot of a flight on the lowest storey bears on the slab:
            // a thickened footing under it.
            if k == 0 {
                let (fa, fb) = ends(foot);
                let ext = 1.0;
                let (fa, fb) = if along_x { ([fa[0], fa[1] - ext], [fb[0], fb[1] + ext]) } else { ([fa[0] - ext, fa[1]], [fb[0] + ext, fb[1]]) };
                props.push(Proposal {
                    key: format!("FTG-S{sn}"),
                    kind: "support/footing".into(),
                    confidence: 0.55,
                    why: format!(
                        "The foot of stair {skey} ({}) bears here: a thickened slab or footing across its {} width, 24\" x 12\" to start. Which end is the foot is read from the plan's layout (it climbs toward the outside wall); move it if the stair runs the other way.",
                        s.title,
                        ft(width)
                    ),
                    shape: FindShape::Line { a: fa, b: fb, width: 2.0 },
                    host: Some(*sid),
                    props: vec![("form".into(), "continuous".into()), ("width_in".into(), "24".into()), ("depth_in".into(), "12".into()), ("size.assumed".into(), "true".into()), ("stair".into(), skey.clone())],
                    plan: "foundation".into(),
                });
            }
            // The floor it climbs to has a hole: headers across the joists at
            // its ends, trimmers along its sides.
            if let Some(up) = st.get(k + 1) {
                let top = if foot_at_a { b } else { a };
                let (ha, hb) = ends(top);
                props.push(Proposal {
                    key: format!("SH{sn}"),
                    kind: "member/beam/header".into(),
                    confidence: 0.55,
                    why: format!("Stair {skey} comes up through {}: a header across the opening at the top of the flight carries the cut joists and hangs the stringers ({}).", up.title, ft(width)),
                    shape: FindShape::Line { a: ha, b: hb, width: 0.5 },
                    host: Some(*sid),
                    props: vec![("span_ft".into(), ft(width)), ("storey".into(), up.title.clone()), ("what".into(), "stair opening header (doubled)".into())],
                    plan: format!("floor:{}", floor_name(st, k + 1)),
                });
                for (i, c) in [c0, c1].into_iter().enumerate() {
                    let (ta, tb) = if along_x { ([a, c], [b, c]) } else { ([c, a], [c, b]) };
                    props.push(Proposal {
                        key: format!("ST{sn}.{}", i + 1),
                        kind: "member/beam/joist".into(),
                        confidence: 0.5,
                        why: format!("A doubled trimmer joist along the side of the stair opening in {}, carrying the header.", up.title),
                        shape: FindShape::Line { a: ta, b: tb, width: 0.25 },
                        host: Some(*sid),
                        props: vec![("span_ft".into(), ft(b - a)), ("what".into(), "trimmer (doubled joist)".into())],
                        plan: format!("floor:{}", floor_name(st, k + 1)),
                    });
                }
            }
        }
    }
    if sn == 0 {
        notes.push("No stair was read on the plans (no runs of treads); add stair footings and framing by hand if the set has one.".into());
    }
}

fn title_word(w: &str) -> String {
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn plural(what: &str) -> String {
    if what.contains("truss") { "trusses".into() } else { "joists".into() }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;
    use crate::scan::{FindDto, LevelDto, NoteDto};

    pub(crate) fn n(i: u128) -> NodeRef {
        NodeRef::new(54, i)
    }

    pub(crate) fn wall(i: u128, key: &str, a: [f64; 2], b: [f64; 2], thk: f64, ext: bool) -> FindDto {
        FindDto {
            id: n(i),
            key: key.into(),
            proposed: "wall".into(),
            confidence: 0.8,
            why: String::new(),
            shape: FindShape::Line { a, b, width: thk / 12.0 },
            host: None,
            props: vec![("thickness_in".into(), num(thk)), ("exterior".into(), ext.to_string())],
            made: None,
        }
    }

    pub(crate) fn view(title: &str, size: [f64; 2], offset: [f64; 2], finds: Vec<FindDto>) -> ScanViewDto {
        ScanViewDto { id: n(9000 + title.len() as u128), sheet: "A1".into(), page: 1, title: title.into(), scale_text: String::new(), source: "cad".into(), size, notes: vec![], lines: vec![], finds, offset, file: String::new() }
    }

    /// A 40 x 30 ft two storey box: 12" ICF outside, an interior 12" wall
    /// at x = 16 on the main floor, a door in the south wall, and the
    /// second floor drawn 4 ft to the left on its sheet.
    pub(crate) fn set() -> (Vec<ScanViewDto>, SetFactsDto) {
        let box_walls = |base: u128, dx: f64| {
            vec![
                wall(base + 1, "W1", [0.5 + dx, 0.5], [39.5 + dx, 0.5], 12.0, true),
                wall(base + 2, "W2", [0.5 + dx, 29.5], [39.5 + dx, 29.5], 12.0, true),
                wall(base + 3, "W3", [0.5 + dx, 0.5], [0.5 + dx, 29.5], 12.0, true),
                wall(base + 4, "W4", [39.5 + dx, 0.5], [39.5 + dx, 29.5], 12.0, true),
            ]
        };
        let mut main = box_walls(100, 0.0);
        main.push(wall(105, "W5", [16.0, 0.5], [16.0, 29.5], 12.0, false));
        main.push(FindDto { id: n(106), key: "W1.O1".into(), proposed: "filler/door".into(), confidence: 0.8, why: String::new(), shape: FindShape::Line { a: [5.0, 0.5], b: [8.0, 0.5], width: 1.0 }, host: Some(n(101)), props: vec![], made: None });
        let second = box_walls(200, 4.0);
        let facts = SetFactsDto {
            levels: vec![
                LevelDto { name: "T.O. FOOTING".into(), elev_ft: 98.0, seen: 3 },
                LevelDto { name: "FINISH FLOOR".into(), elev_ft: 100.0, seen: 3 },
                LevelDto { name: "FINISH FLOOR".into(), elev_ft: 111.0, seen: 3 },
                LevelDto { name: "T.O. ICF".into(), elev_ft: 116.0, seen: 3 },
                LevelDto { name: "B.O. BEAM".into(), elev_ft: 127.0 + 11.0 / 12.0, seen: 2 },
            ],
            pitches: vec![(10.0, 8), (6.0, 6)],
            notes: vec![
                NoteDto { text: "19.2\" o.c.".into(), sheet: "Page 5".into(), about: "joist".into(), markup: false, elev_ft: Some(110.2) },
                NoteDto { text: "12\" tji at 24\" o.c.".into(), sheet: "Page 5".into(), about: "joist".into(), markup: false, elev_ft: Some(129.0) },
                NoteDto { text: "18\" floor truss - 1.5\" gypcrete".into(), sheet: "Page 2".into(), about: "truss".into(), markup: true, elev_ft: None },
                NoteDto { text: "42ft glb ridge beam 30\" deep".into(), sheet: "Page 2".into(), about: "beam".into(), markup: true, elev_ft: None },
            ],
            north_deg: 0,
            roofs: vec![],
        };
        (vec![view("MAIN FLOOR PLAN", [40.0, 30.0], [0.0, 0.0], main), view("SECOND FLOOR PLAN", [40.0, 30.0], [-4.0, 0.0], second)], facts)
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use super::tests_support::*;

    #[test]
    fn the_set_frames_like_an_engineer_would_start() {
        let (views, facts) = set();
        let f = propose(&views, &ScanReview::default(), &facts);
        // Heights from the levels.
        assert_eq!(f.heights.floors, vec![100.0, 111.0]);
        assert_eq!(f.heights.wall_top, Some(116.0));
        assert_eq!(f.heights.footing_top, Some(98.0));
        assert_eq!(f.storeys[1].floor_ft, Some(111.0));
        // The second floor lines up over the main floor.
        assert!((f.storeys[1].outline[0] - f.storeys[0].outline[0]).abs() < 1.0, "{:?}", f.storeys[1].outline);
        // Footings under all five ICF walls, none under nothing.
        let ftg: Vec<&Proposal> = f.proposals.iter().filter(|p| p.key.starts_with("FTG")).collect();
        assert_eq!(ftg.len(), 5);
        assert!(ftg.iter().all(|p| p.prop("width_in") == Some("24")));
        // The floor spans north-south (29 ft) rather than east-west, where
        // the interior wall splits 39 ft into 15.5 and 23.5 ft: 23.5 is
        // shorter than 29, so it runs east-west.
        let joists: Vec<&Proposal> = f.proposals.iter().filter(|p| p.key.starts_with("J2.")).collect();
        assert_eq!(joists.len(), 2, "{joists:#?}");
        assert!(joists.iter().all(|p| p.prop("span") == Some("x")));
        assert!(joists.iter().all(|p| p.kind == "member/truss" && p.prop("depth_in") == Some("18") && p.prop("spacing_in") == Some("19.2")));
        // A lintel over the door in the ICF wall.
        let h = f.proposals.iter().find(|p| p.key == "H1").unwrap();
        assert_eq!(h.kind, "member/beam/lintel");
        assert_eq!(h.host, Some(n(106)));
        // Ridge beam, rafters from the roof note at 10:12.
        let rb = f.proposals.iter().find(|p| p.key == "RB1").unwrap();
        assert_eq!(rb.prop("depth_in"), Some("30"));
        assert_eq!(rb.prop("material"), Some("glulam"));
        let r = f.proposals.iter().find(|p| p.key == "R1").unwrap();
        assert_eq!((r.prop("pitch"), r.prop("depth_in"), r.prop("spacing_in"), r.prop("what")), (Some("10"), Some("12"), Some("24"), Some("TJI")));
    }

    #[test]
    fn a_rejected_wall_does_not_bear() {
        let (views, facts) = set();
        let mut review = ScanReview::default();
        review.finds.push(crate::scan::FindPick::new(n(105), Status::Rejected, "wall"));
        let f = propose(&views, &review, &facts);
        assert_eq!(f.proposals.iter().filter(|p| p.key.starts_with("FTG")).count(), 4);
        // Without the interior wall the floor spans the short way.
        assert!(f.proposals.iter().filter(|p| p.key.starts_with("J2.")).all(|p| p.prop("span") == Some("y")));
    }

    /// aj 2026-12-14: the elevations show roofs at another pitch (a
    /// tower's gable, part of the roof at 6:12); each becomes its own
    /// roof piece where the elevations draw it.
    #[test]
    fn other_roofs_on_the_elevations_become_their_own_pieces() {
        use crate::scan::RoofSeenDto;
        let (views, mut facts) = set();
        let roof = |face: char, from: f64, to: f64, pitch: f64, low: f64, high: f64, along: Option<(char, f64, f64)>| RoofSeenDto { face, seen_on: format!("{face} ELEVATION (Page 3)"), from, to, pitch, low, high, along };
        facts.roofs = vec![
            // The main gable at 10:12 on both ends: the main roof.
            roof('E', 0.0, 0.5, 10.0, 116.5, 131.0, None),
            roof('E', 0.5, 1.0, 10.0, 116.5, 131.0, None),
            // A tower's 6:12 gable over the left third of the east face,
            // its walls rising to its eave over the north fifth.
            roof('E', 0.0, 0.17, 6.0, 132.5, 137.5, Some(('N', 0.8, 1.0))),
            roof('E', 0.17, 0.34, 6.0, 132.5, 137.5, Some(('N', 0.8, 1.0))),
        ];
        let fr = propose(&views, &ScanReview::default(), &facts);
        let r3 = fr.proposals.iter().find(|p| p.key == "R3").expect("the tower's roof");
        assert_eq!(r3.prop("pitch"), Some("6"));
        assert!(fr.proposals.iter().all(|p| p.key != "R4"), "the main 10:12 is not a second roof");
        // North up: seen from the east, its left is south, so the tower
        // sits at the plan's bottom; the north face's right fifth is west.
        let b = r3.shape.bounds();
        let top = fr.storeys.last().unwrap().outline;
        assert!(b[3] < (top[1] + top[3]) / 2.0 + 0.5, "{b:?} in {top:?}");
        assert!(b[0] < top[0] + 1.0 && b[2] < (top[0] + top[2]) / 2.0, "{b:?} in {top:?}");
        assert!(b[2] - b[0] < (top[2] - top[0]) * 0.4, "{b:?}");
        assert!(fr.notes.iter().any(|n| n.contains("R3 at 6:12")), "{:?}", fr.notes);
    }
}
