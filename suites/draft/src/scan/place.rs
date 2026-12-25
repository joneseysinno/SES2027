//! Where a set's members, framing and openings go in the drawn model.
//!
//! The set's own builder ([`super::build`]) already knows on which walls a
//! beam sits, how tall a post is and where a window's head is. This runs it
//! with nothing saved and says, for each find, what to draw. Heights are
//! above the find's own floor, so they can stand on the walls the 3D window
//! has, whatever height those are.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::NodeRef;
use ses_system::{Model, ThingId, builtin, solve};
use ses_units::length::Q_PER_FT;

use super::assembly::{self, Filled};
use super::model::Said;
use super::takedown::{Takedown, any_wall};
use super::{BuildFind, BuildView, FindPick, FindShape, ScanReview, ScanViewDto, SetFactsDto, Status, build, frame, is_layout, storey_of};

/// How far below a beam its storey's floor has to be, ft.
const HEADROOM: f64 = 4.0;

/// What a find is drawn as. Plan positions are in the set's frame, ft.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// The line along its middle.
    Beam { a: [f64; 2], b: [f64; 2] },
    Post { at: [f64; 2] },
    /// A door, window or opening in the wall of find `wall`.
    Opening { wall: NodeRef, mid: [f64; 2], width: f64, height: f64, head: f64 },
    /// The header over the opening of find `opening`: that opening frames it.
    Header { opening: NodeRef },
    /// Joists, rafters or trusses over a bay, spanning along x or y.
    Bay { at: [f64; 4], roof: bool, span_x: Option<bool> },
    /// A floor or a roof a person added, with the members it is made of.
    Filled(Box<Filled>),
    /// Something the library has no prototype for (a pad, a foundation
    /// wall, a hold-down, a hole in a floor, a stair): a plain box, its
    /// heights above the storey's foot. `up`: nobody gave its height, so a
    /// wall goes up to the next level and what is on it sits there.
    Box { at: [f64; 4], z: [f64; 2], up: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub find: NodeRef,
    pub key: String,
    /// What a schedule calls it, when the set gives it a mark.
    pub mark: Option<String>,
    pub kind: String,
    pub storey: u32,
    pub status: Status,
    /// The height a person typed for what it bears on, ft over its floor.
    pub bears: Option<f64>,
    pub what: What,
    /// Everything the set says of it.
    pub said: Said,
}

impl Placed {
    pub fn says(&self, k: &str) -> Option<&String> {
        self.said.props.get(k)
    }
}

/// A set, placed.
#[derive(Default)]
pub struct Set {
    pub placed: Vec<Placed>,
    pub holds: Holds,
    /// What it says of everything each find is, piece by piece, with where
    /// that is on plan in the set's frame, ft.
    pub told: BTreeMap<NodeRef, Vec<(Said, [f64; 4])>>,
}

/// What holds what up in the set, by find: its bays, beams and walls.
pub type Holds = BTreeMap<NodeRef, BTreeSet<NodeRef>>;

/// A header or a lintel: what an opening frames over itself.
pub fn over_opening(kind: &str) -> bool {
    kind.contains("header") || kind.contains("lintel")
}

