//! What the drafting window draws (ADR 0026), built from the graph's
//! records for one revision: a field assembly's parts and welds, or the
//! building (its assemblies and every placed element). The scene is view
//! state: it is sent, drawn and thrown away, never stored.
//!
//! The place tree follows aj's vocabulary: the building (a system) holds
//! assemblies (floors, walls, roofs, foundations), which hold elements
//! (a joist layout, a beam), which hold parts (each joist of a layout).

use std::collections::BTreeMap;

use glam::{DMat3, DQuat, DVec3};
use ses_criteria::geometry::{Axis, RoofForm, Side};
use ses_criteria::parts::{Link, PartKind, Structure};
use ses_units::Length;
use ses_view::Frame;
use ses_view::lvec::LVec3;
use ses_view::scene::{Level, Node, Piece, Prim, Scene, Tone, at};

use crate::geom::V3;
use crate::model::Assembly;
use crate::sdf::Shape;
use crate::tree::solve::{Member, Solved};
use crate::tree::{Kind, Tree};

/// Lengths of an assembly's unit in quanta.
fn unit_q(units: &str) -> f64 {
    match units.trim() {
        "mm" => Length::mm(1).quanta() as f64,
        "ft" => Length::feet(1).quanta() as f64,
        "m" => Length::metres(1).quanta() as f64,
        _ => Length::inches(1).quanta() as f64,
    }
}

fn len_q(q: f64) -> Length {
    Length::from_quanta(q.round() as i64)
}

fn dv(v: V3) -> DVec3 {
    DVec3::from_array(v)
}

/// A shape as pieces relative to `centre` (quanta), in units of `u`.
struct Flatten<'a> {
    u: f64,
    centre: DVec3,
    notes: &'a mut Vec<String>,
    mark: &'a str,
}

impl Flatten<'_> {
    fn frame(&self, rot: DQuat, origin: DVec3) -> Frame {
        Frame::new(rot, LVec3::from_q(origin * self.u - self.centre))
    }

    fn go(&mut self, s: &Shape, cut: bool, round: f64, out: &mut Vec<Piece>) {
        let piece = |prim: Prim, at: Frame| Piece {
            prim,
            at,
            cut,
            round: len_q(round),
        };
        match s {
            Shape::Extrusion {
                frame,
                outer,
                holes,
                depth,
            } => {
                let (u, mut v, n) = (dv(frame.u), dv(frame.v), dv(frame.n));
                // A left-handed frame is mirrored: flip v and the profile.
                let flip = u.cross(v).dot(n) < 0.0;
                if flip {
                    v = -v;
                }
                let m = DMat3::from_cols(u.normalize(), v.normalize(), n.normalize());
                let rot = DQuat::from_mat3(&m).normalize();
                let sy = if flip { -1.0 } else { 1.0 };
                let q = |x: f64| len_q(x * self.u);
                let mut outer: Vec<[Length; 2]> =
                    outer.iter().map(|p| [q(p[0]), q(sy * p[1])]).collect();
                if flip {
                    outer.reverse();
                }
                out.push(piece(
                    Prim::Extrusion {
                        outer,
                        holes: holes
                            .iter()
                            .map(|h| ([q(h.c[0]), q(sy * h.c[1])], q(h.r)))
                            .collect(),
                        depth: q(*depth),
                    },
                    self.frame(rot, dv(frame.origin)),
                ));
            }
            Shape::Cylinder { a, b, r } => {
                let (a, b) = (dv(*a), dv(*b));
                let d = b - a;
                let rot = DQuat::from_rotation_arc(DVec3::Z, d.normalize_or(DVec3::Z));
                out.push(piece(
                    Prim::Cylinder {
                        r: len_q(r * self.u),
                        h: len_q(d.length() * self.u),
                    },
                    self.frame(rot, a),
                ));
            }
            Shape::Sphere { c, r } => out.push(piece(
                Prim::Sphere {
                    r: len_q(r * self.u),
                },
                self.frame(DQuat::IDENTITY, dv(*c)),
            )),
            Shape::Cuboid { min, max } => {
                let (lo, hi) = (dv(*min), dv(*max));
                let half = (hi - lo) / 2.0 * self.u;
                out.push(piece(
                    Prim::Box {
                        half: [len_q(half.x), len_q(half.y), len_q(half.z)],
                    },
                    self.frame(DQuat::IDENTITY, (lo + hi) / 2.0),
                ));
            }
            Shape::Union { of } | Shape::Blend { of, .. } => {
                for s in of {
                    self.go(s, cut, round, out);
                }
            }
            Shape::Intersect { of } => {
                self.notes.push(format!(
                    "{}: an intersection is drawn as its first shape",
                    self.mark
                ));
                if let Some(s) = of.first() {
                    self.go(s, cut, round, out);
                }
            }
            Shape::Subtract { base, cut: c } => {
                self.go(base, cut, round, out);
                if cut {
                    self.notes.push(format!(
                        "{}: a cut inside a cut is drawn as a cut",
                        self.mark
                    ));
                }
                self.go(c, true, round, out);
            }
            Shape::Offset { shape, r } => self.go(shape, cut, round + r * self.u, out),
        }
    }
}

fn tone_for(material: &str, role: &str) -> Tone {
    let m = format!("{material} {role}").to_ascii_lowercase();
    if m.contains("weld") {
        Tone::Weld
    } else if m.contains("wood") || m.contains("lumber") || m.contains("glulam") {
        Tone::Wood
    } else if m.contains("concrete") {
        Tone::Concrete
    } else {
        Tone::Steel
    }
}

/// A field assembly: the assembly (a system of parts) and its parts and
/// weld beads, each centred on its own bounds.
pub fn from_assembly(asm: &Assembly) -> Scene {
    let u = unit_q(&asm.units);
    let mut notes = Vec::new();
    let mut nodes = vec![Node {
        key: "assembly".into(),
        label: asm.name.clone(),
        level: Level::System,
        tone: Tone::Steel,
        parent: None,
        frame: Frame::IDENTITY,
        pieces: vec![],
    }];
    let mut push =
        |mark: &str, label: String, tone: Tone, shape: &Shape, notes: &mut Vec<String>| {
            let b = shape.bounds();
            let centre = LVec3::from_q((dv(b.min) + dv(b.max)) / 2.0 * u);
            let mut pieces = Vec::new();
            Flatten {
                u,
                centre: centre.q(),
                notes,
                mark,
            }
            .go(shape, false, 0.0, &mut pieces);
            nodes.push(Node {
                key: mark.to_string(),
                label,
                level: Level::Part,
                tone,
                parent: Some(0),
                frame: at(centre),
                pieces,
            });
        };
    for p in &asm.parts {
        let label = if p.name.is_empty() {
            p.mark.clone()
        } else {
            format!("{} {}", p.mark, p.name)
        };
        push(
            &p.mark,
            label,
            tone_for(&p.material, &p.role),
            &p.shape,
            &mut notes,
        );
    }
    for b in &asm.beads {
        push(
            &b.mark,
            format!("{} weld", b.mark),
            Tone::Weld,
            &b.shape(),
            &mut notes,
        );
    }
    Scene {
        open_px: Vec::new(),
        name: asm.name.clone(),
        up: [0.0, 0.0, 1.0],
        nodes,
        notes,
        ..Default::default()
    }
}

