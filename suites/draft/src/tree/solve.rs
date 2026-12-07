//! Working out where every node is from its relationships. Nothing here is
//! stored: the result lives in memory, keyed to the graph version by the
//! caller, and is thrown away on the next edit.
//!
//! The building's assemblies are placed first by ADR 0013's
//! `Structure::resolve`. Then the elements are placed in passes: a
//! relationship is used once every face it names is known. A floor's depth
//! is then taken from its elements (structural top less its base) and the
//! building is placed again, so a deeper joist lifts every wall and roof
//! above it. Whatever cannot be placed is flagged, never guessed.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;
use ses_criteria::geometry::Side;
use ses_criteria::parts::{Part, PartKind, Placed, Resolved as PartsResolved, Structure};

use super::{Face, FaceRef, Kind, Node, Rel, Role, Tree};
use crate::expr::{self, Env};

/// A face as a plane: `axis` 0 = x (east), 1 = y (north), 2 = z (up);
/// `at` in feet.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Plane {
    pub axis: u8,
    pub at: f64,
}

/// A placed element, layer or part (feet).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Member {
    pub node: String,
    pub kind: Kind,
    pub role: Role,
    /// The plan axis it runs along: 0 = east-west, 1 = north-south.
    pub run: u8,
    pub start: f64,
    pub end: f64,
    /// Centre lines across its run; more than one for a pattern.
    pub stations: Vec<f64>,
    /// Width across the run and depth, ft.
    pub b: f64,
    pub d: f64,
    pub z0: f64,
    pub z1: f64,
    /// A sloped member drawn as single lines: chords as (along run, z).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub profile: Vec<Vec<[f64; 2]>>,
    /// Pattern spacing, inches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
}

