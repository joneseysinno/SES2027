use super::*;
use crate::detail::BOTTOM;
use crate::drawing::FaceId;
use ses_units::System;

const O: Length = Length::ZERO;

fn ft(x: f64) -> Length {
    Length::from_ft_f64(x)
}

fn plate(w: f64, d: f64) -> Shape {
    Shape::Drawn { pts: vec![[O, O], [ft(w), O], [ft(w), ft(d)], [O, ft(d)]], closed: true }
}

fn piece(shape: Shape, pull: f64, on: Option<On>) -> Piece {
    Piece { id: 0, on, over: None, at: [O; 2], kept: [None; 2], lay: None, shape, pull: ft(pull), upto: None, pins: [false; 3] }
}

/// A 4' x 2' plate with a post at `at` on its top, kept by what caught it.
fn post(at: [f64; 2], typed: [bool; 2]) -> Drawing {
    let mut d = Drawing::default();
    let base = d.add(piece(plate(4.0, 2.0), 1.0, None));
    let on = On { piece: base, face: FaceId::End };
    let at = at.map(ft);
    let kept = d.field(on).unwrap().kept(at.map(q), typed);
    d.add(Piece { at, kept, ..piece(Shape::Named("HSS4X4X1/4".into()), 8.0, Some(on)) });
    d
}

fn stretched(mut d: Drawing, w: f64, deep: f64) -> [f64; 2] {
    d.pieces[0].shape = plate(w, deep);
    d.fit();
    d.pieces[1].at.map(|x| (x.to_ft_f64() * 1e4).round() / 1e4)
}

#[test]
fn a_piece_keeps_its_share_or_its_distance_from_the_edge_it_was_near() {
    let any = [false; 2];
    assert_eq!(stretched(post([2.0, 1.0], any), 6.0, 3.0), [3.0, 1.5], "centered");
    assert_eq!(stretched(post([4.0 / 3.0, 0.5], any), 6.0, 4.0), [2.0, 1.0], "a third, a quarter");
    assert_eq!(stretched(post([8.0 / 3.0, 1.5], any), 6.0, 4.0), [4.0, 3.0], "the far third and quarter");
    assert_eq!(stretched(post([0.4, 0.0], any), 6.0, 3.0), [0.4, 0.0], "from the near edges");
    assert_eq!(stretched(post([3.6, 2.0], any), 6.0, 3.0), [5.6, 3.0], "from the far ones");
    assert_eq!(stretched(post([2.0, 1.0], any), 1.0, 0.5), [0.5, 0.25], "on a face too small to reach where it was");
    assert_eq!(stretched(post([2.0, 1.0], [true, false]), 6.0, 3.0), [2.0, 1.5], "a typed distance stays that distance");
    let mut loose = post([2.0, 1.0], any);
    loose.pieces[1].kept = [None; 2];
    assert_eq!(stretched(loose, 6.0, 3.0), [2.0, 1.0], "as drawings made before");
}

#[test]
fn a_post_on_a_wall_side_keeps_to_the_end_it_was_near() {
    let mut d = Drawing::default();
    let wall = d.add(piece(plate(10.0, 0.5), 8.0, None));
    let on = On { piece: wall, face: FaceId::Side(0) };
    let at = [ft(-4.0), ft(7.0)];
    let kept = d.field(on).unwrap().kept(at.map(q), [false; 2]);
    d.add(Piece { at, kept, ..piece(Shape::Named("HSS4X4X1/4".into()), 1.0, Some(on)) });
    let x = |d: &Drawing| d.frames()[&2].pos;
    assert_eq!((x(&d).x, x(&d).z), (ft(1.0), ft(7.0)));
    d.pieces[0].shape = plate(14.0, 0.5);
    d.pieces[0].pull = ft(9.0);
    d.fit();
    assert_eq!((x(&d).x, x(&d).z), (ft(1.0), ft(8.0)), "1' from the same end, 1' from the top");
}

/// The plate is sized from the beam, so the beam is measured on the column.
#[test]
fn joining_a_centered_beam_does_not_move_it() {
    let mut d = Drawing::default();
    let col = d.add(piece(Shape::Named("W10x22".into()), 9.0, None));
    let on = On { piece: col, face: FaceId::End };
    let kept = d.field(on).unwrap().kept([0.0; 2], [false; 2]);
    assert_eq!(kept, [Some(Keep::Share { n: 1, of: 2 }); 2]);
    let beam = d.add(Piece { kept, lay: Some([ft(1.0), O]), ..piece(Shape::Named("W12x26".into()), 20.0, Some(on)) });
    assert_eq!(d.join(0), 1);
    let j = d.get(beam).unwrap().on.unwrap().piece;
    assert_eq!(d.get(j).unwrap().over, Some(On { piece: beam, face: BOTTOM }));
    d.fit();
    assert_eq!(d.get(beam).unwrap().at, [O; 2]);
    assert_eq!(d.get(beam).unwrap().kept, kept);
    d.remove(j);
    d.fit();
    assert_eq!((d.get(beam).unwrap().on, d.get(beam).unwrap().at), (Some(on), [O; 2]));
}

/// One person stretches the plate while another swaps the post on it.
#[test]
fn a_place_that_moved_with_its_face_is_nobodys_change() {
    let base = post([2.0, 1.0], [false; 2]);
    let mut mine = base.clone();
    mine.pieces[0].shape = plate(6.0, 2.0);
    mine.fit();
    let mut theirs = base.clone();
    theirs.pieces[1].pull = ft(10.0);
    let mut d = Drawing::rebase(&base, &mine, &theirs);
    d.fit();
    assert_eq!((d.pieces[1].pull, d.pieces[1].at[0]), (ft(10.0), ft(3.0)));
}

#[test]
fn words_and_what_is_stored() {
    let f = Format::default_for(System::Imperial);
    let half = Some(Keep::Share { n: 1, of: 2 });
    let six = Some(Keep::Offset { high: true, by: Length::inches(6) });
    let edge = Some(Keep::Offset { high: false, by: O });
    assert_eq!(say([half; 2], f, &|n| format!("piece {n}")).unwrap(), "centered both ways");
    assert_eq!(say([half, six], f, &|n| format!("piece {n}")).unwrap(), "centered, 6\" from the edge");
    let foot = Some(Keep::Offset { high: false, by: ft(1.0) });
    assert_eq!(say([six, foot], f, &|n| format!("piece {n}")).unwrap(), "6\" and 1'-0\" from the edges");
    assert_eq!(say([None, edge], f, &|n| format!("piece {n}")).unwrap(), "on the edge");
    assert_eq!(say([None; 2], f, &|n| format!("piece {n}")), None);
    for k in [half, six, edge].into_iter().flatten() {
        assert_eq!(k.to_string().parse(), Ok(k));
    }
    for bad in ["", "1/0", "2/4", "5/3", "mid 4", "low x"] {
        assert_eq!(bad.parse::<Keep>(), Err(()), "{bad}");
    }
    let mut d = post([2.0, 1.0], [false; 2]);
    d.check().unwrap();
    d.pieces[1].kept[0] = Some(Keep::Share { n: 1, of: 0 });
    assert!(d.check().is_err());
}