fn ft_q(v: f64) -> f64 {
    v * Length::feet(1).quanta() as f64
}

/// A box from plan and height extents in feet.
fn ft_box(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> (LVec3, Vec<Piece>) {
    let lo = DVec3::new(ft_q(x0.min(x1)), ft_q(y0.min(y1)), ft_q(z0.min(z1)));
    let hi = DVec3::new(ft_q(x0.max(x1)), ft_q(y0.max(y1)), ft_q(z0.max(z1)));
    let centre = LVec3::from_q((lo + hi) / 2.0);
    let half = (hi - lo) / 2.0;
    (
        centre,
        vec![Piece::add(
            Prim::Box {
                half: [len_q(half.x), len_q(half.y), len_q(half.z)],
            },
            Frame::IDENTITY,
        )],
    )
}

fn kind_tone(k: Kind) -> Tone {
    match k {
        Kind::Sheathing => Tone::Sheathing,
        Kind::Finish => Tone::Finish,
        _ => Tone::Wood,
    }
}

fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Rim => "rim",
        Kind::Joist => "joist",
        Kind::Beam => "beam",
        Kind::Header => "header",
        Kind::Blocking => "blocking",
        Kind::Plate => "plate",
        Kind::Stud => "stud",
        Kind::Truss => "truss",
        Kind::Rafter => "rafter",
        Kind::Post => "post",
        Kind::Sheathing => "sheathing",
        Kind::Finish => "finish",
        _ => "element",
    }
}

