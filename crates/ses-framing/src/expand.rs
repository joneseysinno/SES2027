//! Expanding a floor system into members, then checking them and the
//! details that carry their loads. Nothing here is stored: it is all
//! rebuilt from the template, the floor's own changes and its outline,
//! so any edit re-frames and re-checks the floor.

use serde::Serialize;
use ses_wood::joist::{JoistCheck, JoistDemand, JoistSection, check_joist};

use crate::detail::{Capacity, Connection, Repeat, detail};
use crate::spec::{Axis, Evidence, FloorSystem, SupportKind, WallAbove};
use crate::template::{FloorTemplate, Rule, template};

/// The floor's plan rectangle, ft (x east, y north).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Outline {
    pub x: f64,
    pub y: f64,
    pub length: f64,
    pub width: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberKind {
    Joist,
    /// A joist doubled under a wall above.
    Doubled,
    Trimmer,
    Header,
    /// A joist cut short by an opening, hung off a header.
    Tail,
    Rim,
    Blocking,
    /// An interior support line (the beam system, designed on its own).
    Beam,
}

impl MemberKind {
    /// The catalog thing this derived member shows. A doubled joist and a
    /// tail joist are both [`ses_building::Thing::Joist`]: the doubling and
    /// the cut are roles, not new kinds. The beam is the beam system.
    pub fn thing(self) -> ses_building::Thing {
        match self {
            Self::Joist | Self::Doubled | Self::Tail => ses_building::Thing::Joist,
            Self::Trimmer => ses_building::Thing::Trimmer,
            Self::Header => ses_building::Thing::Header,
            Self::Rim => ses_building::Thing::Rim,
            Self::Blocking => ses_building::Thing::Blocking,
            Self::Beam => ses_building::Thing::Beam,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Joist => "Joist",
            Self::Doubled => "Doubled joist",
            Self::Trimmer => "Trimmer",
            Self::Header => "Header",
            Self::Tail => "Tail joist",
            Self::Rim => "Rim",
            Self::Blocking => "Blocking",
            Self::Beam => "Beam",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Member {
    pub id: String,
    pub kind: MemberKind,
    /// "11 7/8\" TJI 210", "(2) 2x10 DF-L No.2", "1 1/4\" LSL rim board".
    pub label: String,
    pub plies: u8,
    /// Ends in plan, ft.
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub length_ft: f64,
    /// The rule that made it, when not the plain pattern.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// Index into `Framing::checks`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<usize>,
}

/// One check of a group of identical members.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MemberCheck {
    pub label: String,
    pub section: JoistSection,
    pub demand: JoistDemand,
    pub count: usize,
    pub result: Result<JoistCheck, String>,
    /// Assumptions specific to this group.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl MemberCheck {
    pub fn ratio(&self) -> Option<f64> {
        self.result.as_ref().ok().map(|c| c.ratio)
    }
}

/// A detail as used on this floor: how many places, how much length, and
/// the largest load it carries on the way down.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DetailUse {
    pub connection: Connection,
    pub detail: String,
    pub places: usize,
    pub length_ft: f64,
    /// Largest load at one place, lb (gravity, dead + live).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub demand_lb: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capacity_lb: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f64>,
}

/// How serious a finding is. Not a place in the building
/// ([`ses_building::Rank`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Problem,
    Warn,
    Info,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub level: Level,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Framing {
    pub mark: String,
    pub template: String,
    pub template_name: String,
    pub section: String,
    pub spacing_in: f64,
    pub dead_psf: f64,
    pub live_psf: f64,
    /// Structural depth (joist + sheathing), in.
    pub depth_in: f64,
    pub outline: Outline,
    pub span: Axis,
    pub members: Vec<Member>,
    pub checks: Vec<MemberCheck>,
    pub details: Vec<DetailUse>,
    pub findings: Vec<Finding>,
    pub cites: Vec<String>,
    pub evidence: Vec<Evidence>,
    /// Walls standing on the floor, floor-relative, for the plan.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub walls_above: Vec<WallAbove>,
}

impl Framing {
    pub fn worst_ratio(&self) -> Option<f64> {
        self.checks
            .iter()
            .filter_map(MemberCheck::ratio)
            .chain(self.details.iter().filter_map(|d| d.ratio))
            .reduce(f64::max)
    }

