//! The Rickert residence as a node tree, read from sheets S-1 and S-2.
//! There is no coordinate anywhere below: only sizes, spacings and offsets
//! a drafter would write on the sheet, and relationships between faces.
//!
//! [`frame_floor`] and [`frame_gable`] are what a library template does:
//! they write a relational subtree under an assembly. The library stores
//! the same subtree (ADR 0018).

use ses_criteria::parts::{PartKind, Structure, starters};

use super::{Face, Kind, Node, Rel, Role, Tree, face};

/// A flush beam line across a floor: mark and offset of its centre line
/// from the floor's west edge (or from the previous beam), inches.
pub struct BeamLine {
    pub mark: &'static str,
    pub offset: &'static str,
}

/// Frame a floor: rims along its four edges, flush beams, a joist bay
/// between each pair of supports at a spacing, an optional opening between
/// two beams with headers, and sheathing on the joists. Everything sits on
/// `on` (the top of what holds the floor).
#[allow(clippy::too_many_arguments)]
pub fn frame_floor(
    t: &mut Tree,
    floor: &str,
    on: &[(&str, Face)],
    joist: &str,
    spacing: &str,
    beams: &[BeamLine],
    opening: Option<(&str, &str, &str)>,
) -> Vec<String> {
    let mut ids = Vec::new();
    let sits = |t: &mut Tree, id: &str| {
        t.link(
            id,
            Rel::SitsOn {
                on: on.iter().map(|(n, f)| face(n, *f)).collect(),
            },
        )
    };
    let p = |t: &Tree, x: &str| (1..).map(|k| format!("{floor}.{x}{k}")).find(|id| t.node(id).is_none()).unwrap_or_default();
    // Rims.
    let mut rim = std::collections::BTreeMap::new();
    for (side, f) in [
        ("S", Face::South),
        ("N", Face::North),
        ("W", Face::West),
        ("E", Face::East),
    ] {
        let id = format!("{floor}.rim{side}");
        t.add(
            Node::new(&id, &format!("Rim {side}"), floor, Kind::Rim)
                .size("1.125", "joist_d")
                .spec("1 1/8\" rim board"),
        );
        t.link(
            &id,
            Rel::Along {
                face: face(floor, f),
                flush: Face::Outside,
                offset: String::new(),
            },
        );
        rim.insert(side, id.clone());
        ids.push(id);
    }
    for side in ["W", "E"] {
        t.link(
            &rim[side],
            Rel::Between {
                a: face(&rim["S"], Face::Inside),
                b: face(&rim["N"], Face::Inside),
                past_a: String::new(),
                past_b: String::new(),
            },
        );
    }
    for id in rim.values() {
        sits(t, id);
    }
    // Beams, west to east.
    let mut supports = vec![(rim["W"].clone(), Face::Inside)];
    let mut prev: Option<String> = None;
    for (i, bl) in beams.iter().enumerate() {
        let id = format!("{floor}.beam{}", i + 1);
        t.add(
            Node::new(&id, &format!("Beam {}", bl.mark), floor, Kind::Beam)
                .size("3.5", "joist_d")
                .mark(bl.mark)
                .spec("(2) 1 3/4\" LVL"),
        );
        t.link(
            &id,
            Rel::Between {
                a: face(&rim["S"], Face::Inside),
                b: face(&rim["N"], Face::Inside),
                past_a: String::new(),
                past_b: String::new(),
            },
        );
        let from = match &prev {
            None => face(floor, Face::West),
            Some(b) => face(b, Face::Axis),
        };
        t.link(
            &id,
            Rel::OffsetFrom {
                face: from,
                offset: bl.offset.into(),
                own: Face::Axis,
            },
        );
        t.link(
            &id,
            Rel::Flush {
                own: Face::Top,
                with: face(&rim["S"], Face::Top),
                offset: String::new(),
            },
        );
        supports.push((id.clone(), Face::West));
        supports.push((id.clone(), Face::East));
        prev = Some(id.clone());
        ids.push(id);
    }
    supports.push((rim["E"].clone(), Face::Inside));
    // Joist bays between supports.
    let bays: Vec<_> = supports
        .chunks(2)
        .map(|c| (c[0].clone(), c[1].clone()))
        .collect();
    let mut first_bay = None;
    for (i, ((a, fa), (b, fb))) in bays.into_iter().enumerate() {
        let id = format!("{floor}.joists{}", i + 1);
        t.add(
            Node::new(&id, &format!("Joists bay {}", i + 1), floor, Kind::Joist)
                .size("2.0625", "joist_d")
                .spec(joist)
                .param("spacing", spacing),
        );
        t.link(
            &id,
            Rel::Between {
                a: face(&a, fa),
                b: face(&b, fb),
                past_a: String::new(),
                past_b: String::new(),
            },
        );
        t.link(
            &id,
            Rel::Repeats {
                from: face(&rim["S"], Face::Inside),
                spacing: "spacing".into(),
                up_to: face(&rim["N"], Face::Inside),
                first: String::new(),
                range: Some([12.0, 24.0]),
            },
        );
        sits(t, &id);
        first_bay.get_or_insert(id.clone());
        ids.push(id);
    }
    // An opening between two beams, with a header on each side.
    if let (Some((name, from_south, length)), true) = (opening, beams.len() >= 2) {
        let (b1, b2) = (format!("{floor}.beam1"), format!("{floor}.beam2"));
        let id = p(t, "opening");
        t.add(Node::new(&id, name, floor, Kind::Opening).size(length, "0"));
        t.link(
            &id,
            Rel::Between {
                a: face(&b1, Face::East),
                b: face(&b2, Face::West),
                past_a: String::new(),
                past_b: String::new(),
            },
        );
        t.link(
            &id,
            Rel::OffsetFrom {
                face: face(floor, Face::South),
                offset: from_south.into(),
                own: Face::South,
            },
        );
        ids.push(id.clone());
        for (side, own, f) in [
            ("S", Face::North, Face::South),
            ("N", Face::South, Face::North),
        ] {
            let h = format!("{floor}.header{side}");
            t.add(
                Node::new(&h, &format!("Header {side}"), floor, Kind::Header)
                    .size("3.5", "joist_d")
                    .spec("(2) 11 7/8\" TJI"),
            );
            t.link(
                &h,
                Rel::Between {
                    a: face(&b1, Face::East),
                    b: face(&b2, Face::West),
                    past_a: String::new(),
                    past_b: String::new(),
                },
            );
            t.link(
                &h,
                Rel::OffsetFrom {
                    face: face(&id, f),
                    offset: "0".into(),
                    own,
                },
            );
            t.link(
                &h,
                Rel::Flush {
                    own: Face::Top,
                    with: face(&b1, Face::Top),
                    offset: String::new(),
                },
            );
            ids.push(h);
        }
    }
    // Sheathing on the joists.
    if let Some(j) = first_bay {
        let id = format!("{floor}.sheathing");
        t.add(
            Node::new(&id, "Sheathing", floor, Kind::Sheathing)
                .size("0", "sheathing_t")
                .spec("3/4\" T&G plywood"),
        );
        t.link(
            &id,
            Rel::SitsOn {
                on: vec![face(&j, Face::Top)],
            },
        );
        ids.push(id);
        let f = format!("{floor}.flooring");
        let mut n = Node::new(&f, "Flooring", floor, Kind::Finish)
            .size("0", "0.75")
            .spec("Flooring (arch.)");
        n.role = Role::Architectural;
        t.add(n);
        t.link(
            &f,
            Rel::SitsOn {
                on: vec![face(&format!("{floor}.sheathing"), Face::Top)],
            },
        );
        ids.push(f);
    }
    ids
}

