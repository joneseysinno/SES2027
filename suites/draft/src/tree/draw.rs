//! The drawing view (ADR 0020): a drafter's plan of one storey at a time,
//! not a sheet. The drafter picks a storey (tabs down the left), selects
//! what is drawn, drags grips or types numbers to change an assembly (a
//! wall's length is its foundation's, a roof's pitch is the roof's), and
//! places pieces from the library with a tool.
//!
//! Nothing here stores a position. A grip changes a number on an assembly;
//! a placed beam is a set of relationships ("runs between the rims, offset
//! 17'-1 1/4" from the floor's west face, top flush with the rims"), with
//! the click turned into the offset.

use std::fmt::Write;

use serde::{Deserialize, Serialize};
use ses_criteria::geometry::{Axis, Side};
use ses_criteria::parts::{Link as PartLink, PartKind, Structure};

use super::sheet::{self, View};
use super::svg::{STYLE, group};
use super::{Face, Kind, Node, Rel, Solved, Tree, face};
use crate::expr::ft_in;

/// The tab for every roof.
pub const ROOFS: &str = "@roofs";

/// Which system a storey tab shows. Not a new kind, and not
/// [`ses_building::Rank`]: a foundation tab, a floor tab, or the roofs.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Foundation,
    Floor,
    Roof,
}

impl Level {
    /// The system this tab is about. A floor tab is the floor system, not
    /// a second floor.
    pub fn thing(self) -> ses_building::Thing {
        match self {
            Level::Foundation => ses_building::Thing::Foundation,
            Level::Floor => ses_building::Thing::Floor,
            Level::Roof => ses_building::Thing::Roof,
        }
    }
}

/// One storey tab: a foundation, a floor (with the walls on it) or the
/// roofs.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Storey {
    pub id: String,
    pub label: String,
    pub level: Level,
}

/// The tabs, top down: roofs, floors from the highest, foundations.
pub fn storeys(s: &Structure, r: &Solved) -> Vec<Storey> {
    let name = |p: &ses_criteria::parts::Part, d: &str| {
        if p.name.is_empty() {
            d.to_string()
        } else {
            p.name.clone()
        }
    };
    let bottom = |id: &str| r.parts.placed.get(id).map(|p| p.bottom).unwrap_or(0.0);
    let mut out = Vec::new();
    if s.parts
        .iter()
        .any(|p| matches!(p.kind, PartKind::Roof { .. }))
    {
        out.push(Storey {
            id: ROOFS.into(),
            label: "Roof".into(),
            level: Level::Roof,
        });
    }
    let mut floors: Vec<&ses_criteria::parts::Part> = s
        .parts
        .iter()
        .filter(|p| matches!(p.kind, PartKind::Floor { .. }))
        .collect();
    floors.sort_by(|a, b| bottom(&b.id).total_cmp(&bottom(&a.id)));
    for p in floors {
        out.push(Storey {
            id: p.id.clone(),
            label: name(p, "Floor"),
            level: Level::Floor,
        });
    }
    for p in s
        .parts
        .iter()
        .filter(|p| matches!(p.kind, PartKind::Foundation { .. }))
    {
        out.push(Storey {
            id: p.id.clone(),
            label: name(p, "Foundation"),
            level: Level::Foundation,
        });
    }
    out
}

/// The walls that sit on a part.
fn walls_on(s: &Structure, id: &str) -> Vec<String> {
    s.links
        .iter()
        .filter_map(|l| match l {
            PartLink::On { upper, lower } if lower.iter().any(|x| x == id) => Some(upper.clone()),
            _ => None,
        })
        .filter(|u| matches!(s.part(u).map(|p| &p.kind), Some(PartKind::Wall { .. })))
        .collect()
}