impl Member {
    pub fn across(&self) -> u8 {
        1 - self.run
    }
    pub fn lo(&self) -> f64 {
        self.stations.iter().cloned().fold(f64::INFINITY, f64::min) - self.b / 2.0
    }
    pub fn hi(&self) -> f64 {
        self.stations
            .iter()
            .cloned()
            .fold(f64::NEG_INFINITY, f64::max)
            + self.b / 2.0
    }
    /// Plan corners of one station: [x0, y0, x1, y1].
    pub fn rect_at(&self, st: f64) -> [f64; 4] {
        let (a0, a1) = (st - self.b / 2.0, st + self.b / 2.0);
        if self.run == 0 {
            [self.start, a0, self.end, a1]
        } else {
            [a0, self.start, a1, self.end]
        }
    }
    /// Plan envelope [x0, y0, x1, y1].
    pub fn envelope(&self) -> [f64; 4] {
        if self.run == 0 {
            [self.start, self.lo(), self.end, self.hi()]
        } else {
            [self.lo(), self.start, self.hi(), self.end]
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Flag {
    pub node: String,
    pub text: String,
}

/// The building worked out: the assemblies (with floor depths taken from
/// their framing) and every element.
#[derive(Clone, Debug, Default)]
pub struct Solved {
    /// The building as placed, floor depths updated from their elements.
    pub structure: Structure,
    pub parts: PartsResolved,
    pub members: BTreeMap<String, Member>,
    pub flags: Vec<Flag>,
    /// Floor depth derived from its elements, ft.
    pub depths: BTreeMap<String, f64>,
}

impl Solved {
    pub fn flags_for(&self, node: &str) -> Vec<&Flag> {
        self.flags.iter().filter(|f| f.node == node).collect()
    }
}

const EPS: f64 = 1.0 / 16.0 / 12.0;

fn ft(inches: f64) -> f64 {
    inches / 12.0
}

/// What is known so far about one node.
#[derive(Default, Clone)]
struct State {
    run: Option<(u8, f64, f64)>,
    stations: Option<Vec<f64>>,
    /// Axis of the stations (from an across relationship), when the run is
    /// not known yet.
    across_axis: Option<u8>,
    z0: Option<f64>,
    profile: Vec<Vec<[f64; 2]>>,
    z1: Option<f64>,
    spacing: Option<f64>,
    /// Overhang past the start and finish faces, ft.
    past: (f64, f64),
}

impl Tree {
    /// Place the building and every element in it.
    pub fn solve(&self, s: &Structure) -> Solved {
        let mut st = s.clone();
        let mut last = Solved::default();
        for _ in 0..(2 + s.parts.len()) {
            let parts = st.resolve();
            let (members, flags) = self.place_members(&st, &parts);
            let mut depths = BTreeMap::new();
            let mut changed = false;
            for p in &mut st.parts {
                let PartKind::Floor { thickness_ft } = &mut p.kind else {
                    continue;
                };
                let Some(at) = parts.placed.get(&p.id) else {
                    continue;
                };
                let top = members
                    .values()
                    .filter(|m| {
                        m.role == Role::Structural
                            && m.kind != Kind::Opening
                            && self.assembly_of(&m.node) == p.id
                    })
                    .map(|m| m.z1)
                    .fold(f64::NEG_INFINITY, f64::max);
                if !top.is_finite() {
                    continue;
                }
                let depth = round6(top - at.bottom);
                depths.insert(p.id.clone(), depth);
                if (depth - *thickness_ft).abs() > 1e-9 {
                    *thickness_ft = depth;
                    changed = true;
                }
            }
            last = Solved {
                structure: st.clone(),
                parts,
                members,
                flags,
                depths,
            };
            if !changed {
                break;
            }
        }
        last
    }

    fn place_members(
        &self,
        s: &Structure,
        parts: &PartsResolved,
    ) -> (BTreeMap<String, Member>, Vec<Flag>) {
        let mut flags: Vec<Flag> = Vec::new();
        let flag = |flags: &mut Vec<Flag>, node: &str, text: String| {
            if !flags.iter().any(|f| f.node == node && f.text == text) {
                flags.push(Flag {
                    node: node.into(),
                    text,
                });
            }
        };
        // Sizes.
        let mut env: HashMap<&str, Env> = HashMap::new();
        let mut size: HashMap<&str, (f64, f64)> = HashMap::new();
        for n in &self.nodes {
            let e = self.env_of(n);
            let num = |src: &str, what: &str, flags: &mut Vec<Flag>| -> f64 {
                if src.trim().is_empty() {
                    return 0.0;
                }
                match expr::eval(src, &e) {
                    Ok(v) => ft(v),
                    Err(err) => {
                        flag(
                            flags,
                            &n.id,
                            format!("{} {what} \"{src}\": {err}", n.label()),
                        );
                        0.0
                    }
                }
            };
            let b = num(&n.b, "width", &mut flags);
            let d = num(&n.d, "depth", &mut flags);
            size.insert(n.id.as_str(), (b, d));
            env.insert(n.id.as_str(), e);
        }
        // Relationships naming what is not there.
        for l in &self.links {
            if self.node(&l.node).is_none() {
                flag(
                    &mut flags,
                    &l.node,
                    format!(
                        "A \"{}\" relationship places {}, which does not exist.",
                        l.rel.label(),
                        l.node
                    ),
                );
            }
            for f in l.rel.faces() {
                if self.node(&f.node).is_none() && s.part(&f.node).is_none() {
                    flag(
                        &mut flags,
                        &l.node,
                        format!(
                            "{} {} {}, which does not exist.",
                            self.label_of(&l.node, s),
                            l.rel.label(),
                            f.node
                        ),
                    );
                }
            }
        }
        let mut state: HashMap<&str, State> = self
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), State::default()))
            .collect();
        let mut done: HashMap<&str, Member> = HashMap::new();

        // Layers and openings take what they can from their assembly.
        loop {
            let mut moved = false;
            for n in &self.nodes {
                if done.contains_key(n.id.as_str()) {
                    continue;
                }
                let (b, d) = size[n.id.as_str()];
                let e = &env[n.id.as_str()];
                let asm = self.assembly_of(&n.id);
                let centre = parts.placed.get(asm).map(|p| centre_of(p));
                let mut stt = state[n.id.as_str()].clone();
                let before = stt.clone();
                if n.kind.layer() {
                    if let Some(p) = parts.placed.get(asm) {
                        let r = p.rect;
                        stt.run = Some((0, r.x, r.x + r.length));
                        stt.stations = Some(vec![r.y + r.width / 2.0]);
                    }
                }
                for (_, l) in self.links_of(&n.id) {
                    let face_of = |f: &FaceRef| self.plane(f, s, parts, &done, &state, &size);
                    match &l.rel {
                        Rel::Between {
                            a,
                            b: bf,
                            past_a,
                            past_b,
                        } => {
                            let (Some(pa), Some(pb)) = (face_of(a), face_of(bf)) else {
                                continue;
                            };
                            if pa.axis != pb.axis || pa.axis == 2 {
                                flag(
                                    &mut flags,
                                    &n.id,
                                    format!(
                                        "{} runs between two faces that are not parallel walls of a bay.",
                                        n.label()
                                    ),
                                );
                                continue;
                            }
                            let (xa, xb) = (num(past_a, e), num(past_b, e));
                            let (run, past) = if pa.at <= pb.at {
                                ((pa.axis, pa.at - xa, pb.at + xb), (xa, xb))
                            } else {
                                ((pa.axis, pb.at - xb, pa.at + xa), (xb, xa))
                            };
                            if stt.run.is_none() {
                                stt.past = past;
                            }
                            set_run(&mut stt, run, n, &mut flags);
                        }
                        Rel::Along {
                            face,
                            flush,
                            offset,
                        } => {
                            let Some(p) = face_of(face) else { continue };
                            if p.axis == 2 {
                                flag(
                                    &mut flags,
                                    &n.id,
                                    format!(
                                        "{} runs along a top or bottom; pick a side face.",
                                        n.label()
                                    ),
                                );
                                continue;
                            }
                            let Some(c) = centre else { continue };
                            let inward = if c[p.axis as usize] >= p.at {
                                1.0
                            } else {
                                -1.0
                            };
                            let off = num(offset, e);
                            let pos = match flush {
                                Face::Inside => p.at + inward * off - inward * b / 2.0,
                                Face::Axis => p.at + inward * off,
                                _ => p.at + inward * (off + b / 2.0),
                            };
                            set_across(&mut stt, p.axis, vec![round6(pos)], n, &mut flags);
                            if !self
                                .links_of(&n.id)
                                .iter()
                                .any(|(_, l)| matches!(l.rel, Rel::Between { .. }))
                                && !n.kind.layer()
                            {
                                if let Some((lo, hi)) =
                                    self.extent(&face.node, 1 - p.axis, s, parts, &done)
                                {
                                    set_run(&mut stt, (1 - p.axis, lo, hi), n, &mut flags);
                                }
                            }
                        }
                        Rel::OffsetFrom { face, offset, own } => {
                            let Some(p) = face_of(face) else { continue };
                            if p.axis == 2 {
                                flag(
                                    &mut flags,
                                    &n.id,
                                    format!(
                                        "{} is offset from a top or bottom; use \"flush\" for heights.",
                                        n.label()
                                    ),
                                );
                                continue;
                            }
                            let dir = if s.part(&face.node).is_some() {
                                let c = parts
                                    .placed
                                    .get(face.node.as_str())
                                    .map(centre_of)
                                    .unwrap_or([0.0, 0.0]);
                                if c[p.axis as usize] >= p.at {
                                    1.0
                                } else {
                                    -1.0
                                }
                            } else {
                                match done.get(face.node.as_str()) {
                                    Some(m) => {
                                        let mid = if m.run == p.axis {
                                            (m.start + m.end) / 2.0
                                        } else {
                                            (m.lo() + m.hi()) / 2.0
                                        };
                                        if p.at >= mid { 1.0 } else { -1.0 }
                                    }
                                    None => 1.0,
                                }
                            };
                            let at = p.at + dir * num(offset, e);
                            let pos = match own {
                                Face::East | Face::North | Face::End => at - b / 2.0,
                                Face::West | Face::South | Face::Start => at + b / 2.0,
                                _ => at,
                            };
                            set_across(&mut stt, p.axis, vec![round6(pos)], n, &mut flags);
                        }
                        Rel::Repeats {
                            from,
                            spacing,
                            up_to,
                            first,
                            range,
                        } => {
                            let (Some(pf), Some(pu)) = (face_of(from), face_of(up_to)) else {
                                continue;
                            };
                            if pf.axis != pu.axis || pf.axis == 2 {
                                flag(
                                    &mut flags,
                                    &n.id,
                                    format!(
                                        "{} repeats between faces that are not parallel.",
                                        n.label()
                                    ),
                                );
                                continue;
                            }
                            let sp_in = expr::eval(spacing, e).unwrap_or(0.0);
                            if let Some([lo, hi]) = range {
                                if sp_in < lo - 1e-9 || sp_in > hi + 1e-9 {
                                    flag(
                                        &mut flags,
                                        &n.id,
                                        format!(
                                            "{} spacing {sp_in}\" is outside the {lo}\" to {hi}\" allowed.",
                                            n.label()
                                        ),
                                    );
                                }
                            }
                            let sp = ft(sp_in);
                            if sp <= 0.0 {
                                flag(
                                    &mut flags,
                                    &n.id,
                                    format!("{} repeats at a spacing of 0.", n.label()),
                                );
                                continue;
                            }
                            let f0 = if first.trim().is_empty() {
                                sp
                            } else {
                                num(first, e)
                            };
                            let dir = if pu.at >= pf.at { 1.0 } else { -1.0 };
                            let mut out = Vec::new();
                            let mut x = pf.at + dir * f0;
                            while dir * (pu.at - x) > b / 2.0 + 1e-6 && out.len() < 2000 {
                                out.push(round6(x));
                                x += dir * sp;
                            }
                            out.sort_by(|a, b| a.partial_cmp(b).unwrap());
                            stt.spacing = Some(sp_in);
                            set_across(&mut stt, pf.axis, out, n, &mut flags);
                        }
                        Rel::SitsOn { on } => {
                            let mut top = f64::NEG_INFINITY;
                            let mut all = true;
                            for f in on {
                                match face_of(f) {
                                    Some(p) if p.axis == 2 => top = top.max(p.at),
                                    Some(_) => {
                                        flag(
                                            &mut flags,
                                            &n.id,
                                            format!(
                                                "{} sits on the {} of {}; it needs a top.",
                                                n.label(),
                                                f.face.label(),
                                                self.label_of(&f.node, s)
                                            ),
                                        );
                                        all = false;
                                    }
                                    None => all = false,
                                }
                            }
                            if all && top.is_finite() {
                                set_z0(&mut stt, round6(top), n, &mut flags);
                            }
                        }
                        Rel::Flush { own, with, offset } => {
                            let Some(p) = face_of(with) else { continue };
                            if p.axis != 2 {
                                flag(
                                    &mut flags,
                                    &n.id,
                                    format!(
                                        "{} is flush with a side face; flush sets a top or bottom.",
                                        n.label()
                                    ),
                                );
                                continue;
                            }
                            let at = p.at + num(offset, e);
                            let z0 = if *own == Face::Bottom { at } else { at - d };
                            set_z0(&mut stt, round6(z0), n, &mut flags);
                        }
                    }
                }
                // A sloped member's heights come from its roof.
                if n.kind.sloped() && stt.profile.is_empty() {
                    if let (Some(run), Some(_)) = (stt.run, &stt.stations) {
                        if let Some(prof) =
                            self.slope_profile(n, run, stt.past, stt.z0, s, parts, e)
                        {
                            let zs = prof.iter().flatten().map(|p| p[1]);
                            let (lo, hi) = zs
                                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| {
                                    (a.min(z), b.max(z))
                                });
                            stt.profile = prof;
                            if stt.z0.is_none() {
                                stt.z0 = Some(round6(lo));
                            }
                            stt.z1 = Some(round6(hi));
                        }
                    }
                }
                if n.kind == Kind::Opening && stt.z0.is_none() {
                    if let Some(p) = parts.placed.get(asm) {
                        stt.z0 = Some(p.bottom);
                        stt.z1 = Some(p.top);
                    }
                }
                if stt.run != before.run
                    || stt.stations != before.stations
                    || stt.z0 != before.z0
                    || stt.profile != before.profile
                {
                    moved = true;
                }
                if let (Some((run, a0, a1)), Some(sts), Some(z0)) =
                    (stt.run, stt.stations.clone(), stt.z0)
                {
                    if stt.across_axis.is_some_and(|ax| ax == run) {
                        flag(
                            &mut flags,
                            &n.id,
                            format!(
                                "{} is placed across and along the same direction; check its relationships.",
                                n.label()
                            ),
                        );
                    } else {
                        let z1 = stt.z1.unwrap_or(z0 + d);
                        done.insert(
                            n.id.as_str(),
                            Member {
                                node: n.id.clone(),
                                kind: n.kind,
                                role: n.role,
                                run,
                                start: round6(a0),
                                end: round6(a1),
                                stations: sts,
                                b,
                                d: if n.kind.sloped() { d } else { round6(z1 - z0) },
                                z0,
                                z1: round6(z1),
                                profile: stt.profile.clone(),
                                spacing: stt.spacing,
                            },
                        );
                        moved = true;
                    }
                }
                state.insert(n.id.as_str(), stt);
            }
            if !moved {
                break;
            }
        }
        // Patterns stop at openings in the same assembly.
        let openings: Vec<Member> = done
            .values()
            .filter(|m| m.kind == Kind::Opening)
            .cloned()
            .collect();
        for m in done.values_mut() {
            if m.kind == Kind::Opening || m.stations.len() < 2 {
                continue;
            }
            for o in &openings {
                if self.assembly_of(&o.node) != self.assembly_of(&m.node) || o.run != m.run {
                    continue;
                }
                let overlap = m.end.min(o.end) - m.start.max(o.start);
                if overlap <= 1e-6 {
                    continue;
                }
                let (lo, hi) = (o.lo(), o.hi());
                m.stations.retain(|st| *st < lo - 1e-6 || *st > hi + 1e-6);
            }
        }
        // What could not be placed, and why.
        for n in &self.nodes {
            if done.contains_key(n.id.as_str()) {
                continue;
            }
            let st = &state[n.id.as_str()];
            let mut missing = Vec::new();
            if st.run.is_none() {
                missing.push("where it runs (add \"runs between\" two faces)");
            }
            if st.stations.is_none() {
                missing.push(
                    "where it is across (add \"runs along\", \"is offset from\" or \"repeats\")",
                );
            }
            if st.z0.is_none() && !n.kind.sloped() {
                missing.push("its height (add \"sits on\" or \"is flush with\")");
            }
            let says = self
                .links_of(&n.id)
                .iter()
                .map(|(_, l)| l.rel.fixes())
                .collect::<Vec<_>>();
            let text = if missing.is_empty() {
                format!(
                    "{} could not be placed: a face it names is not placed, or its relationships go in a loop.",
                    n.label()
                )
            } else if says.is_empty() {
                format!(
                    "{} has no relationships yet: nothing says {}.",
                    n.label(),
                    missing.join(", ")
                )
            } else {
                format!(
                    "{} is not placed: nothing gives {}, or a face it names is not placed yet.",
                    n.label(),
                    missing.join(", ")
                )
            };
            flag(&mut flags, &n.id, text);
        }
        let members = done.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        (members, flags)
    }

    /// The roof profile of a truss or rafter: single lines as (along its
    /// run, z), per chord.
    fn slope_profile(
        &self,
        n: &Node,
        run: (u8, f64, f64),
        past: (f64, f64),
        bearing: Option<f64>,
        s: &Structure,
        parts: &PartsResolved,
        e: &Env,
    ) -> Option<Vec<Vec<[f64; 2]>>> {
        let roof_id = self.assembly_of(&n.id);
        let roof = s.part(roof_id)?;
        let at = parts.placed.get(roof_id)?;
        let PartKind::Roof { pitch, heel_ft, .. } = &roof.kind else {
            return None;
        };
        let p = pitch / 12.0;
        let (_, a0, a1) = run;
        // The bearing faces, inside the overhangs.
        let (w0, w1) = (a0 + past.0, a1 - past.1);
        Some(match n.kind {
            Kind::Truss => {
                let zb = bearing.unwrap_or(at.bottom - heel_ft);
                let top0 = zb + heel_ft;
                let mid = (w0 + w1) / 2.0;
                let ridge = top0 + (mid - w0) * p;
                let top = vec![
                    [a0, top0 - (w0 - a0) * p],
                    [w0, top0],
                    [mid, ridge],
                    [w1, top0],
                    [a1, top0 - (a1 - w1) * p],
                ];
                let bp = n
                    .params
                    .get("bottom_pitch")
                    .and_then(|v| expr::eval(v, e).ok())
                    .unwrap_or(0.0)
                    / 12.0;
                let bottom = if bp > 0.0 {
                    vec![[w0, zb], [mid, zb + (mid - w0) * bp], [w1, zb]]
                } else {
                    vec![[w0, zb], [w1, zb]]
                };
                vec![top, bottom]
            }
            _ => {
                // A rafter falls from its roof's high edge toward the other
                // end; which end is high is the one nearer the roof's top.
                let high_at_start = self.high_end_is_start(roof_id, run.0, at, s);
                let (hz, len) = (at.top, a1 - a0);
                let line = if high_at_start {
                    vec![[a0, hz + past.0 * p], [a1, hz + past.0 * p - len * p]]
                } else {
                    vec![[a0, hz + past.1 * p - len * p], [a1, hz + past.1 * p]]
                };
                vec![line]
            }
        })
    }

    /// For an attached roof, whether its high edge (the wall it hangs on)
    /// is at the low-coordinate end of a run along `axis`.
    fn high_end_is_start(&self, roof: &str, axis: u8, at: &Placed, s: &Structure) -> bool {
        let side = s.attached_side(roof);
        match (axis, side) {
            (1, Some(Side::South)) => false,
            (1, Some(Side::North)) => true,
            (0, Some(Side::West)) => false,
            (0, Some(Side::East)) => true,
            _ => at.rect.y >= 0.0,
        }
    }

    pub fn label_of<'a>(&'a self, id: &'a str, s: &'a Structure) -> &'a str {
        if let Some(n) = self.node(id) {
            return n.label();
        }
        match s.part(id) {
            Some(Part { name, .. }) if !name.is_empty() => name,
            _ => id,
        }
    }

    /// The extent along `axis` of what owns a face (so a rim along a floor
    /// edge runs the floor's length).
    fn extent(
        &self,
        node: &str,
        axis: u8,
        _s: &Structure,
        parts: &PartsResolved,
        done: &HashMap<&str, Member>,
    ) -> Option<(f64, f64)> {
        if let Some(p) = parts.placed.get(node) {
            let r = p.rect;
            return Some(if axis == 0 {
                (r.x, r.x + r.length)
            } else {
                (r.y, r.y + r.width)
            });
        }
        let m = done.get(node)?;
        Some(if m.run == axis {
            (m.start, m.end)
        } else {
            (m.lo(), m.hi())
        })
    }

    /// A face as a plane, once what owns it is placed far enough.
    fn plane(
        &self,
        f: &FaceRef,
        s: &Structure,
        parts: &PartsResolved,
        done: &HashMap<&str, Member>,
        state: &HashMap<&str, State>,
        size: &HashMap<&str, (f64, f64)>,
    ) -> Option<Plane> {
        if let Some(part) = s.part(&f.node) {
            return self.part_plane(part, f.face, parts.placed.get(&f.node)?);
        }
        if let Some(m) = done.get(f.node.as_str()) {
            let c = parts.placed.get(self.assembly_of(&m.node)).map(centre_of);
            return member_plane(m, f.face, c);
        }
        // Partly placed: heights and ends are usable before the rest.
        let st = state.get(f.node.as_str())?;
        let (_, d) = size.get(f.node.as_str()).copied().unwrap_or((0.0, 0.0));
        match f.face {
            Face::Top => st.z0.map(|z| Plane {
                axis: 2,
                at: st.z1.unwrap_or(z + d),
            }),
            Face::Bottom => st.z0.map(|z| Plane { axis: 2, at: z }),
            Face::Start => st.run.map(|(a, s0, _)| Plane { axis: a, at: s0 }),
            Face::End => st.run.map(|(a, _, s1)| Plane { axis: a, at: s1 }),
            _ => None,
        }
    }

    fn part_plane(&self, part: &Part, f: Face, at: &Placed) -> Option<Plane> {
        let r = at.rect;
        let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.length, r.y + r.width);
        let p = |axis, at| Some(Plane { axis, at });
        match (&part.kind, f) {
            (_, Face::Top) => p(2, at.top),
            (_, Face::Bottom) => p(2, at.bottom),
            (PartKind::Wall { side, .. }, _) => {
                let t = ft(self.assembly_num(&part.id, "t", 5.5));
                let (axis, out, inward) = match side {
                    Side::South => (1, y0, 1.0),
                    Side::North => (1, y1, -1.0),
                    Side::West => (0, x0, 1.0),
                    Side::East => (0, x1, -1.0),
                };
                let (run0, run1) = if axis == 1 { (x0, x1) } else { (y0, y1) };
                let named = |s: Side| -> Option<f64> {
                    let (ax, hi) = match s {
                        Side::North => (1, true),
                        Side::South => (1, false),
                        Side::East => (0, true),
                        Side::West => (0, false),
                    };
                    if ax == axis {
                        let outer_hi = inward < 0.0;
                        Some(if hi == outer_hi {
                            out
                        } else {
                            out + inward * t
                        })
                    } else {
                        None
                    }
                };
                match f {
                    Face::Outside => p(axis, out),
                    Face::Inside => p(axis, out + inward * t),
                    Face::Axis => p(axis, out + inward * t / 2.0),
                    Face::Start => p(1 - axis, run0),
                    Face::End => p(1 - axis, run1),
                    Face::North => named(Side::North).map(|v| Plane { axis: 1, at: v }),
                    Face::South => named(Side::South).map(|v| Plane { axis: 1, at: v }),
                    Face::East => named(Side::East).map(|v| Plane { axis: 0, at: v }),
                    Face::West => named(Side::West).map(|v| Plane { axis: 0, at: v }),
                    _ => None,
                }
            }
            (PartKind::Beam { .. } | PartKind::Posts { .. }, _) => {
                let axis = if r.width.abs() < 1e-9 { 1 } else { 0 };
                let line = if axis == 1 { y0 } else { x0 };
                match f {
                    Face::Start => p(1 - axis, if axis == 1 { x0 } else { y0 }),
                    Face::End => p(1 - axis, if axis == 1 { x1 } else { y1 }),
                    _ => p(axis, line),
                }
            }
            (_, Face::North) => p(1, y1),
            (_, Face::South) => p(1, y0),
            (_, Face::East) => p(0, x1),
            (_, Face::West) => p(0, x0),
            _ => None,
        }
    }
}

