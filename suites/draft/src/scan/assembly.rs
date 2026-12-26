//! What an added floor or roof is made of (ADR 0201).
//!
//! A person drags a floor or a roof on a plan; its members follow. This says
//! which assembly of the library it is, which way its members run, how deep
//! and how far apart, from what the set says: its bearing walls, its framing
//! notes, its roof pitch. It is worked out from the shape as it is now each
//! time it is asked, for the plan and for the model alike, so nothing falls
//! behind when a side is dragged. What a person says instead is kept on the
//! find's pick and wins.

use std::collections::BTreeMap;

use ses_ports::NodeRef;

use super::fields::MADE_OF;
use super::{FindDto, FindPick, FindShape, ScanReview, ScanViewDto, SetFactsDto, Status, frame, is_layout, pieces};

pub const JOISTS: &str = "floor/wood-joists";
pub const SLAB: &str = "floor/concrete-slab-6";
pub const TRUSSES: &str = "roof/gable-trusses";
pub const RAFTERS: &str = "roof/gable-rafters";

/// A pick's value: the axis members run along (`x` or `y`) over the way
/// they would.
pub const RUN: &str = "members_run";

/// Depth of the floor sheathing over the joists, in (23/32").
const DECK_IN: f64 = 0.71875;

/// One piece of an added floor or roof, with what fills it.
#[derive(Clone, Debug, PartialEq)]
pub struct Filled {
    /// On plan in the set's frame, ft.
    pub at: [f64; 4],
    pub roof: bool,
    /// The library's assembly.
    pub proto: String,
    /// Its values that are not the assembly's own.
    pub values: Vec<(String, String)>,
    /// Its members run along x.
    pub run_x: bool,
    /// How far apart they are; `None`: nothing to draw one by one.
    pub spacing_in: Option<f64>,
    /// How deep a floor's joists are.
    pub depth_in: Option<f64>,
    /// The storey it is on, from the lowest.
    pub storey: usize,
    /// How far its top (a floor) or its underside (a roof) is above that
    /// storey's floor, where a person gave its elevation.
    pub up_ft: Option<f64>,
    /// What was chosen and why, for the panel.
    pub why: String,
}

impl Filled {
    /// The assembly's `along` for an outline `size` big: a floor's joists
    /// run along it, a roof's ridge does.
    pub fn along(&self, size: [f64; 2]) -> &'static str {
        let along_x = self.run_x != self.roof;
        if along_x == (size[0] >= size[1]) { "longer" } else { "shorter" }
    }
}

fn said<'a>(f: &'a FindDto, p: &'a FindPick, key: &str) -> Option<&'a str> {
    p.value(key).or_else(|| f.prop(key)).map(str::trim).filter(|v| !v.is_empty())
}

fn number(f: &FindDto, p: &FindPick, key: &str) -> Option<f64> {
    said(f, p, key)?.parse().ok().filter(|v: &f64| *v > 0.0)
}

fn inches(v: f64) -> String {
    format!("{}\"", (v * 1000.0).round() / 1000.0)
}

/// Whether a find is a floor or a roof that is filled: one a person added,
/// or a read one they said what it is made of.
pub fn fills(f: &FindDto, p: &FindPick) -> bool {
    matches!(p.kind.as_str(), "floor" | "roof") && p.status != Status::Rejected && matches!(f.shape, FindShape::Rect { .. }) && (f.prop("added") == Some("true") || p.value(MADE_OF).is_some())
}

/// A member as a line on plan, end to end, ft.
pub type Mark = ([f64; 2], [f64; 2]);

/// How far apart a wall's studs are, in, where nothing says.
const STUDS_IN: f64 = 16.0;