/// Frame a gable roof with trusses between the eave walls (overhang past
/// each), one gable end truss along each end wall and common trusses at a
/// spacing between them, all sitting on the walls.
#[allow(clippy::too_many_arguments)]
pub fn frame_gable(
    t: &mut Tree,
    roof: &str,
    eave_a: &str,
    eave_b: &str,
    end_a: &str,
    end_b: &str,
    spec: &str,
    spacing: &str,
    overhang: &str,
    bottom_pitch: &str,
) -> Vec<String> {
    let mut ids = Vec::new();
    let on = vec![face(eave_a, Face::Top), face(eave_b, Face::Top)];
    let mk = |t: &mut Tree, id: &str, name: &str, spec: &str| {
        t.add(
            Node::new(id, name, roof, Kind::Truss)
                .size("1.5", "3.5")
                .spec(spec)
                .param("spacing", spacing)
                .param("bottom_pitch", bottom_pitch),
        );
        t.link(
            id,
            Rel::Between {
                a: face(eave_a, Face::Outside),
                b: face(eave_b, Face::Outside),
                past_a: overhang.into(),
                past_b: overhang.into(),
            },
        );
        t.link(id, Rel::SitsOn { on: on.clone() });
    };
    let c = format!("{roof}.trusses");
    mk(t, &c, "Trusses", spec);
    t.link(
        &c,
        Rel::Repeats {
            from: face(end_a, Face::Outside),
            spacing: "spacing".into(),
            up_to: face(end_b, Face::Outside),
            first: String::new(),
            range: Some([16.0, 24.0]),
        },
    );
    ids.push(c);
    for (i, end) in [end_a, end_b].iter().enumerate() {
        let id = format!("{roof}.gable{}", i + 1);
        mk(
            t,
            &id,
            &format!("Gable end truss {}", i + 1),
            "Gable end truss (lower), detail H/SD1",
        );
        t.link(
            &id,
            Rel::Along {
                face: face(end, Face::Outside),
                flush: Face::Outside,
                offset: String::new(),
            },
        );
        ids.push(id);
    }
    ids
}

