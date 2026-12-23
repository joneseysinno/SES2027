use super::*;
use crate::detail::Edit;
use crate::session::tests::{Hand, ft};

/// Two columns with a beam over them, a cap plate on each.
fn joined() -> Hand {
    let mut h = Hand::new();
    let mut d = Drawing::default();
    let column = |x: f64| Piece {
        id: 0,
        on: None,
        over: None,
        at: [ft(x), Length::ZERO],
        kept: [None; 2],
        lay: None,
        shape: Shape::Named("W10x22".into()),
        pull: ft(9.0),
        upto: None,
        pins: [false; 3],
    };
    d.add(column(0.0));
    d.add(column(10.0));
    d.add(Piece {
        on: Some(On { piece: 1, face: FaceId::End }),
        at: [ft(-1.0), Length::ZERO],
        lay: Some([ft(1.0), Length::ZERO]),
        shape: Shape::Named("W12x26".into()),
        pull: ft(12.0),
        ..column(0.0)
    });
    assert_eq!(d.join(0), 2);
    h.s.load(&mut h.c, d, true);
    h.c.still = true;
    h
}

fn seen(h: &Hand, parts: &[u32]) -> bool {
    let s = h.c.scene.as_ref().unwrap();
    let drawn = h.c.drawn_solid();
    let (w, t) = h.c.camera.size;
    let mut found: Vec<u32> = Vec::new();
    for i in 0..60 * 40 {
        let px = (w * (i % 60) as f64 / 60.0, t * (i / 60) as f64 / 40.0);
        if let Some(k) = s.pick(&h.c.camera, px, &drawn).map(|p| s.nodes[p.node].key.clone()) {
            found.extend(parts.iter().filter(|p| key(**p) == k));
        }
    }
    parts.iter().all(|p| found.contains(p))
}

/// B with the beam picked: the best angle on one of its joints, then on the
/// next, with the column, the plate and the beam all in sight.
#[test]
fn b_goes_round_the_joints_of_the_picked_piece() {
    let mut h = joined();
    h.s.selected = Some(3);
    let mut eyes = Vec::new();
    for joint in [4, 5, 4] {
        assert!(h.s.key(&mut h.c, "b"));
        let at = h.s.frame(joint).pos;
        let (x, y) = h.c.camera.project(at).unwrap();
        assert!((x - 600.0).hypot(y - 400.0) < 1.0, "{joint}: {x} {y}");
        assert!(seen(&h, &[joint, 3, joint - 3]), "{joint}");
        eyes.push(h.c.camera.eye);
    }
    assert_ne!(eyes[0], eyes[1]);
}

#[test]
fn b_with_nothing_picked_says_so() {
    let mut h = Hand::new();
    let was = h.c.camera;
    h.s.key(&mut h.c, "b");
    assert_eq!(h.c.camera, was);
    assert!(h.s.said.is_some());
}

/// V holds the view to the joint in the middle, the camera goes along when
/// the column grows, and it is let go once the camera is moved.
#[test]
fn a_kept_view_goes_along_until_the_camera_is_moved() {
    let mut h = joined();
    h.s.selected = Some(4);
    h.s.key(&mut h.c, "b");
    h.s.key(&mut h.c, "v");
    let v = h.s.drawing().views[0].clone();
    assert_eq!((v.name.as_str(), v.to), ("Cap plate 1", Holds::Face(On { piece: 4, face: FaceId::End })));
    assert_eq!(h.s.take_changed().unwrap().views, vec![v]);
    let taller = |h: &mut Hand, by: f64| {
        let mut d = h.s.drawing().clone();
        for i in [1, 2] {
            d.get_mut(i).unwrap().pull = ft(by);
        }
        h.s.load(&mut h.c, d, false);
    };
    let was = h.c.camera;
    taller(&mut h, 12.0);
    let up = h.c.camera.eye.rel(was.eye);
    assert!((up - DVec3::Z * q(ft(3.0))).length() < 4.0, "{up:?}");
    h.c.wheel((600.0, 400.0), 300.0);
    let was = h.c.camera;
    taller(&mut h, 9.0);
    assert_eq!(h.c.camera, was, "moved since, so it is the hand's");
    // Undo takes the view out like anything else.
    h.s.look_through(&mut h.c, 1).unwrap();
    h.s.edit(&mut h.c, Edit::DropView(1)).unwrap();
    assert!(h.s.drawing().views.is_empty());
    h.s.undo(&mut h.c, false);
    assert_eq!(h.s.drawing().views.len(), 1);
}

/// One view for the detail: Look goes from place to place, and B uses it.
#[test]
fn a_details_view_is_used_at_every_joint() {
    let mut h = joined();
    h.s.selected = Some(4);
    h.s.key(&mut h.c, "b");
    h.c.camera.orbit(h.s.frame(4).pos, 0.4, 0.1);
    h.s.key(&mut h.c, "v");
    let first = h.c.camera;
    assert_eq!(h.s.edit(&mut h.c, Edit::ViewEverywhere(1)).unwrap(), "The detail has this view now, at 2 places");
    assert_eq!(h.s.look_through(&mut h.c, 1).unwrap(), "Cap plate 1, place 2 of 2");
    let along = h.c.camera.eye.rel(first.eye);
    assert!((along - DVec3::X * q(ft(10.0))).length() < 4.0, "{along:?}");
    assert_eq!(h.s.look_through(&mut h.c, 1).unwrap(), "Cap plate 1, place 1 of 2");
    h.s.selected = Some(5);
    h.s.key(&mut h.c, "b");
    assert!(h.c.camera.eye.rel(first.eye + LVec3::new(ft(10.0), ft(0.0), ft(0.0))).length() < 4.0);
}

/// The second camera has the best angle on the joint by the cursor.
#[test]
fn the_circle_shows_the_joint_by_the_cursor() {
    let mut h = joined();
    h.s.second_eye(&mut h.c);
    assert!(h.c.second.is_none());
    h.c.glass = Some(Glass::Angle);
    h.over(0.0, -0.1, 8.7);
    h.s.second_eye(&mut h.c);
    let (_, aim) = h.c.second.expect("the column's end is by the cursor");
    assert_eq!(aim, h.s.frame(4).pos);
    h.over(0.0, -0.1, 3.0);
    h.s.second_eye(&mut h.c);
    assert!(h.c.second.is_none(), "too far from any joint");
}