/// The building: assemblies as their envelopes, elements inside them.
///
/// `ids` names the graph node each scene node stands for, by key (a part's
/// mark to its thing, a tree node's id to its node): the right-click card
/// asks the graph about that node. Keys not in it are view-only.
pub fn from_building(
    name: &str,
    tree: &Tree,
    solved: &Solved,
    ids: &BTreeMap<String, String>,
) -> Scene {
    let s: &Structure = &solved.structure;
    let mut notes = Vec::new();
    let mut about: Vec<ses_view::About> = vec![ses_view::About {
        key: "building".into(),
        node: ids.get("building").cloned(),
        facts: vec![
            ("parts".into(), s.parts.len().to_string()),
            ("elements".into(), solved.members.len().to_string()),
        ],
    }];
    let mut nodes = vec![Node {
        key: "building".into(),
        label: if name.is_empty() {
            "Building".into()
        } else {
            name.to_string()
        },
        level: Level::System,
        tone: Tone::Other,
        parent: None,
        frame: Frame::IDENTITY,
        pieces: vec![],
    }];
    let mut index: BTreeMap<String, u32> = BTreeMap::new();
    let num = |id: &str, key: &str, or: f64| -> f64 {
        tree.assembly
            .get(id)
            .and_then(|m| m.get(key))
            .and_then(|v| v.trim().parse::<f64>().ok())
            .unwrap_or(or)
    };

    for part in &s.parts {
        let Some(pl) = solved.parts.placed.get(&part.id) else {
            continue;
        };
        let r = pl.rect;
        let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.length, r.y + r.width);
        let (tone, made) = match &part.kind {
            PartKind::Foundation { .. } | PartKind::Footing { .. } => {
                let t = num(&part.id, "t", 8.0) / 12.0;
                // A foundation wall ring when it has a wall thickness and
                // some height; otherwise a block.
                (Tone::Concrete, ft_box(x0, y0, pl.bottom, x1, y1, pl.top)).then_ring(
                    t,
                    x0,
                    y0,
                    x1,
                    y1,
                    pl.bottom,
                    pl.top,
                    matches!(part.kind, PartKind::Foundation { .. }),
                )
            }
            PartKind::Floor { .. } => (Tone::Sheathing, ft_box(x0, y0, pl.bottom, x1, y1, pl.top)),
            PartKind::Wall { side, .. } => {
                let t = num(&part.id, "t", 5.5) / 12.0;
                let b = match side {
                    Side::South => ft_box(x0, y0, pl.bottom, x1, y0 + t, pl.top),
                    Side::North => ft_box(x0, y1 - t, pl.bottom, x1, y1, pl.top),
                    Side::West => ft_box(x0, y0, pl.bottom, x0 + t, y1, pl.top),
                    Side::East => ft_box(x1 - t, y0, pl.bottom, x1, y1, pl.top),
                };
                (Tone::Wall, b)
            }
            PartKind::Roof {
                form,
                pitch,
                ridge,
                reversed,
                ..
            } => (
                Tone::Roof,
                roof(*form, *pitch, *ridge, *reversed, x0, y0, x1, y1, pl.bottom),
            ),
            PartKind::Beam { .. } => (
                Tone::Wood,
                ft_box(
                    x0,
                    y0,
                    pl.bottom,
                    x1.max(x0 + 0.29),
                    y1.max(y0 + 0.29),
                    pl.top,
                ),
            ),
            PartKind::Posts { count, bays_ft, .. } => (
                Tone::Wood,
                posts(*count, bays_ft, x0, y0, x1, y1, pl.bottom, pl.top),
            ),
        };
        let (centre, pieces) = made;
        about.push(ses_view::About {
            key: part.id.clone(),
            node: ids.get(&part.id).cloned(),
            facts: vec![
                ("kind".into(), part.kind.label().to_string()),
                ("mark".into(), part.id.clone()),
                ("material".into(), tone_word(tone).into()),
                ("plan".into(), format!("{} x {}", feet(r.length), feet(r.width))),
                ("bottom".into(), feet(pl.bottom)),
                ("top".into(), feet(pl.top)),
            ],
        });
        index.insert(part.id.clone(), nodes.len() as u32);
        nodes.push(Node {
            key: part.id.clone(),
            label: if part.name.is_empty() {
                part.kind.label().to_string()
            } else {
                part.name.clone()
            },
            level: Level::Assembly,
            tone,
            parent: Some(0),
            frame: at(centre),
            pieces,
        });
    }

    // The assembly a tree node belongs to: up its parents to a part.
    let assembly_of = |id: &str| -> Option<u32> {
        let mut cur = id.to_string();
        for _ in 0..32 {
            if let Some(&i) = index.get(&cur) {
                return Some(i);
            }
            cur = tree.node(&cur)?.parent.clone();
        }
        None
    };

    for (id, m) in &solved.members {
        let Some(node) = tree.node(id) else { continue };
        let parent = assembly_of(&node.parent).unwrap_or(0);
        let label = if node.mark.is_empty() {
            if node.name.is_empty() {
                kind_label(node.kind).to_string()
            } else {
                node.name.clone()
            }
        } else {
            format!("{} {}", node.mark, kind_label(node.kind))
        };
        let element = nodes.len() as u32;
        let mut facts = vec![("kind".into(), kind_label(node.kind).to_string())];
        if !node.mark.is_empty() {
            facts.push(("mark".into(), node.mark.clone()));
        }
        if !node.spec.is_empty() {
            facts.push(("spec".into(), node.spec.clone()));
        }
        facts.push(("size".into(), format!("{} x {}", feet(m.b), feet(m.d))));
        facts.push(("length".into(), feet((m.end - m.start).abs())));
        facts.push(("material".into(), tone_word(kind_tone(node.kind)).into()));
        facts.push(("copies".into(), m.stations.len().to_string()));
        for (k, v) in &node.params {
            facts.push((k.clone(), v.clone()));
        }
        about.push(ses_view::About {
            key: id.clone(),
            node: ids.get(id).cloned(),
            facts,
        });
        nodes.push(Node {
            key: id.clone(),
            label: label.clone(),
            level: Level::Element,
            tone: kind_tone(node.kind),
            parent: Some(parent),
            frame: Frame::IDENTITY,
            pieces: vec![],
        });
        let tone = kind_tone(node.kind);
        if m.profile.is_empty() {
            for (k, st) in m.stations.iter().enumerate() {
                let [x0, y0, x1, y1] = m.rect_at(*st);
                let (centre, pieces) = ft_box(x0, y0, m.z0, x1, y1, m.z1);
                nodes.push(Node {
                    key: format!("{id}#{k}"),
                    label: format!("{label} {}", k + 1),
                    level: Level::Part,
                    tone,
                    parent: Some(element),
                    frame: at(centre),
                    pieces,
                });
            }
        } else {
            for (k, st) in m.stations.iter().enumerate() {
                if let Some(n) = sloped(
                    m,
                    *st,
                    tone,
                    element,
                    &format!("{id}#{k}"),
                    &format!("{label} {}", k + 1),
                ) {
                    nodes.push(n);
                }
            }
        }
    }
    if !solved.flags.is_empty() {
        notes.push(format!(
            "{} element(s) could not be placed and are not shown",
            solved.flags.len()
        ));
    }
    // The relationships between parts, as wires for the nodes view.
    let mut links = Vec::new();
    for l in &s.links {
        let pairs: Vec<(&str, &str)> = match l {
            Link::On { upper, lower } => lower.iter().map(|lo| (upper.as_str(), lo.as_str())).collect(),
            Link::Attached { part, host, .. } | Link::Beside { part, host, .. } => {
                vec![(part.as_str(), host.as_str())]
            }
            Link::Held { part, support } => vec![(support.as_str(), part.as_str())],
        };
        let word = match l {
            Link::On { .. } => "bears on",
            Link::Attached { .. } => "attached to",
            Link::Held { .. } => "supports",
            Link::Beside { .. } => "abuts",
        };
        for (a, b) in pairs {
            if index.contains_key(a) && index.contains_key(b) {
                links.push(ses_view::SceneLink {
                    from: a.to_string(),
                    to: b.to_string(),
                    label: word.to_string(),
                });
            }
        }
    }
    Scene {
        open_px: Vec::new(),
        name: nodes[0].label.clone(),
        up: [0.0, 0.0, 1.0],
        nodes,
        notes,
        about,
        links,
    }
}

/// A length in feet, as a drafter writes it (12'-6 1/2").
fn feet(ft: f64) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial)
        .format(ses_units::Length::from_in_f64(ft * 12.0))
}

/// A drawn thing's prop saying it is a generic element (ADR 0110), set on
/// the copy the scene is built from, never stored.
pub const GENERIC: &str = "generic";

fn tone_word(t: Tone) -> &'static str {
    match t {
        Tone::Concrete => "concrete",
        Tone::Wood | Tone::Sheathing => "wood",
        Tone::Steel => "steel",
        Tone::Weld => "weld",
        Tone::Finish => "finish",
        Tone::Wall => "wall (by its framing)",
        Tone::Roof => "roof (by its framing)",
        Tone::Other => "not set",
        Tone::GenericBeam | Tone::GenericColumn | Tone::GenericWall | Tone::GenericDiaphragm | Tone::GenericFooting => "generic (no system yet)",
    }
}

/// A sloped member (truss, rafter): each chord a bar of the member's width,
/// square, turned to its slope.
fn sloped(m: &Member, st: f64, tone: Tone, parent: u32, key: &str, label: &str) -> Option<Node> {
    let w = ft_q(m.b);
    let mut pieces = Vec::new();
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    // (along run, z) to a 3D point at the station.
    let pt = |a: f64, z: f64| -> DVec3 {
        if m.run == 0 {
            DVec3::new(ft_q(a), ft_q(st), ft_q(z))
        } else {
            DVec3::new(ft_q(st), ft_q(a), ft_q(z))
        }
    };
    let mut segs = Vec::new();
    for chord in &m.profile {
        for w2 in chord.windows(2) {
            let (a, b) = (pt(w2[0][0], w2[0][1]), pt(w2[1][0], w2[1][1]));
            lo = lo.min(a).min(b);
            hi = hi.max(a).max(b);
            segs.push((a, b));
        }
    }
    if segs.is_empty() {
        return None;
    }
    let centre = LVec3::from_q((lo + hi) / 2.0);
    for (a, b) in segs {
        let d = b - a;
        let rot = DQuat::from_rotation_arc(DVec3::X, d.normalize_or(DVec3::X));
        let mid = (a + b) / 2.0 - centre.q();
        pieces.push(Piece::add(
            Prim::Box {
                half: [len_q(d.length() / 2.0), len_q(w / 2.0), len_q(w / 2.0)],
            },
            Frame::new(rot, LVec3::from_q(mid)),
        ));
    }
    Some(Node {
        key: key.to_string(),
        label: label.to_string(),
        level: Level::Part,
        tone,
        parent: Some(parent),
        frame: at(centre),
        pieces,
    })
}

