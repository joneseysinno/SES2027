use super::*;
use crate::detail::Edit;
use crate::drawing::{Piece, Shape};

fn ft(x: f64) -> Length {
    Length::from_ft_f64(x)
}

fn piece(shape: &str, x: f64, long: f64) -> Piece {
    Piece {
        id: 0,
        on: None,
        over: None,
        at: [ft(x), Length::ZERO],
        kept: [None; 2],
        lay: None,
        shape: Shape::Named(shape.into()),
        pull: ft(long),
        upto: None,
        pins: [false; 3],
    }
}

/// Three columns and a beam over them, a cap plate on each.
fn joined() -> Drawing {
    let mut d = Drawing::default();
    for i in 0..3 {
        d.add(piece("W10x22", 10.0 * i as f64, 9.0));
    }
    d.add(Piece {
        on: Some(On { piece: 1, face: FaceId::End }),
        at: [ft(-1.5), Length::ZERO],
        lay: Some([ft(1.0), Length::ZERO]),
        ..piece("W12x26", 0.0, 23.0)
    });
    assert_eq!(d.join(0), 3);
    d
}

fn camera() -> Camera {
    let z = |z: f64| LVec3::new(ft(4.0), ft(-6.0), ft(z));
    Camera::looking_at(z(7.0), LVec3::new(ft(0.0), ft(0.0), ft(9.0)), DVec3::Z, Projection::Perspective { fov_y: 0.6 }, (900.0, 600.0))
}

fn near(a: &Camera, b: &Camera) {
    assert!(a.eye.rel(b.eye).length() < 4.0, "{:?} {:?}", a.eye, b.eye);
    assert!(a.forward().dot(b.forward()) > 1.0 - 1e-9 && a.cam_up().dot(b.cam_up()) > 1.0 - 1e-9);
}

fn kept(d: &mut Drawing, c: &Camera, on: On) -> u32 {
    let aim = LVec3::new(ft(0.0), ft(0.0), ft(9.0));
    let v = View { to: Holds::Face(on), name: "a".into(), ..View::of(c, aim, d.axes(on).unwrap()) };
    d.add_view(v)
}

#[test]
fn a_view_comes_back_as_it_was_and_goes_up_with_its_column() {
    let mut d = joined();
    let c = camera();
    let id = kept(&mut d, &c, On { piece: 1, face: FaceId::End });
    d.check().unwrap();
    let now = |d: &Drawing| {
        let v = d.view(id).unwrap();
        v.camera(d.spots(v)[0].axes, &c).0
    };
    near(&now(&d), &c);
    d.get_mut(1).unwrap().pull = ft(12.0);
    d.fit();
    near(&now(&d), &Camera { eye: c.eye + LVec3::new(ft(0.0), ft(0.0), ft(3.0)), ..c });
}

/// Straight down has no up of its own: the view keeps which way it was.
#[test]
fn a_plan_keeps_its_up() {
    let down = Camera::looking_at(
        LVec3::new(ft(1.0), ft(1.0), ft(20.0)),
        LVec3::new(ft(1.0), ft(1.0), ft(0.0)),
        DVec3::new(0.6, 0.8, 0.0),
        Projection::Ortho { height: 4.0e6 },
        (900.0, 600.0),
    );
    let down = Camera { up: DVec3::Z, ..down };
    let v = View::of(&down, LVec3::new(ft(1.0), ft(1.0), ft(0.0)), Frame::IDENTITY);
    let (back, _) = v.camera(Frame::IDENTITY, &down);
    near(&back, &down);
    assert_eq!((back.projection, back.up), (down.projection, DVec3::Z));
}

/// One view for a detail shows every place alike, and new ones too.
#[test]
fn a_detail_carries_its_view_to_every_place() {
    let mut d = joined();
    let joints: Vec<u32> = d.joints().iter().map(|j| j.piece).collect();
    let c = camera();
    let id = kept(&mut d, &c, On { piece: joints[0], face: FaceId::End });
    assert_eq!(d.edit(Edit::ViewEverywhere(id)), Ok(3));
    let v = d.view(id).unwrap().clone();
    for (i, s) in d.spots(&v).iter().enumerate() {
        near(&v.camera(s.axes, &c).0, &Camera { eye: c.eye + LVec3::new(ft(10.0 * i as f64), ft(0.0), ft(0.0)), ..c });
    }
    assert_eq!(d.view_of_joint(joints[2]).unwrap().id, id);
    // The detail changes: it is a view of the new one, and of the old places.
    let new = crate::Detail { thick: Length::inches(1), ..d.details[0].clone() };
    d.edit(Edit::Change(new)).unwrap();
    d.check().unwrap();
    assert_eq!(d.view(id).unwrap().to, Holds::Detail(2));
    assert_eq!(d.spots(d.view(id).unwrap()).len(), 3);
    assert!(d.edit(Edit::ViewEverywhere(id)).is_err(), "it is already");
    let g = d.graph();
    g.check().unwrap();
    assert!(g.links.iter().any(|l| l.kind == "looks_at"));
}

#[test]
fn a_view_stays_where_it_was_when_its_piece_goes() {
    let mut d = joined();
    let c = camera();
    let id = kept(&mut d, &c, On { piece: 1, face: FaceId::Side(3) });
    d.remove(1);
    let v = d.view(id).unwrap();
    assert_eq!(v.to, Holds::Ground);
    near(&v.camera(Frame::IDENTITY, &c).0, &c);
    d.check().unwrap();
}

/// Two people keep a view at once: both are there, on the pieces they meant.
#[test]
fn views_merge_like_pieces() {
    let base = joined();
    let c = camera();
    let (mut mine, mut theirs) = (base.clone(), base.clone());
    let new = mine.add(piece("W8x10", 40.0, 5.0));
    kept(&mut mine, &c, On { piece: new, face: FaceId::End });
    theirs.add(piece("W8x18", 50.0, 5.0));
    kept(&mut theirs, &c, On { piece: 2, face: FaceId::End });
    let both = Drawing::rebase(&base, &mine, &theirs);
    both.check().unwrap();
    assert_eq!(both.views.len(), 2);
    let Holds::Face(on) = both.views[1].to else { panic!("{:?}", both.views) };
    assert_eq!(both.get(on.piece).unwrap().name(), "W8x10");
    // One put in another drawing goes along with its piece.
    let mut two = base.clone();
    two.append(&mine);
    two.check().unwrap();
    let Holds::Face(on) = two.views[0].to else { panic!() };
    assert_eq!(two.get(on.piece).unwrap().name(), "W8x10");
}

#[test]
fn a_view_of_nothing_is_refused() {
    let mut d = joined();
    let id = kept(&mut d, &camera(), On { piece: 1, face: FaceId::End });
    assert!(d.name_view(id, "  ").is_err());
    let mut bad = d.clone();
    bad.views[0].aim = bad.views[0].eye;
    assert!(bad.check().is_err());
    bad = d.clone();
    bad.views[0].to = Holds::Detail(9);
    assert!(bad.check().is_err());
}
