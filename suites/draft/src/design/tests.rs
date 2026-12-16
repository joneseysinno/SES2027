use super::*;
use ses_building::Rank;
use ses_view::make::DrawPlane;

fn len_in(d: &Design, text: &str) -> Length {
    let t = text.trim();
    if t.is_empty() {
        Length::ZERO
    } else {
        ses_units::parse(t, d.units).unwrap_or_else(|e| panic!("\"{text}\": {e}"))
    }
}

/// The same blocks, places and relationships, solved by the system core.
fn core_solved(d: &Design) -> ses_system::Solved {
    let things = d
        .parts
        .iter()
        .map(|p| {
            let Body::Block { x, y, z } = &p.body else {
                panic!("{} is not a block", p.id);
            };
            let mut thing = ses_system::Thing::new(p.id.as_str(), "box", ses_system::Level::Part);
            thing.body = ses_system::Body::new_box(len_in(d, x), len_in(d, y), len_in(d, z));
            thing.place = p.place.as_ref().map(|pl| ses_system::Place {
                on: ses_system::ThingId::new(pl.on.as_str()),
                face: pl.face.name().into(),
                at: [len_in(d, &pl.at[0]), len_in(d, &pl.at[1])],
                gap: len_in(d, &pl.gap),
                turn: pl.turn,
                flip: pl.flip,
                locked: pl.locked,
            });
            thing.rels = p
                .rels
                .iter()
                .map(|r| ses_system::Constraint {
                    meaning: r.kind.core(),
                    own_face: r.own.name().into(),
                    to: ses_system::ThingId::new(r.to.as_str()),
                    face: r.face.name().into(),
                    offset: len_in(d, &r.offset),
                    locked: r.locked,
                    said: Default::default(),
                })
                .collect();
            thing
        })
        .collect();
    let library = ses_system::Library::new(vec![ses_system::Kind::rectangular("box")]);
    ses_system::solve(&ses_system::Model { things }, &library)
}

fn assert_same_boxes(d: &Design) {
    let draft = d.solve();
    let core = core_solved(d);
    assert!(draft.flags.is_empty(), "{:?}", draft.flags);
    let said: Vec<_> = core.flags.iter().map(|f| f.message.as_str()).collect();
    assert!(core.flags.is_empty(), "{said:?}");
    for i in 0..draft.poses.len() {
        assert_eq!(core.poses[i].pos, draft.poses[i].pos, "{}", d.parts[i].id);
        assert_eq!(core.poses[i].rot, draft.poses[i].rot, "{}", d.parts[i].id);
        let Sized::Block(sz) = &draft.shapes[i].body else {
            panic!("{} is not a block", d.parts[i].id);
        };
        assert_eq!(core.bodies[i].sizes(), *sz, "{}", d.parts[i].id);
    }
}