/// A roof's envelope from its eave: gable and hip as a ridge prism, mono
/// as a single slope, flat as a thin slab.
#[allow(clippy::too_many_arguments)]
fn roof(
    form: RoofForm,
    pitch: f64,
    ridge: Axis,
    reversed: bool,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    eave: f64,
) -> (LVec3, Vec<Piece>) {
    let (lx, ly) = (x1 - x0, y1 - y0);
    if lx <= 0.0 || ly <= 0.0 || matches!(form, RoofForm::Flat) || pitch <= 0.0 {
        return ft_box(x0, y0, eave, x1.max(x0 + 0.1), y1.max(y0 + 0.1), eave + 1.0);
    }
    let s = pitch / 12.0;
    // Profile across the ridge (in the plane square to it), extruded along
    // the ridge.
    let (span, along) = match ridge {
        Axis::X => (ly, lx),
        Axis::Y => (lx, ly),
    };
    let profile: Vec<[f64; 2]> = match form {
        RoofForm::Mono => {
            let rise = span * s;
            if reversed {
                vec![[0.0, 0.0], [span, 0.0], [0.0, rise]]
            } else {
                vec![[0.0, 0.0], [span, 0.0], [span, rise]]
            }
        }
        _ => vec![[0.0, 0.0], [span, 0.0], [span / 2.0, span / 2.0 * s]],
    };
    let rise = profile.iter().map(|p| p[1]).fold(0.0, f64::max);
    // Extrusion frame: profile x across, profile y up, depth along ridge.
    let (u, n, origin) = match ridge {
        // Right-handed (u, v = up, n): y × z = x, and x × z = -y.
        Axis::X => (DVec3::Y, DVec3::X, DVec3::new(x0, y0, eave)),
        Axis::Y => (DVec3::X, -DVec3::Y, DVec3::new(x0, y1, eave)),
    };
    let v = DVec3::Z;
    let rot = DQuat::from_mat3(&DMat3::from_cols(u, v, n)).normalize();
    let lo = DVec3::new(ft_q(x0), ft_q(y0), ft_q(eave));
    let hi = DVec3::new(ft_q(x1), ft_q(y1), ft_q(eave + rise));
    let centre = LVec3::from_q((lo + hi) / 2.0);
    let q = |f: f64| len_q(ft_q(f));
    let piece = Piece::add(
        Prim::Extrusion {
            outer: profile.iter().map(|p| [q(p[0]), q(p[1])]).collect(),
            holes: vec![],
            depth: q(along),
        },
        Frame::new(
            rot,
            LVec3::from_q(DVec3::new(ft_q(origin.x), ft_q(origin.y), ft_q(origin.z)) - centre.q()),
        ),
    );
    (centre, vec![piece])
}

/// A post line: a 3 1/2" square post at each station, as one node.
#[allow(clippy::too_many_arguments)]
fn posts(
    count: u32,
    bays: &[f64],
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    z0: f64,
    z1: f64,
) -> (LVec3, Vec<Piece>) {
    const POST: f64 = 3.5 / 12.0;
    let along_x = x1 - x0 >= y1 - y0;
    let len = if along_x { x1 - x0 } else { y1 - y0 };
    let stations = ses_criteria::parts::post_stations(count, bays, len);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let lo = DVec3::new(
        ft_q(x0.min(cx - POST / 2.0)),
        ft_q(y0.min(cy - POST / 2.0)),
        ft_q(z0),
    );
    let hi = DVec3::new(
        ft_q(x1.max(cx + POST / 2.0)),
        ft_q(y1.max(cy + POST / 2.0)),
        ft_q(z1),
    );
    let centre = LVec3::from_q((lo + hi) / 2.0);
    let half = len_q(ft_q(POST / 2.0));
    let pieces = stations
        .iter()
        .map(|st| {
            // Keep the end posts inside the line.
            let a = st.clamp(POST / 2.0, (len - POST / 2.0).max(POST / 2.0));
            let (x, y) = if along_x { (x0 + a, cy) } else { (cx, y0 + a) };
            let mid = DVec3::new(ft_q(x), ft_q(y), ft_q((z0 + z1) / 2.0));
            Piece::add(
                Prim::Box {
                    half: [half, half, len_q(ft_q((z1 - z0).max(0.01) / 2.0))],
                },
                Frame::new(DQuat::IDENTITY, LVec3::from_q(mid - centre.q())),
            )
        })
        .collect();
    (centre, pieces)
}

trait Ring {
    #[allow(clippy::too_many_arguments)]
    fn then_ring(
        self,
        t: f64,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        z0: f64,
        z1: f64,
        ring: bool,
    ) -> (Tone, (LVec3, Vec<Piece>));
}