/// Everything in the set nobody rejected but the walls, floors and footings
/// the library draws, posts first and bays last, so what holds a thing up is
/// drawn before it.
pub fn placed(views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto) -> Set {
    let picks: BTreeMap<NodeRef, &FindPick> = review.finds.iter().map(|p| (p.id, p)).collect();
    let roles = frame::wall_roles(views, review, facts);
    // Bays under the roof, by the rule the set's own sheets go by; the
    // proposed layout says it on each.
    let roofs: BTreeSet<NodeRef> = frame::read_members(views, review, &frame::storeys(views, review, facts)).into_iter().filter(|m| m.p.plan == "roof").map(|m| m.find).collect();
    let mut set: Vec<BuildView> = views
        .iter()
        .map(|v| BuildView {
            title: v.title.clone(),
            sheet: v.sheet.clone(),
            size: v.size,
            offset: v.offset,
            finds: v
                .finds
                .iter()
                .filter(|f| picks.get(&f.id).is_none_or(|p| p.status != Status::Rejected))
                .map(|f| {
                    let p = picks.get(&f.id);
                    let mut props = f.props.clone();
                    props.extend(p.into_iter().flat_map(|p| p.set.clone()));
                    BuildFind {
                        id: f.id,
                        key: f.key.clone(),
                        kind: p.map(|p| p.kind.as_str()).filter(|k| !k.is_empty()).unwrap_or(&f.proposed).to_string(),
                        shape: p.and_then(|p| p.moved.clone()).unwrap_or_else(|| f.shape.clone()),
                        host: f.host,
                        props,
                        made: None,
                        roles: roles.get(&f.id).map(|r| r.0),
                    }
                })
                .collect(),
        })
        .collect();
    set.sort_by_key(|v| is_layout(&v.title));
    let floors = set.iter().filter(|v| !is_layout(&v.title) && !v.finds.is_empty() && storey_of(&v.title).is_none_or(|s| s != 0 && s != 3)).count();
    let built = build("Placed", ThingId::new("placed"), &ThingId::new("set"), &set, &frame::heights(facts, floors));
    let mut model = Model { things: built.things };
    let Some(top) = model.things.first_mut() else { return Default::default() };
    top.parent = None;
    let Ok(lib) = builtin() else { return Default::default() };
    let solved = solve(&model, &lib);
    let ft = |v: f64| v / Q_PER_FT as f64;
    let at_start = |i: usize| {
        let (lo, hi) = crate::drawn::world_box(&solved.poses[i], [0.0; 3], solved.bodies[i].sizes().map(|l| l.quanta() as f64));
        (lo.map(ft), hi.map(ft))
    };
    let made: BTreeMap<NodeRef, ThingId> = built.made.into_iter().collect();
    // The built set starts at its lowest floor's corner; that corner in the
    // set's own frame.
    let corner = set
        .iter()
        .filter(|v| !is_layout(&v.title))
        .flat_map(|v| v.finds.iter().map(move |f| (v, f)))
        .filter(|(_, f)| matches!(f.kind.as_str(), "floor" | "foundation" | "wall" | "support/stem-wall"))
        .find_map(|(v, f)| {
            let b = f.shape.bounds();
            let i = model.index(made.get(&f.id)?).filter(|&i| model.things[i].kind.as_str() == f.kind)?;
            let lo = at_start(i).0;
            Some([0, 1].map(|k| ((b[k] + v.offset[k] - lo[k]) * 192.0).round() / 192.0))
        })
        .unwrap_or_default();
    let boxed = |i: usize| {
        let (mut lo, mut hi) = at_start(i);
        for k in 0..2 {
            lo[k] += corner[k];
            hi[k] += corner[k];
        }
        (lo, hi)
    };
    // Each storey stands where its walls do.
    let mut base: BTreeMap<u32, f64> = BTreeMap::new();
    for (i, v) in views.iter().enumerate().filter(|(_, v)| !is_layout(&v.title)) {
        let s = storey_of(&v.title).map_or(10 + i as u32, u32::from);
        for z in v.finds.iter().filter_map(|f| made.get(&f.id)).filter_map(|t| model.index(t)).filter(|&k| model.things[k].kind.as_str().starts_with("wall")).map(|k| boxed(k).0[2]) {
            base.entry(s).and_modify(|b| *b = b.min(z)).or_insert(z);
        }
    }
    // The storey each find was read on, and the lowest of them.
    let read_on: BTreeMap<NodeRef, u32> = views.iter().enumerate().filter(|(_, v)| !is_layout(&v.title)).flat_map(|(i, v)| v.finds.iter().map(move |f| (f.id, storey_of(&v.title).map_or(10 + i as u32, u32::from)))).filter(|(f, _)| made.contains_key(f)).collect();
    let lowest = read_on.values().min().copied().unwrap_or(0);
    // Footings read as lines on that plan are drawn on its level, so what
    // goes with them is measured from under them.
    let ground = set
        .iter()
        .flat_map(|v| &v.finds)
        .filter(|f| f.kind == "support/footing" && matches!(f.shape, FindShape::Line { .. }) && read_on.get(&f.id) == Some(&lowest))
        .filter_map(|f| model.index(made.get(&f.id)?))
        .map(|k| boxed(k).0[2])
        .reduce(f64::min);
    let said = |i: usize| {
        let t = &model.things[i];
        Said { name: t.name.clone(), kind: t.kind.as_str().into(), props: t.props.clone() }
    };
    let mut told: BTreeMap<NodeRef, Vec<(Said, [f64; 4])>> = BTreeMap::new();
    let storey = |z: f64, under: f64| base.iter().filter(|(_, b)| **b <= z - under + 0.5).max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(a.0))).map(|(s, _)| *s);
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for f in set.iter().flat_map(|v| &v.finds) {
        let Some(id) = made.get(&f.id) else { continue };
        if !seen.insert(f.id) {
            continue;
        }
        let prop = |k: &str| f.props.iter().rev().find(|(x, _)| x == k).map(|(_, v)| v.as_str());
        let mut put = |i: usize, storey: u32, what: What| {
            out.push(Placed {
                find: f.id,
                key: f.key.clone(),
                mark: prop("mark").map(str::to_string),
                kind: f.kind.clone(),
                storey,
                status: picks.get(&f.id).map_or(Status::Unchecked, |p| p.status),
                bears: prop("bears_ft").and_then(|v| v.parse().ok()).filter(|h| *h > 0.5),
                what,
                said: said(i),
            })
        };
        // A split bay's other pieces are `<id>#2`, `<id>#3`.
        let more = format!("{id}#");
        for i in (0..model.things.len()).filter(|&i| model.things[i].id == *id || model.things[i].id.as_str().starts_with(&more)) {
            let (lo, hi) = boxed(i);
            told.entry(f.id).or_default().push((said(i), [lo[0], lo[1], hi[0], hi[1]]));
            let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
            let k = f.kind.as_str();
            let hung = f.host.filter(|h| made.contains_key(h));
            let on = read_on.get(&f.id).copied().unwrap_or(lowest);
            let foot = ground.filter(|_| on == lowest).or(base.get(&on).copied()).or(ground).unwrap_or(0.0);
            let plain = |up: bool, foot: f64| What::Box { at: [lo[0], lo[1], hi[0], hi[1]], z: [lo[2] - foot, hi[2] - foot], up };
            let line = matches!(f.shape, FindShape::Line { .. });
            if k == "support/stem-wall" {
                put(i, on, plain(model.things[i].props.contains_key("height.assumed"), foot));
            } else if k == "support/footing" {
                // One read as a line is drawn from the library, as a wall is.
                if !line || !read_on.contains_key(&f.id) {
                    put(i, on, plain(false, foot));
                }
            } else if k == "hardware/hold-down" {
                put(i, on, plain(true, foot));
            } else if k.ends_with("stringer") {
                let s = storey(lo[2], HEADROOM).unwrap_or(on);
                put(i, s, plain(false, base.get(&s).copied().unwrap_or(foot)));
            } else if k.starts_with("filler/") || k.starts_with("void/") {
                // A hole in a floor is not in a wall.
                let Some((wall, w)) = hung.filter(|h| model.things[i].parent.as_ref() == made.get(h)).zip(model.things[i].parent.as_ref().and_then(|w| model.index(w)).filter(|&w| any_wall(&model.things[w]))) else {
                    put(i, on, plain(false, foot));
                    continue;
                };
                let foot = boxed(w).0[2];
                let s = if model.things[w].kind.as_str() == "support/stem-wall" { on } else { storey(foot, 0.0).unwrap_or(on) };
                let runs_x = hi[0] - lo[0] >= hi[1] - lo[1];
                put(i, s, What::Opening { wall, mid, width: if runs_x { hi[0] - lo[0] } else { hi[1] - lo[1] }, height: hi[2] - lo[2], head: hi[2] - foot });
            } else if k.starts_with("member/column") {
                let Some(s) = storey(lo[2], 0.0) else { continue };
                put(i, s, What::Post { at: mid });
            } else if let Some(opening) = hung.filter(|_| over_opening(k)) {
                let Some(s) = storey(lo[2], HEADROOM) else { continue };
                put(i, s, What::Header { opening });
            } else if k.starts_with("member/beam") || k == "system/beam" || k.contains("truss") {
                let Some(s) = storey(lo[2], HEADROOM) else { continue };
                if matches!(f.shape, FindShape::Rect { .. }) || k.contains("joist") || k.contains("rafter") || k.contains("truss") {
                    let roof = roofs.contains(&f.id) || prop("plan") == Some("roof");
                    put(i, s, What::Bay { at: [lo[0], lo[1], hi[0], hi[1]], roof, span_x: prop("span").map(|v| v == "x") });
                } else if hi[0] - lo[0] >= hi[1] - lo[1] {
                    put(i, s, What::Beam { a: [lo[0], mid[1]], b: [hi[0], mid[1]] });
                } else {
                    put(i, s, What::Beam { a: [mid[0], lo[1]], b: [mid[0], hi[1]] });
                }
            }
        }
    }
    // The floors and roofs a person added, filled. The sheets draw a roof
    // from its members, so what is said of it is a bay of them.
    let storeys: Vec<u32> = {
        let own = views.iter().enumerate().filter(|(_, v)| !is_layout(&v.title)).map(|(i, v)| storey_of(&v.title).map_or(10 + i as u32, u32::from)).filter(|s| *s != 3);
        own.collect::<BTreeSet<_>>().into_iter().collect()
    };
    let filled = assembly::filled(views, review, facts);
    for f in views.iter().flat_map(|v| &v.finds) {
        let (Some(pieces), Some(pick)) = (filled.get(&f.id), picks.get(&f.id)) else { continue };
        if pieces.iter().any(|x| x.roof) {
            told.remove(&f.id);
        }
        for x in pieces {
            let Some(storey) = storeys.get(x.storey) else { continue };
            let mut said = Said { name: format!("{} {}", if x.roof { "Roof" } else { "Floor" }, f.key), kind: pick.kind.clone(), props: BTreeMap::new() };
            if let Some(spacing) = x.spacing_in.filter(|_| x.roof) {
                let trusses = x.proto.contains("truss");
                said.kind = if trusses { "member/truss" } else { "member/beam/rafter" }.into();
                said.props = [("what", if trusses { "truss" } else { "rafter" }.to_string()), ("spacing_in", format!("{spacing}")), ("span", if x.run_x { "x" } else { "y" }.into()), ("plan", "roof".into())].map(|(k, v)| (k.to_string(), v)).into();
                said.props.extend(x.values.iter().filter(|(k, _)| k == "pitch").cloned());
                told.entry(f.id).or_default().push((said.clone(), x.at));
            }
            out.push(Placed { find: f.id, key: f.key.clone(), mark: None, kind: pick.kind.clone(), storey: *storey, status: pick.status, bears: x.up_ft, what: What::Filled(Box::new(x.clone())), said });
        }
    }
    out.sort_by_key(|p| match p.what {
        What::Box { .. } | What::Post { .. } => 0,
        What::Opening { .. } => 1,
        What::Header { .. } => 2,
        What::Beam { .. } => 3,
        What::Bay { .. } | What::Filled(_) => 4,
    });
    let find: BTreeMap<&str, NodeRef> = made.iter().map(|(f, t)| (t.as_str(), *f)).collect();
    let find = |t: &ThingId| find.get(t.as_str().split('#').next().unwrap_or_default()).copied();
    let down = Takedown::new(&model, &solved);
    let mut holds = Holds::new();
    for t in &model.things {
        if let Some(f) = find(&t.id) {
            holds.entry(f).or_default().extend(down.under(&t.id).iter().filter_map(find).filter(|h| *h != f));
        }
    }
    // These are on what they touch.
    holds.retain(|f, _| !filled.contains_key(f));
    Set { placed: out, holds, told }
}