#[test]
fn the_core_places_boxes_as_the_window_does() {
    let mut d = base();
    let top = world(LVec3::new(Length::ZERO, Length::ZERO, ft(1)));
    d.apply(&block(
        Some("P1"),
        top,
        [Length::inches(6), Length::inches(3)],
        [Length::inches(18), Length::inches(9)],
        Length::inch_fraction(3, 4),
    ))
    .unwrap();
    assert_same_boxes(&d);
    if let Body::Block { z, .. } = &mut d.parts[0].body {
        *z = "1'-6".into();
    }
    assert_same_boxes(&d);

    let mut side = base();
    let right = DrawPlane {
        zero: LVec3::new(ft(4), Length::ZERO, Length::ZERO),
        u: [0.0, 1.0, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    side.apply(&block(
        Some("P1"),
        right,
        [Length::ZERO, Length::ZERO],
        [ft(1), ft(1)],
        -Length::inches(2),
    ))
    .unwrap();
    assert_same_boxes(&side);

    let mut flush = base();
    flush
        .apply(&block(
            Some("P1"),
            world(LVec3::new(Length::ZERO, Length::ZERO, ft(1))),
            [Length::inches(6), Length::ZERO],
            [Length::inches(18), Length::inches(6)],
            Length::inches(1),
        ))
        .unwrap();
    flush.parts[1].rels.push(Relate {
        kind: RelKind::Flush,
        own: Face::Left,
        to: "P1".into(),
        face: Face::Left,
        offset: "0\"".into(),
        locked: false,
        source: Source::Typed,
    });
    assert_same_boxes(&flush);

    let mut up = base();
    up.apply(&block(
        Some("P1"),
        world(LVec3::new(Length::ZERO, Length::ZERO, ft(1))),
        [Length::ZERO, Length::ZERO],
        [ft(1), ft(1)],
        Length::inches(1),
    ))
    .unwrap();
    up.parts[1].rels.push(Relate {
        kind: RelKind::UpTo,
        own: Face::Right,
        to: "P1".into(),
        face: Face::Right,
        offset: "0\"".into(),
        locked: false,
        source: Source::Typed,
    });
    assert_same_boxes(&up);
}

#[test]
fn every_window_relationship_is_one_core_meaning() {
    for kind in RelKind::ALL {
        let hit = ses_system::legacy(kind.legacy_source()).unwrap();
        assert_eq!(kind.core(), hit.meaning);
        assert!(!hit.reversed);
    }
    assert_eq!(
        ses_system::legacy(Place::LEGACY_SOURCE).unwrap().meaning,
        ses_system::Meaning::Mates
    );
    assert_eq!(
        ses_system::legacy(Repeat::LEGACY_SOURCE).unwrap().meaning,
        ses_system::Meaning::Pattern
    );
    assert_eq!(
        ses_system::legacy(crate::kinds::SITS_ON).unwrap().meaning,
        ses_system::Meaning::Mates
    );
    assert_eq!(
        ses_system::legacy(crate::kinds::MEMBER_OF).unwrap().meaning,
        ses_system::Meaning::PartOf
    );
}

#[test]
fn a_group_level_is_a_catalog_rank() {
    assert_eq!(GroupLevel::System.rank(), Rank::System);
    assert_eq!(GroupLevel::Assembly.rank(), Rank::Assembly);
    assert_eq!(GroupLevel::Element.rank(), Rank::Element);
}

fn ft(n: i64) -> Length {
    Length::feet(n)
}

fn world(zero: LVec3) -> DrawPlane {
    DrawPlane {
        zero,
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    }
}

fn block(
    on: Option<&str>,
    plane: DrawPlane,
    a: [Length; 2],
    b: [Length; 2],
    depth: Length,
) -> Made {
    Made::Solid {
        on: on.map(String::from),
        plane,
        outline: Outline::Rect { a, b },
        depth,
    }
}

/// A 4' x 2' x 1' block that starts the design.
fn base() -> Design {
    let mut d = Design {
        name: "Test".into(),
        ..Design::default()
    };
    let said = d
        .apply(&block(
            None,
            world(LVec3::new(ft(10), ft(10), Length::ZERO)),
            [ft(1), ft(1)],
            [ft(5), ft(3)],
            ft(1),
        ))
        .unwrap();
    assert_eq!(said, "P1 starts the design");
    d
}

#[test]
fn the_first_part_starts_the_design_with_no_place() {
    let d = base();
    let p = &d.parts[0];
    assert!(p.place.is_none());
    assert_eq!(
        p.body,
        Body::Block {
            x: "4'-0\"".into(),
            y: "2'-0\"".into(),
            z: "1'-0\"".into()
        }
    );
    let s = d.solve();
    assert!(s.flags.is_empty(), "{:?}", s.flags);
    assert_eq!(s.poses[0], Pose::START);
}

#[test]
fn a_block_drawn_on_a_top_face_sits_on_it_exactly() {
    let mut d = base();
    // The window's plane on P1's top, zero at its corner.
    let top = world(LVec3::new(Length::ZERO, Length::ZERO, ft(1)));
    let said = d
        .apply(&block(
            Some("P1"),
            top,
            [Length::inches(6), Length::inches(3)],
            [Length::inches(18), Length::inches(9)],
            Length::inch_fraction(3, 4),
        ))
        .unwrap();
    assert_eq!(said, "P2 sits on the top of P1");
    let pl = d.parts[1].place.clone().unwrap();
    assert_eq!(pl.face, Face::Top);
    assert_eq!(pl.at, ["6\"".to_string(), "3\"".to_string()]);
    assert_eq!(pl.gap, "0\"");
    assert_eq!((pl.turn, pl.flip), (0, false));
    let s = d.solve();
    assert_eq!(
        s.poses[1].pos,
        [
            Length::inches(6).quanta(),
            Length::inches(3).quanta(),
            ft(1).quanta()
        ]
    );
    // Change P1's height: P2 rides up with it (the relationship holds).
    if let Body::Block { z, .. } = &mut d.parts[0].body {
        *z = "1'-6".into();
    }
    assert_eq!(d.solve().poses[1].pos[2], Length::inches(18).quanta());
}

#[test]
fn a_block_on_a_side_face_is_turned_and_a_pull_inward_flips_it() {
    let mut d = base();
    // P1's right face (x = 4'): plane u = +y, v = +z, normal +x.
    let right = DrawPlane {
        zero: LVec3::new(ft(4), Length::ZERO, Length::ZERO),
        u: [0.0, 1.0, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    d.apply(&block(
        Some("P1"),
        right,
        [Length::ZERO, Length::ZERO],
        [ft(1), ft(1)],
        Length::inches(2),
    ))
    .unwrap();
    let pl = d.parts[1].place.clone().unwrap();
    assert_eq!((pl.face, pl.flip), (Face::Right, false));
    // Pulled 2" into P1 from the same face.
    d.apply(&block(
        Some("P1"),
        right,
        [Length::ZERO, Length::ZERO],
        [ft(1), ft(1)],
        -Length::inches(2),
    ))
    .unwrap();
    let pl = d.parts[2].place.clone().unwrap();
    assert_eq!(pl.face, Face::Right);
    assert_eq!(pl.gap, "-2\"");
    let s = d.solve();
    // Its corner is 2" inside P1's right face, and it grows out to it.
    assert_eq!(s.poses[2].pos[0], (ft(4) - Length::inches(2)).quanta());
    let (lo, hi) = {
        let sh = &s.shapes[2];
        (s.poses[2].apply(sh.lo), s.poses[2].apply(sh.hi))
    };
    assert_eq!(lo[0].max(hi[0]), ft(4).quanta());
}

#[test]
fn a_rod_a_profile_and_a_hole() {
    let mut d = base();
    let top = world(LVec3::new(Length::ZERO, Length::ZERO, ft(1)));
    d.apply(&Made::Solid {
        on: Some("P1".into()),
        plane: top,
        outline: Outline::Circle {
            c: [ft(2), ft(1)],
            d: Length::inches(3),
        },
        depth: ft(2),
    })
    .unwrap();
    assert_eq!(d.parts[1].name, "Rod 1");
    let s = d.solve();
    // The rod's axis is over (2', 1').
    let axis = s.poses[1].apply([
        Length::inch_fraction(3, 2).quanta(),
        Length::inch_fraction(3, 2).quanta(),
        0,
    ]);
    assert_eq!(&axis[..2], &[ft(2).quanta(), ft(1).quanta()]);

    d.apply(&Made::Solid {
        on: Some("P1".into()),
        plane: top,
        outline: Outline::Poly {
            pts: vec![[ft(1), ft(1)], [ft(2), ft(1)], [ft(1), ft(2)]],
        },
        depth: Length::inch_fraction(1, 2),
    })
    .unwrap();
    let Body::Profile { outer, .. } = &d.parts[2].body else {
        panic!()
    };
    assert_eq!(outer[0], ["0\"".to_string(), "0\"".to_string()]);
    assert_eq!(d.parts[2].place.as_ref().unwrap().at[0], "1'-0\"");

    d.apply(&Made::Hole {
        on: "P1".into(),
        plane: top,
        c: [ft(3), ft(1)],
        d: Length::inch_fraction(13, 16),
    })
    .unwrap();
    assert_eq!(d.parts[0].holes.len(), 1);
    assert!(d.solve().flags.is_empty());
    let scene = d.scene(&d.solve());
    assert!(matches!(
        scene.nodes[0].pieces[0].prim,
        Prim::Extrusion { ref holes, .. } if holes.len() == 1
    ));
    // A hole in a side face is refused for now.
    let side = DrawPlane {
        zero: LVec3::ZERO,
        u: [1.0, 0.0, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    assert!(
        d.apply(&Made::Hole {
            on: "P1".into(),
            plane: side,
            c: [ft(1), ft(1)],
            d: Length::inches(1),
        })
        .is_err()
    );
}

#[test]
fn place_relates_two_parts_and_refuses_a_circle() {
    let mut d = base();
    let top = world(LVec3::new(Length::ZERO, Length::ZERO, ft(1)));
    d.apply(&block(
        Some("P1"),
        top,
        [Length::ZERO; 2],
        [ft(1), ft(1)],
        ft(1),
    ))
    .unwrap();
    // A third part on the bare grid relates to the starting part.
    d.apply(&block(
        None,
        world(LVec3::new(ft(8), Length::ZERO, Length::ZERO)),
        [Length::ZERO; 2],
        [ft(1), ft(1)],
        ft(1),
    ))
    .unwrap();
    assert_eq!(d.parts[2].place.as_ref().unwrap().on, "P1");
    // P3 sits on P2's top now.
    let p2_top = world(LVec3::new(Length::ZERO, Length::ZERO, ft(2)));
    let said = d
        .apply(&Made::SitOn {
            part: "P3".into(),
            on: "P2".into(),
            plane: p2_top,
            at: [Length::inches(4), Length::inches(4)],
        })
        .unwrap();
    assert_eq!(said, "P3 sits on the top of P2");
    let s = d.solve();
    assert_eq!(s.poses[2].pos[2], ft(2).quanta());
    // P2 cannot sit on P3: P3 hangs off P2.
    let p3_top = world(LVec3::new(Length::ZERO, Length::ZERO, ft(3)));
    let e = d
        .apply(&Made::SitOn {
            part: "P2".into(),
            on: "P3".into(),
            plane: p3_top,
            at: [Length::ZERO; 2],
        })
        .unwrap_err();
    assert!(e.contains("circle"), "{e}");
}

#[test]
fn elements_group_parts_and_formulas_drive_sizes() {
    let mut d = base();
    d.values.push(Value {
        name: "t".into(),
        formula: "3/4".into(),
    });
    let top = world(LVec3::new(Length::ZERO, Length::ZERO, ft(1)));
    d.apply(&block(
        Some("P1"),
        top,
        [Length::ZERO; 2],
        [ft(1), ft(1)],
        ft(1),
    ))
    .unwrap();
    if let Body::Block { z, .. } = &mut d.parts[1].body {
        *z = "t * 2".into();
    }
    let s = d.solve();
    assert_eq!(s.shapes[1].hi[2], Length::inch_fraction(3, 2).quanta());
    let e = d
        .group(
            &["P1".into(), "P2".into()],
            GroupLevel::Element,
            "Base",
            "lug",
        )
        .unwrap();
    assert_eq!(e, "E1");
    let scene = d.scene(&s);
    assert_eq!(scene.nodes[0].level, SceneLevel::Element);
    assert_eq!(scene.nodes[1].parent, Some(0));
    assert_eq!(scene.nodes[2].key, "P2");
    // The element's parts can be clicked; the element cannot be drawn on.
    assert!(
        d.apply(&block(
            Some("E1"),
            top,
            [Length::ZERO; 2],
            [ft(1), ft(1)],
            ft(1)
        ))
        .unwrap_err()
        .contains("Zoom in")
    );
}

#[test]
fn a_bad_size_is_flagged_not_refused() {
    let mut d = base();
    if let Body::Block { x, .. } = &mut d.parts[0].body {
        *x = "wide".into();
    }
    let s = d.solve();
    assert_eq!(s.flags.len(), 1);
    assert!(s.flags[0].message.contains("1\" cube"));
}

// --- groups at every level, placing groups, copies, repeats (ADR 0028) ---

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// P1 starts; P2 (1' cube) sits on P1's top at its corner; P3 (1' cube)
/// sits on P2's top. E1 gathers P2 and P3.
fn stack() -> Design {
    let mut d = base();
    let top = |z| world(LVec3::new(Length::ZERO, Length::ZERO, ft(z)));
    d.apply(&block(
        Some("P1"),
        top(1),
        [Length::ZERO; 2],
        [ft(1), ft(1)],
        ft(1),
    ))
    .unwrap();
    d.apply(&block(
        Some("P2"),
        top(2),
        [Length::ZERO; 2],
        [ft(1), ft(1)],
        ft(1),
    ))
    .unwrap();
    assert_eq!(d.parts[2].place.as_ref().unwrap().on, "P2");
    let e = d
        .group(&ids(&["P2", "P3"]), GroupLevel::Element, "Post", "post")
        .unwrap();
    assert_eq!(e, "E1");
    d
}

fn pos(d: &Design, id: &str) -> I3 {
    d.solve().poses[d.part(id).unwrap()].pos
}

#[test]
fn a_group_has_one_base_part() {
    let d = stack();
    assert_eq!(d.base_part("E1"), Ok(1));
    assert_eq!(d.parts_in("E1"), vec![1, 2]);
    assert!(d.within("P3", "E1"));
    assert!(!d.within("P1", "E1"));
}

#[test]
fn placing_a_group_moves_its_base_part_and_the_rest_follow() {
    let mut d = stack();
    let said = d
        .apply(&Made::SitOn {
            part: "E1".into(),
            on: "P1".into(),
            plane: world(LVec3::new(Length::ZERO, Length::ZERO, ft(1))),
            at: [ft(2), ft(1)],
        })
        .unwrap();
    assert!(said.contains("E1"), "{said}");
    let q = |l: Length| l.quanta();
    assert_eq!(pos(&d, "P2"), [q(ft(2)), q(ft(1)), q(ft(1))]);
    assert_eq!(pos(&d, "P3"), [q(ft(2)), q(ft(1)), q(ft(2))]);
    // Not on one of its own parts.
    let e = d
        .apply(&Made::SitOn {
            part: "E1".into(),
            on: "P3".into(),
            plane: world(LVec3::new(Length::ZERO, Length::ZERO, ft(3))),
            at: [Length::ZERO; 2],
        })
        .unwrap_err();
    assert!(e.contains("part of E1"), "{e}");
}

#[test]
fn groups_nest_elements_in_assemblies_in_systems() {
    let mut d = stack();
    let a = d
        .group(&ids(&["P1", "E1"]), GroupLevel::Assembly, "Frame", "frame")
        .unwrap();
    assert_eq!(a, "A1");
    assert_eq!(d.groups[0].parent.as_deref(), Some("A1"));
    assert_eq!(d.parts[0].group.as_deref(), Some("A1"));
    assert_eq!(d.base_part("A1"), Ok(0));
    assert_eq!(d.ancestors("P3"), ids(&["E1", "A1"]));
    // Smaller or equal levels are refused.
    assert!(d.group(&ids(&["A1"]), GroupLevel::Element, "", "").is_err());
    assert!(d.group(&ids(&["E1"]), GroupLevel::Element, "", "").is_err());
    let s = d
        .group(&ids(&["A1"]), GroupLevel::System, "Rig", "")
        .unwrap();
    assert_eq!(s, "S1");
    let scene = d.scene(&d.solve());
    let keys: Vec<&str> = scene.nodes.iter().map(|n| n.key.as_str()).collect();
    assert_eq!(keys, ["S1", "A1", "E1", "P1", "P2", "P3"]);
    assert_eq!(scene.nodes[1].parent, Some(0));
    assert_eq!(scene.nodes[2].parent, Some(1));
    assert_eq!(scene.nodes[5].parent, Some(2));
    assert_eq!(scene.nodes[1].level, SceneLevel::Assembly);
    // A new element made from parts all in A1 goes into A1.
    let e2 = d
        .group(&ids(&["P1"]), GroupLevel::Element, "Sill", "")
        .unwrap();
    assert_eq!(d.up(&e2).as_deref(), Some("A1"));
    // Ungrouping moves what was inside up a level.
    d.ungroup("E1");
    assert_eq!(d.parts[1].group.as_deref(), Some("A1"));
}

#[test]
fn copying_a_group_makes_new_records_side_by_side() {
    let mut d = stack();
    let c = d.copy("E1").unwrap();
    assert_eq!(c, "E2");
    assert_eq!(d.parts.len(), 5);
    assert_eq!(d.parts[3].id, "P4");
    assert_eq!(d.parts[4].place.as_ref().unwrap().on, "P4");
    assert_eq!(d.parts[3].group.as_deref(), Some("E2"));
    assert_eq!(d.groups[1].name, "Post copy");
    let q = |l: Length| l.quanta();
    // One foot over (the post is a foot wide), still on P1's top.
    assert_eq!(pos(&d, "P4"), [q(ft(1)), 0, q(ft(1))]);
    assert_eq!(pos(&d, "P5"), [q(ft(1)), 0, q(ft(2))]);
    // A part on its own, and the part that starts the design.
    let p = d.copy("P1").unwrap();
    assert_eq!(p, "P6");
    assert_eq!(pos(&d, "P6"), [q(ft(4)), 0, 0]);
    assert!(d.solve().flags.is_empty(), "{:?}", d.solve().flags);
}

#[test]
fn a_repeat_is_one_record_drawn_many_times() {
    let mut d = stack();
    d.groups[0].repeat = Some(Repeat {
        count: 3,
        spacing: "16".into(),
        along: Axis::X,
        skip: vec![],
    });
    d.parts[0].repeat = Some(Repeat {
        count: 2,
        spacing: "3'".into(),
        along: Axis::Y,
        skip: vec![],
    });
    let s = d.solve();
    let i16 = Length::inches(16).quanta();
    assert_eq!(s.copies[1], vec![[i16, 0, 0], [2 * i16, 0, 0]]);
    assert_eq!(s.copies[2], s.copies[1]);
    assert_eq!(s.copies[0], vec![[0, ft(3).quanta(), 0]]);
    let scene = d.scene(&s);
    let p2 = scene.nodes.iter().find(|n| n.key == "P2").unwrap();
    assert_eq!(p2.pieces.len(), 3);
    // Repeats multiply down the tree.
    let a = d
        .group(&ids(&["P1", "E1"]), GroupLevel::Assembly, "", "")
        .unwrap();
    let k = d.group_at(&a).unwrap();
    d.groups[k].repeat = Some(Repeat {
        count: 2,
        spacing: "10'".into(),
        along: Axis::Z,
        skip: vec![],
    });
    let s = d.solve();
    assert_eq!(s.copies[1].len(), 5);
    assert_eq!(s.copies[0].len(), 3);
    // A bad spacing is flagged and drawn once.
    d.groups[k].repeat.as_mut().unwrap().spacing = "lots".into();
    let s = d.solve();
    assert!(s.flags.iter().any(|f| f.message.contains("repeat spacing")));
}

// --- flush, up to, centred; splitting a repeat (ADR 0029) -----------------

/// A 10' x 2' x 1' slab (P1); beams P2 and P3, 1' x 2' x 1', on its top
/// at 0 and 9'; a 1' cube P4 on its top at 3'.
fn bay() -> Design {
    let mut d = Design {
        name: "Bay".into(),
        ..Design::default()
    };
    let blk = |x: &str, y: &str, z: &str| Body::Block {
        x: x.into(),
        y: y.into(),
        z: z.into(),
    };
    let on = |at: &str| Place {
        on: "P1".into(),
        face: Face::Top,
        at: [at.into(), "0".into()],
        gap: String::new(),
        turn: 0,
        flip: false,
        locked: false,
        source: Source::Typed,
    };
    let part = |id: &str, body: Body, place: Option<Place>| Part {
        id: id.into(),
        name: String::new(),
        role: String::new(),
        material: String::new(),
        group: None,
        body,
        holes: vec![],
        place,
        repeat: None,
        rels: vec![],
    };
    d.parts.push(part("P1", blk("10'", "2'", "1'"), None));
    d.parts
        .push(part("P2", blk("1'", "2'", "1'"), Some(on("0"))));
    d.parts
        .push(part("P3", blk("1'", "2'", "1'"), Some(on("9'"))));
    d.parts
        .push(part("P4", blk("1'", "1'", "1'"), Some(on("3'"))));
    d
}

fn rel(kind: RelKind, own: Face, to: &str, face: Face) -> Relate {
    Relate {
        kind,
        own,
        to: to.into(),
        face,
        offset: String::new(),
        locked: false,
        source: Source::Typed,
    }
}

#[test]
fn a_joist_between_two_beams_follows_them() {
    let mut d = bay();
    d.parts[3].rels = vec![
        rel(RelKind::Flush, Face::Left, "P2", Face::Right),
        rel(RelKind::UpTo, Face::Right, "P3", Face::Left),
    ];
    let s = d.solve();
    assert!(s.flags.is_empty(), "{:?}", s.flags);
    let q = |l: Length| l.quanta();
    assert_eq!(s.poses[3].pos, [q(ft(1)), 0, q(ft(1))]);
    assert_eq!(s.shapes[3].hi[0], q(ft(8)));
    // Move the far beam: the joist gets shorter, still between them.
    d.parts[2].place.as_mut().unwrap().at[0] = "8'".into();
    let s = d.solve();
    assert_eq!(s.shapes[3].hi[0], q(ft(7)));
    assert_eq!(s.poses[3].pos[0], q(ft(1)));
    // An offset leaves a gap at the far end.
    d.parts[3].rels[1].offset = "1/2\"".into();
    let s = d.solve();
    assert_eq!(
        s.shapes[3].hi[0],
        q(ft(7)) - Length::inch_fraction(1, 2).quanta()
    );
}

#[test]
fn up_to_from_the_low_side_keeps_the_far_face() {
    let mut d = bay();
    // P4's left runs up to P2's right: it grows back to 1', its right
    // stays at 4'.
    d.parts[3].rels = vec![rel(RelKind::UpTo, Face::Left, "P2", Face::Right)];
    let s = d.solve();
    let q = |l: Length| l.quanta();
    assert!(s.flags.is_empty(), "{:?}", s.flags);
    assert_eq!(s.poses[3].pos[0], q(ft(1)));
    assert_eq!(s.shapes[3].hi[0], q(ft(3)));
}

#[test]
fn centred_and_refusals() {
    let mut d = bay();
    d.parts[3].rels = vec![rel(RelKind::Centred, Face::Front, "P1", Face::Front)];
    let s = d.solve();
    assert!(s.flags.is_empty(), "{:?}", s.flags);
    assert_eq!(s.poses[3].pos[1], Length::inches(6).quanta());
    // Flush along the face it sits on would lift it off: flagged.
    d.parts[3].rels = vec![rel(RelKind::Flush, Face::Bottom, "P2", Face::Bottom)];
    let s = d.solve();
    assert!(s.flags[0].message.contains("lift it off"), "{:?}", s.flags);
    // Faces that are not parallel.
    d.parts[3].rels = vec![rel(RelKind::Flush, Face::Left, "P2", Face::Front)];
    assert!(d.solve().flags[0].message.contains("not parallel"));
    // A circle through a relationship is seen.
    d.parts[3].rels = vec![rel(RelKind::Flush, Face::Left, "P2", Face::Right)];
    assert!(d.depends_on("P4", "P2"));
}

#[test]
fn the_relate_tool_proposal_becomes_a_relationship() {
    let mut d = bay();
    let x_plane = |x: Length| DrawPlane {
        zero: LVec3::new(x, Length::ZERO, ft(1)),
        u: [0.0, 1.0, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    let said = d
        .apply(&Made::Relate {
            part: "P4".into(),
            own: x_plane(ft(4)),
            to: "P3".into(),
            their: x_plane(ft(9)),
            mode: RelMode::UpTo,
            offset: Length::ZERO,
        })
        .unwrap();
    assert_eq!(said, "P4's right runs up to the left of P3");
    assert_eq!(d.parts[3].rels.len(), 1);
    assert_eq!(d.solve().shapes[3].hi[0], ft(6).quanta());
    // The part the design starts from is not moved by relationships.
    assert!(
        d.apply(&Made::Relate {
            part: "P1".into(),
            own: x_plane(ft(10)),
            to: "P3".into(),
            their: x_plane(ft(10)),
            mode: RelMode::Flush,
            offset: Length::ZERO,
        })
        .unwrap_err()
        .contains("where the design starts")
    );
    // Nor round in a circle.
    let e = d
        .apply(&Made::Relate {
            part: "P3".into(),
            own: x_plane(ft(9)),
            to: "P4".into(),
            their: x_plane(ft(9)),
            mode: RelMode::Flush,
            offset: Length::ZERO,
        })
        .unwrap_err();
    assert!(e.contains("circle"), "{e}");
}

#[test]
fn splitting_a_repeat_makes_one_copy_its_own_record() {
    let mut d = bay();
    d.parts[3].repeat = Some(Repeat {
        count: 3,
        spacing: "2'".into(),
        along: Axis::X,
        skip: vec![],
    });
    let id = d.split("P4", 1).unwrap();
    assert_eq!(id, "P5");
    let s = d.solve();
    let q = |l: Length| l.quanta();
    assert_eq!(s.poses[4].pos, [q(ft(5)), 0, q(ft(1))]);
    assert_eq!(d.parts[4].place.as_ref().unwrap().at[0], "5'-0\"");
    assert_eq!(d.parts[3].repeat.as_ref().unwrap().skip, vec![1]);
    assert_eq!(s.copies[3], vec![[q(ft(4)), 0, 0]]);
    assert!(d.parts[4].repeat.is_none());
    assert!(d.split("P4", 1).is_err());
    assert!(d.split("P4", 3).is_err());
}

// --- shapes by name (ADR 0032) ------------------------------------------

fn member(
    on: Option<&str>,
    z: Length,
    a: [Length; 2],
    b: [Length; 2],
    height: Length,
    shape: &str,
) -> Made {
    Made::Member {
        on: on.map(String::from),
        plane: world(LVec3::new(Length::ZERO, Length::ZERO, z)),
        a,
        b,
        height,
        shape: shape.into(),
    }
}

#[test]
fn a_shape_body_is_its_real_outline() {
    let mut d = base();
    d.parts[0].body = Body::Section {
        shape: "W12x26".into(),
        length: "10'".into(),
        along: Axis::X,
    };
    let s = d.solve();
    assert!(s.flags.is_empty(), "{:?}", s.flags);
    let sh = &s.shapes[0];
    assert_eq!(
        sh.hi,
        [
            ft(10).quanta(),
            Length::from_in_f64(6.49).quanta(),
            Length::from_in_f64(12.2).quanta()
        ]
    );
    let pieces = sh.pieces();
    assert_eq!(pieces.len(), 1);
    let Prim::Extrusion { outer, .. } = &pieces[0].prim else {
        panic!()
    };
    assert_eq!(outer.len(), 12);
    // The piece's box lands in the part's box.
    let (lo, hi) = pieces[0].bounds();
    assert!(lo.x > -1.0 && lo.y > -1.0 && lo.z > -1.0, "{lo:?}");
    assert!((hi.x - sh.hi[0] as f64).abs() < 2.0, "{hi:?}");
    assert!((hi.z - sh.hi[2] as f64).abs() < 2.0, "{hi:?}");
    // Tubes are hollow; round ones too; a lumber size works.
    d.parts[0].body = Body::Section {
        shape: "HSS6x6x1/4".into(),
        length: "8'".into(),
        along: Axis::Z,
    };
    let p = d.solve().shapes[0].pieces();
    assert_eq!((p.len(), p[1].cut), (2, true));
    d.parts[0].body = Body::Section {
        shape: "HSS6.625x.280".into(),
        length: "8'".into(),
        along: Axis::Y,
    };
    let s = d.solve();
    assert!(s.flags.is_empty(), "{:?}", s.flags);
    let p = s.shapes[0].pieces();
    assert!(matches!(p[0].prim, Prim::Cylinder { .. }));
    let (lo, hi) = p[0].bounds();
    assert!(lo.min_element() > -2.0, "{lo:?}");
    assert!((hi.y - ft(8).quanta() as f64).abs() < 2.0, "{hi:?}");
    d.parts[0].body = Body::Section {
        shape: "W12x99".into(),
        length: "8'".into(),
        along: Axis::X,
    };
    assert!(d.solve().flags[0].message.contains("no shape named"));
}

#[test]
fn the_member_tool_makes_beams_and_columns() {
    let mut d = base();
    // A 2x10 lying on P1's top from (0, 1') to (3', 1').
    let said = d
        .apply(&member(
            Some("P1"),
            ft(1),
            [Length::ZERO, ft(1)],
            [ft(3), ft(1)],
            Length::ZERO,
            "2x10",
        ))
        .unwrap();
    assert_eq!(said, "P2 2x10 sits on the top of P1");
    let p2 = &d.parts[1];
    assert_eq!(
        p2.body,
        Body::Section {
            shape: "2x10".into(),
            length: "3'-0\"".into(),
            along: Axis::X
        }
    );
    assert_eq!(p2.material, "DF-L No. 2 lumber");
    let s = d.solve();
    let q = |l: Length| l.quanta();
    let half = Length::inch_fraction(3, 4);
    assert_eq!(s.poses[1].pos, [0, q(ft(1)) - q(half), q(ft(1))]);
    // An HSS column standing at (2', 1'), 8' high, centred on the point.
    d.apply(&member(
        Some("P1"),
        ft(1),
        [ft(2), ft(1)],
        [ft(2), ft(1)],
        ft(8),
        "HSS4x4x1/4",
    ))
    .unwrap();
    let s = d.solve();
    let two = Length::inches(2).quanta();
    assert_eq!(s.poses[2].pos, [q(ft(2)) - two, q(ft(1)) - two, q(ft(1))]);
    assert_eq!(s.shapes[2].hi[2], q(ft(8)));
    assert_eq!(d.parts[2].name, "Column 1");
    // The beam runs up to the column and shortens.
    d.parts[1].rels = vec![Relate {
        kind: RelKind::UpTo,
        own: Face::Right,
        to: "P3".into(),
        face: Face::Left,
        offset: String::new(),
        locked: false,
        source: Source::Typed,
    }];
    let s = d.solve();
    assert!(s.flags.is_empty(), "{:?}", s.flags);
    assert_eq!(s.shapes[1].hi[0], q(ft(2)) - two);
    // A name that is not a shape is refused.
    assert!(
        d.apply(&member(
            Some("P1"),
            ft(1),
            [Length::ZERO; 2],
            [ft(1), Length::ZERO],
            Length::ZERO,
            "W12x27"
        ))
        .unwrap_err()
        .contains("No shape named")
    );
}

#[test]
fn the_first_member_runs_along_the_design_axes() {
    let mut d = Design::default();
    d.apply(&member(
        None,
        Length::ZERO,
        [ft(1), ft(1)],
        [ft(1), ft(9)],
        Length::ZERO,
        "W8x10",
    ))
    .unwrap();
    assert!(matches!(
        d.parts[0].body,
        Body::Section { along: Axis::Y, .. }
    ));
    assert_eq!(d.solve().shapes[0].hi[1], ft(8).quanta());
}