/// The plan of one storey: a floor's framing with the walls it bears on
/// and the walls standing on it; the foundation; or the roofs.
pub fn plan(t: &Tree, r: &Solved, storey: &str) -> View {
    let s = &r.structure;
    if storey == ROOFS {
        return sheet::roof_framing_plan(t, r, "ROOF FRAMING PLAN");
    }
    match s.part(storey).map(|p| &p.kind) {
        Some(PartKind::Floor { .. }) => {
            let title = format!("{} FRAMING PLAN", t.label_of(storey, s).to_uppercase());
            let mut v = sheet::floor_framing_plan(t, r, storey, &title);
            for w in walls_on(s, storey) {
                v.groups.extend(sheet::wall_plan(t, r, &w, "wall"));
            }
            v
        }
        Some(PartKind::Foundation { .. }) => {
            let mut v = View {
                title: format!("{} PLAN", t.label_of(storey, s).to_uppercase()),
                scale: "1/4\" = 1'-0\"".into(),
                groups: Vec::new(),
            };
            v.groups.extend(sheet::foundation_plan(t, r, storey));
            for w in walls_on(s, storey) {
                v.groups.extend(sheet::wall_plan(t, r, &w, "wall"));
            }
            v.groups.extend(sheet::posts_plan(r));
            v
        }
        _ => View::default(),
    }
}

/// The foundation a part stands on (itself for a foundation).
pub fn base_of(s: &Structure, id: &str) -> Option<String> {
    let mut at = id.to_string();
    for _ in 0..32 {
        if matches!(s.part(&at)?.kind, PartKind::Foundation { .. }) {
            return Some(at);
        }
        at = sheet::below(s, &at).into_iter().next()?;
    }
    None
}

/// A handle to drag: moving it along `axis` (0 = x, 1 = y) sets `key` on
/// `part` to the pointer's coordinate less `origin`, ft.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Grip {
    pub part: String,
    pub key: String,
    pub at: [f64; 2],
    pub axis: u8,
    pub origin: f64,
}

/// The grips of what is picked: a wall's or floor's or foundation's far
/// ends set its foundation's length (east) and width (north).
pub fn grips(s: &Structure, r: &Solved, picked: &str) -> Vec<Grip> {
    let Some(base) = base_of(s, picked) else {
        return Vec::new();
    };
    let Some(p) = r.parts.placed.get(&base) else {
        return Vec::new();
    };
    let [x0, y0, x1, y1] = sheet::rect_of(p);
    let side = match s.part(picked).map(|p| &p.kind) {
        Some(PartKind::Wall { side, .. }) => Some(*side),
        _ => None,
    };
    let mut out = Vec::new();
    if !matches!(side, Some(Side::East | Side::West)) {
        let y = match side {
            Some(Side::North) => y1,
            Some(Side::South) => y0,
            _ => (y0 + y1) / 2.0,
        };
        out.push(Grip {
            part: base.clone(),
            key: "length".into(),
            at: [x1, y],
            axis: 0,
            origin: x0,
        });
    }
    if !matches!(side, Some(Side::North | Side::South)) {
        let x = match side {
            Some(Side::East) => x1,
            Some(Side::West) => x0,
            _ => (x0 + x1) / 2.0,
        };
        out.push(Grip {
            part: base,
            key: "width".into(),
            at: [x, y1],
            axis: 1,
            origin: y0,
        });
    }
    out
}

/// A number of an assembly the drawing view can change.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Prop {
    /// The part it is set on (a wall's length is its foundation's).
    pub part: String,
    pub key: String,
    pub label: String,
    pub value: f64,
    /// "ft", "in12" (rise in 12) or "count".
    pub unit: &'static str,
    pub note: String,
}

