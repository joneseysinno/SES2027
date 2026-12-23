use super::*;
use crate::drawing::Shape;

const O: Length = Length::ZERO;

fn ft(x: f64) -> Length {
    Length::from_ft_f64(x)
}
fn inches(x: f64) -> Length {
    Length::from_in_f64(x)
}

fn steel(name: &str, at: [f64; 2], pull: f64, on: Option<On>) -> Piece {
    Piece {
        id: 0,
        on,
        over: None,
        at: at.map(ft),
        kept: [None; 2],
        lay: None,
        shape: Shape::Named(name.into()),
        pull: ft(pull),
        upto: None,
            pins: [false; 3],
    }
}

/// Two columns 10' apart along x, and a beam over the first that passes over
/// the second. The second starts 1' higher.
fn frame() -> Drawing {
    let mut d = Drawing::default();
    let a = d.add(steel("W10x22", [0.0, 0.0], 9.0, None));
    let block = Shape::Drawn { pts: vec![[ft(8.0), ft(-1.0)], [ft(12.0), ft(-1.0)], [ft(12.0), ft(1.0)], [ft(8.0), ft(1.0)]], closed: true };
    let footing = d.add(Piece { shape: block, ..steel("", [0.0, 0.0], 1.0, None) });
    d.add(steel("W10x22", [10.0, 0.0], 3.0, Some(On { piece: footing, face: FaceId::End })));
    d.add(Piece { lay: Some([ft(1.0), O]), ..steel("W12x26", [-1.0, 0.0], 12.0, Some(On { piece: a, face: FaceId::End })) });
    d
}

fn run(d: &mut Drawing, id: u32) -> On {
    let (on, long) = d.stops(id, 1.0)[0];
    let p = d.get_mut(id).unwrap();
    (p.upto, p.pull) = (Some(on), long);
    d.check().unwrap();
    on
}

#[test]
fn a_column_runs_up_to_the_beam_and_grows_with_it() {
    let mut d = frame();
    assert_eq!(run(&mut d, 3), On { piece: 4, face: FaceId::Side(0) }, "the beam's underside");
    assert_eq!(d.get(3).unwrap().pull, ft(8.0));
    // The first column lifts the beam: the second follows.
    d.get_mut(1).unwrap().pull = ft(11.0);
    d.fit();
    assert_eq!(d.get(3).unwrap().pull, ft(10.0));
    // The footing under it is thicker: it is shorter.
    d.get_mut(2).unwrap().pull = ft(2.0);
    d.fit();
    assert_eq!((d.get(3).unwrap().pull, d.unmet(3)), (ft(9.0), None));
}

/// The order pieces were drawn in does not matter, however long the chain.
#[test]
fn it_follows_through_other_pieces_in_one_go() {
    let mut d = frame();
    run(&mut d, 3);
    // A post on the second column's side, up to nothing; a beam on its end.
    let up = d.add(steel("W10x22", [20.0, 0.0], 2.0, None));
    let over = d.add(Piece { lay: Some([ft(1.0), O]), ..steel("W12x26", [0.0, 0.0], 12.0, Some(On { piece: 3, face: FaceId::End })) });
    d.pieces.sort_by_key(|p| std::cmp::Reverse(p.id));
    run(&mut d, up);
    assert_eq!(d.get(up).unwrap().upto.unwrap().piece, over);
    let was = d.get(up).unwrap().pull;
    d.get_mut(1).unwrap().pull = ft(10.0);
    d.fit();
    assert_eq!(d.get(up).unwrap().pull, was + ft(1.0));
}