/// Rafters on an attached (porch) roof: from the wall it hangs on to its
/// beam, running past the beam, at a spacing across the roof.
pub fn frame_porch(
    t: &mut Tree,
    roof: &str,
    wall: &str,
    beam: &str,
    spec: &str,
    spacing: &str,
    past_beam: &str,
    across: (Face, Face),
) -> String {
    let id = format!("{roof}.rafters");
    t.add(
        Node::new(&id, "Rafters", roof, Kind::Rafter)
            .size("1.5", "7.25")
            .spec(spec)
            .param("spacing", spacing),
    );
    t.link(
        &id,
        Rel::Between {
            a: face(wall, Face::Outside),
            b: face(beam, Face::Outside),
            past_a: String::new(),
            past_b: past_beam.into(),
        },
    );
    t.link(
        &id,
        Rel::Repeats {
            from: face(roof, across.0),
            spacing: "spacing".into(),
            up_to: face(roof, across.1),
            first: "0".into(),
            range: Some([16.0, 24.0]),
        },
    );
    id
}

pub fn part_named<'a>(s: &'a Structure, name: &str) -> &'a str {
    s.parts
        .iter()
        .find(|p| p.name == name)
        .map(|p| p.id.as_str())
        .unwrap_or("")
}

/// The Rickert building (ADR 0013 starter) and its tree.
pub fn rickert() -> (Structure, Tree) {
    let s = starters::rickert();
    let mut t = Tree::default();
    let n = |x: &str| part_named(&s, x).to_string();
    let (fdn, f1, f2, roof) = (
        n("Basement wall"),
        n("Main floor"),
        n("Second floor"),
        n("Main roof"),
    );
    t.assembly
        .entry(fdn.clone())
        .or_default()
        .insert("t".into(), "8".into());
    for f in [&f1, &f2] {
        let a = t.assembly.entry(f.clone()).or_default();
        a.insert("joist_d".into(), "11.875".into());
        a.insert("sheathing_t".into(), "0.75".into());
    }
    // S-1: 11 7/8" TJI @ 16" o.c.; B2-1 at 17'-1 1/4" and 3'-11 1/2"
    // further; the stair between them, 6'-2" to 17'-2" from the south.
    frame_floor(
        &mut t,
        &f1,
        &[(fdn.as_str(), Face::Top)],
        "11 7/8\" TJI 210",
        "16",
        &[
            BeamLine {
                mark: "B2-1",
                offset: "17*12 + 1.25",
            },
            BeamLine {
                mark: "B2-1",
                offset: "3*12 + 11.5",
            },
        ],
        Some(("Stair", "6*12 + 2", "11*12")),
    );
    // S-2 second floor: 11 7/8" TJI @ 16" o.c., the stair below the same
    // beams (they carry the stair walls).
    let main_s = n("Main wall south");
    frame_floor(
        &mut t,
        &f2,
        &[(main_s.as_str(), Face::Top)],
        "11 7/8\" TJI 210",
        "16",
        &[
            BeamLine {
                mark: "B2-2",
                offset: "17*12 + 1.25",
            },
            BeamLine {
                mark: "B2-2",
                offset: "3*12 + 11.5",
            },
        ],
        Some(("Stair", "6*12 + 2", "11*12")),
    );
    // S-2 roof: engineered scissor trusses @ 24" o.c., gable end trusses.
    let (ks, kn, kw, ke) = (
        n("Knee wall south"),
        n("Knee wall north"),
        n("Knee wall west"),
        n("Knee wall east"),
    );
    frame_gable(
        &mut t,
        &roof,
        &ks,
        &kn,
        &kw,
        &ke,
        "Engineered scissor truss",
        "24",
        "12",
        "4",
    );
    for (r, w, b) in [
        ("Front deck roof", &ks, "Front deck beam"),
        ("Back deck roof", &kn, "Back deck beam"),
    ] {
        let (rid, bid) = (n(r), n(b));
        t.assembly
            .entry(bid.clone())
            .or_default()
            .insert("mark".into(), "B2".into());
        frame_porch(
            &mut t,
            &rid,
            w,
            &bid,
            "2x8 DF #2 rafters",
            "24",
            "18",
            (Face::West, Face::East),
        );
    }
    // Every porch roof in the starter is a part; check nothing was missed.
    debug_assert!(
        s.parts
            .iter()
            .filter(|p| matches!(p.kind, PartKind::Roof { .. }))
            .count()
            == 3
    );
    (s, t)
}