fn member_plane(m: &Member, f: Face, centre: Option<[f64; 2]>) -> Option<Plane> {
    let (run, across) = (m.run, m.across());
    let p = |axis, at| Some(Plane { axis, at });
    let side = |axis: u8, hi: bool| {
        if axis == run {
            if hi { m.end } else { m.start }
        } else if hi {
            m.hi()
        } else {
            m.lo()
        }
    };
    match f {
        Face::Top => p(2, m.z1),
        Face::Bottom => p(2, m.z0),
        Face::East => p(0, side(0, true)),
        Face::West => p(0, side(0, false)),
        Face::North => p(1, side(1, true)),
        Face::South => p(1, side(1, false)),
        Face::Start => p(run, m.start),
        Face::End => p(run, m.end),
        Face::Axis => p(across, (m.lo() + m.hi()) / 2.0),
        Face::Inside | Face::Outside => {
            let c = centre?[across as usize];
            let mid = (m.lo() + m.hi()) / 2.0;
            let inside_hi = c > mid;
            let hi = if f == Face::Inside {
                inside_hi
            } else {
                !inside_hi
            };
            p(across, if hi { m.hi() } else { m.lo() })
        }
    }
}

fn centre_of(p: &Placed) -> [f64; 2] {
    [
        p.rect.x + p.rect.length / 2.0,
        p.rect.y + p.rect.width / 2.0,
    ]
}