/// The members to draw on `view` for what a person added there, by find, in
/// the view's own frame: each joist, truss and rafter as a line, each stud
/// as a tick across its wall.
pub fn marks(view: &ScanViewDto, review: &ScanReview, filled: &BTreeMap<NodeRef, Vec<Filled>>) -> BTreeMap<NodeRef, Vec<Mark>> {
    let mut out = BTreeMap::new();
    for f in &view.finds {
        let Some(p) = review.finds.iter().find(|p| p.id == f.id) else { continue };
        if let Some(pieces) = filled.get(&f.id) {
            let off = view.offset;
            let of = |x: &Filled| x.spacing_in.map(|s| frame::member_lines([x.at[0] - off[0], x.at[1] - off[1], x.at[2] - off[0], x.at[3] - off[1]], x.run_x, s)).unwrap_or_default();
            out.insert(f.id, pieces.iter().flat_map(of).collect());
        } else if p.kind == "wall" && p.status != Status::Rejected && f.prop("added") == Some("true") {
            let FindShape::Line { a, b, width } = p.moved.clone().unwrap_or_else(|| f.shape.clone()) else { continue };
            let long = (b[0] - a[0]).hypot(b[1] - a[1]);
            // A thicker one is concrete, and has none.
            if width * 12.0 > 7.5 || long < 0.5 {
                continue;
            }
            let step = number(f, p, "stud_spacing_in").unwrap_or(STUDS_IN).max(4.0) / 12.0;
            let d = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
            let tick = |s: f64| {
                let c = [a[0] + d[0] * s, a[1] + d[1] * s];
                let half = width / 2.0;
                ([c[0] - d[1] * half, c[1] + d[0] * half], [c[0] + d[1] * half, c[1] - d[0] * half])
            };
            let n = ((long / step) as usize).min(399);
            out.insert(f.id, (0..=n).map(|i| tick(i as f64 * step)).chain([tick(long)]).collect());
        }
    }
    out
}

/// The size a joist or a rafter this deep is called by: sawn lumber, else
/// the I-joist no shallower.
fn size_of(depth_in: f64) -> (String, f64) {
    let sawn = [(5.5, "2x6"), (7.25, "2x8"), (9.25, "2x10"), (11.25, "2x12")];
    if let Some((d, w)) = sawn.iter().find(|(d, _)| (d - depth_in).abs() < 0.13) {
        return (format!("{w} DF-L No. 2"), *d);
    }
    let i = [(9.5, "9 1/2"), (11.875, "11 7/8"), (14.0, "14"), (16.0, "16")];
    let (d, w) = i.iter().find(|(d, _)| *d >= depth_in - 0.1).unwrap_or(&i[3]);
    (format!("{w}\" TJI 210"), *d)
}

/// The share of `a` that `bs` cover.
fn covered(a: [f64; 4], bs: &[[f64; 4]]) -> f64 {
    let on = |b: &[f64; 4]| (a[2].min(b[2]) - a[0].max(b[0])).max(0.0) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    bs.iter().map(on).sum::<f64>() / ((a[2] - a[0]) * (a[3] - a[1])).max(1e-9)
}

