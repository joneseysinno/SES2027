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

use super::takedown::Takedown;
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
    /// What its framing is (`what`, `spacing_in`), as the set says it.
    pub said: Vec<(String, String)>,
}

/// What holds what up in the set, by find: its bays, beams and walls.
pub type Holds = BTreeMap<NodeRef, BTreeSet<NodeRef>>;

/// Every member, bay and opening of the set nobody rejected, posts first
/// and bays last, so what holds a thing up is drawn before it.
pub fn placed(views: &[ScanViewDto], review: &ScanReview, facts: &SetFactsDto) -> (Vec<Placed>, Holds) {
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
    let boxed = |i: usize| {
        let (lo, hi) = crate::drawn::world_box(&solved.poses[i], [0.0; 3], solved.bodies[i].sizes().map(|l| l.quanta() as f64));
        (lo.map(ft), hi.map(ft))
    };
    let made: BTreeMap<NodeRef, ThingId> = built.made.into_iter().collect();
    // Each storey stands where its walls do.
    let mut base: BTreeMap<u32, f64> = BTreeMap::new();
    for (i, v) in views.iter().enumerate().filter(|(_, v)| !is_layout(&v.title)) {
        let s = storey_of(&v.title).map_or(10 + i as u32, u32::from);
        for z in v.finds.iter().filter_map(|f| made.get(&f.id)).filter_map(|t| model.index(t)).filter(|&k| model.things[k].kind.as_str().starts_with("wall")).map(|k| boxed(k).0[2]) {
            base.entry(s).and_modify(|b| *b = b.min(z)).or_insert(z);
        }
    }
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
                said: ["what", "spacing_in"].into_iter().filter_map(|k| Some((k.to_string(), model.things[i].props.get(k)?.clone()))).collect(),
            })
        };
        // A split bay's other pieces are `<id>#2`, `<id>#3`.
        let more = format!("{id}#");
        for i in (0..model.things.len()).filter(|&i| model.things[i].id == *id || model.things[i].id.as_str().starts_with(&more)) {
            let (lo, hi) = boxed(i);
            let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
            let k = f.kind.as_str();
            let hung = f.host.filter(|h| made.contains_key(h));
            if k.starts_with("filler/") || k.starts_with("void/") {
                // A hole in a floor is not in a wall.
                let wall = hung.filter(|h| model.things[i].parent.as_ref() == made.get(h));
                let (Some(wall), Some(s)) = (wall, model.things[i].parent.as_ref().and_then(|w| model.index(w)).and_then(|w| storey(boxed(w).0[2], 0.0))) else { continue };
                let foot = model.things[i].parent.as_ref().and_then(|w| model.index(w)).map_or(0.0, |w| boxed(w).0[2]);
                let runs_x = hi[0] - lo[0] >= hi[1] - lo[1];
                put(i, s, What::Opening { wall, mid, width: if runs_x { hi[0] - lo[0] } else { hi[1] - lo[1] }, height: hi[2] - lo[2], head: hi[2] - foot });
            } else if k.starts_with("member/column") {
                let Some(s) = storey(lo[2], 0.0) else { continue };
                put(i, s, What::Post { at: mid });
            } else if let Some(opening) = hung.filter(|_| k.contains("header")) {
                let Some(s) = storey(lo[2], HEADROOM) else { continue };
                put(i, s, What::Header { opening });
            } else if (k.starts_with("member/beam") && !k.contains("lintel")) || k.contains("truss") {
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
    out.sort_by_key(|p| match p.what {
        What::Post { .. } => 0,
        What::Opening { .. } => 1,
        What::Header { .. } => 2,
        What::Beam { .. } => 3,
        What::Bay { .. } => 4,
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
    (out, holds)
}
