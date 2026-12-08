use super::*;
use ses_view::make::DrawPlane;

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
    let e = d.group(&["P1".into(), "P2".into()], "Base", "lug");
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