impl Ring for (Tone, (LVec3, Vec<Piece>)) {
    /// A foundation as four walls (a box less its inside) when it is a
    /// wall of some height around a space.
    fn then_ring(
        self,
        t: f64,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        z0: f64,
        z1: f64,
        ring: bool,
    ) -> (Tone, (LVec3, Vec<Piece>)) {
        let (tone, (centre, mut pieces)) = self;
        if ring && z1 - z0 > 1.0 && x1 - x0 > 2.0 * t && y1 - y0 > 2.0 * t {
            let (_, inner) = ft_box(x0 + t, y0 + t, z0 - 1.0, x1 - t, y1 - t, z1 + 1.0);
            let mid = DVec3::new(
                ft_q((x0 + x1) / 2.0),
                ft_q((y0 + y1) / 2.0),
                ft_q((z0 + z1) / 2.0),
            );
            for mut p in inner {
                p.cut = true;
                p.at = Frame::new(DQuat::IDENTITY, LVec3::from_q(mid - centre.q()));
                pieces.push(p);
            }
        }
        (tone, (centre, pieces))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_view::pick::Field;
    use ses_view::scene::NodeField;

    #[test]
    fn spreader_bar_parts_and_welds_become_nodes() {
        let asm = crate::starters::spreader_bar_100t();
        let s = from_assembly(&asm);
        assert_eq!(s.nodes.len(), 1 + asm.parts.len() + asm.beads.len());
        // Every part's field is solid at the middle of one of its pieces'
        // surfaces: check a part's own centre is near or in it.
        for n in &s.nodes[1..] {
            assert!(!n.pieces.is_empty(), "{}", n.key);
            assert!(n.bounds().is_some());
        }
        // A plate with bores keeps them as holes.
        let holes: usize = s.nodes[1..]
            .iter()
            .flat_map(|n| &n.pieces)
            .map(|p| match &p.prim {
                Prim::Extrusion { holes, .. } => holes.len(),
                _ => 0,
            })
            .sum();
        assert!(holes > 10, "{holes}");
        // Fields agree with the drafting suite's own: probe the first part.
        let part = &asm.parts[0];
        let node = &s.nodes[1];
        let f = NodeField::new(node);
        let b = part.shape.bounds();
        let u = unit_q(&asm.units);
        for t in [0.2, 0.5, 0.8] {
            let p = [
                b.min[0] + (b.max[0] - b.min[0]) * t,
                b.min[1] + (b.max[1] - b.min[1]) * 0.5,
                b.min[2] + (b.max[2] - b.min[2]) * t,
            ];
            let want = part.shape.dist(p) * u;
            let local = dv(p) * u - node.frame.pos.q();
            let got = f.distance(local);
            assert!(
                (want.signum() == got.signum()) || want.abs() < u * 0.01,
                "{t}: {want} vs {got}"
            );
        }
    }

    #[test]
    fn rickert_building_has_assemblies_and_joists() {
        let (s, t) = crate::tree::rickert::rickert();
        let solved = t.solve(&s);
        let scene = from_building("Rickert", &t, &solved, &BTreeMap::new());
        let assemblies = scene
            .nodes
            .iter()
            .filter(|n| n.level == Level::Assembly)
            .count();
        let parts = scene
            .nodes
            .iter()
            .filter(|n| n.level == Level::Part)
            .count();
        assert!(assemblies >= 5, "{assemblies}");
        assert!(parts > 40, "{parts}");
        // Joists hang under their floor.
        let joist = scene
            .nodes
            .iter()
            .find(|n| n.level == Level::Part && n.label.to_lowercase().contains("joist"))
            .unwrap_or_else(|| {
                let labels: Vec<&str> = scene.nodes.iter().map(|n| n.label.as_str()).collect();
                panic!("no joist in {labels:?}")
            });
        let el = &scene.nodes[joist.parent.unwrap() as usize];
        let asm = &scene.nodes[el.parent.unwrap() as usize];
        assert_eq!(asm.level, Level::Assembly, "{}", asm.label);
        // The nodes view's wires: every relationship between parts, by key.
        assert!(scene.links.iter().any(|l| l.label == "bears on"), "{:?}", scene.links);
        assert!(scene.links.iter().all(|l| scene.nodes.iter().any(|n| n.key == l.from)));
        // Each part and element says what it is; no graph ids were given.
        let about = |k: &str| scene.about.iter().find(|a| a.key == k).unwrap();
        assert!(about(&asm.key).facts.iter().any(|(k, _)| k == "material"));
        assert!(about(&el.key).facts.iter().any(|(k, _)| k == "size"));
        assert!(scene.about.iter().all(|a| a.node.is_none()));
        let ids: BTreeMap<String, String> = [(asm.key.clone(), "n24:9".to_string())].into();
        let linked = from_building("Rickert", &t, &solved, &ids);
        assert_eq!(linked.find("n24:9").map(|i| &linked.nodes[i].key), Some(&asm.key));
        if let Ok(dir) = std::env::var("SES_SCENE_OUT") {
            std::fs::write(
                format!("{dir}/rickert.json"),
                serde_json::to_string(&scene).unwrap(),
            )
            .unwrap();
            let bar = from_assembly(&crate::starters::spreader_bar_100t());
            std::fs::write(
                format!("{dir}/spreader.json"),
                serde_json::to_string(&bar).unwrap(),
            )
            .unwrap();
        }
    }
}

/// Things of the system model as the drafting window draws them (aj
/// 2026-12-14: a scanned set "imported into the drafting window as our
/// nested node drawing"). Everything under `root` is a node; its parent in
/// the model is its parent here, so the nodes view draws each storey as
/// glass around its walls, each wall around its openings. A thing's level
/// in the scene comes from its depth under `root` (the root a system, its
/// children assemblies, theirs elements, deeper parts), since the nodes
/// view nests glass by level. Each thing is its solved box. Relationships
/// that are not placement (braces, bears on) are the wires.
/// Half the thickness of an opening's pane (1/2"), quanta.
const PANE_Q: i64 = ses_units::length::Q_PER_IN / 2;
/// A wall opens to show what is inside it when its thickness is this many
/// pixels on screen; a lintel shows its bars at this.
const WALL_OPEN_PX: f64 = 36.0;
const LINTEL_OPEN_PX: f64 = 48.0;
/// Half a #5 bar's size (5/8"), quanta.
const BAR_Q: i64 = ses_units::length::Q_PER_IN * 5 / 16;

pub(crate) fn is_hole(kind: &str) -> bool {
    kind.starts_with("void") || kind.starts_with("filler")
}

fn is_walled(kind: &str) -> bool {
    kind == "wall" || kind.starts_with("wall/") || kind == "support/stem-wall"
}

fn thinnest(half: &[Length; 3]) -> usize {
    (0..3).min_by_key(|k| half[*k].quanta()).unwrap_or(1)
}

/// A bay of joists, trusses or rafters drawn member by member (ADR 0065):
/// one 1 3/4" wide member every `spacing_in` across the bay, each running
/// the bay's `span` way, as deep as the bay. A roof bay with a `pitch` and
/// the side it `rise`s to (`+`: toward its far edge) tilts each member up
/// from the eave, so the roof shows its slope.
fn member_pieces(props: &BTreeMap<String, String>, half: [Length; 3]) -> Option<Vec<Piece>> {
    let spacing = props.get("spacing_in")?.parse::<f64>().ok().filter(|s| *s >= 4.0)?;
    let along_x = props.get("span")? == "x";
    let q = half.map(|h| h.quanta() as f64 * 2.0);
    let per_ft = ses_units::length::Q_PER_FT as f64;
    let (lk, ak) = if along_x { (0, 1) } else { (1, 0) };
    let w = 1.75 / 12.0 * per_ft;
    if q[ak] < w || q[lk] <= 0.0 || q[2] <= 0.0 {
        return None;
    }
    let step = spacing / 12.0 * per_ft;
    let n = (((q[ak] - w) / step).floor() as usize + 1).min(400);
    let pitch = props.get("pitch").and_then(|v| v.parse::<f64>().ok()).filter(|p| *p > 0.0);
    let up = props.get("rise").map(String::as_str);
    let theta = match (pitch, up) {
        (Some(p), Some("+")) => (p / 12.0).atan(),
        (Some(p), Some("-")) => -(p / 12.0).atan(),
        _ => 0.0,
    };
    let rot = if theta == 0.0 {
        DQuat::IDENTITY
    } else if along_x {
        DQuat::from_rotation_y(-theta)
    } else {
        DQuat::from_rotation_x(theta)
    };
    let rise = q[lk] / 2.0 * theta.abs().tan();
    let mut out = Vec::with_capacity(n + 1);
    let mut place = |c: f64| {
        let mut h = [0.0; 3];
        h[lk] = q[lk] / 2.0 / theta.cos();
        h[ak] = w / 2.0;
        h[2] = q[2] / 2.0;
        let mut at = [0.0; 3];
        at[lk] = q[lk] / 2.0;
        at[ak] = c;
        at[2] = q[2] / 2.0 + rise;
        out.push(Piece::add(Prim::Box { half: h.map(|v| Length::from_quanta(v.round() as i64)) }, Frame::new(rot, LVec3::from_q(DVec3::new(at[0], at[1], at[2])))));
    };
    for i in 0..n {
        place(w / 2.0 + i as f64 * step);
    }
    // The last member on the far edge, unless the spacing put one there.
    if q[ak] - w / 2.0 - (w / 2.0 + (n - 1) as f64 * step) > w {
        place(q[ak] - w / 2.0);
    }
    Some(out)
}

/// A sloped member (ADR 0189): its upright outline, as thick as it is wide.
fn upright_piece(u: &ses_system::Upright) -> Piece {
    let way = DVec3::new(u.way[0], u.way[1], 0.0);
    let side = way.cross(DVec3::Z);
    let rot = DQuat::from_mat3(&DMat3::from_cols(way, DVec3::Z, side)).normalize();
    Piece::add(
        Prim::Extrusion { outer: u.outline.map(|p| p.map(len_q)).to_vec(), holes: vec![], depth: len_q(u.w) },
        Frame::new(rot, LVec3::from_q(DVec3::from_array(u.origin) - side * (u.w / 2.0))),
    )
}

/// A level (ADR 0088) as the frame round its edge, 6" wide, so what is
/// below it stays in sight; the window hooks its grid to the level's top.
fn level_frame(half: [Length; 3]) -> Vec<Piece> {
    let band = Length::inches(3);
    let (x, y, z) = (half[0], half[1], half[2]);
    let strip = |hx: Length, hy: Length, cx: Length, cy: Length| {
        Piece::add(Prim::Box { half: [hx, hy, z] }, Frame::new(DQuat::IDENTITY, LVec3::new(cx, cy, z)))
    };
    let far_x = Length::from_quanta(2 * x.quanta() - band.quanta());
    let far_y = Length::from_quanta(2 * y.quanta() - band.quanta());
    vec![
        strip(x, band, x, band),
        strip(x, band, x, far_y),
        strip(band, y, band, y),
        strip(band, y, far_x, y),
    ]
}

pub fn from_things(name: &str, model: &ses_system::Model, root: &ses_system::ThingId, library: &ses_system::Library) -> Scene {
    from_things_with(name, model, root, library, &BTreeMap::new())
}

fn part_pieces(parts: &[crate::drawn::hardware::Part]) -> Vec<Piece> {
    use crate::drawn::hardware::Part;
    let len = Length::from_in_f64;
    parts
        .iter()
        .map(|p| match *p {
            Part::Plate { lo, hi } => {
                let half = [0, 1, 2].map(|k| len((hi[k] - lo[k]) / 2.0));
                let c = [0, 1, 2].map(|k| len((hi[k] + lo[k]) / 2.0));
                Piece::add(Prim::Box { half }, Frame::new(DQuat::IDENTITY, LVec3::new(c[0], c[1], c[2])))
            }
            Part::Rod { at, radius, height } => {
                Piece::add(Prim::Cylinder { r: len(radius), h: len(height) }, Frame::new(DQuat::IDENTITY, LVec3::new(len(at[0]), len(at[1]), len(at[2]))))
            }
        })
        .collect()
}

/// The straps and blocking at a force-transfer wall's openings (ADR 0165).
pub fn add_corners(scene: &mut Scene, wall: &str, laid: &crate::drawn::corners::Laid) {
    let Some((frame, level, parent)) = scene.nodes.iter().find(|n| n.key == wall).map(|n| (n.frame, n.level, n.parent)) else {
        return;
    };
    for (key, label, tone, parts) in [("straps", "Corner straps", Tone::Steel, &laid.straps), ("blocking", "Strap blocking", Tone::Wood, &laid.blocks)] {
        if !parts.is_empty() {
            scene.nodes.push(Node { key: format!("{wall}/{key}"), label: label.into(), level, tone, parent, frame, pieces: part_pieces(parts) });
        }
    }
}

/// A verified thing (ADR 0180): who verified it and what its sheets say, and
/// its box at the size they settled on. A beam keeps its bottom, a footing
/// its top, and both keep the line they were drawn on.
pub fn add_verified(scene: &mut Scene, key: &str, v: &crate::dto::VerifiedDto, size: Option<crate::drawn::Sized>) {
    use crate::drawn::Sized;
    if let Some(a) = scene.about.iter_mut().find(|a| a.key == key) {
        a.facts.push(("verified".into(), v.again.clone().unwrap_or_else(|| format!("by {}", v.by))));
        for c in &v.sheets {
            a.facts.push((c.title.clone(), c.not_ready.clone().or_else(|| c.size.clone()).unwrap_or_default()));
        }
    }
    let (Some(size), Some(n)) = (size, scene.nodes.iter_mut().find(|n| n.key == key)) else { return };
    // Its box as drawn, in its own frame.
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in n.pieces.iter().filter(|p| !p.cut) {
        if let Prim::Box { half } = &p.prim {
            let c = p.at.pos.q().to_array();
            for k in 0..3 {
                let h = half[k].quanta() as f64;
                (lo[k], hi[k]) = (lo[k].min(c[k] - h), hi[k].max(c[k] + h));
            }
        }
    }
    if lo[0] > hi[0] {
        return;
    }
    let up_in = (n.frame.rot.inverse() * DVec3::Z).to_array();
    let up = (0..3).max_by(|a, b| up_in[*a].abs().total_cmp(&up_in[*b].abs())).unwrap_or(2);
    let (a, b) = ((up + 1) % 3, (up + 2) % 3);
    let (long, across) = if hi[a] - lo[a] >= hi[b] - lo[b] { (a, b) } else { (b, a) };
    let q = |v: f64| v * Length::inches(1).quanta() as f64;
    // One direction: about its middle, or holding its top or its bottom.
    let mut set = |k: usize, v: f64, top: Option<bool>| match top.map(|top| top == (up_in[k] > 0.0)) {
        None => {
            let mid = (lo[k] + hi[k]) / 2.0;
            (lo[k], hi[k]) = (mid - q(v) / 2.0, mid + q(v) / 2.0);
        }
        Some(true) => lo[k] = hi[k] - q(v),
        Some(false) => hi[k] = lo[k] + q(v),
    };
    match size {
        Sized::Beam([b, d]) => {
            set(across, b, None);
            set(up, d, Some(false));
        }
        Sized::Post([b, d]) => {
            set(across, b, None);
            set(long, d, None);
        }
        Sized::Footing { plan: (w, l), thick } => {
            set(across, w, None);
            if let Some(l) = l {
                set(long, l, None);
            }
            set(up, thick, Some(true));
        }
    }
    let half = [0, 1, 2].map(|k| len_q((hi[k] - lo[k]) / 2.0));
    let mid = DVec3::from_array([0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0));
    n.pieces = vec![Piece::add(Prim::Box { half }, Frame::new(DQuat::IDENTITY, LVec3::from_q(mid)))];
    // Sized, it is no longer see-through.
    n.tone = if matches!(size, Sized::Footing { .. }) { Tone::Concrete } else { Tone::Wood };
}

/// Draw a detail's holdowns or straps on its wall (ADR 0135): steel as the
/// connection itself, so a click picks the detail, and the end posts as
/// wood.
pub fn add_hardware(scene: &mut Scene, wall: &str, connection: &str, laid: &crate::drawn::hardware::Laid) {
    let Some((frame, level, parent)) = scene.nodes.iter().find(|n| n.key == wall).map(|n| (n.frame, n.level, n.parent)) else {
        return;
    };
    if !laid.posts.is_empty() {
        scene.nodes.push(Node {
            key: format!("{connection}/posts"),
            label: "End posts".into(),
            level,
            tone: Tone::Wood,
            parent,
            frame,
            pieces: part_pieces(&laid.posts),
        });
    }
    if let Some(n) = scene.nodes.iter_mut().find(|n| n.key == connection) {
        n.tone = Tone::Steel;
        n.frame = frame;
        n.pieces = part_pieces(&laid.steel);
    }
}

/// [`from_things`], with the members a thing's prototype lays out
/// (ADR 0086), by thing id: such a thing is drawn as its members (studs,
/// plates, joists), each a box in the thing's own frame, not as one block.
pub fn from_things_with(
    name: &str,
    model: &ses_system::Model,
    root: &ses_system::ThingId,
    library: &ses_system::Library,
    members: &BTreeMap<String, Vec<ses_system::Made>>,
) -> Scene {
    let solved = ses_system::solve(model, library);
    let mut nodes = Vec::new();
    let mut about = Vec::new();
    let mut links = Vec::new();
    let mut at_of: BTreeMap<String, u32> = BTreeMap::new();
    let mut open_px = Vec::new();
    let frame_of = |i: usize| {
        solved.poses.get(i).map(|p| {
            let c = |v: [i64; 3]| DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64);
            let m = DMat3::from_cols(c(p.rot[0]), c(p.rot[1]), c(p.rot[2]));
            let l = Length::from_quanta;
            Frame::new(DQuat::from_mat3(&m).normalize(), LVec3::new(l(p.pos[0]), l(p.pos[1]), l(p.pos[2])))
        })
    };
    // Parents before children: walk down from the root.
    let mut queue: Vec<(usize, Option<u32>, usize)> = model.index(root).map(|i| vec![(i, None, 0)]).unwrap_or_default();
    while let Some((i, parent, depth)) = queue.pop() {
        let t = &model.things[i];
        let me = nodes.len() as u32;
        at_of.insert(t.id.as_str().to_string(), me);
        let level = match depth {
            0 => Level::System,
            1 => Level::Assembly,
            2 => Level::Element,
            _ => Level::Part,
        };
        let sizes = t.body.sizes();
        let half = sizes.map(|s| Length::from_quanta(s.quanta() / 2));
        let kind = t.kind.as_str();
        let tone = match kind.split('/').next().unwrap_or("") {
            "support" | "foundation" => Tone::Concrete,
            "wall" if t.props.get("thickness_in").and_then(|v| v.parse::<f64>().ok()).is_some_and(|v| v >= 7.0) => Tone::Concrete,
            "wall" => Tone::Wall,
            "roof" => Tone::Roof,
            "floor" | "member" => Tone::Wood,
            "level" => Tone::Finish,
            "void" | "filler" => Tone::Finish,
            _ => Tone::Other,
        };
        // A generic element (ADR 0110): a see-through box by its type.
        let tone = match t.props.get(GENERIC).map(String::as_str) {
            Some(_) if kind.contains("column") => Tone::GenericColumn,
            Some(_) if kind.contains("beam") => Tone::GenericBeam,
            Some(_) if kind.starts_with("wall") => Tone::GenericWall,
            Some(_) if kind.starts_with("support") || kind.starts_with("foundation") => Tone::GenericFooting,
            Some(_) => Tone::GenericDiaphragm,
            None => tone,
        };
        let mut pieces = if depth == 0 || sizes.contains(&Length::ZERO) {
            Vec::new()
        } else if is_hole(kind) {
            // An opening shows as a thin pane in the middle of its wall;
            // the wall itself is cut through (below).
            let k = thinnest(&half);
            let mut h = half;
            h[k] = Length::from_quanta(PANE_Q);
            vec![Piece::add(Prim::Box { half: h }, Frame::new(DQuat::IDENTITY, LVec3::new(half[0], half[1], half[2])))]
        } else if kind == "level" {
            level_frame(half)
        } else if let Some(made) = members.get(t.id.as_str()).filter(|m| !m.is_empty()) {
            made.iter()
                .map(|m| {
                    if let Some(u) = m.upright() {
                        return upright_piece(&u);
                    }
                    let h = m.body.sizes().map(|s| Length::from_quanta(s.quanta() / 2));
                    let c = [0, 1, 2].map(|k| Length::from_quanta(m.at[k].quanta() + h[k].quanta()));
                    Piece::add(Prim::Box { half: h }, Frame::new(DQuat::IDENTITY, LVec3::new(c[0], c[1], c[2])))
                })
                .collect()
        } else if let Some(members) = member_pieces(&t.props, half) {
            members
        } else {
            vec![Piece::add(Prim::Box { half }, Frame::new(DQuat::IDENTITY, LVec3::new(half[0], half[1], half[2])))]
        };
        let frame = frame_of(i);
        let unchecked = t.props.get("proposed").is_some_and(|v| v == "unchecked");
        // A wall: each opening in it cut right through, so it reads as a
        // wall with its windows and doors from across the room; it opens
        // (to glass, in the nodes view) only up close.
        let kids_of: Vec<usize> = model.things.iter().enumerate().filter(|(_, c)| c.parent.as_ref() == Some(&t.id)).map(|(k, _)| k).collect();
        if is_walled(kind) && !pieces.is_empty()
            && let Some(wf) = frame
        {
            let tk = thinnest(&half);
            for &k in kids_of.iter().filter(|&&k| is_hole(model.things[k].kind.as_str())) {
                let Some(of) = frame_of(k) else { continue };
                let oh = model.things[k].body.sizes().map(|s| s.quanta() as f64 / 2.0);
                // The opening's middle and its half sizes in the wall's frame.
                let centre = of.pos.q() + of.rot * DVec3::new(oh[0], oh[1], oh[2]);
                let c = wf.rot.inverse() * (centre - wf.pos.q());
                let r = wf.rot.inverse() * of.rot;
                let ext = |v: DVec3| (r * v).abs();
                let e = ext(DVec3::X * oh[0]) + ext(DVec3::Y * oh[1]) + ext(DVec3::Z * oh[2]);
                let mut h = [e.x, e.y, e.z].map(|v| Length::from_quanta(v.round() as i64));
                h[tk] = Length::from_quanta(half[tk].quanta() + PANE_Q * 4);
                let mut cut = Piece::add(Prim::Box { half: h }, Frame::new(DQuat::IDENTITY, LVec3::from_q(c)));
                cut.cut = true;
                pieces.push(cut);
            }
            if !kids_of.is_empty() {
                open_px.push((nodes.len() as u32, WALL_OPEN_PX));
            }
        }
        nodes.push(Node {
            key: t.id.as_str().to_string(),
            label: {
                let name = if t.name.is_empty() { t.id.as_str().to_string() } else { t.name.clone() };
                // Proposed from a drawing set and not checked (ADR 0096).
                if unchecked { format!("{name} (proposed)") } else { name }
            },
            level,
            // Pale until a person checks it.
            tone: if unchecked { Tone::Finish } else { tone },
            parent,
            frame: frame.unwrap_or(Frame::IDENTITY),
            pieces,
        });
        let mut facts: Vec<(String, String)> = vec![("kind".into(), kind.to_string())];
        for k in ["proposed", "proposed.from", "scan.key", "scan.sheet", "bearing", "shear", "line", "head_ft", "sill_ft", "elev_ft", "pitch", "spacing_in", "depth_in", "what"] {
            if let Some(v) = t.props.get(k) {
                facts.push((k.into(), v.clone()));
            }
        }
        about.push(ses_view::About { key: t.id.as_str().to_string(), node: (!t.id.as_str().starts_with("new:")).then(|| t.id.as_str().to_string()), facts });
        for r in &t.rels {
            if !matches!(r.meaning, ses_system::Meaning::Flush | ses_system::Meaning::Centered | ses_system::Meaning::UpTo) {
                let label = if r.face.is_empty() { r.meaning.word().to_string() } else { format!("{} at {}", r.meaning.word(), r.face) };
                links.push(ses_view::SceneLink { from: t.id.as_str().to_string(), to: r.to.as_str().to_string(), label });
            }
        }
        // A concrete lintel's bars, view-only, seen when it opens up close:
        // two at the bottom and two at the top, 2" clear of each face.
        if kind.contains("lintel") && !sizes.contains(&Length::ZERO) {
            let q = sizes.map(|s| s.quanta() as f64);
            let long = (0..3).max_by(|a, b| q[*a].total_cmp(&q[*b])).unwrap_or(0);
            let (a1, a2) = ((long + 1) % 3, (long + 2) % 3);
            let cover = Length::inches(2).quanta() as f64 + BAR_Q as f64;
            let at = |v: f64, k: usize| if q[k] > 2.0 * cover { [cover, q[k] - cover] } else { [v, v] };
            let mut n = 0;
            for u in at(q[a1] / 2.0, a1) {
                for w in at(q[a2] / 2.0, a2) {
                    n += 1;
                    let mut half = [Length::from_quanta(BAR_Q); 3];
                    half[long] = Length::from_quanta((q[long] / 2.0 - cover).max(1.0) as i64);
                    let mut c = [0.0; 3];
                    c[long] = q[long] / 2.0;
                    c[a1] = u;
                    c[a2] = w;
                    nodes.push(Node {
                        key: format!("{}#bar{n}", t.id.as_str()),
                        label: format!("Bar {n} (#5, starting size)"),
                        level: Level::Part,
                        tone: Tone::Steel,
                        parent: Some(me),
                        frame: frame.unwrap_or(Frame::IDENTITY),
                        pieces: vec![Piece::add(Prim::Box { half }, Frame::new(DQuat::IDENTITY, LVec3::from_q(DVec3::new(c[0], c[1], c[2]))))],
                    });
                }
            }
            open_px.push((me, LINTEL_OPEN_PX));
        }
        let mut kids = kids_of;
        kids.reverse();
        queue.extend(kids.into_iter().map(|k| (k, Some(me), depth + 1)));
    }
    links.retain(|l| at_of.contains_key(&l.to));
    Scene {
        open_px,
        name: name.to_string(),
        up: [0.0, 0.0, 1.0],
        nodes,
        notes: solved.flags.iter().map(|f| f.message.clone()).collect(),
        about,
        links,
    }
}