    pub fn count(&self, kind: MemberKind) -> usize {
        self.members.iter().filter(|m| m.kind == kind).count()
    }
}

const EPS: f64 = 0.01;

/// Local frame: `u` along the joists, `v` across them.
struct Frame {
    o: Outline,
    axis: Axis,
}

impl Frame {
    fn span(&self) -> f64 {
        match self.axis {
            Axis::X => self.o.length,
            Axis::Y => self.o.width,
        }
    }
    fn across(&self) -> f64 {
        match self.axis {
            Axis::X => self.o.width,
            Axis::Y => self.o.length,
        }
    }
    /// Floor-relative plan (x, y from the south-west corner) to (u, v).
    fn uv(&self, p: [f64; 2]) -> [f64; 2] {
        match self.axis {
            Axis::X => p,
            Axis::Y => [p[1], p[0]],
        }
    }
    /// (u, v) to absolute plan.
    fn plan(&self, u: f64, v: f64) -> [f64; 2] {
        match self.axis {
            Axis::X => [self.o.x + u, self.o.y + v],
            Axis::Y => [self.o.x + v, self.o.y + u],
        }
    }
}

/// What ends a piece of joist line at one end.
#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    /// The floor's edge: bears on the wall below, into the rim.
    Edge,
    Support(SupportKind),
    /// Hangs off a header at an opening.
    Header,
}

struct Piece {
    kind: MemberKind,
    plies: u8,
    v: f64,
    u0: f64,
    u1: f64,
    ends: [End; 2],
    rule: Option<String>,
    /// Check group key.
    group: String,
}