fn num(src: &str, e: &Env) -> f64 {
    if src.trim().is_empty() {
        return 0.0;
    }
    expr::eval(src, e).map(ft).unwrap_or(0.0)
}

fn round6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

impl Tree {
    /// A node's formula names: its assembly's numbers (`joist_d`), then its
    /// own params.
    pub fn env_of(&self, n: &Node) -> Env {
        let mut e = Env::new();
        let asm = self.assembly.get(self.assembly_of(&n.id));
        for _ in 0..3 {
            for (k, v) in asm.into_iter().flatten().chain(&n.params) {
                if let Ok(x) = expr::eval(v, &e) {
                    e.insert(k.clone(), x);
                }
            }
        }
        // Values linked from other nodes and function nodes (dotted names).
        for (_, f) in Self::fields(n) {
            for nm in Self::names_in(&f) {
                if !e.contains_key(&nm)
                    && let Some(x) = self.value_of(&n.id, &nm)
                {
                    e.insert(nm, x);
                }
            }
        }
        e
    }
}

fn set_run(st: &mut State, run: (u8, f64, f64), n: &Node, flags: &mut Vec<Flag>) {
    match st.run {
        Some(old)
            if old.0 != run.0 || (old.1 - run.1).abs() > EPS || (old.2 - run.2).abs() > EPS =>
        {
            let text = format!(
                "{} is given two different runs; the first is used.",
                n.label()
            );
            if !flags.iter().any(|f| f.node == n.id && f.text == text) {
                flags.push(Flag {
                    node: n.id.clone(),
                    text,
                });
            }
        }
        Some(_) => {}
        None => st.run = Some((run.0, round6(run.1), round6(run.2))),
    }
}

