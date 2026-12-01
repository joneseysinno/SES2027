//! Relationships found from the fields: contacts, joints, bores, zones.
//!
//! Nothing here is drawn or typed in by a drafter. Two parts are related
//! because their fields say so:
//!
//! * **contact**: A's surface points where `|d_B| <= tol`;
//! * **interference**: A's surface points where `d_B < -tol`;
//! * **joint form** (lap, tee, butt), from probing the fields beside and
//!   behind the contact patch;
//! * **welds**: a bead belongs to the parts whose surfaces pass through its
//!   root line;
//! * **bores**: holes in different parts that share an axis;
//! * **zones**: clearance is a zone's surface measured in each part's field.
//!
//! Because the relations are derived, they are always current. Storing them
//! in the graph (as `draft.contact` / `draft.joins` edges) is a cache that
//! can be rebuilt, never the source of truth.

use serde::{Deserialize, Serialize};

use crate::cloud::{self, Cloud};
use crate::geom::*;
use crate::model::{Assembly, ZoneKind};
use crate::sdf::Shape;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Surfaces closer than this count as touching.
    pub contact_tol: f64,
    /// Point spacing used to sample contact regions.
    pub spacing: f64,
    /// How far a bead's root may sit from a part's surface.
    pub bead_tol: f64,
    pub seed: u64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            contact_tol: 0.02,
            spacing: 0.25,
            bead_tol: 0.06,
            seed: 2027,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JointForm {
    /// Face on face (doubler on web).
    Lap,
    /// One part's edge against another's face (stiffener on web). `b` is
    /// the stem.
    Tee,
    /// Edge against edge (doubler end against cheek plate).
    Butt,
    /// The parts overlap: a modelling error or a fit-up clash.
    Interference,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Contact {
    /// For a tee, `a` is the through member and `b` the stem.
    pub a: String,
    pub b: String,
    pub form: JointForm,
    pub centroid: V3,
    /// Along the patch's long direction.
    pub axis: V3,
    /// Across the patch.
    pub width_axis: V3,
    /// Unit normal pointing out of `a` toward `b`.
    pub normal: V3,
    pub length: f64,
    pub width: f64,
    /// Approximate touching area.
    pub area: f64,
    /// Deepest overlap (0 when the parts only touch).
    pub overlap: f64,
    /// Weld beads that join this pair.
    pub beads: Vec<String>,
    pub weld_length: f64,
    /// Bores (indexes into `Relations::bores`) through both parts.
    pub bores: Vec<usize>,
    /// Sampled touching points (for drawing the patch).
    pub patch: Vec<V3>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BoreLayer {
    pub part: String,
    pub r: f64,
    /// Where the layer starts and ends along the bore axis.
    pub from: f64,
    pub to: f64,
}

/// Holes in several parts on one axis: where a pin or bolt goes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bore {
    pub mark: String,
    /// A point on the axis and the axis direction.
    pub point: V3,
    pub dir: V3,
    pub layers: Vec<BoreLayer>,
    /// Total thickness of the stack (the pin's bearing length).
    pub grip: f64,
    pub r_min: f64,
    pub r_max: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BeadLink {
    pub bead: String,
    pub parts: Vec<String>,
    pub length: f64,
    pub leg: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ZoneCheck {
    pub zone: String,
    /// Smallest distance from the zone's surface to any checked part;
    /// negative means a part is inside the zone.
    pub clearance: f64,
    /// The part that set the clearance.
    pub closest: Option<String>,
    pub intruders: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warn,
    Problem,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Finding {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    pub parts: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Relations {
    pub contacts: Vec<Contact>,
    pub bores: Vec<Bore>,
    pub beads: Vec<BeadLink>,
    pub zones: Vec<ZoneCheck>,
    pub findings: Vec<Finding>,
}

/// Work out every relationship in the assembly.
pub fn relate(asm: &Assembly, opt: &Options) -> Relations {
    let mut rel = Relations {
        contacts: find_contacts(asm, opt),
        bores: find_bores(asm, opt),
        ..Relations::default()
    };
    rel.beads = link_beads(asm, opt);
    for link in &rel.beads {
        if link.parts.len() != 2 {
            continue;
        }
        let bead = asm
            .beads
            .iter()
            .find(|b| b.mark == link.bead)
            .expect("link names a bead");
        let mid = lerp(bead.root[0], bead.root[1], 0.5);
        let pair = |c: &Contact| {
            (c.a == link.parts[0] && c.b == link.parts[1])
                || (c.a == link.parts[1] && c.b == link.parts[0])
        };
        let gap = |c: &Contact| {
            c.patch
                .iter()
                .map(|p| len(sub(*p, mid)))
                .fold(f64::INFINITY, f64::min)
        };
        if let Some(c) = rel
            .contacts
            .iter_mut()
            .filter(|c| pair(c))
            .min_by(|x, y| gap(x).total_cmp(&gap(y)))
        {
            c.beads.push(link.bead.clone());
            c.weld_length += link.length;
        }
    }
    for (bi, bore) in rel.bores.iter().enumerate() {
        for c in rel.contacts.iter_mut() {
            let has = |m: &str| bore.layers.iter().any(|l| l.part == m);
            if has(&c.a) && has(&c.b) {
                c.bores.push(bi);
            }
        }
    }
    rel.zones = check_zones(asm, opt);
    rel.findings = findings(asm, &rel);
    rel
}

fn find_contacts(asm: &Assembly, opt: &Options) -> Vec<Contact> {
    let tol = opt.contact_tol;
    let bounds: Vec<Aabb> = asm
        .parts
        .iter()
        .map(|p| p.shape.bounds().expand(tol))
        .collect();
    // Pairs whose boxes overlap are the only candidates.
    let mut pairs = Vec::new();
    for i in 0..asm.parts.len() {
        for j in i + 1..asm.parts.len() {
            let region = bounds[i].intersect(bounds[j]);
            if !region.is_empty() {
                pairs.push((i, j, region));
            }
        }
    }
    let one = |&(i, j, region): &(usize, usize, Aabb)| {
        let (a, b) = (&asm.parts[i], &asm.parts[j]);
        let seed = opt.seed ^ ((i as u64) << 32) ^ j as u64;
        let ca = cloud::sample_in(&a.shape, region, opt.spacing, seed);
        let cb = cloud::sample_in(&b.shape, region, opt.spacing, seed.rotate_left(7));
        contact_between(&a.mark, &a.shape, &ca, &b.mark, &b.shape, &cb, opt)
    };
    // Each pair is independent and seeded by its indexes, so splitting the
    // pairs across threads gives exactly the same answer as one thread.
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(pairs.len().max(1));
    if threads <= 1 {
        return pairs.iter().flat_map(one).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut results: Vec<(usize, Vec<Contact>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(pair) = pairs.get(k) else { break };
                        mine.push((k, one(pair)));
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("contact worker panicked"))
            .collect()
    });
    results.sort_by_key(|r| r.0);
    results.into_iter().flat_map(|r| r.1).collect()
}

fn contact_between(
    ma: &str,
    sa: &Shape,
    ca: &Cloud,
    mb: &str,
    sb: &Shape,
    cb: &Cloud,
    opt: &Options,
) -> Vec<Contact> {
    let tol = opt.contact_tol;
    // Touching points, each with the normal pointing out of `a`.
    let mut touch: Vec<(V3, V3)> = Vec::new();
    let mut overlap: f64 = 0.0;
    let mut inside = 0usize;
    // Faces touch only where they face each other. Points on a crease, or
    // on a side face grazing the other part, have normals that do not
    // oppose and are left out.
    let facing = |n: V3, other: &Shape, p: V3| dot(n, normalize(other.grad(p))) < -0.9;
    for (p, n) in ca.points.iter().zip(&ca.normals) {
        let d = sb.dist(*p);
        if d.abs() <= tol {
            if facing(*n, sb, *p) {
                touch.push((*p, *n));
            }
        } else if d < -tol {
            inside += 1;
            overlap = overlap.max(-d);
        }
    }
    for (p, n) in cb.points.iter().zip(&cb.normals) {
        let d = sa.dist(*p);
        if d.abs() <= tol {
            if facing(*n, sa, *p) {
                touch.push((*p, scale(*n, -1.0)));
            }
        } else if d < -tol {
            inside += 1;
            overlap = overlap.max(-d);
        }
    }
    if inside >= 3 && inside * 20 > touch.len() {
        let pts: Vec<V3> = if touch.is_empty() {
            ca.points.clone()
        } else {
            touch.iter().map(|t| t.0).collect()
        };
        let mut c = patch_contact(ma, mb, &pts, [0.0, 0.0, 1.0], opt);
        c.form = JointForm::Interference;
        c.overlap = overlap;
        return vec![c];
    }
    // One part can meet another on several faces (a stiffener sits on a
    // tee's stem and against its flange). Split the touching points by
    // normal direction so each face pair is its own contact.
    let mut groups: Vec<(V3, Vec<V3>)> = Vec::new();
    for (p, n) in touch {
        match groups.iter_mut().find(|g| dot(normalize(g.0), n) > 0.9) {
            Some(g) => {
                g.0 = add(g.0, n);
                g.1.push(p);
            }
            None => groups.push((n, vec![p])),
        }
    }
    let mut out = Vec::new();
    for (nsum, pts) in groups {
        if pts.len() < 8 {
            continue;
        }
        // Edges grazing a face give one-row "patches": a line, not a face.
        let (_, vals, _) = pca(&pts);
        if (12.0 * vals[1].max(0.0)).sqrt() < 0.6 * opt.spacing {
            continue;
        }
        let normal = normalize(nsum);
        let mut c = patch_contact(ma, mb, &pts, normal, opt);
        let e2 = c.width_axis;
        let edge_a = edge_on(sa, c.centroid, normal, e2, c.width);
        let edge_b = edge_on(sb, c.centroid, scale(normal, -1.0), e2, c.width);
        c.form = match (edge_a, edge_b) {
            (true, true) => JointForm::Butt,
            (false, false) => JointForm::Lap,
            (true, false) => {
                // a is the stem: swap so `a` is always the through member.
                std::mem::swap(&mut c.a, &mut c.b);
                c.normal = scale(c.normal, -1.0);
                JointForm::Tee
            }
            (false, true) => JointForm::Tee,
        };
        out.push(c);
    }
    out
}

/// Size and orientation of one touching patch.
fn patch_contact(ma: &str, mb: &str, pts: &[V3], normal: V3, opt: &Options) -> Contact {
    let (centroid, _vals, axes) = pca(pts);
    let span = |e: V3| {
        let (lo, hi) = pts
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                let t = dot(sub(*p, centroid), e);
                (lo.min(t), hi.max(t))
            });
        (hi - lo).max(0.0)
    };
    let mut axis = axes[0];
    // Stable sign: point the long axis toward its largest positive component.
    let k = (0..3)
        .max_by(|&x, &y| axis[x].abs().total_cmp(&axis[y].abs()))
        .unwrap_or(0);
    if axis[k] < 0.0 {
        axis = scale(axis, -1.0);
    }
    Contact {
        a: ma.to_string(),
        b: mb.to_string(),
        form: JointForm::Lap,
        centroid,
        axis,
        width_axis: axes[1],
        normal,
        length: span(axes[0]),
        width: span(axes[1]),
        area: pts.len() as f64 * opt.spacing * opt.spacing,
        overlap: 0.0,
        beads: Vec::new(),
        weld_length: 0.0,
        bores: Vec::new(),
        patch: pts.to_vec(),
    }
}

/// Is this part presenting an *edge* at the contact? It is when the patch
/// reaches the part's own boundary on both sides (probes just beside the
/// patch fall outside it) and the part runs deep behind the patch compared
/// with the patch width.
fn edge_on(s: &Shape, c: V3, out: V3, across: V3, width: f64) -> bool {
    let step_in = 0.05;
    let beside = width * 0.5 + 0.1;
    let inner = sub(c, scale(out, step_in));
    let left = s.dist(add(inner, scale(across, beside))) < 0.0;
    let right = s.dist(sub(inner, scale(across, beside))) < 0.0;
    if left && right {
        return false; // the part carries on past the patch: it is the through member
    }
    let depth = s.depth_along(inner, scale(out, -1.0), 1000.0) + step_in;
    depth > 1.5 * width
}

fn find_bores(asm: &Assembly, _opt: &Options) -> Vec<Bore> {
    struct H {
        part: String,
        p: V3,
        dir: V3,
        r: f64,
        depth: f64,
    }
    let mut holes = Vec::new();
    for part in &asm.parts {
        if let Shape::Extrusion {
            frame,
            holes: hs,
            depth,
            ..
        } = &part.shape
        {
            for h in hs {
                let mut dir = frame.n;
                let mut p = frame.to_world([h.c[0], h.c[1], 0.0]);
                let k = (0..3)
                    .max_by(|&x, &y| dir[x].abs().total_cmp(&dir[y].abs()))
                    .unwrap_or(0);
                if dir[k] < 0.0 {
                    dir = scale(dir, -1.0);
                    p = add(p, scale(dir, -*depth));
                }
                holes.push(H {
                    part: part.mark.clone(),
                    p,
                    dir,
                    r: h.r,
                    depth: *depth,
                });
            }
        }
    }
    let mut used = vec![false; holes.len()];
    let mut bores = Vec::new();
    for i in 0..holes.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut group = vec![i];
        for j in i + 1..holes.len() {
            if used[j] || dot(holes[i].dir, holes[j].dir) < 0.9999 {
                continue;
            }
            let d = sub(holes[j].p, holes[i].p);
            let off = len(sub(d, scale(holes[i].dir, dot(d, holes[i].dir))));
            if off < 0.01 {
                used[j] = true;
                group.push(j);
            }
        }
        let dir = holes[i].dir;
        let base = holes[i].p;
        let mut layers: Vec<BoreLayer> = group
            .iter()
            .map(|&g| {
                let from = dot(sub(holes[g].p, base), dir);
                BoreLayer {
                    part: holes[g].part.clone(),
                    r: holes[g].r,
                    from,
                    to: from + holes[g].depth,
                }
            })
            .collect();
        layers.sort_by(|x, y| x.from.total_cmp(&y.from));
        let start = layers[0].from;
        for l in layers.iter_mut() {
            l.from -= start;
            l.to -= start;
        }
        let point = add(base, scale(dir, start));
        let grip = layers.iter().map(|l| l.to - l.from).sum();
        let r_min = layers.iter().map(|l| l.r).fold(f64::INFINITY, f64::min);
        let r_max = layers.iter().map(|l| l.r).fold(0.0, f64::max);
        bores.push(Bore {
            mark: String::new(),
            point,
            dir,
            layers,
            grip,
            r_min,
            r_max,
        });
    }
    // Number bores left to right, then bottom to top, for stable marks.
    bores.sort_by(|a, b| {
        a.point[0]
            .total_cmp(&b.point[0])
            .then(a.point[2].total_cmp(&b.point[2]))
    });
    for (k, b) in bores.iter_mut().enumerate() {
        b.mark = format!("B{}", k + 1);
    }
    bores
}

/// Which parts each bead joins: the parts whose surfaces its root runs on.
pub fn link_beads(asm: &Assembly, opt: &Options) -> Vec<BeadLink> {
    asm.beads
        .iter()
        .map(|bead| {
            let samples = [0.15, 0.5, 0.85].map(|t| lerp(bead.root[0], bead.root[1], t));
            let parts = asm
                .parts
                .iter()
                .filter(|p| {
                    samples
                        .iter()
                        .all(|s| p.shape.dist(*s).abs() <= opt.bead_tol)
                })
                .map(|p| p.mark.clone())
                .collect();
            BeadLink {
                bead: bead.mark.clone(),
                parts,
                length: bead.length(),
                leg: bead.leg,
            }
        })
        .collect()
}

pub fn check_zones(asm: &Assembly, opt: &Options) -> Vec<ZoneCheck> {
    asm.zones
        .iter()
        .enumerate()
        .map(|(zi, zone)| {
            let zc = cloud::sample(&zone.shape, opt.spacing, opt.seed ^ (zi as u64 + 99));
            let zb = zone.shape.bounds().expand(opt.spacing);
            let mut check = ZoneCheck {
                zone: zone.mark.clone(),
                clearance: f64::INFINITY,
                closest: None,
                intruders: Vec::new(),
            };
            for (pi, part) in asm.parts.iter().enumerate() {
                if zone.kind == ZoneKind::KeepOut && zone.hosts.contains(&part.mark) {
                    continue;
                }
                let mut min = zc
                    .points
                    .iter()
                    .map(|p| part.shape.dist(*p))
                    .fold(f64::INFINITY, f64::min);
                // A part wholly inside the zone never meets its surface;
                // catch it from the part's side.
                let pc = cloud::sample_in(&part.shape, zb, opt.spacing, opt.seed ^ pi as u64);
                let inside = pc
                    .points
                    .iter()
                    .any(|p| zone.shape.dist(*p) < -opt.contact_tol);
                if inside {
                    min = min.min(-opt.contact_tol);
                }
                let intrudes = match zone.kind {
                    ZoneKind::KeepOut | ZoneKind::Clear => min < -opt.contact_tol || inside,
                    ZoneKind::KeepIn => false,
                };
                if intrudes {
                    check.intruders.push(part.mark.clone());
                }
                if min < check.clearance {
                    check.clearance = min;
                    check.closest = Some(part.mark.clone());
                }
            }
            check
        })
        .collect()
}

fn findings(asm: &Assembly, rel: &Relations) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut f = |severity, code: &str, message: String, parts: Vec<String>| {
        out.push(Finding {
            severity,
            code: code.into(),
            message,
            parts,
        })
    };
    for c in &rel.contacts {
        match c.form {
            JointForm::Interference => f(
                Severity::Problem,
                "clash",
                format!(
                    "{} and {} overlap by up to {:.3} {}.",
                    c.a, c.b, c.overlap, asm.units
                ),
                vec![c.a.clone(), c.b.clone()],
            ),
            _ if c.beads.is_empty() && c.bores.is_empty() => f(
                Severity::Warn,
                "unjoined",
                format!(
                    "{} sits against {} ({:?}, {:.1} {} long) but no weld or pin joins them.",
                    c.b, c.a, c.form, c.length, asm.units
                ),
                vec![c.a.clone(), c.b.clone()],
            ),
            _ => {}
        }
    }
    for b in &rel.beads {
        if b.parts.len() != 2 {
            f(
                Severity::Warn,
                "bead_parts",
                format!(
                    "Weld {} touches {} part(s) ({}); a fillet should join exactly two.",
                    b.bead,
                    b.parts.len(),
                    b.parts.join(", ")
                ),
                b.parts.clone(),
            );
        }
    }
    for b in &rel.bores {
        let parts: Vec<String> = b.layers.iter().map(|l| l.part.clone()).collect();
        if b.r_max - b.r_min > 0.03 {
            f(
                Severity::Warn,
                "bore_step",
                format!(
                    "Bore {} steps from Ø{:.3} to Ø{:.3} through {}.",
                    b.mark,
                    2.0 * b.r_min,
                    2.0 * b.r_max,
                    parts.join(" + ")
                ),
                parts.clone(),
            );
        }
        let gaps = b.layers.windows(2).any(|w| w[1].from - w[0].to > 0.02);
        if gaps {
            f(
                Severity::Warn,
                "bore_gap",
                format!("Bore {} has a gap between plates in its stack.", b.mark),
                parts,
            );
        }
    }
    for z in &rel.zones {
        let zone = asm.zones.iter().find(|x| x.mark == z.zone);
        let name = zone.map(|x| x.name.as_str()).unwrap_or(&z.zone);
        if z.intruders.is_empty() {
            f(
                Severity::Info,
                "zone_clear",
                format!(
                    "{name}: clear by {:.3} {} (closest {}).",
                    z.clearance,
                    asm.units,
                    z.closest.as_deref().unwrap_or("-")
                ),
                z.closest.iter().cloned().collect(),
            );
        } else {
            f(
                Severity::Problem,
                "zone_intrusion",
                format!("{name}: entered by {}.", z.intruders.join(", ")),
                z.intruders.clone(),
            );
        }
    }
    out.sort_by(|a, b| b.severity.cmp(&a.severity));
    out
}