/// Frame `spec` on a floor whose plan rectangle is `outline`.
pub fn frame(spec: &FloorSystem, outline: Outline) -> Framing {
    let mut findings = Vec::new();
    let Some(t) = template(&spec.template) else {
        return empty(spec, outline, format!("No floor template {} in the library.", spec.template));
    };
    let joist = spec.joist.clone().unwrap_or_else(|| t.joist.clone());
    let s_in = spec.spacing_in.filter(|s| *s > 0.0).unwrap_or(t.spacing_in);
    let s = s_in / 12.0;
    let dead = t.dead_psf();
    let live = spec.live_psf.unwrap_or(t.live_psf);
    let f = Frame { o: outline, axis: spec.span };
    let (l, w) = (f.span(), f.across());
    if !(l > 0.0 && w > 0.0) {
        return empty(spec, outline, "The floor has no plan size yet.".into());
    }
    let has = |want: fn(&Rule) -> bool| t.rules.iter().find(|r| want(r)).copied();

    // Stations along the span: the two edges and the interior supports.
    let mut stations: Vec<(f64, End)> = vec![(0.0, End::Edge), (l, End::Edge)];
    for sp in &spec.supports {
        if sp.at_ft > EPS && sp.at_ft < l - EPS {
            stations.push((sp.at_ft, End::Support(sp.kind)));
        } else {
            findings.push(Finding { level: Level::Warn, text: format!("Support {} at {:.2} ft is outside the {:.2} ft span; left out.", sp.mark, sp.at_ft, l) });
        }
    }
    stations.sort_by(|a, b| a.0.total_cmp(&b.0));
    let bays: Vec<(f64, End, f64, End)> = stations.windows(2).map(|p| (p[0].0, p[0].1, p[1].0, p[1].1)).collect();
    let at_station = |u: f64| stations.iter().any(|(x, _)| (x - u).abs() < 0.25);
    let station_end = |u: f64| stations.iter().find(|(x, _)| (x - u).abs() < 0.25).map(|(_, e)| *e).unwrap_or(End::Header);

    // Joist lines across the floor; the edges are rim.
    let mut lines: Vec<f64> = Vec::new();
    let mut k = 1;
    while (k as f64) * s < w - 0.1 {
        lines.push(k as f64 * s);
        k += 1;
    }

    let mut pieces: Vec<Piece> = Vec::new();
    // Doubled or trimmer lines: (v, bay index, kind, rule).
    let mut doubles: Vec<(f64, usize, MemberKind, String)> = Vec::new();
    let mut headers: Vec<(f64, f64, f64, f64, String)> = Vec::new(); // u, v0, v1, tail length, opening
    let mut cuts: Vec<(f64, f64, f64, f64)> = Vec::new(); // u0, u1, v0, v1 in local

    if has(|r| matches!(r, Rule::OpeningFraming)).is_some() || !spec.openings.is_empty() {
        for o in &spec.openings {
            let a = f.uv([o.x0.min(o.x1), o.y0.min(o.y1)]);
            let b = f.uv([o.x0.max(o.x1), o.y0.max(o.y1)]);
            let (u0, u1, v0, v1) = (a[0].min(b[0]).max(0.0), a[0].max(b[0]).min(l), a[1].min(b[1]).max(0.0), a[1].max(b[1]).min(w));
            if u1 - u0 < EPS || v1 - v0 < EPS {
                findings.push(Finding { level: Level::Warn, text: format!("Opening {} is outside the floor; left out.", o.name) });
                continue;
            }
            cuts.push((u0, u1, v0, v1));
            if has(|r| matches!(r, Rule::OpeningFraming)).is_none() {
                continue;
            }
            for (bi, (a, _, b, _)) in bays.iter().enumerate() {
                if u1 <= a + EPS || u0 >= b - EPS {
                    continue;
                }
                for ue in [u0, u1] {
                    if ue > a + EPS && ue < b - EPS && !at_station(ue) {
                        let tail = if ue == u0 { ue - a } else { b - ue };
                        headers.push((ue, v0, v1, tail, o.name.clone()));
                    }
                }
                for ve in [v0, v1] {
                    if ve > 0.1 && ve < w - 0.1 {
                        doubles.push((ve, bi, MemberKind::Trimmer, format!("Opening {}", o.name)));
                    }
                }
            }
        }
    }
    if let Some(Rule::DoubleUnderParallelWalls { within_in }) = has(|r| matches!(r, Rule::DoubleUnderParallelWalls { .. })) {
        for wa in &spec.walls_above {
            let (a, b) = (f.uv(wa.a), f.uv(wa.b));
            if (b[1] - a[1]).abs() > (b[0] - a[0]).abs() {
                // On a beam or bearing line it bears there, not on joists.
                let u = (a[0] + b[0]) / 2.0;
                if stations.iter().any(|(x, _)| (x - u).abs() < 0.5) {
                    continue;
                }
                findings.push(Finding { level: Level::Warn, text: format!("Wall {} above crosses the joists: check its line load on them and block under it.", wa.name) });
                continue;
            }
            let vw = (a[1] + b[1]) / 2.0;
            let (wu0, wu1) = (a[0].min(b[0]), a[0].max(b[0]));
            let near = lines.iter().copied().min_by(|x, y| (x - vw).abs().total_cmp(&(y - vw).abs()));
            let v = match near {
                Some(x) if (x - vw).abs() <= within_in / 12.0 => x,
                _ => vw,
            };
            for (bi, (a, _, b, _)) in bays.iter().enumerate() {
                if wu1 > a + EPS && wu0 < b - EPS {
                    doubles.push((v, bi, MemberKind::Doubled, format!("Wall {} above", wa.name)));
                }
            }
        }
    } else if !spec.walls_above.is_empty() {
        findings.push(Finding { level: Level::Info, text: "This template has no rule for walls above; joists under them are not doubled.".into() });
    }

    // Plain joist lines, cut at openings and replaced where doubled.
    let near_double = |v: f64, bi: usize| doubles.iter().find(|(x, b, _, _)| *b == bi && (x - v).abs() < 0.17);
    for &v in &lines {
        for (bi, (a, ea, b, eb)) in bays.iter().enumerate() {
            if near_double(v, bi).is_some() {
                continue;
            }
            let cut = cuts.iter().find(|(u0, u1, v0, v1)| v > v0 + EPS && v < v1 - EPS && *u1 > a + EPS && *u0 < b - EPS);
            let group = format!("bay{bi}");
            match cut {
                None => pieces.push(Piece { kind: MemberKind::Joist, plies: 1, v, u0: *a, u1: *b, ends: [*ea, *eb], rule: None, group }),
                Some((u0, u1, _, _)) => {
                    if *u0 > a + EPS {
                        let end = station_end(*u0);
                        let kind = if end == End::Header { MemberKind::Tail } else { MemberKind::Joist };
                        pieces.push(Piece { kind, plies: 1, v, u0: *a, u1: *u0, ends: [*ea, end], rule: None, group: if kind == MemberKind::Tail { format!("tail{bi}a") } else { group.clone() } });
                    }
                    if *u1 < b - EPS {
                        let end = station_end(*u1);
                        let kind = if end == End::Header { MemberKind::Tail } else { MemberKind::Joist };
                        pieces.push(Piece { kind, plies: 1, v, u0: *u1, u1: *b, ends: [end, *eb], rule: None, group: if kind == MemberKind::Tail { format!("tail{bi}b") } else { group } });
                    }
                }
            }
        }
    }
    for (v, bi, kind, rule) in &doubles {
        let (a, ea, b, eb) = bays[*bi];
        if pieces.iter().any(|p| p.kind == *kind && p.plies == 2 && (p.v - v).abs() < 0.17 && (p.u0 - a).abs() < EPS) {
            continue;
        }
        pieces.push(Piece { kind: *kind, plies: 2, v: *v, u0: a, u1: b, ends: [ea, eb], rule: Some(rule.clone()), group: format!("{}{bi}", kind.label()) });
    }
    pieces.sort_by(|a, b| a.v.total_cmp(&b.v).then(a.u0.total_cmp(&b.u0)));

    // Checks, one per group.
    let mut checks: Vec<MemberCheck> = Vec::new();
    let mut group_ix: std::collections::BTreeMap<String, usize> = Default::default();
    let demand = |span: f64, spacing_in: f64| JoistDemand { span_ft: span, spacing_in, dead_psf: dead, live_psf: live, live_limit: t.live_limit, total_limit: t.total_limit };
    for p in &pieces {
        if group_ix.contains_key(&p.group) {
            continue;
        }
        let span = p.u1 - p.u0;
        let (label, d, notes) = match p.kind {
            MemberKind::Joist => (format!("Joists, {:.2} ft span", span), demand(span, s_in), vec![]),
            MemberKind::Tail => (format!("Tail joists, {:.2} ft", span), demand(span, s_in), vec![]),
            MemberKind::Doubled => (format!("Doubled joist, {:.2} ft span ({})", span, p.rule.as_deref().unwrap_or("")), demand(span, s_in), vec!["The wall's own line load is not added yet; enter it once interior walls carry their weight.".into()]),
            MemberKind::Trimmer => {
                let wide = cuts.iter().map(|c| c.3 - c.2).fold(0.0, f64::max);
                (format!("Trimmers, {:.2} ft span", span), demand(span, (s + wide / 2.0) * 12.0), vec!["The header's reaction is spread along the trimmer as if uniform (half the opening width added to its tributary width).".into()])
            }
            _ => continue,
        };
        let sec = joist.with_plies(p.plies);
        group_ix.insert(p.group.clone(), checks.len());
        let count = pieces.iter().filter(|q| q.group == p.group).count();
        checks.push(MemberCheck { label, result: check_joist(&d, &sec), section: sec, demand: d, count, notes });
    }
    let mut header_checks = Vec::new();
    for (_, v0, v1, tail, name) in &headers {
        let sec = joist.with_plies(2);
        let d = demand(v1 - v0, tail / 2.0 * 12.0);
        header_checks.push(checks.len());
        checks.push(MemberCheck { label: format!("Header at opening {name}, {:.2} ft", v1 - v0), result: check_joist(&d, &sec), section: sec, demand: d, count: 1, notes: vec![format!("Carries the tail joists: tributary width is half the {:.2} ft tail.", tail)] });
    }

    // Members, in plan.
    let mut members: Vec<Member> = Vec::new();
    let label = |plies: u8| joist.with_plies(plies).label();
    for (i, p) in pieces.iter().enumerate() {
        members.push(Member {
            id: format!("{}{}", short(p.kind), i + 1),
            kind: p.kind,
            label: label(p.plies),
            plies: p.plies,
            a: f.plan(p.u0, p.v),
            b: f.plan(p.u1, p.v),
            length_ft: p.u1 - p.u0,
            rule: p.rule.clone(),
            check: group_ix.get(&p.group).copied(),
        });
    }
    for (i, (u, v0, v1, _, name)) in headers.iter().enumerate() {
        members.push(Member { id: format!("H{}", i + 1), kind: MemberKind::Header, label: label(2), plies: 2, a: f.plan(*u, *v0), b: f.plan(*u, *v1), length_ft: v1 - v0, rule: Some(format!("Opening {name}")), check: header_checks.get(i).copied() });
    }
    for (i, (a, b)) in [((0.0, 0.0), (0.0, w)), ((l, 0.0), (l, w)), ((0.0, 0.0), (l, 0.0)), ((0.0, w), (l, w))].into_iter().enumerate() {
        members.push(Member { id: format!("R{}", i + 1), kind: MemberKind::Rim, label: t.rim.into(), plies: 1, a: f.plan(a.0, a.1), b: f.plan(b.0, b.1), length_ft: if i < 2 { w } else { l }, rule: None, check: None });
    }
    for (i, sp) in spec.supports.iter().filter(|sp| sp.at_ft > EPS && sp.at_ft < l - EPS).enumerate() {
        members.push(Member { id: format!("S{}", i + 1), kind: MemberKind::Beam, label: if sp.mark.is_empty() { sp.kind.label().into() } else { sp.mark.clone() }, plies: 1, a: f.plan(sp.at_ft, 0.0), b: f.plan(sp.at_ft, w), length_ft: w, rule: None, check: None });
    }

    // Blocking.
    let mut edge_blocks = 0usize;
    let mut edge_block_lf = 0.0;
    let mut edges_v = vec![0.0];
    edges_v.extend(lines.iter().copied());
    edges_v.push(w);
    let in_cut = |u: f64, v: f64| cuts.iter().any(|(u0, u1, v0, v1)| u > *u0 && u < *u1 && v > *v0 && v < *v1);
    let mut nb = 0;
    if let Some(Rule::ParallelEdgeBlocking { bays: n, every_ft }) = has(|r| matches!(r, Rule::ParallelEdgeBlocking { .. })) {
        let n = n as usize;
        let spaces: Vec<(f64, f64)> = edges_v.windows(2).map(|p| (p[0], p[1])).collect();
        let picks: Vec<(f64, f64)> = spaces.iter().take(n).chain(spaces.iter().rev().take(n)).copied().collect();
        let mut u = every_ft;
        while u < l - 0.5 && every_ft > 0.0 {
            if !at_station(u) {
                for (va, vb) in &picks {
                    if in_cut(u, (va + vb) / 2.0) {
                        continue;
                    }
                    nb += 1;
                    edge_blocks += 1;
                    edge_block_lf += vb - va;
                    members.push(Member { id: format!("B{nb}"), kind: MemberKind::Blocking, label: t.blocking.into(), plies: 1, a: f.plan(u, *va), b: f.plan(u, *vb), length_ft: vb - va, rule: Some("Edge blocking".into()), check: None });
                }
            }
            u += every_ft;
        }
    }
    if let Some(Rule::MidspanBlocking { over_ft }) = has(|r| matches!(r, Rule::MidspanBlocking { .. })) {
        for (a, _, b, _) in &bays {
            if b - a > over_ft {
                let u = (a + b) / 2.0;
                for p in edges_v.windows(2) {
                    if in_cut(u, (p[0] + p[1]) / 2.0) {
                        continue;
                    }
                    nb += 1;
                    members.push(Member { id: format!("B{nb}"), kind: MemberKind::Blocking, label: t.blocking.into(), plies: 1, a: f.plan(u, p[0]), b: f.plan(u, p[1]), length_ft: p[1] - p[0], rule: Some("Mid-span blocking".into()), check: None });
                }
            }
        }
    }

    // Details: where each connection is used, and the load it carries.
    let mut uses: std::collections::BTreeMap<Connection, DetailUse> = Default::default();
    let mut add = |c: Connection, places: usize, length_ft: f64, load: Option<f64>, width_in: f64| {
        let key = spec.detail_for(c.id(), t.detail(c)).to_string();
        let e = uses.entry(c).or_insert(DetailUse { connection: c, detail: key, places: 0, length_ft: 0.0, demand_lb: None, capacity_lb: None, ratio: None });
        e.places += places;
        e.length_ft += length_ft;
        if let Some(lb) = load {
            e.demand_lb = Some(e.demand_lb.unwrap_or(0.0).max(lb));
            if let Some(d) = detail(&e.detail) {
                let cap = match d.capacity {
                    Capacity::Bearing { fc_perp_psi, length_in } => Some(fc_perp_psi * width_in * length_in),
                    Capacity::Allowable { lb } => Some(lb),
                    _ => None,
                };
                if let Some(cap) = cap {
                    let r = lb / cap;
                    if e.ratio.is_none_or(|x| r > x) {
                        e.ratio = Some(r);
                        e.capacity_lb = Some(cap);
                    }
                }
            }
        }
    };
    let reaction = |p: &Piece| group_ix.get(&p.group).and_then(|i| checks[*i].result.as_ref().ok()).map(|c| c.reaction_lb);
    let width = |plies: u8| joist.with_plies(plies).width_in() * plies as f64;
    let mut joist_lf = 0.0;
    for p in &pieces {
        joist_lf += p.u1 - p.u0;
        let r = reaction(p);
        for e in p.ends {
            match e {
                End::Edge => {
                    add(Connection::JoistBearing, 1, 0.0, r, width(p.plies));
                    add(Connection::JoistToRim, 1, 0.0, None, 0.0);
                }
                End::Support(SupportKind::FlushBeam) | End::Header => add(Connection::JoistToFlushBeam, 1, 0.0, r, width(p.plies)),
                End::Support(_) => add(Connection::JoistBearing, 1, 0.0, r, width(p.plies)),
            }
        }
        if p.plies > 1 {
            add(Connection::PlyToPly, 0, p.u1 - p.u0, None, 0.0);
        }
    }
    for (i, (_, v0, v1, _, _)) in headers.iter().enumerate() {
        let r = header_checks.get(i).and_then(|c| checks[*c].result.as_ref().ok()).map(|c| c.reaction_lb);
        add(Connection::HeaderToTrimmer, 2, 0.0, r, width(2));
        add(Connection::PlyToPly, 0, v1 - v0, None, 0.0);
    }
    let rim_lf = 2.0 * (l + w);
    add(Connection::SheathingToJoist, 0, joist_lf + rim_lf, None, 0.0);
    add(Connection::RimToSill, 0, rim_lf, None, 0.0);
    if edge_blocks > 0 {
        add(Connection::BlockingToSill, edge_blocks, 0.0, None, 0.0);
        add(Connection::SheathingToBlocking, 0, edge_block_lf, None, 0.0);
    }
    let details: Vec<DetailUse> = uses.into_values().collect();

    // Findings.
    for c in &checks {
        match &c.result {
            Ok(r) if !r.passes => findings.push(Finding { level: Level::Problem, text: format!("{}: {} fails at {:.0}% ({}).", c.label, r.section, r.ratio * 100.0, r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)).map(|i| i.name.as_str()).unwrap_or("")) }),
            Err(e) => findings.push(Finding { level: Level::Problem, text: format!("{}: {e}", c.label) }),
            _ => {}
        }
    }
    let mut unverified = std::collections::BTreeSet::new();
    for c in &checks {
        if let Ok(r) = &c.result {
            for n in r.notes.iter().filter(|n| n.contains("not yet checked")) {
                unverified.insert(n.clone());
            }
        }
    }
    for n in unverified {
        findings.push(Finding { level: Level::Warn, text: n });
    }
    for d in &details {
        match detail(&d.detail) {
            None => findings.push(Finding { level: Level::Problem, text: format!("{}: no detail {} in the library.", d.connection.label(), d.detail) }),
            Some(x) => {
                if d.connection != x.connection {
                    findings.push(Finding { level: Level::Problem, text: format!("{}: detail {} is for {}.", d.connection.label(), x.name, x.connection.label()) });
                }
                if let Some(r) = d.ratio.filter(|r| *r > 1.0) {
                    findings.push(Finding { level: Level::Problem, text: format!("{} ({}) carries {:.0} lb, {:.0}% of what it can.", d.connection.label(), x.name, d.demand_lb.unwrap_or(0.0), r * 100.0) });
                }
                if x.capacity == Capacity::NotSet && d.demand_lb.is_some() {
                    findings.push(Finding { level: Level::Warn, text: format!("{} ({}) carries up to {:.0} lb; an engineer must pick the product and enter its allowable load.", d.connection.label(), x.name, d.demand_lb.unwrap_or(0.0)) });
                }
            }
        }
    }
    if t.checked.is_none() {
        findings.push(Finding { level: Level::Info, text: format!("Template {} has not been checked by an engineer.", t.key) });
    }
    findings.sort_by_key(|f| f.level);

    Framing {
        mark: if spec.mark.is_empty() { t.mark.into() } else { spec.mark.clone() },
        template: t.key.into(),
        template_name: t.name.into(),
        section: joist.label(),
        spacing_in: s_in,
        dead_psf: dead,
        live_psf: live,
        depth_in: t.depth_in(&joist),
        outline,
        span: spec.span,
        members,
        checks,
        details,
        findings,
        cites: t.cites.iter().map(|c| c.to_string()).collect(),
        evidence: spec.evidence.clone(),
        walls_above: spec.walls_above.clone(),
    }
}