/// What the picked assembly lets the drafter change.
pub fn props(s: &Structure, picked: &str) -> Vec<Prop> {
    let Some(part) = s.part(picked) else {
        return Vec::new();
    };
    let prop =
        |part: &str, key: &str, label: &str, value: f64, unit: &'static str, note: &str| Prop {
            part: part.into(),
            key: key.into(),
            label: label.into(),
            value,
            unit,
            note: note.into(),
        };
    let mut out = Vec::new();
    let base = base_of(s, picked);
    let base_dims = |out: &mut Vec<Prop>, which: Option<Axis>| {
        if let Some(b) = &base
            && let Some(PartKind::Foundation { length, width, .. }) = s.part(b).map(|p| &p.kind)
        {
            let note = if b == picked {
                ""
            } else {
                "from the foundation: the walls and floors on it follow"
            };
            if which != Some(Axis::X) {
                out.push(prop(b, "length", "length (east-west)", *length, "ft", note));
            }
            if which != Some(Axis::Y) {
                out.push(prop(b, "width", "width (north-south)", *width, "ft", note));
            }
        }
    };
    match &part.kind {
        PartKind::Foundation { top_ft, .. } => {
            base_dims(&mut out, None);
            out.push(prop(picked, "top", "top above grade", *top_ft, "ft", ""));
        }
        PartKind::Wall {
            side, height_ft, ..
        } => {
            // A north or south wall's length is the east-west size.
            base_dims(&mut out, Some(side.axis()));
            out.push(prop(
                picked,
                "height",
                "height",
                *height_ft,
                "ft",
                "floor top to plate",
            ));
        }
        PartKind::Floor { thickness_ft } => {
            base_dims(&mut out, None);
            out.push(prop(
                picked,
                "thickness",
                "depth (typed)",
                *thickness_ft,
                "ft",
                "the framing's own depth wins once it is framed",
            ));
        }
        PartKind::Roof {
            pitch,
            heel_ft,
            overhang,
            ridge,
            ..
        } => {
            out.push(prop(picked, "pitch", "pitch", *pitch, "in12", "rise in 12"));
            out.push(prop(
                picked,
                "heel",
                "heel",
                *heel_ft,
                "ft",
                "plate to the underside at the wall line",
            ));
            let eave = [Side::North, Side::South, Side::East, Side::West]
                .into_iter()
                .find(|x| x.axis() != *ridge)
                .map(|x| overhang.get(x))
                .unwrap_or(0.0);
            let rake = [Side::North, Side::South, Side::East, Side::West]
                .into_iter()
                .find(|x| x.axis() == *ridge)
                .map(|x| overhang.get(x))
                .unwrap_or(0.0);
            out.push(prop(picked, "eaves", "eave overhang", eave, "ft", ""));
            out.push(prop(
                picked,
                "rake",
                "rake overhang",
                rake,
                "ft",
                "at the gable ends",
            ));
        }
        PartKind::Posts { count, base_ft, .. } => {
            out.push(prop(picked, "count", "posts", *count as f64, "count", ""));
            out.push(prop(picked, "base", "base above grade", *base_ft, "ft", ""));
        }
        PartKind::Beam { depth_ft } => {
            out.push(prop(picked, "depth", "depth", *depth_ft, "ft", ""));
        }
        PartKind::Footing {
            width_ft,
            thickness_ft,
            bottom_ft,
        } => {
            out.push(prop(picked, "width", "width", *width_ft, "ft", ""));
            out.push(prop(
                picked,
                "thickness",
                "thickness",
                *thickness_ft,
                "ft",
                "",
            ));
            out.push(prop(
                picked,
                "bottom",
                "bottom below grade",
                *bottom_ft,
                "ft",
                "",
            ));
        }
    }
    out
}

/// Change one number of an assembly. Lengths are ft, pitch is rise in 12.
pub fn edit(s: &mut Structure, part: &str, key: &str, value: f64) -> Result<(), String> {
    if !value.is_finite() {
        return Err("Not a number".into());
    }
    let positive = |v: f64, what: &str| {
        if v > 0.0 {
            Ok(v)
        } else {
            Err(format!("The {what} must be more than zero"))
        }
    };
    if s.part(part).is_none() {
        return Err(format!("No assembly {part}"));
    }
    if let Some(PartKind::Roof { .. }) = s.part(part).map(|p| &p.kind) {
        match key {
            "eaves" => {
                s.set_eaves(part, value.max(0.0));
                return Ok(());
            }
            "rake" => {
                s.set_rake(part, value.max(0.0));
                return Ok(());
            }
            _ => {}
        }
    }
    let p = s.parts.iter_mut().find(|p| p.id == part).unwrap();
    match (&mut p.kind, key) {
        (PartKind::Foundation { length, .. }, "length") => *length = positive(value, "length")?,
        (PartKind::Foundation { width, .. }, "width") => *width = positive(value, "width")?,
        (PartKind::Foundation { top_ft, .. }, "top") => *top_ft = value,
        (PartKind::Wall { height_ft, .. }, "height") => *height_ft = positive(value, "height")?,
        (PartKind::Floor { thickness_ft }, "thickness") => *thickness_ft = value.max(0.0),
        (PartKind::Roof { pitch, .. }, "pitch") => {
            if !(0.0..=24.0).contains(&value) {
                return Err("A pitch is 0 to 24 in 12".into());
            }
            *pitch = value
        }
        (PartKind::Roof { heel_ft, .. }, "heel") => *heel_ft = value.max(0.0),
        (PartKind::Posts { count, .. }, "count") => *count = value.round().max(0.0) as u32,
        (PartKind::Posts { base_ft, .. }, "base") => *base_ft = value,
        (PartKind::Beam { depth_ft }, "depth") => *depth_ft = value.max(0.0),
        (PartKind::Footing { width_ft, .. }, "width") => *width_ft = positive(value, "width")?,
        (PartKind::Footing { thickness_ft, .. }, "thickness") => {
            *thickness_ft = positive(value, "thickness")?
        }
        (PartKind::Footing { bottom_ft, .. }, "bottom") => *bottom_ft = value,
        _ => return Err(format!("{part} has no {key} to change here")),
    }
    Ok(())
}

