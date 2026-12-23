use super::rickert::{part_named, rickert};
use super::*;
use ses_building::{Rank, Thing};

#[test]
fn every_tree_kind_names_one_catalog_thing() {
    assert_eq!(Kind::Header.thing(), Thing::Header);
    assert_eq!(Kind::Header.thing().rank(), Rank::Element);
    assert_eq!(Kind::Beam.thing(), Thing::Beam);
    assert_eq!(Kind::Beam.thing().rank(), Rank::Element);
    assert_eq!(Kind::Opening.thing(), Thing::Opening);
    assert_eq!(Kind::Ply.thing(), Thing::Ply);
    assert_eq!(Kind::Ply.thing().rank(), Rank::Part);
    assert_eq!(Kind::Sheathing.thing().rank(), Rank::Element);
    for kind in Kind::ALL {
        let _ = kind.thing();
    }
    assert_eq!(draw::Level::Floor.thing(), Thing::Floor);
}

#[test]
fn every_tree_relationship_is_one_core_meaning() {
    let f = face("n", Face::Top);
    let rels = [
        Rel::Between {
            a: f.clone(),
            b: f.clone(),
            past_a: String::new(),
            past_b: String::new(),
        },
        Rel::Along {
            face: f.clone(),
            flush: Face::Outside,
            offset: String::new(),
        },
        Rel::OffsetFrom {
            face: f.clone(),
            offset: "0".into(),
            own: Face::Axis,
        },
        Rel::Repeats {
            from: f.clone(),
            spacing: "16".into(),
            up_to: f.clone(),
            first: String::new(),
            range: None,
        },
        Rel::SitsOn { on: vec![f.clone()] },
        Rel::Flush {
            own: Face::Top,
            with: f,
            offset: String::new(),
        },
    ];
    for rel in &rels {
        let hit = ses_system::legacy(rel.legacy_source()).expect(rel.legacy_source());
        assert_eq!(rel.core(), hit.meaning);
        assert!(!hit.reversed);
    }
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn rickert_places_every_node_from_relationships() {
    let (s, t) = rickert();
    let r = t.solve(&s);
    assert!(r.flags.is_empty(), "{:#?}", r.flags);
    assert_eq!(r.members.len(), t.nodes.len());
    // Floor depth is the joist plus the sheathing, not the 1.000 ft typed
    // in the parts.
    let f1 = part_named(&s, "Main floor");
    assert!(
        close(r.depths[f1], (11.875 + 0.75) / 12.0, 1e-5),
        "{}",
        r.depths[f1]
    );
    // The beams are where S-1 dimensions them.
    let b1 = &r.members[&format!("{f1}.beam1")];
    let b2 = &r.members[&format!("{f1}.beam2")];
    assert!(close(b1.stations[0], 17.0 + 1.25 / 12.0, 1e-5));
    assert!(close(
        b2.stations[0] - b1.stations[0],
        3.0 + 11.5 / 12.0,
        1e-5
    ));
    // Joists bay 1 runs from the west rim to beam 1, 16" o.c.
    let j1 = &r.members[&format!("{f1}.joists1")];
    assert_eq!(j1.run, 0);
    assert!(close(j1.start, 1.125 / 12.0, 1e-5));
    assert!(close(j1.end, b1.stations[0] - 1.75 / 12.0, 1e-5));
    assert!(close(j1.stations[1] - j1.stations[0], 16.0 / 12.0, 1e-5));
    // The stair drops the joists of bay 2 that cross it.
    let j2 = &r.members[&format!("{f1}.joists2")];
    assert!(j2.stations.len() < j1.stations.len());
    // No coordinate is stored: the tree's JSON has no x, y or z.
    let json = serde_json::to_string(&t).unwrap();
    for k in ["\"x\"", "\"y\"", "\"z\"", "\"at\""] {
        assert!(!json.contains(k), "{k} in {json}");
    }
}

#[test]
fn a_deeper_joist_lifts_the_walls_and_the_ridge() {
    let (s, mut t) = rickert();
    let r0 = t.solve(&s);
    let f1 = part_named(&s, "Main floor").to_string();
    t.assembly
        .get_mut(&f1)
        .unwrap()
        .insert("joist_d".into(), "14".into());
    let r1 = t.solve(&s);
    let wall = part_named(&s, "Main wall south");
    let rise = r1.parts.placed[wall].bottom - r0.parts.placed[wall].bottom;
    assert!(close(rise, 2.125 / 12.0, 1e-5), "{rise}");
    let roof = format!("{}.trusses", part_named(&s, "Main roof"));
    let ridge = r1.members[&roof].z1 - r0.members[&roof].z1;
    assert!(close(ridge, 2.125 / 12.0, 1e-5), "{ridge}");
}

#[test]
fn moving_the_stair_beam_moves_what_relates_to_it() {
    let (s, mut t) = rickert();
    let r0 = t.solve(&s);
    let f1 = part_named(&s, "Main floor").to_string();
    for l in &mut t.links {
        if l.node == format!("{f1}.beam1") {
            if let Rel::OffsetFrom { offset, .. } = &mut l.rel {
                *offset = "17*12 + 7.25".into();
            }
        }
    }
    let r1 = t.solve(&s);
    let d = |id: &str, f: fn(&Member) -> f64| {
        f(&r1.members[&format!("{f1}.{id}")]) - f(&r0.members[&format!("{f1}.{id}")])
    };
    assert!(close(d("beam2", |m| m.stations[0]), 0.5, 1e-5));
    assert!(close(d("joists1", |m| m.end), 0.5, 1e-5));
    assert!(close(d("joists2", |m| m.start), 0.5, 1e-5));
    assert!(close(d("joists3", |m| m.start), 0.5, 1e-5));
    assert!(close(d("headerS", |m| m.start), 0.5, 1e-5));
}

#[test]
fn trusses_and_rafters_are_single_lines_off_the_roof() {
    let (s, t) = rickert();
    let r = t.solve(&s);
    let roof = part_named(&s, "Main roof");
    let tr = &r.members[&format!("{roof}.trusses")];
    assert_eq!(
        tr.run, 1,
        "trusses span north-south under an east-west ridge"
    );
    assert_eq!(tr.profile.len(), 2, "top chords and a scissor bottom chord");
    // 8:12 from the knee wall plates: ridge over the middle of the 28 ft.
    let knee = r.parts.placed[part_named(&s, "Knee wall south")].top;
    let ridge = tr.profile[0][2][1];
    assert!(
        close(ridge, knee + 0.5 + 14.0 * 8.0 / 12.0, 1e-6),
        "{ridge}"
    );
    // About 27'-10" above grade on A-4 (within 3").
    assert!(close(ridge, 27.0 + 10.0 / 12.0, 0.25), "{ridge}");
    let raf = &r.members[&format!("{}.rafters", part_named(&s, "Front deck roof"))];
    assert_eq!(raf.profile.len(), 1);
    assert!(raf.stations.len() > 10);
}

#[test]
fn what_cannot_be_placed_is_flagged() {
    let (s, mut t) = rickert();
    let f1 = part_named(&s, "Main floor").to_string();
    t.add(Node::new("blk", "Blocking", &f1, Kind::Blocking).size("1.5", "joist_d"));
    t.link(
        "blk",
        Rel::SitsOn {
            on: vec![face(&s.parts[0].id, Face::Top)],
        },
    );
    let r = t.solve(&s);
    let f = r.flags_for("blk");
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(f[0].text.contains("where it runs"), "{}", f[0].text);
    // A loop: A flush with B, B flush with A.
    t.add(Node::new("a", "A", &f1, Kind::Beam).size("3", "10"));
    t.add(Node::new("b", "B", &f1, Kind::Beam).size("3", "10"));
    t.link(
        "a",
        Rel::Flush {
            own: Face::Top,
            with: face("b", Face::Top),
            offset: String::new(),
        },
    );
    t.link(
        "b",
        Rel::Flush {
            own: Face::Top,
            with: face("a", Face::Top),
            offset: String::new(),
        },
    );
    let r = t.solve(&s);
    assert!(!r.flags_for("a").is_empty() && !r.flags_for("b").is_empty());
}

#[test]
fn templates_frame_any_building_from_its_assemblies() {
    for (id, _, make) in ses_criteria::parts::starters::ALL {
        let s = make();
        let (t, notes) = frame_building(&s);
        assert!(notes.is_empty(), "{id}: {notes:?}");
        let r = t.solve(&s);
        assert!(r.flags.is_empty(), "{id}: {:#?}", r.flags);
        assert_eq!(r.members.len(), t.nodes.len(), "{id}");
        for p in &s.parts {
            if matches!(p.kind, ses_criteria::parts::PartKind::Floor { .. }) {
                assert!(
                    close(r.depths[&p.id], (11.875 + 0.75) / 12.0, 1e-5),
                    "{id} {}",
                    p.name
                );
            }
        }
        // Every sheet renders.
        let pages = sheet::sheet_set(&t, &r, id);
        assert!(pages.len() >= 3);
        for p in &pages {
            assert!(svg::page_svg(p, None).contains("<path"));
        }
    }
}

#[test]
fn the_stair_template_rebuilds_rickert_main_floor() {
    let (s, t) = rickert();
    let f1 = part_named(&s, "Main floor").to_string();
    let mut fresh = Tree::default();
    fresh.assembly = t.assembly.clone();
    builtin_apply(&mut fresh, &s, &f1, "floor-tji-1178-16-stair");
    let (a, b) = (t.solve(&s), fresh.solve(&s));
    for (id, m) in a
        .members
        .iter()
        .filter(|(id, _)| id.starts_with(&format!("{f1}.")))
    {
        let n = &b.members[id];
        assert_eq!(
            (m.start, m.end, &m.stations, m.z0),
            (n.start, n.end, &n.stations, n.z0),
            "{id}"
        );
    }
    // The template refuses a roof.
    let roof = part_named(&s, "Main roof");
    assert!(
        library::builtin("floor-2x10-16")
            .unwrap()
            .apply(&mut fresh, &s, roof, Source::Template, "")
            .is_err()
    );
}

fn builtin_apply(t: &mut Tree, s: &ses_criteria::parts::Structure, target: &str, key: &str) {
    library::builtin(key)
        .unwrap()
        .apply(t, s, target, Source::Template, "")
        .unwrap();
}

#[test]
fn an_assemblys_framing_becomes_a_template_that_frames_another() {
    let (s, t) = rickert();
    let f1 = part_named(&s, "Main floor").to_string();
    let f2 = part_named(&s, "Second floor").to_string();
    let tpl = Template::from_assembly(&t, &s, &f1, "rickert-main", "Rickert main floor").unwrap();
    assert!(
        tpl.nodes.iter().all(|n| n.id.starts_with("$asm.")),
        "{:?}",
        tpl.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
    assert!(
        tpl.links
            .iter()
            .flat_map(|l| l.rel.faces())
            .all(|f| f.node.starts_with('$'))
    );
    // Applied to the second floor, it frames it the same way on its walls.
    let mut t2 = t.clone();
    tpl.apply(&mut t2, &s, &f2, Source::Template, "company:rickert-main")
        .unwrap();
    let r = t2.solve(&s);
    assert!(r.flags.is_empty(), "{:#?}", r.flags);
    let wall = r.parts.placed[part_named(&s, "Main wall south")].top;
    assert!(close(r.members[&format!("{f2}.joists1")].z0, wall, 1e-6));
}