/// Every added floor and roof of the set, piece by piece.
pub fn filled(views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto) -> BTreeMap<NodeRef, Vec<Filled>> {
    let picks: BTreeMap<NodeRef, &FindPick> = review.finds.iter().map(|p| (p.id, p)).collect();
    let all = || views.iter().flat_map(|v| v.finds.iter().map(move |f| (v, f)));
    let mine: Vec<(&ScanViewDto, &FindDto, &FindPick)> = all().filter_map(|(v, f)| Some((v, f, *picks.get(&f.id)?))).filter(|(v, f, p)| !is_layout(&v.title) && fills(f, p)).collect();
    let mut out = BTreeMap::new();
    if mine.is_empty() {
        return out;
    }
    let mut st = frame::storeys(views, review, facts);
    frame::mark_bearing(&mut st);
    let Some(top) = st.len().checked_sub(1) else { return out };
    let h = frame::heights(facts, st.iter().filter(|s| !s.foundation).count());
    // The bays of members the set shows itself, by the storey whose walls
    // carry them.
    let bays: Vec<(usize, [f64; 4])> = all()
        .filter_map(|(v, f)| {
            let p = picks.get(&f.id);
            let kind = p.map_or(f.proposed.as_str(), |p| p.kind.as_str());
            let bay = kind.starts_with("member/") && ["joist", "rafter", "truss"].iter().any(|w| kind.contains(w)) && matches!(f.shape, FindShape::Rect { .. });
            if !bay || p.is_some_and(|p| p.status == Status::Rejected) {
                return None;
            }
            let k = f.prop("plan").and_then(|p| frame::carried_by(&st, p)).or_else(|| st.iter().position(|s| s.views.contains(&v.id))).or((v.storey() == Some(3)).then_some(top))?;
            let b = p.and_then(|p| p.moved.clone()).unwrap_or_else(|| f.shape.clone()).bounds();
            Some((k, [b[0] + v.offset[0], b[1] + v.offset[1], b[2] + v.offset[0], b[3] + v.offset[1]]))
        })
        .collect();
    for (v, f, p) in mine {
        let roof = p.kind == "roof";
        // A roof drawn on the roof plan is over the top floor's walls.
        let Some(k) = st.iter().position(|s| s.views.contains(&v.id)).or((roof && v.storey() == Some(3)).then_some(top)) else { continue };
        let pitches = pieces::pitches_of(Some(p));
        let up_ft = number(f, p, "elev_ft").zip(st[k].floor_ft).map(|(e, floor)| e - floor);
        let list = pieces::shape_pieces(f, Some(p)).into_iter().enumerate().map(|(i, r)| {
            let at = [r[0] + v.offset[0], r[1] + v.offset[1], r[2] + v.offset[0], r[3] + v.offset[1]];
            let base = Filled { at, roof, proto: String::new(), values: vec![], run_x: true, spacing_in: None, depth_in: None, storey: k, up_ft, why: String::new() };
            let carrier = if roof { Some(k) } else { k.checked_sub(1) };
            let theirs: Vec<[f64; 4]> = bays.iter().filter(|b| Some(b.0) == carrier).map(|b| b.1).collect();
            let shown = covered(at, &theirs) > 0.5;
            if p.value(MADE_OF).is_none() && shown {
                let (proto, what) = if roof { ("generic/roof", "trusses or rafters") } else { ("generic/floor", "joists") };
                return Filled { proto: proto.into(), why: format!("The set shows its own {what} here, so no more are added. Say what it is made of to fill it anyway."), ..base };
            }
            let pitch = pitches.get(i).copied().flatten().or_else(|| number(f, p, "pitch")).or(h.pitch);
            let run = p.value(RUN).map(|r| r == "x");
            let mut x = if roof { rafters(base, f, p, facts, &h, pitch, run) } else { joists(base, f, p, facts, &h, &st, frame::on_ground(views, review, &st, k), run) };
            // Two in one place would bring their load down twice.
            let twin = v.finds.iter().find(|o| o.id != f.id && picks.get(&o.id).is_some_and(|q| q.kind == p.kind && q.status != Status::Rejected && pieces::shape_pieces(o, Some(q)).iter().any(|b| covered(r, &[*b]) > 0.5)));
            if let Some(o) = twin {
                x.why.push_str(&format!(" {} is here too: discard one of them.", o.key));
            }
            if shown && x.spacing_in.is_some() {
                x.why.push_str(" The set shows its own members here too: discard those, or the load is counted twice.");
            }
            x
        });
        out.insert(f.id, list.collect());
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn joists(base: Filled, f: &FindDto, p: &FindPick, facts: &SetFactsDto, h: &frame::Heights, st: &[frame::FrameStorey], on_ground: bool, run: Option<bool>) -> Filled {
    let k = base.storey;
    let proto = p.value(MADE_OF).unwrap_or(if on_ground { SLAB } else { JOISTS }).to_string();
    if proto != JOISTS {
        let why = if on_ground { "A slab: this floor is on the ground, or the set shows no framing for it." } else { "A slab, as you said." };
        return Filled { proto, why: why.into(), ..base };
    }
    let [w, d] = [base.at[2] - base.at[0], base.at[3] - base.at[1]];
    let under: Vec<&frame::FrameWall> = k.checked_sub(1).map(|b| st[b].walls.iter().filter(|w| w.bearing).collect()).unwrap_or_default();
    // The longest a joist goes between walls: its whole length where they
    // do not hold it up all the way.
    let clear = |x: bool| frame::clear_span(base.at, &under, x).unwrap_or(if x { w } else { d });
    let (sx, sy) = (clear(true), clear(false));
    let run_x = run.unwrap_or(if (sx - sy).abs() > 0.5 { sx < sy } else { w <= d });
    let span = if run_x { sx } else { sy };
    let spec = frame::spec(facts, false, h);
    let depth = number(f, p, "depth_in").or(spec.depth_in);
    let from = if depth.is_some() { "as the set or you say" } else { "usual for that span" };
    let (size, deep) = size_of(depth.unwrap_or_else(|| frame::typical_floor(span).0));
    let spacing = number(f, p, "spacing_in").or(spec.spacing_in).unwrap_or(16.0);
    let mut why = format!("{size} at {} o.c., spanning {}, {from}. Its check still has to size them.", inches(spacing), frame::ft(span));
    if span > 21.0 {
        why.push_str(" That is longer than these joists usually go: add a beam or a bearing wall under them, or have floor trusses designed.");
    }
    let values = vec![("joist".into(), size), ("spacing".into(), inches(spacing)), ("depth".into(), inches(deep + DECK_IN))];
    Filled { proto, values, run_x, spacing_in: Some(spacing), depth_in: Some(deep), why, ..base }
}

fn rafters(base: Filled, f: &FindDto, p: &FindPick, facts: &SetFactsDto, h: &frame::Heights, pitch: Option<f64>, run: Option<bool>) -> Filled {
    let spec = frame::spec(facts, true, h);
    let stick = spec.what.as_deref().is_some_and(|w| !w.contains("truss"));
    let proto = p.value(MADE_OF).unwrap_or(if stick { RAFTERS } else { TRUSSES }).to_string();
    let trusses = proto.contains("truss");
    let run_x = run.unwrap_or(base.at[2] - base.at[0] <= base.at[3] - base.at[1]);
    let spacing = number(f, p, "spacing_in").or(spec.spacing_in).unwrap_or(if trusses { 24.0 } else { 16.0 });
    let mut values = vec![("spacing".to_string(), inches(spacing))];
    if let Some(v) = pitch {
        values.push(("pitch".into(), format!("{v}")));
    }
    for (key, value) in [("eave_ft", "overhang"), ("rake_ft", "rake")] {
        if let Some(v) = p.value(key).and_then(frame::length_ft) {
            values.push((value.into(), inches(v * 12.0)));
        }
    }
    if let Some(d) = spec.depth_in.filter(|_| !trusses && stick) {
        values.push(("rafter".into(), size_of(d).0));
    }
    let at = pitch.map_or("the library's usual pitch, as the set gives none".to_string(), |v| format!("{v} in 12"));
    let why = format!("{} at {} o.c., {at}. {}", if trusses { "Trusses" } else { "Rafters" }, inches(spacing), if trusses { "The truss maker designs them." } else { "Starting sizes: an engineer still has to check them." });
    Filled { proto, values, run_x, spacing_in: Some(spacing), why, ..base }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(n: u128, title: &str, finds: Vec<FindDto>) -> ScanViewDto {
        ScanViewDto { id: NodeRef::new(53, n), sheet: String::new(), page: 1, title: title.into(), scale_text: String::new(), source: "cad".into(), size: [40.0, 28.0], notes: vec![], lines: vec![], finds, offset: [0.0; 2], file: String::new() }
    }

    fn find(n: u128, kind: &str, shape: FindShape, props: &[(&str, &str)]) -> FindDto {
        let props = props.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        FindDto { id: NodeRef::new(54, n), key: format!("F{n}"), proposed: kind.into(), confidence: 1.0, why: String::new(), shape, host: None, props, made: None }
    }

    fn rect(r: [f64; 4]) -> FindShape {
        FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] }
    }

    /// The walls of a 40 by 28 storey with a bearing wall down its middle.
    fn walls(n: u128) -> Vec<FindDto> {
        let wall = |k: u128, a, b| find(n + k, "wall", FindShape::Line { a, b, width: 0.5 }, &[("exterior", "true"), ("thickness_in", "6")]);
        vec![wall(0, [0.0, 0.0], [40.0, 0.0]), wall(1, [0.0, 28.0], [40.0, 28.0]), wall(2, [0.0, 0.0], [0.0, 28.0]), wall(3, [40.0, 0.0], [40.0, 28.0]), wall(4, [0.0, 14.0], [40.0, 14.0])]
    }

    fn set() -> (Vec<ScanViewDto>, ScanReview) {
        let mut up = walls(20);
        up.push(find(30, "floor", rect([0.0, 0.0, 40.0, 28.0]), &[("added", "true")]));
        let roof = vec![find(31, "roof", rect([0.0, 0.0, 28.0, 28.0]), &[("added", "true")])];
        let views = vec![view(1, "MAIN FLOOR PLAN", walls(1)), view(2, "SECOND FLOOR PLAN", up), view(3, "ROOF PLAN", roof)];
        let finds = views.iter().flat_map(|v| &v.finds).map(|f| FindPick::new(f.id, Status::Confirmed, f.proposed.clone())).collect();
        (views, ScanReview { finds, ..ScanReview::default() })
    }

    fn say(r: &mut ScanReview, n: u128, k: &str, v: &str) {
        r.finds.iter_mut().find(|p| p.id == NodeRef::new(54, n)).unwrap().set.push((k.into(), v.into()));
    }

    #[test]
    fn joists_span_between_the_walls_below_and_a_roof_plans_roof_is_over_the_top_floor() {
        let (views, mut review) = set();
        let facts = SetFactsDto::default();
        let of = |r: &ScanReview, n: u128| filled(&views, r, &facts)[&NodeRef::new(54, n)].clone();
        let f = &of(&review, 30)[0];
        assert!(!f.run_x && f.why.contains("14'-0\""), "{f:?}");
        assert_eq!(f.values[0].1, "11 7/8\" TJI 210");
        assert_eq!((f.storey, f.along([480.0, 336.0])), (1, "shorter"));
        let r = &of(&review, 31)[0];
        assert_eq!((r.storey, r.proto.as_str(), r.spacing_in), (1, TRUSSES, Some(24.0)));
        // Typed over: the way they run, how deep, how far apart.
        for (k, v) in [(RUN, "x"), ("depth_in", "9.25"), ("spacing_in", "19.2")] {
            say(&mut review, 30, k, v);
        }
        let f = &of(&review, 30)[0];
        assert!(f.run_x);
        assert_eq!(f.values[..2].iter().map(|v| v.1.as_str()).collect::<Vec<_>>(), ["2x10 DF-L No. 2", "19.2\""]);
        assert_eq!(f.along([480.0, 336.0]), "longer");
        // An L is two roofs, each with its own pitch.
        say(&mut review, 31, "pieces", "0 0 28 14; 0 14 14 28");
        say(&mut review, 31, "pitches", "8;");
        let r = of(&review, 31);
        assert_eq!(r.len(), 2);
        assert!(r[0].values.contains(&("pitch".into(), "8".into())) && !r[1].values.iter().any(|v| v.0 == "pitch"));
    }

    #[test]
    fn the_sets_own_joists_are_not_drawn_twice() {
        let (mut views, mut review) = set();
        views[0].finds.push(find(40, "member/beam/joist", rect([0.0, 0.0, 40.0, 28.0]), &[]));
        review.finds.push(FindPick::new(NodeRef::new(54, 40), Status::Unchecked, "member/beam/joist"));
        let of = |r: &ScanReview| filled(&views, r, &SetFactsDto::default())[&NodeRef::new(54, 30)][0].clone();
        assert_eq!((of(&review).proto.as_str(), of(&review).spacing_in), ("generic/floor", None));
        say(&mut review, 30, MADE_OF, JOISTS);
        assert!(of(&review).why.contains("counted twice"));
        // Discarded, they are no longer in the way.
        review.finds.last_mut().unwrap().status = Status::Rejected;
        assert!(!of(&review).why.contains("counted twice"));
    }
}