fn set_across(st: &mut State, axis: u8, sts: Vec<f64>, n: &Node, flags: &mut Vec<Flag>) {
    match &st.stations {
        Some(old)
            if old.len() != sts.len()
                || old.iter().zip(&sts).any(|(a, b)| (a - b).abs() > EPS)
                || st.across_axis != Some(axis) =>
        {
            let text = format!(
                "{} is placed across by two relationships that disagree; the first is used.",
                n.label()
            );
            if !flags.iter().any(|f| f.node == n.id && f.text == text) {
                flags.push(Flag {
                    node: n.id.clone(),
                    text,
                });
            }
        }
        Some(_) => {}
        None => {
            st.stations = Some(sts);
            st.across_axis = Some(axis);
        }
    }
}

fn set_z0(st: &mut State, z0: f64, n: &Node, flags: &mut Vec<Flag>) {
    match st.z0 {
        Some(old) if (old - z0).abs() > EPS => {
            let text = format!(
                "{} is given two heights that disagree by {:.3}\"; the first is used.",
                n.label(),
                (old - z0).abs() * 12.0
            );
            if !flags.iter().any(|f| f.node == n.id && f.text == text) {
                flags.push(Flag {
                    node: n.id.clone(),
                    text,
                });
            }
        }
        Some(_) => {}
        None => st.z0 = Some(z0),
    }
}