/// Round to the nearest quarter inch.
fn quarter(inches: f64) -> f64 {
    (inches * 4.0).round() / 4.0
}

fn inches(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The four rims of a floor (`{floor}.rimS` ...), when it has them.
fn rim(t: &Tree, floor: &str, side: &str) -> Option<String> {
    let id = format!("{floor}.rim{side}");
    t.node(&id).map(|_| id)
}

/// The vertical relationship of a sibling: new pieces bear like the rest.
fn sibling_sits(t: &Tree, floor: &str) -> Option<Rel> {
    t.links
        .iter()
        .find(|l| {
            matches!(l.rel, Rel::SitsOn { .. })
                && t.node(&l.node).is_some_and(|n| n.parent == floor)
        })
        .map(|l| l.rel.clone())
}

/// Place a flush beam on a floor where the drafter clicked: it runs
/// between the rims (north-south, or east-west), its centre line is the
/// click's distance from the floor's west (or south) face, and its top is
/// flush with the rims. Returns the new node's id.
pub fn place_beam(
    t: &mut Tree,
    s: &Structure,
    r: &Solved,
    floor: &str,
    at: [f64; 2],
    north_south: bool,
) -> Result<String, String> {
    let p = r
        .parts
        .placed
        .get(floor)
        .ok_or("That floor is not placed")?;
    let [x0, y0, _, _] = sheet::rect_of(p);
    let (a, b, from, off) = if north_south {
        (
            rim(t, floor, "S")
                .map(|x| face(&x, Face::Inside))
                .unwrap_or(face(floor, Face::South)),
            rim(t, floor, "N")
                .map(|x| face(&x, Face::Inside))
                .unwrap_or(face(floor, Face::North)),
            face(floor, Face::West),
            quarter((at[0] - x0) * 12.0),
        )
    } else {
        (
            rim(t, floor, "W")
                .map(|x| face(&x, Face::Inside))
                .unwrap_or(face(floor, Face::West)),
            rim(t, floor, "E")
                .map(|x| face(&x, Face::Inside))
                .unwrap_or(face(floor, Face::East)),
            face(floor, Face::South),
            quarter((at[1] - y0) * 12.0),
        )
    };
    if off <= 0.0 {
        return Err("Click inside the floor".into());
    }
    let id = t.next_id(&format!("{floor}.beam"), s);
    let n = t
        .nodes
        .iter()
        .filter(|n| n.parent == floor && n.kind == Kind::Beam)
        .count();
    let depth = if t
        .assembly
        .get(floor)
        .is_some_and(|m| m.contains_key("joist_d"))
    {
        "joist_d"
    } else {
        "11.875"
    };
    t.add(
        Node::new(&id, &format!("Beam B{}", n + 1), floor, Kind::Beam)
            .size("3.5", depth)
            .spec("(2) 1 3/4\" LVL"),
    );
    let top_with = rim(t, floor, "S")
        .map(|x| face(&x, Face::Top))
        .unwrap_or(face(floor, Face::Top));
    t.link(
        &id,
        Rel::Between {
            a,
            b,
            past_a: String::new(),
            past_b: String::new(),
        },
    );
    t.link(
        &id,
        Rel::OffsetFrom {
            face: from,
            offset: inches(off),
            own: Face::Axis,
        },
    );
    t.link(
        &id,
        Rel::Flush {
            own: Face::Top,
            with: top_with,
            offset: String::new(),
        },
    );
    Ok(id)
}

/// Place a bay of joists where the drafter clicked: between the nearest
/// supports either side of the click (rims and beams across the joists),
/// repeating at the floor's spacing, bearing like its neighbours.
pub fn place_joists(
    t: &mut Tree,
    s: &Structure,
    r: &Solved,
    floor: &str,
    at: [f64; 2],
) -> Result<String, String> {
    // Joists run across the beams: east-west when the beams run
    // north-south (the usual case), and the other way round.
    let beams_ns = r
        .members
        .values()
        .filter(|m| t.assembly_of(&m.node) == floor && m.kind == Kind::Beam)
        .map(|m| m.run == 1)
        .next()
        .unwrap_or(true);
    let (run_axis, across_at) = if beams_ns { (1u8, at[0]) } else { (0u8, at[1]) };
    let mut supports: Vec<(f64, String, bool)> = r
        .members
        .values()
        .filter(|m| {
            t.assembly_of(&m.node) == floor
                && matches!(m.kind, Kind::Beam | Kind::Rim)
                && m.run == run_axis
                && m.stations.len() == 1
        })
        .map(|m| (m.stations[0], m.node.clone(), m.kind == Kind::Rim))
        .collect();
    supports.sort_by(|a, b| a.0.total_cmp(&b.0));
    let left = supports.iter().rev().find(|s| s.0 < across_at).cloned();
    let right = supports.iter().find(|s| s.0 > across_at).cloned();
    let (Some(l), Some(rt)) = (left, right) else {
        return Err("Click between two supports (rims or beams) to place a bay of joists".into());
    };
    let near = |s: &(f64, String, bool), lo: bool| {
        let f = match (s.2, lo, beams_ns) {
            (true, _, _) => Face::Inside,
            (false, true, true) => Face::East,
            (false, false, true) => Face::West,
            (false, true, false) => Face::North,
            (false, false, false) => Face::South,
        };
        face(&s.1, f)
    };
    let (from, up_to) = if beams_ns {
        (
            rim(t, floor, "S")
                .map(|x| face(&x, Face::Inside))
                .unwrap_or(face(floor, Face::South)),
            rim(t, floor, "N")
                .map(|x| face(&x, Face::Inside))
                .unwrap_or(face(floor, Face::North)),
        )
    } else {
        (
            rim(t, floor, "W")
                .map(|x| face(&x, Face::Inside))
                .unwrap_or(face(floor, Face::West)),
            rim(t, floor, "E")
                .map(|x| face(&x, Face::Inside))
                .unwrap_or(face(floor, Face::East)),
        )
    };
    let like = t
        .nodes
        .iter()
        .find(|n| n.parent == floor && n.kind == Kind::Joist)
        .cloned();
    let id = t.next_id(&format!("{floor}.joists"), s);
    let n = t
        .nodes
        .iter()
        .filter(|n| n.parent == floor && n.kind == Kind::Joist)
        .count();
    let mut node = Node::new(&id, &format!("Joists bay {}", n + 1), floor, Kind::Joist);
    match &like {
        Some(j) => {
            node.b = j.b.clone();
            node.d = j.d.clone();
            node.spec = j.spec.clone();
            node.params = j.params.clone();
        }
        None => node = node.size("1.5", "joist_d").param("spacing", "16"),
    }
    let spacing = if node.params.contains_key("spacing") {
        "spacing"
    } else {
        "16"
    };
    t.add(node);
    t.link(
        &id,
        Rel::Between {
            a: near(&l, true),
            b: near(&rt, false),
            past_a: String::new(),
            past_b: String::new(),
        },
    );
    t.link(
        &id,
        Rel::Repeats {
            from,
            spacing: spacing.into(),
            up_to,
            first: String::new(),
            range: Some([12.0, 24.0]),
        },
    );
    if let Some(v) = sibling_sits(t, floor) {
        t.link(&id, v);
    }
    Ok(id)
}

/// The plan as SVG for the drawing view: paper inches at 1/4" = 1'-0",
/// with the mapping back to world feet on the root (`data-ox`, `data-oy`,
/// `data-bx0`, `data-by1`, `data-scale`), so a click can be turned into a
/// distance from a face; the picked node outlined; grips as circles.
pub fn plan_svg(v: &View, picked: Option<&str>, grips: &[Grip]) -> String {
    let [x0, y0, x1, y1] = v.bounds();
    let scale = 4.0;
    let pad = 0.6;
    let (w, h) = ((x1 - x0) / scale + 2.0 * pad, (y1 - y0) / scale + 2.0 * pad);
    let pl = super::svg::Place {
        ox: pad,
        oy: pad,
        bx0: x0,
        by1: y1,
        scale,
    };
    let mut out = String::new();
    let _ = write!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"ses-page ses-draw\" viewBox=\"0 0 {w:.3} {h:.3}\" preserveAspectRatio=\"xMidYMid meet\" data-ox=\"{pad}\" data-oy=\"{pad}\" data-bx0=\"{x0:.4}\" data-by1=\"{y1:.4}\" data-scale=\"{scale}\"><style>{STYLE}.ses-page.ses-draw path {{ vector-effect: non-scaling-stroke; stroke-width: 1px; }} .ses-page.ses-draw .bearing, .ses-page.ses-draw .wall, .ses-page.ses-draw .edge, .ses-page.ses-draw .post, .ses-page.ses-draw .frame {{ stroke-width: 1.6px; }} .ses-page.ses-draw .beam {{ stroke-width: 2.2px; }} .ses-page.ses-draw path.dim, .ses-page.ses-draw path.thin, .ses-page.ses-draw path.leader, .ses-page.ses-draw path.callout {{ stroke-width: 0.7px; stroke: #555; }} .ses-page.ses-draw path.joist, .ses-page.ses-draw path.truss, .ses-page.ses-draw path.rafter {{ stroke-dasharray: 7 4; }} .ses-page.ses-draw path.beam {{ stroke-dasharray: 10 3 2 3; }} .ses-page.ses-draw path.hidden {{ stroke-dasharray: 5 3; }} .ses-page.ses-draw path.finish {{ stroke-dasharray: 3 2; }} .ses-page.ses-draw path.datum {{ stroke-dasharray: 12 3 2 3; }} .ses-page.ses-draw [data-node] {{ cursor: pointer; }} .ses-page.ses-draw .hit {{ stroke: #000 !important; stroke-opacity: 0 !important; stroke-width: 0.1 !important; vector-effect: none !important; stroke-dasharray: none !important; fill: none !important; pointer-events: stroke; }} .ses-page.ses-draw [data-node]:hover path:not(.hit) {{ stroke: #2b6cb0 !important; }} .ses-page.ses-draw .picked path:not(.hit) {{ stroke: #2b6cb0 !important; stroke-width: 2.6px !important; }} .ses-page.ses-draw .grip {{ fill: #fff; stroke: #2b6cb0; stroke-width: 2px; vector-effect: non-scaling-stroke; cursor: grab; }}</style><rect class=\"ses-bg\" x=\"0\" y=\"0\" width=\"{w:.3}\" height=\"{h:.3}\" fill=\"#fff\"/>"
    );
    for g in &v.groups {
        let mut one = String::new();
        group(&mut one, g, &pl, picked);
        if !g.node.is_empty() && one.ends_with("</g>") {
            // A wide, invisible copy of each line, so thin and dashed lines
            // are easy to click.
            one.truncate(one.len() - 4);
            for p in &g.paths {
                let mut d = String::new();
                for (i, q) in p.pts.iter().enumerate() {
                    let (x, y) = pl.p(*q);
                    let _ = write!(d, "{}{x:.4} {y:.4}", if i == 0 { "M" } else { "L" });
                }
                let _ = write!(one, "<path class=\"hit\" d=\"{d}\"/>");
            }
            one.push_str("</g>");
        }
        out.push_str(&one);
    }
    for g in grips {
        let (x, y) = pl.p(g.at);
        let _ = write!(
            out,
            "<circle class=\"grip\" cx=\"{x:.4}\" cy=\"{y:.4}\" r=\"0.09\" data-part=\"{}\" data-key=\"{}\" data-axis=\"{}\" data-origin=\"{:.4}\"><title>Drag to change the {} ({})</title></circle>",
            g.part,
            g.key,
            g.axis,
            g.origin,
            g.key,
            ft_in((g.at[g.axis as usize] - g.origin) * 12.0)
        );
    }
    out.push_str("</svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::rickert::rickert;

    #[test]
    fn storeys_run_roof_to_foundation() {
        let (s, t) = rickert();
        let r = t.solve(&s);
        let tabs = storeys(&s, &r);
        assert_eq!(tabs.first().unwrap().level, Level::Roof);
        assert_eq!(tabs.last().unwrap().level, Level::Foundation);
        assert!(tabs.iter().any(|x| x.id == "floor1"));
        // The main floor's plan has its framing and the walls on it.
        let v = plan(&t, &r, "floor1");
        assert!(v.groups.iter().any(|g| g.node == "floor1.joists1"));
        assert!(
            v.groups
                .iter()
                .any(|g| walls_on(&s, "floor1").contains(&g.node))
        );
    }

    #[test]
    fn a_wall_length_is_its_foundations() {
        let (mut s, t) = rickert();
        let r = t.solve(&s);
        let wall = walls_on(&s, "floor1")
            .into_iter()
            .find(|w| {
                matches!(
                    s.part(w).map(|p| &p.kind),
                    Some(PartKind::Wall {
                        side: Side::North,
                        ..
                    })
                )
            })
            .unwrap();
        let ps = props(&s, &wall);
        let len = ps.iter().find(|p| p.key == "length").unwrap();
        assert_eq!(len.value, 38.0);
        assert_eq!(grips(&s, &r, &wall).len(), 1);
        edit(&mut s, &len.part.clone(), "length", 40.0).unwrap();
        let r2 = t.solve(&s);
        let p = r2.parts.placed.get(&wall).unwrap();
        assert!((p.rect.length - 40.0).abs() < 1e-6);
        // Pitch is the roof's own.
        let roof = s
            .parts
            .iter()
            .find(|p| matches!(p.kind, PartKind::Roof { .. }))
            .unwrap()
            .id
            .clone();
        edit(&mut s, &roof, "pitch", 10.0).unwrap();
        assert!(
            props(&s, &roof)
                .iter()
                .any(|p| p.key == "pitch" && p.value == 10.0)
        );
        assert!(edit(&mut s, &roof, "pitch", 40.0).is_err());
    }

    #[test]
    fn placing_is_relationships_not_coordinates() {
        let (s, mut t) = rickert();
        let r = t.solve(&s);
        let x0 = r.parts.placed["floor1"].rect.x;
        let y0 = r.parts.placed["floor1"].rect.y;
        let id = place_beam(&mut t, &s, &r, "floor1", [x0 + 8.0, y0 + 10.0], true).unwrap();
        let rels: Vec<&Rel> = t.links_of(&id).into_iter().map(|(_, l)| &l.rel).collect();
        assert!(
            rels.iter()
                .any(|r| matches!(r, Rel::OffsetFrom { offset, .. } if offset == "96"))
        );
        let r2 = t.solve(&s);
        let m = &r2.members[&id];
        assert!((m.stations[0] - (x0 + 8.0)).abs() < 1e-6);
        // A bay of joists between the new beam and the next support east.
        let j = place_joists(&mut t, &s, &r2, "floor1", [x0 + 10.0, y0 + 10.0]).unwrap();
        let r3 = t.solve(&s);
        let m = &r3.members[&j];
        assert!(m.stations.len() > 5);
        assert!(m.start > x0 + 8.0);
        // No coordinates stored.
        let json = serde_json::to_string(&t).unwrap();
        assert!(!json.contains("\"at\""));
    }
}