fn short(k: MemberKind) -> &'static str {
    match k {
        MemberKind::Joist => "J",
        MemberKind::Doubled => "DJ",
        MemberKind::Trimmer => "T",
        MemberKind::Header => "H",
        MemberKind::Tail => "TJ",
        MemberKind::Rim => "R",
        MemberKind::Blocking => "B",
        MemberKind::Beam => "S",
    }
}

fn empty(spec: &FloorSystem, outline: Outline, why: String) -> Framing {
    Framing {
        mark: spec.mark.clone(),
        template: spec.template.clone(),
        template_name: String::new(),
        section: String::new(),
        spacing_in: 0.0,
        dead_psf: 0.0,
        live_psf: 0.0,
        depth_in: 0.0,
        outline,
        span: spec.span,
        members: vec![],
        checks: vec![],
        details: vec![],
        findings: vec![Finding { level: Level::Problem, text: why }],
        cites: vec![],
        evidence: spec.evidence.clone(),
        walls_above: spec.walls_above.clone(),
    }
}

/// The template a floor system calls out.
pub fn template_of(spec: &FloorSystem) -> Option<FloorTemplate> {
    template(&spec.template)
}

/// Fastener repeat of the detail used on `connection`, for schedules.
pub fn repeat_of(d: &DetailUse) -> Option<Repeat> {
    detail(&d.detail).map(|x| x.repeat)
}
