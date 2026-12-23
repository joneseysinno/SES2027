//! The report's own tests for how relationships behave, by hand (ADR 0140).

use super::tests::{Hand, ft};
use super::*;
use crate::line::Part;
use crate::sets::Set;

fn named(n: &str) -> Shape {
    Shape::Named(n.into())
}

/// Columns stood on open ground at these places, 4' tall.
fn columns(at: &[(f64, f64)]) -> Hand {
    let mut h = Hand::new();
    let mut d = Drawing::default();
    for &(x, y) in at {
        d.add(Piece { shape: named("W10x22"), pull: ft(4.0), ..point(None, [ft(x), ft(y)]) });
    }
    h.s.load(&mut h.c, d, true);
    // As far back as someone laying out a bay would be.
    for _ in 0..4 {
        h.c.wheel((600.0, 400.0), 120.0);
    }
    h
}

fn at(h: &Hand, id: u32) -> (f64, f64) {
    let p = h.s.drawing().get(id).unwrap().at;
    let r = |x: Length| (x.to_ft_f64() * 1e4).round() / 1e4;
    (r(p[0]), r(p[1]))
}

/// Drag from a column's side, 2' up, by so many feet.
fn drag(h: &mut Hand, id: u32, by: (f64, f64)) {
    drag_with(h, id, by, |_| {});
}
fn drag_with(h: &mut Hand, id: u32, by: (f64, f64), before: impl Fn(&mut Hand)) {
    let (x, y) = at(h, id);
    let side = -5.1 / 12.0;
    let (a, b) = (h.px(x, y + side, 2.0), h.px(x + by.0, y + by.1 + side, 2.0));
    h.s.pointer_move(&mut h.c, a);
    h.s.pointer_down(&mut h.c, a, Button::Left, Mods::default());
    h.s.pointer_move(&mut h.c, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
    h.s.pointer_move(&mut h.c, b);
    before(h);
    h.s.pointer_up(&mut h.c, b);
}

const IN_LINE: fn(u32) -> Option<Keep> =
    |piece| Some(Keep::With { piece, its: Part::Mid, mine: Part::Mid, by: Length::ZERO });

/// Step 3: line up three columns on open ground without typing a number.
#[test]
fn three_columns_line_up_on_open_ground() {
    let mut h = columns(&[(0.0, 0.0)]);
    h.s.key(&mut h.c, "s");
    h.over(0.0, -5.1 / 12.0, 2.0);
    for x in [6.0, 13.0] {
        h.over(x, 0.05, 0.0);
        assert!(h.s.chip(&h.c).unwrap().starts_with("in line with W10x22"), "{:?}", h.s.chip(&h.c));
        h.click(h.px(x, 0.05, 0.0));
    }
    assert_eq!((at(&h, 2), at(&h, 3)), ((6.0, 0.0), (13.0, 0.0)));
    assert!(h.s.drawing().get(3).unwrap().kept[1].unwrap().with().is_some());
    // The first moves across the line: the others go with it.
    h.s.key(&mut h.c, "Escape");
    drag(&mut h, 1, (0.0, 3.0));
    assert_eq!((at(&h, 1), at(&h, 2), at(&h, 3)), ((0.0, 3.0), (6.0, 3.0), (13.0, 3.0)));
    h.s.undo(&mut h.c, false);
    assert_eq!((at(&h, 1).1, at(&h, 3).1), (0.0, 0.0), "one step back");
}

#[test]
fn sides_come_flush_and_the_distance_from_a_piece_can_be_typed() {
    let mut d = Drawing::default();
    let o = Length::ZERO;
    let wall = Shape::Drawn { pts: vec![[o, o], [ft(8.0), o], [ft(8.0), ft(2.0)], [o, ft(2.0)]], closed: true };
    d.add(Piece { shape: wall, pull: ft(3.0), ..point(None, [o; 2]) });
    let mut h = Hand::new();
    h.s.load(&mut h.c, d, true);
    h.s.set_profile("HSS8x8x1/4");
    h.s.key(&mut h.c, "s");
    h.over(4.0, 1.0, 3.0);
    // Its near side flush with the wall's.
    let half = 4.0 / 12.0;
    h.click(h.px(12.0, half + 0.03, 0.0));
    let p = h.s.drawing().get(2).unwrap().clone();
    assert_eq!(p.kept[1], Some(Keep::With { piece: 1, its: Part::Low, mine: Part::Low, by: o }), "{p:?}");
    assert_eq!(p.at[1], ft(half));

    // In line with the last one, typed 10' away.
    h.over(17.0, half, 0.0);
    h.types("10'");
    let p = h.s.drawing().get(3).unwrap();
    assert_eq!(p.at[0], h.s.drawing().get(2).unwrap().at[0] + ft(10.0));
    assert_eq!((p.kept[0].unwrap().with(), p.pins), (Some(2), [true, false, false]));
    h.s.drawing().check().unwrap();
}

/// Tab goes to the next answer, and back round.
#[test]
fn tab_offers_the_next_answer() {
    let mut h = columns(&[(0.0, 0.0)]);
    h.s.key(&mut h.c, "s");
    h.over(0.0, -5.1 / 12.0, 2.0);
    h.s.set_profile("HSS8x8x1/4");
    h.over(6.0, 0.05, 0.0);
    let was = h.s.hover;
    let Some(Grab::Place { others, .. }) = was else { panic!() };
    assert!(others >= 1);
    assert!(h.s.key(&mut h.c, "Tab"));
    assert_ne!(h.s.hover, was);
    for _ in 0..others {
        h.s.key(&mut h.c, "Tab");
    }
    assert_eq!(h.s.hover, was);
}

/// Step 4: pull a post off center, then put it back, without a panel.
#[test]
fn a_centered_post_holds_lets_go_and_catches_again() {
    let mut d = Drawing::default();
    let o = Length::ZERO;
    let footing = Shape::Drawn { pts: vec![[o, o], [ft(4.0), o], [ft(4.0), ft(4.0)], [o, ft(4.0)]], closed: true };
    d.add(Piece { shape: footing, pull: ft(1.0), ..point(None, [o; 2]) });
    let on = On { piece: 1, face: FaceId::End };
    let half = Some(Keep::Share { n: 1, of: 2 });
    d.add(Piece { shape: named("W10x22"), pull: ft(4.0), kept: [half; 2], ..point(Some(on), [ft(2.0); 2]) });
    let mut h = Hand::new();
    h.s.load(&mut h.c, d, true);
    let grab = |h: &Hand, x: f64| h.px(x, 2.0 - 5.1 / 12.0, 3.0);
    let (a, near, far) = (grab(&h, 2.0), grab(&h, 2.12), grab(&h, 3.1));
    h.pull(a, near);
    assert_eq!(h.s.drawing().get(2).unwrap().kept, [half; 2], "it holds");
    h.pull(a, far);
    let p = h.s.drawing().get(2).unwrap().clone();
    assert!(p.kept[0].is_some() && p.kept[0] != half && p.kept[1] == half, "{p:?}");
    let back = grab(&h, p.at[0].to_ft_f64());
    h.pull(back, a);
    assert_eq!((at(&h, 2), h.s.drawing().get(2).unwrap().kept), ((2.0, 2.0), [half; 2]));
    // Pinned, it stays and says so.
    assert!(h.s.choose(&mut h.c, Blank::Across, Choice::Pin));
    assert!(h.s.choose(&mut h.c, Blank::Along, Choice::Pin));
    h.pull(a, far);
    assert_eq!(at(&h, 2), (2.0, 2.0));
    assert!(h.s.said.as_ref().unwrap().contains("pinned"), "{:?}", h.s.said);
}

#[test]
fn a_piece_says_why_it_is_there_and_each_part_can_be_changed() {
    let mut h = columns(&[(0.0, 0.0), (8.0, 0.0)]);
    let on = On { piece: 1, face: FaceId::End };
    let mut d = h.s.drawing().clone();
    let half = Some(Keep::Share { n: 1, of: 2 });
    d.get_mut(2).unwrap().pull = ft(9.0);
    d.add(Piece { shape: named("W12x26"), lay: Some([ft(1.0), ft(0.0)]), pull: ft(7.0), kept: [half; 2], ..point(Some(on), [ft(0.0); 2]) });
    h.s.load(&mut h.c, d, true);
    h.s.selected = Some(3);
    let said = |h: &Hand| h.s.sentence(&h.c).unwrap().iter().map(|p| p.text.clone()).take(5).collect::<Vec<_>>();
    assert_eq!(said(&h), ["W12x26", "7'-0\" long", "on W10x22", "centered across", "centered along"]);
    assert!(h.s.choose(&mut h.c, Blank::Across, Choice::Third));
    assert_eq!(said(&h)[3], "a third in across");
    assert!(h.s.choose(&mut h.c, Blank::Along, Choice::LetGo));
    assert_eq!(said(&h)[4], "not kept along");
    assert!(h.s.choose(&mut h.c, Blank::Long, Choice::Type));
    h.types("5'");
    let p = h.s.drawing().get(3).unwrap();
    assert_eq!((p.pull, p.pins), (ft(5.0), [false, false, true]));
    assert!(h.s.sentence(&h.c).unwrap()[1].pinned);
    assert!(h.s.choose(&mut h.c, Blank::Across, Choice::Type));
    h.types("2\"");
    let p = h.s.drawing().get(3).unwrap();
    assert!(matches!(p.kept[0], Some(Keep::Offset { by, .. }) if by == Length::inches(2)) && p.pins[0], "{p:?}");
    for _ in 0..4 {
        h.s.undo(&mut h.c, false);
    }
    h.s.selected = Some(3);
    assert_eq!(said(&h)[3..], ["centered across", "centered along"]);
}

/// Decided by aj: a beam's end lets go of its column, and Tab brings the
/// column along.
#[test]
fn a_beams_end_lets_go_and_tab_brings_the_column() {
    let start = || {
        let mut h = columns(&[(0.0, 0.0), (8.0, 0.0)]);
        let mut d = h.s.drawing().clone();
        d.get_mut(2).unwrap().pull = ft(9.0);
        let on = On { piece: 1, face: FaceId::End };
        let beam = d.add(Piece { shape: named("W12x26"), lay: Some([ft(1.0), ft(0.0)]), pull: ft(7.0), ..point(Some(on), [ft(0.0); 2]) });
        let (to, long) = d.stops(beam, 1.0)[0];
        let b = d.get_mut(beam).unwrap();
        (b.upto, b.pull) = (Some(to), long);
        h.s.load(&mut h.c, d, true);
        h
    };
    let pull = |h: &mut Hand, by: f64, tab: bool| {
        // By the end's box, over the flange and beside the web it runs to.
        let held = Held {
            grab: Grab::Face { piece: 3, face: FaceId::End },
            tool: Tool::Pull,
            px: (0.0, 0.0),
            at: h.s.frame(3).pos + LVec3::new(h.s.drawing().get(3).unwrap().pull, ft(0.0), ft(0.0)),
            base: h.s.drawing().clone(),
            moved: true,
            dir: [1.0, 0.0],
            free: false,
        };
        let end = held.at + LVec3::new(ft(by), ft(0.0), ft(0.0));
        h.s.turn = tab as usize;
        let px = h.c.camera.project(end).unwrap();
        h.s.pull(&h.c, &mut held.clone(), By::Cursor(px))
    };
    let mut h = start();
    let long = h.s.drawing().get(3).unwrap().pull;
    pull(&mut h, 0.05, false).unwrap();
    assert_eq!(h.s.drawing().get(3).unwrap().pull, long, "it holds a little");
    pull(&mut h, -3.0, false).unwrap();
    let b = h.s.drawing().get(3).unwrap();
    assert_eq!((b.upto, b.pull, at(&h, 2)), (None, ft(5.0), (8.0, 0.0)), "then lets go");

    let mut h = start();
    pull(&mut h, 3.0, true).unwrap();
    let b = h.s.drawing().get(3).unwrap();
    assert!(b.upto.is_some());
    assert_eq!(b.pull, ft(11.0));
    assert_eq!(at(&h, 2).0, ((8.0 + 11.0 - long.to_ft_f64()) * 1e4).round() / 1e4, "the column came along");
    let mut h = start();
    h.s.drawing.get_mut(2).unwrap().pins = [true, true, false];
    assert!(pull(&mut h, 3.0, true).unwrap_err().contains("pinned"));
}

/// Step 5: drag the last of five posts and the gaps stay equal.
#[test]
fn a_row_stays_evenly_spaced() {
    let mut h = columns(&[(0.0, 0.0)]);
    h.s.key(&mut h.c, "s");
    h.over(0.0, -5.1 / 12.0, 2.0);
    h.click(h.px(3.0, 0.0, 0.0));
    h.s.key(&mut h.c, "Escape");
    // Alike in name is enough: the second is not pulled up yet.
    h.s.key(&mut h.c, "s");
    for x in [6.0, 9.0, 12.0] {
        h.over(x + 0.03, 0.03, 0.0);
        let chip = h.s.chip(&h.c).unwrap();
        assert!(chip.starts_with("evenly spaced at 3'-0\""), "{chip}");
        h.click(h.px(x + 0.03, 0.03, 0.0));
    }
    assert_eq!(h.s.drawing().sets, [Set { kind: Common::Even, members: vec![1, 2, 3, 4, 5] }]);
    h.s.drawing().check().unwrap();
    let mut d = h.s.drawing().clone();
    d.pieces.iter_mut().for_each(|p| p.pull = ft(4.0));
    h.s.load(&mut h.c, d, true);
    h.s.key(&mut h.c, "Escape");
    drag(&mut h, 5, (4.0, 0.0));
    let xs = |h: &Hand| (1..=5).map(|i| at(h, i).0).collect::<Vec<_>>();
    assert_eq!(xs(&h), [0.0, 4.0, 8.0, 12.0, 16.0]);
    // One from the middle leaves, and the others stay where they are.
    drag(&mut h, 3, (0.0, 3.0));
    assert_eq!((xs(&h), at(&h, 3).1), (vec![0.0, 4.0, 8.0, 12.0, 16.0], 3.0));
    assert!(h.s.drawing().sets.is_empty());
}

#[test]
fn pieces_of_one_length_change_together() {
    let mut h = columns(&[(0.0, 0.0), (4.0, 0.0)]);
    let mut d = h.s.drawing().clone();
    d.get_mut(2).unwrap().pull = ft(2.0);
    h.s.load(&mut h.c, d, true);
    h.over(0.0, -5.1 / 12.0, 2.0);
    h.pull(h.px(4.0, -0.4, 2.0), h.px(4.0, -0.4, 3.96));
    assert_eq!(h.s.drawing().sets, [Set { kind: Common::Same, members: vec![1, 2] }], "{:?}", h.s.drawing());
    h.pull(h.px(4.0, -0.4, 4.0), h.px(4.0, -0.4, 5.1));
    let one = |h: &Hand| h.s.drawing().pieces.iter().map(|p| p.pull).collect::<Vec<_>>();
    assert!(one(&h)[0] > ft(4.5) && one(&h)[0] == one(&h)[1], "{:?}", one(&h));
    h.types("6'");
    assert_eq!(one(&h), [ft(6.0); 2]);
    let d = h.s.drawing().clone();
    h.s.load(&mut h.c, d, true);
    // Pinned by typing: the other does not pull either, until it is let go.
    h.pull(h.px(0.12, 0.1, 6.0), h.px(0.12, 0.1, 4.0));
    assert!(h.s.said.as_ref().is_some_and(|s| s.contains("pinned")), "{:?} {:?}", h.s.said, h.s.drawing());
    h.s.selected = Some(1);
    assert!(h.s.choose(&mut h.c, Blank::Long, Choice::LetGo));
    h.pull(h.px(0.12, 0.1, 6.0), h.px(0.12, 0.1, 3.0));
    assert_eq!(h.s.drawing().pieces.iter().map(|p| p.pull).collect::<Vec<_>>(), [ft(3.0), ft(6.0)]);
}

/// Four footings in a row, 6' apart.
fn footings() -> Hand {
    let mut d = Drawing::default();
    let o = Length::ZERO;
    for i in 0..4 {
        let pts = vec![[o, o], [ft(3.0), o], [ft(3.0), ft(3.0)], [o, ft(3.0)]];
        d.add(Piece { shape: Shape::Drawn { pts, closed: true }, pull: ft(1.0), ..point(None, [ft(i as f64 * 6.0), o]) });
    }
    let mut h = Hand::new();
    h.s.load(&mut h.c, d, true);
    h
}

/// Step 6: center two posts, press Enter, and the other footings fill.
#[test]
fn enter_finishes_what_was_done_twice() {
    let mut h = footings();
    h.s.key(&mut h.c, "s");
    h.click(h.px(1.5, 1.5, 1.0));
    assert!(h.s.offer.is_none(), "once is not a habit");
    h.click(h.px(7.5, 1.5, 1.0));
    assert!(h.s.chip(&h.c).unwrap().contains("2 more places like these"), "{:?}", h.s.chip(&h.c));
    assert_eq!(h.s.drawing().pieces.len(), 6, "nothing is put down before Enter");
    assert!(h.s.key(&mut h.c, "Enter"));
    let d = h.s.drawing();
    let mut on: Vec<u32> = d.pieces.iter().filter_map(|p| p.on.map(|o| o.piece)).collect();
    on.sort();
    assert_eq!(on, [1, 2, 3, 4]);
    assert!(d.pieces[4..].iter().all(|p| p.kept == d.pieces[4].kept));
    h.s.undo(&mut h.c, false);
    assert_eq!(h.s.drawing().pieces.len(), 6);
    // Not when they are kept by different things.
    let mut h = footings();
    h.s.key(&mut h.c, "s");
    h.click(h.px(1.5, 1.5, 1.0));
    h.click(h.px(7.0, 1.0, 1.0));
    assert!(h.s.offer.is_none());
}

/// Rocking shows what an answer does and changes nothing.
#[test]
fn a_relationship_rocks_the_model_and_leaves_it_as_it_was() {
    let mut h = footings();
    h.s.key(&mut h.c, "s");
    h.click(h.px(1.5, 1.5, 1.0));
    h.s.take_changed();
    let was = h.s.drawing().clone();
    let place = |h: &Hand, k: &str| {
        let s = h.c.scene.as_ref().unwrap();
        s.nodes.iter().find(|n| n.key == k).unwrap().frame.pos.x
    };
    let x = place(&h, "piece-5");
    assert!(h.s.rock(&mut h.c, Blank::Across, Some(1.0)));
    assert_eq!(place(&h, "piece-5"), x + Length::inches(3), "half of what the face grew");
    assert!(!h.s.rock(&mut h.c, Blank::Across, None));
    assert_eq!((place(&h, "piece-5"), h.s.drawing()), (x, &was));
    assert!(h.s.take_changed().is_none());
}

/// What a piece was in line with is taken out: it stays where it was.
#[test]
fn nothing_moves_when_what_it_was_in_line_with_goes() {
    let h = columns(&[(0.0, 0.0), (5.0, 0.0), (9.0, 0.0)]);
    let mut d = h.s.drawing().clone();
    d.get_mut(2).unwrap().kept[1] = IN_LINE(1);
    d.get_mut(3).unwrap().kept[1] = IN_LINE(2);
    d.fit();
    let was: Vec<_> = d.pieces[1..].iter().map(|p| p.at).collect();
    d.remove(1);
    d.check().unwrap();
    assert_eq!(d.pieces.iter().map(|p| p.at).collect::<Vec<_>>(), was);
    assert_eq!((d.pieces[0].kept[1], d.pieces[1].kept[1]), (None, IN_LINE(2)));
}

/// Two people add to one drawing: ids move, and so does what names them.
#[test]
fn rows_and_lines_survive_two_people() {
    let base = columns(&[(0.0, 0.0)]).s.drawing().clone();
    let grown = |y: f64| {
        let mut d = base.clone();
        for i in 1..3 {
            let mut p = Piece { shape: named("W10x22"), pull: ft(4.0), ..point(None, [ft(3.0 * i as f64), ft(y)]) };
            p.kept[1] = if i == 2 { IN_LINE(2) } else { None };
            d.add(p);
        }
        d
    };
    let mut mine = grown(5.0);
    mine.same_length(3, 2);
    let out = Drawing::rebase(&base, &mine, &grown(1.0));
    out.check().unwrap();
    assert_eq!(out.pieces.len(), 5);
    assert_eq!(out.sets, [Set { kind: Common::Same, members: vec![4, 5] }]);
    assert_eq!(out.get(5).unwrap().kept[1], IN_LINE(4));
}