#[test]
fn a_beam_reaches_a_column_that_moves() {
    let mut d = Drawing::default();
    d.add(steel("W10x22", [0.0, 0.0], 12.0, None));
    d.add(steel("W10x22", [10.0, 0.0], 12.0, None));
    // Out of the first column's web, 9' up, toward the second.
    let web = (0..12).map(FaceId::Side).find(|f| {
        let p = d.plane(Some(On { piece: 1, face: *f })).unwrap();
        p.normal().x > 0.9 && p.frame.pos.x < inches(1.0)
    });
    let beam = d.add(steel("W12x26", [0.0, 9.0], 3.0, Some(On { piece: 1, face: web.unwrap() })));
    let on = run(&mut d, beam);
    assert_eq!(on.piece, 2);
    let half_webs = |d: &Drawing| (d.get(beam).unwrap().pull + inches(0.24)).to_ft_f64();
    assert!((half_webs(&d) - 10.0).abs() < 1e-3, "web to web, {}", half_webs(&d));
    d.get_mut(2).unwrap().at[0] = ft(14.0);
    d.fit();
    assert!((half_webs(&d) - 14.0).abs() < 1e-3);
    // Moved out of its way: it says so.
    d.get_mut(2).unwrap().at[1] = ft(3.0);
    d.fit();
    assert_eq!(d.unmet(beam), Some(ASTRAY));
    // Moved behind it: it stays as long as it was.
    let was = d.get(beam).unwrap().pull;
    d.get_mut(2).unwrap().at = [ft(-5.0), O];
    d.fit();
    assert_eq!((d.unmet(beam), d.get(beam).unwrap().pull), (Some(PAST), was));
}

#[test]
fn nothing_runs_up_to_what_it_places() {
    let mut d = frame();
    assert!(d.stops(1, 1.0).iter().all(|(on, _)| on.piece != 4), "the beam sits on it");
    run(&mut d, 3);
    assert!(d.leans_on(3, 1));
    d.get_mut(1).unwrap().upto = Some(On { piece: 3, face: FaceId::End });
    assert!(d.check().unwrap_err().contains("placed by it"));
    d.fit();
    assert_eq!(d.let_ends_go(), 1);
    d.check().unwrap();
}

/// The plate goes between the two, and the column makes room for it.
#[test]
fn a_cap_plate_fits_where_a_column_runs_up_to_a_beam() {
    let mut d = frame();
    run(&mut d, 3);
    assert_eq!(d.join(0), 2);
    d.check().unwrap();
    assert!(d.joints().iter().all(|j| j.wrong.is_none()), "{:?}", d.joints());
    // One plate lifts the beam and the other sits in the column's way.
    assert_eq!(d.get(3).unwrap().pull, ft(8.0));
    let j = d.pieces.iter().find(|p| p.detail().is_some() && p.on.unwrap().piece == 3).unwrap().id;
    d.get_mut(j).unwrap().pull = inches(1.0);
    d.fit();
    assert_eq!(d.get(3).unwrap().pull, ft(8.0) - inches(0.5));
    assert!(d.joints().iter().all(|j| j.wrong.is_none()), "{:?}", d.joints());
}

#[test]
fn an_end_lets_go_when_its_piece_is_taken_out() {
    let mut d = frame();
    run(&mut d, 3);
    let base = d.clone();
    d.remove(4);
    assert_eq!((d.get(3).unwrap().upto, d.get(3).unwrap().pull), (None, ft(8.0)));
    // Someone else makes the column shorter while the beam goes.
    let mut theirs = base.clone();
    theirs.get_mut(1).unwrap().pull = ft(10.0);
    theirs.fit();
    let out = Drawing::rebase(&base, &d, &theirs);
    out.check().unwrap();
    assert_eq!(out.get(1).unwrap().pull, ft(10.0));
}

#[test]
fn faces_overlap_by_area_even_when_no_corner_is_inside() {
    let tall = [[-1.0, -9.0], [1.0, -9.0], [1.0, 9.0], [-1.0, 9.0]];
    assert_eq!(overlap(&tall, [-5.0, -2.0], [5.0, 2.0]), 8.0);
    assert_eq!(overlap(&tall, [1.0, -2.0], [5.0, 2.0]), 0.0);
}
