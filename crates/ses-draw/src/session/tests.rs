use super::*;
use ses_units::System;

pub(super) struct Hand {
    pub c: Controls,
    pub s: Session,
}

pub(super) fn ft(x: f64) -> Length {
    Length::from_ft_f64(x)
}

impl Hand {
    pub fn new() -> Hand {
        let mut c = Controls::new((1200.0, 800.0), System::Imperial);
        let mut s = Session::new();
        s.load(&mut c, Drawing::default(), true);
        Hand { c, s }
    }
    /// The pixel of a point in the model, feet.
    pub fn px(&self, x: f64, y: f64, z: f64) -> (f64, f64) {
        self.c.camera.project(LVec3::new(ft(x), ft(y), ft(z))).unwrap()
    }
    pub fn pull(&mut self, from: (f64, f64), to: (f64, f64)) {
        let c = &mut self.c;
        self.s.pointer_move(c, from);
        self.s.pointer_down(c, from, Button::Left, Mods::default());
        self.s.pointer_move(c, ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0));
        self.s.pointer_move(c, to);
        self.s.pointer_up(c, to);
    }
    pub fn over(&mut self, x: f64, y: f64, z: f64) {
        let px = self.px(x, y, z);
        self.s.pointer_move(&mut self.c, px);
    }
    pub fn click(&mut self, at: (f64, f64)) {
        self.s.pointer_move(&mut self.c, at);
        self.s.pointer_down(&mut self.c, at, Button::Left, Mods::default());
        self.s.pointer_up(&mut self.c, at);
    }
    pub fn types(&mut self, text: &str) {
        for ch in text.chars() {
            assert!(self.s.key(&mut self.c, &ch.to_string()), "{ch}");
        }
        assert!(self.s.key(&mut self.c, "Enter"));
    }
    fn only(&self) -> &Piece {
        assert_eq!(self.s.drawing().pieces.len(), 1, "{:?}", self.s.drawing());
        &self.s.drawing().pieces[0]
    }
    fn pts(&self) -> (Vec<[Length; 2]>, bool) {
        match &self.only().shape {
            Shape::Drawn { pts, closed } => (pts.clone(), *closed),
            s => panic!("{s:?}"),
        }
    }
}

/// aj's order: a point, pulled into a line, pulled into a face, pulled into
/// a solid, with exact lengths typed after each pull.
#[test]
fn a_point_pulls_into_a_line_a_face_and_a_solid() {
    let mut h = Hand::new();
    h.s.key(&mut h.c, "p");
    h.click(h.px(0.0, 0.0, 0.0));
    assert_eq!(h.only().name(), "Point");

    h.pull(h.px(0.0, 0.0, 0.0), h.px(4.1, 0.0, 0.0));
    h.types("4'");
    assert_eq!(h.pts(), (vec![[ft(0.0); 2], [ft(4.0), ft(0.0)]], false));

    h.pull(h.px(2.0, 0.0, 0.0), h.px(2.0, 1.9, 0.0));
    h.types("2'");
    let (pts, closed) = h.pts();
    assert!(closed);
    assert_eq!(pts[2], [ft(4.0), ft(2.0)]);
    assert_eq!(h.only().name(), "Face");

    h.pull(h.px(2.0, 1.0, 0.0), h.px(2.0, 1.0, 2.6));
    h.types("3'");
    assert_eq!(h.only().pull, ft(3.0));
    assert!((h.only().volume() / 1728.0 - 24.0).abs() < 1e-9);

    // One step back per pull; typing a length is not a step of its own.
    for name in ["Face", "Line", "Point"] {
        h.s.undo(&mut h.c, false);
        assert_eq!(h.only().name(), name);
    }
    for _ in 0..3 {
        h.s.undo(&mut h.c, true);
    }
    assert_eq!(h.only().pull, ft(3.0));
}

#[test]
fn a_chain_of_lines_closes_on_its_first_point() {
    let mut h = Hand::new();
    h.s.key(&mut h.c, "p");
    let at = [(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (2.0, 3.0), (0.0, 2.0), (0.0, 0.0)];
    for w in at.windows(2) {
        h.pull(h.px(w[0].0, w[0].1, 0.0), h.px(w[1].0, w[1].1, 0.0));
    }
    let (pts, closed) = h.pts();
    assert!(closed, "{pts:?}");
    assert_eq!(pts.len(), 5);
    assert_eq!(pts[4], [ft(0.0), ft(2.0)]);
}

#[test]
fn an_outline_never_crosses_itself() {
    let mut h = Hand::new();
    h.s.key(&mut h.c, "p");
    for w in [(0.0, 0.0), (4.0, 0.0), (0.0, 3.0), (4.0, 3.0), (0.0, 0.0)].windows(2) {
        h.pull(h.px(w[0].0, w[0].1, 0.0), h.px(w[1].0, w[1].1, 0.0));
    }
    let (pts, closed) = h.pts();
    assert!(!closed && pts.len() == 4, "{pts:?}");
    assert!(h.s.chip(&h.c).unwrap().contains("cross itself"));
}

#[test]
fn a_library_profile_stands_on_a_click_and_lies_along_a_pull() {
    let mut h = Hand::new();
    h.s.key(&mut h.c, "s");
    assert!(h.s.set_profile("w10X22"));
    assert!(!h.s.set_profile("W10x23"));
    h.click(h.px(0.0, 0.0, 0.0));
    assert!(h.only().lay.is_none() && h.only().pull.is_zero());
    // It is a face already: pull it up, still with the tool out, from the
    // empty space beside its web.
    let middle = h.px(0.12, 0.1, 0.0);
    h.pull(middle, h.px(0.12, 0.1, 3.0));
    h.types("9'");
    assert_eq!(h.only().pull, ft(9.0));
    assert!(h.s.status(&h.c).starts_with("W10x22 · 9'-0\" · area 6.49"), "{}", h.s.status(&h.c));

    h.pull(h.px(4.0, -2.0, 0.0), h.px(4.0, 3.0, 0.0));
    h.types("5'");
    let beam = h.s.drawing().pieces[1].clone();
    assert_eq!(beam.pull, ft(5.0));
    let f = h.s.drawing().frames()[&beam.id];
    assert!((f.rot * DVec3::Z - DVec3::Y).length() < 1e-6, "along y");
    assert_eq!(f.pos.z, Length::from_in_f64(5.1), "resting on the ground");
}

#[test]
fn what_is_drawn_on_a_face_follows_it() {
    let mut h = Hand::new();
    let col = Piece {
        shape: Shape::Named("W10x22".into()),
        pull: ft(4.0),
        ..point(None, [Length::ZERO; 2])
    };
    h.s.load(&mut h.c, Drawing { pieces: vec![Piece { id: 1, ..col }], ..Default::default() }, true);
    h.s.key(&mut h.c, "s");
    h.pull(h.px(0.0, 0.0, 4.0), h.px(3.0, 0.0, 4.0));
    let beam = h.s.drawing().pieces[1].clone();
    assert_eq!(beam.on, Some(On { piece: 1, face: FaceId::End }));
    let z = h.s.drawing().frames()[&beam.id].pos.z;

    // The column cannot be grabbed by its library-sized side...
    h.s.key(&mut h.c, "Escape");
    let side = h.px(0.0, -5.1 / 12.0, 2.0);
    h.pull(side, (side.0 + 60.0, side.1));
    assert_eq!(h.s.drawing().pieces[0].pull, ft(4.0));
    // ...but a longer one lifts the beam.
    let mut d = h.s.drawing().clone();
    d.pieces[0].pull = ft(6.0);
    h.s.load(&mut h.c, d, false);
    assert_eq!(h.s.drawing().frames()[&beam.id].pos.z, z + ft(2.0));
}

#[test]
fn escape_puts_back_what_was_there_and_only_finished_pulls_are_saved() {
    let mut h = Hand::new();
    h.s.key(&mut h.c, "p");
    h.click(h.px(0.0, 0.0, 0.0));
    let first = h.s.take_changed().unwrap();
    assert!(h.s.take_changed().is_none());
    let (a, b) = (h.px(0.0, 0.0, 0.0), h.px(3.0, 0.0, 0.0));
    h.s.pointer_down(&mut h.c, a, Button::Left, Mods::default());
    h.s.pointer_move(&mut h.c, b);
    assert_eq!(h.only().name(), "Line");
    assert!(h.s.take_changed().is_none(), "not while pulling");
    h.s.key(&mut h.c, "Escape");
    assert_eq!(*h.s.drawing(), first);
    h.s.pointer_up(&mut h.c, b);
    assert!(h.s.take_changed().is_none());
}

#[test]
fn a_drawn_solids_sides_pull_too() {
    for ccw in [true, false] {
        let o = Length::ZERO;
        let mut pts = vec![[o, o], [ft(4.0), o], [ft(4.0), ft(2.0)], [o, ft(2.0)]];
        if !ccw {
            pts.reverse();
        }
        let mut h = Hand::new();
        let piece = Piece {
            id: 1,
            shape: Shape::Drawn { pts, closed: true },
            pull: ft(3.0),
            ..point(None, [o; 2])
        };
        h.s.load(&mut h.c, Drawing { pieces: vec![piece], ..Default::default() }, true);
        // The near side (y = 0), pulled toward us.
        h.pull(h.px(2.0, 0.0, 1.5), h.px(2.0, -0.9, 1.5));
        h.types("1'");
        assert!((h.only().volume() / 1728.0 - 36.0).abs() < 1e-9, "{ccw} {:?}", h.only());
    }
}

/// Saves come back one behind while the hand is quick: none of them may
/// take the drawing back or lose undo.
#[test]
fn a_late_echo_of_a_save_changes_nothing() {
    let mut h = Hand::new();
    h.s.key(&mut h.c, "p");
    h.click(h.px(0.0, 0.0, 0.0));
    let one = h.s.take_changed().unwrap();
    h.pull(h.px(0.0, 0.0, 0.0), h.px(3.0, 0.0, 0.0));
    let two = h.s.take_changed().unwrap();
    h.s.load(&mut h.c, one.clone(), false);
    assert_eq!(*h.s.drawing(), two);
    h.s.load(&mut h.c, two, false);
    h.s.undo(&mut h.c, false);
    assert_eq!(*h.s.drawing(), one);
}

#[test]
fn someone_elses_change_during_a_pull_is_kept() {
    let mut h = Hand::new();
    h.s.key(&mut h.c, "p");
    h.click(h.px(0.0, 0.0, 0.0));
    let mut theirs = h.s.take_changed().unwrap();
    h.s.load(&mut h.c, theirs.clone(), false);
    let (a, b) = (h.px(0.0, 0.0, 0.0), h.px(3.0, 0.0, 0.0));
    h.s.pointer_down(&mut h.c, a, Button::Left, Mods::default());
    h.s.pointer_move(&mut h.c, b);
    theirs.add(point(None, [ft(5.0), ft(5.0)]));
    h.s.load(&mut h.c, theirs, false);
    h.s.pointer_up(&mut h.c, b);
    let d = h.s.take_changed().unwrap();
    let names: Vec<_> = d.pieces.iter().map(Piece::name).collect();
    assert_eq!(names, ["Line", "Point"]);
}

#[test]
fn rebasing_gives_a_new_id_to_a_piece_both_added() {
    let base = Drawing::default();
    let (mut mine, mut theirs) = (base.clone(), base.clone());
    mine.add(point(None, [ft(1.0), ft(0.0)]));
    theirs.add(point(None, [ft(2.0), ft(0.0)]));
    let d = Drawing::rebase(&base, &mine, &theirs);
    assert_eq!(d.pieces.iter().map(|p| (p.id, p.at[0])).collect::<Vec<_>>(), [(1, ft(2.0)), (2, ft(1.0))]);
    // Mine sits on what they took out: it goes too.
    let mut on = d.clone();
    on.add(point(Some(On { piece: 1, face: FaceId::End }), [ft(0.0); 2]));
    let mut less = d.clone();
    less.remove(1);
    assert_eq!(Drawing::rebase(&d, &on, &less), less);
}

/// A 4' x 2' block 3' tall, its corner on the ground's zero.
fn block() -> Hand {
    let o = Length::ZERO;
    let mut h = Hand::new();
    let piece = Piece {
        id: 1,
        shape: Shape::Drawn { pts: vec![[o, o], [ft(4.0), o], [ft(4.0), ft(2.0)], [o, ft(2.0)]], closed: true },
        pull: ft(3.0),
        ..point(None, [o; 2])
    };
    h.s.load(&mut h.c, Drawing { pieces: vec![piece], ..Default::default() }, true);
    h
}

#[test]
fn the_grid_lies_on_the_face_being_drawn_on() {
    let mut h = block();
    assert_eq!(h.c.grid.plane.normal(), DVec3::Z);
    h.s.key(&mut h.c, "p");
    // On its top, from the corner nearest the cursor.
    h.over(3.5, 0.3, 3.0);
    assert_eq!(h.c.grid.plane.zero, LVec3::new(ft(4.0), ft(0.0), ft(3.0)));
    assert!((h.c.grid.plane.normal() - DVec3::Z).length() < 1e-9);
    assert!(h.c.grid_reach().is_some(), "no wider than the piece needs");
    // Onto its near side, without a click.
    h.over(0.5, 0.0, 0.5);
    assert!((h.c.grid.plane.normal() + DVec3::Y).length() < 1e-9, "{:?}", h.c.grid.plane);
    assert_eq!(h.c.grid.plane.zero.z, ft(0.0));
    // Back down on the ground.
    h.over(-2.0, -2.0, 0.0);
    assert_eq!(h.c.grid.plane, ground());
    // Pinned, it stays.
    h.s.key(&mut h.c, "z");
    h.over(0.5, 0.0, 0.5);
    assert_eq!(h.c.grid.plane, ground());
    h.s.key(&mut h.c, "z");

    // Pulling, a click picks the face, and the grid rides on it.
    h.s.key(&mut h.c, "Escape");
    h.click(h.px(2.0, 1.0, 3.0));
    assert_eq!(h.c.grid.plane.zero.z, ft(3.0));
    h.pull(h.px(2.0, 1.0, 3.0), h.px(2.0, 1.0, 4.0));
    assert_eq!(h.c.grid.plane.zero.z, h.only().pull);
    // It does not stay in the air when the piece goes. Picked in a list or
    // clicked, it is the one that goes.
    h.s.select("another thing");
    h.s.key(&mut h.c, "Delete");
    assert_eq!(h.s.drawing().pieces.len(), 1);
    let name = key(h.s.drawing().pieces[0].id);
    h.s.select(&name);
    h.s.key(&mut h.c, "Delete");
    assert_eq!(h.c.grid.plane, ground());
}

#[test]
fn ties_say_how_far_the_edges_are_and_when_a_spot_is_in_the_middle() {
    let mut h = block();
    h.s.key(&mut h.c, "p");
    let near = |t: &[Tag], k| t.iter().filter(|t| t.kind == k).map(|t| t.text.clone()).collect::<Vec<_>>();
    h.over(0.8, 0.5, 3.0);
    let t = h.s.tags(&h.c);
    assert_eq!(t.len(), 4, "{t:?}");
    assert_eq!(near(&t, TagKind::Far).len(), 2);
    h.over(2.01, 1.01, 3.0);
    let t = h.s.tags(&h.c);
    assert_eq!(near(&t, TagKind::Caught), ["½ · 2'-0\"", "½ · 2'-0\"", "½ · 1'-0\"", "½ · 1'-0\""]);
    h.click(h.px(2.01, 1.01, 3.0));
    assert_eq!(h.s.drawing().pieces[1].at, [ft(2.0), ft(1.0)]);
    // Nothing to measure on the ground.
    h.over(-2.0, -2.0, 0.0);
    assert!(h.s.tags(&h.c).is_empty());
}

#[test]
fn typed_distances_place_a_spot_from_the_nearest_edges() {
    let mut h = block();
    h.s.key(&mut h.c, "s");
    h.over(3.2, 0.4, 3.0);
    h.types("6\", 3\"");
    let p = &h.s.drawing().pieces[1];
    assert_eq!(p.at, [ft(3.5), ft(0.25)]);
    assert_eq!(p.on, Some(On { piece: 1, face: FaceId::End }));
}

#[test]
fn a_line_pulled_on_a_face_settles_on_its_edges() {
    let mut h = block();
    h.s.key(&mut h.c, "p");
    h.pull(h.px(1.0, 1.0, 3.0), h.px(3.98, 1.0, 3.0));
    let p = &h.s.drawing().pieces[1];
    let Shape::Drawn { pts, .. } = &p.shape else { panic!() };
    assert_eq!(p.at[0] + pts[1][0], ft(4.0));
    assert_eq!(pts[1][1], ft(0.0), "square");
}

/// A model with one wall in it: 10 ft long, 6 in thick, `high` ft high.
fn walled(high: f64) -> Scene {
    let node = |name: &str, parent| ses_view::Node {
        key: name.into(),
        label: name.into(),
        level: ses_view::Level::Element,
        tone: Default::default(),
        parent,
        frame: Frame::IDENTITY,
        pieces: Vec::new(),
    };
    let o = Length::ZERO;
    let pts = vec![[o, o], [ft(10.0), o], [ft(10.0), ft(0.5)], [o, ft(0.5)]];
    let mut wall = node("wall", Some(0));
    wall.pieces = vec![ses_view::Piece::add(Profile::Polygon(pts).prim(ft(high)), Frame::IDENTITY)];
    Scene {
        up: [0.0, 0.0, 1.0],
        nodes: vec![node("model", None), wall],
        ..Default::default()
    }
}

fn in_model() -> Hand {
    let mut h = Hand::new();
    h.s.set_model(&mut h.c, walled(8.0), true);
    h
}

/// A column stood on a wall of the model rises with the wall.
#[test]
fn a_piece_on_a_wall_of_the_model_follows_the_wall() {
    let mut h = in_model();
    h.s.key(&mut h.c, "s");
    h.over(5.0, 0.25, 8.0);
    assert!(!h.s.tags(&h.c).is_empty(), "ties to the wall's edges");
    h.click(h.px(5.0, 0.25, 8.0));
    let d = h.s.take_changed().unwrap();
    assert_eq!(d.pieces.len(), 2, "{d:?}");
    assert_eq!(d.pieces[0].thing(), Some("wall"));
    assert_eq!(d.pieces[1].on, Some(On { piece: d.pieces[0].id, face: FaceId::End }));
    d.check().unwrap();
    let top = |h: &Hand| h.s.frame(h.s.selected().unwrap()).pos.z;
    assert_eq!(top(&h), ft(8.0));
    h.s.set_model(&mut h.c, walled(9.0), false);
    assert_eq!(top(&h), ft(9.0));
    // The wall is taken out: what stood on it stays where it was.
    h.s.set_model(&mut h.c, Scene::default(), false);
    assert_eq!(top(&h), ft(9.0));
}

/// Pointing at the model writes nothing, and a click on it picks it there.
#[test]
fn the_model_is_picked_not_pulled() {
    let mut h = in_model();
    h.s.key(&mut h.c, "p");
    h.over(5.0, 0.25, 8.0);
    h.s.key(&mut h.c, "Escape");
    h.pull(h.px(5.0, 0.25, 8.0), h.px(5.0, 0.25, 9.0));
    assert!(h.s.take_changed().is_none());
    h.click(h.px(5.0, 0.25, 8.0));
    assert_eq!(h.c.picked, Some(1));
    assert!(h.s.take_changed().is_none());
    assert!(h.s.drawing().pieces.is_empty());
}

/// Ctrl+Z takes back the drawing's and the model's changes in one order.
#[test]
fn undo_keeps_one_order_with_the_host() {
    let mut h = in_model();
    h.s.set_host_steps(1, 0);
    h.s.key(&mut h.c, "p");
    h.click(h.px(-3.0, -3.0, 0.0));
    h.s.set_host_steps(2, 0);
    assert!(h.s.undo(&mut h.c, false), "the host's last edit first");
    h.s.set_host_steps(1, 1);
    assert!(!h.s.undo(&mut h.c, false));
    assert!(h.s.drawing().tidy().pieces.is_empty());
    assert!(h.s.undo(&mut h.c, false));
}

/// Two people each add something on a new piece at once.
#[test]
fn what_sits_on_a_renumbered_piece_goes_with_it() {
    let base = Drawing::default();
    let two = |x: f64| {
        let mut d = Drawing::default();
        let a = d.add(point(None, [ft(x), ft(0.0)]));
        d.add(point(Some(On { piece: a, face: FaceId::End }), [ft(0.0); 2]));
        d
    };
    let d = Drawing::rebase(&base, &two(1.0), &two(5.0));
    assert_eq!(d.pieces.len(), 4);
    for p in &d.pieces {
        if let Some(on) = p.on {
            assert_eq!(on.piece, p.id - 1);
        }
    }
    let mut all = two(5.0);
    all.append(&two(1.0));
    assert_eq!(all, d);
}

/// Joining is one step of undo, and pulling a plate thicker lifts the beam.
#[test]
fn a_joint_is_a_piece_like_any_other() {
    let mut h = Hand::new();
    h.s.set_profile("W10x22");
    h.s.key(&mut h.c, "s");
    h.click(h.px(0.0, 0.0, 0.0));
    h.s.key(&mut h.c, "Escape");
    let mut d = h.s.drawing().clone();
    d.pieces[0].pull = ft(4.0);
    d.add(Piece {
        on: Some(On { piece: 1, face: FaceId::End }),
        at: [ft(-1.0), ft(0.0)],
        kept: [None; 2],
            upto: None,
            pins: [false; 3],
        lay: Some([ft(1.0), ft(0.0)]),
        pull: ft(6.0),
        ..point(None, [ft(0.0); 2])
    });
    d.pieces[1].shape = Shape::Named("W12x26".into());
    h.s.load(&mut h.c, d.clone(), true);
    assert_eq!(h.s.edit(&mut h.c, Edit::Join(0)).unwrap(), "Joined 1 place");
    let saved = h.s.take_changed().unwrap();
    assert_eq!((saved.pieces.len(), saved.details.len()), (3, 1));
    // Its own save coming back changes nothing.
    h.s.load(&mut h.c, saved, false);
    assert!(h.s.drawing().joints()[0].wrong.is_none());

    // Grab the plate's top past the beam's flange and type a thickness.
    let at = h.px(0.0, -0.36, 4.0 + 0.5 / 12.0);
    h.pull(at, (at.0, at.1 - 30.0));
    assert_eq!(h.s.selected(), Some(3), "{:?}", h.s.drawing());
    h.types("1\"");
    assert_eq!(h.s.drawing().get(3).unwrap().pull, Length::inches(1));
    let beam = h.s.drawing().frames()[&2].pos.z;
    assert_eq!(beam, ft(4.0) + Length::inches(1) + Length::from_in_f64(6.1));
    assert!(h.s.drawing().joints()[0].own);

    h.s.undo(&mut h.c, false);
    h.s.undo(&mut h.c, false);
    assert_eq!(h.s.drawing().tidy(), d);
}

/// What is lit when it is clicked is what is kept, and it is shown again
/// when the piece is picked (ADR 0137).
#[test]
fn a_snap_is_kept_when_the_face_is_pulled() {
    let place = |shift: bool| {
        let mut h = block();
        h.s.key(&mut h.c, "s");
        let at = h.px(2.01, 1.01, 3.0);
        h.s.pointer_move(&mut h.c, at);
        assert!(h.s.chip(&h.c).unwrap().starts_with("centered both ways on Solid\n"), "{:?}", h.s.chip(&h.c));
        h.s.pointer_down(&mut h.c, at, Button::Left, Mods { shift, ..Default::default() });
        h.s.pointer_up(&mut h.c, at);
        h.s.key(&mut h.c, "Escape");
        // The block's right side, 2' further out.
        h.pull(h.px(4.0, 1.0, 1.5), h.px(6.0, 1.0, 1.5));
        h.types("2'");
        h
    };
    let h = place(false);
    assert_eq!(h.s.drawing().pieces[1].at, [ft(3.0), ft(1.0)]);
    let h = place(true);
    assert_eq!(h.s.drawing().pieces[1].at, [ft(2.0), ft(1.0)], "Shift keeps no reason");

    let mut h = block();
    h.s.key(&mut h.c, "s");
    h.over(3.2, 0.4, 3.0);
    h.types("6\", 3\"");
    h.s.key(&mut h.c, "Escape");
    h.over(-3.0, -3.0, 0.0);
    assert!(h.s.status(&h.c).ends_with("6\" and 3\" from the edges on Solid"), "{}", h.s.status(&h.c));
    let (_, _, ties) = h.s.ties().unwrap();
    assert_eq!(ties.iter().map(|t| (t.kind, l(t.len))).collect::<Vec<_>>(), [(TagKind::Near, ft(0.5)), (TagKind::Near, ft(0.25))]);
}

/// Pulling a beam's start back along the column keeps how far it hangs over.
#[test]
fn a_beams_start_is_kept_where_it_is_pulled_to() {
    let mut h = block();
    let on = Some(On { piece: 1, face: FaceId::End });
    let mut d = h.s.drawing().clone();
    let at = [ft(2.0), ft(1.0)];
    let kept = d.field(on.unwrap()).unwrap().kept(at.map(q), [false; 2]);
    let shape = Shape::Named("W10x22".into());
    d.add(Piece { shape, kept, lay: Some([ft(1.0), ft(0.0)]), pull: ft(8.0), ..point(on, at) });
    h.s.load(&mut h.c, d, false);
    let held = Held {
        grab: Grab::Face { piece: 2, face: FaceId::Start },
        tool: Tool::Pull,
        px: (0.0, 0.0),
        at: LVec3::ZERO,
        base: h.s.drawing().clone(),
        moved: true,
        dir: [1.0, 0.0],
        free: false,
    };
    // 11' long: its start goes 3' back, 1' past the block.
    h.s.pull(&h.c, &mut held.clone(), By::Exactly(ft(11.0))).unwrap();
    let p = &h.s.drawing().pieces[1];
    assert_eq!((p.at, p.pull), ([ft(-1.0), ft(1.0)], ft(11.0)));
    assert_eq!(p.kept, [Some(Keep::Offset { high: false, by: ft(-1.0) }), Some(Keep::Share { n: 1, of: 2 })]);
}

/// A second column pulled up near the beam's underside catches it, says so,
/// and grows with it (ADR 0140).
#[test]
fn a_pulled_end_catches_the_piece_it_meets() {
    let mut h = Hand::new();
    let named = |n: &str| Shape::Named(n.into());
    let mut d = Drawing::default();
    d.add(Piece { shape: named("W10x22"), pull: ft(5.0), ..point(None, [ft(0.0); 2]) });
    d.add(Piece {
        shape: named("W12x26"),
        lay: Some([ft(1.0), ft(0.0)]),
        pull: ft(8.0),
        ..point(Some(On { piece: 1, face: FaceId::End }), [ft(-1.0), ft(0.0)])
    });
    d.add(Piece { shape: named("W10x22"), pull: ft(3.0), ..point(None, [ft(6.0), ft(0.0)]) });
    h.s.load(&mut h.c, d.clone(), true);
    let from = h.px(6.0, -0.35, 3.0);
    let near = h.px(6.0, -0.35, 4.95);
    h.pull(from, near);
    let p = h.s.drawing().get(3).unwrap();
    assert_eq!((p.pull, p.upto), (ft(5.0), Some(On { piece: 2, face: FaceId::Side(0) })));
    assert!(h.s.status(&h.c).ends_with("up to W12x26"), "{}", h.s.status(&h.c));
    // Pulled well away it lets go; typed, it is that length.
    h.types("4'");
    let p = h.s.drawing().get(3).unwrap();
    assert_eq!((p.pull, p.upto), (ft(4.0), None));

    // Laying a beam to a taller column runs it up to that column.
    d.pieces.truncate(1);
    d.add(Piece { shape: named("W10x22"), pull: ft(9.0), ..point(None, [ft(8.0), ft(0.0)]) });
    h.s.load(&mut h.c, d, true);
    h.s.set_profile("W12x26");
    h.s.key(&mut h.c, "s");
    h.pull(h.px(0.0, 0.0, 5.0), h.px(7.9, 0.0, 5.0));
    let beam = h.s.drawing().get(3).unwrap();
    assert_eq!(beam.upto.map(|o| o.piece), Some(2), "{beam:?}");
}

/// A view kept on a wall of the model goes up with the wall's top
/// (ADR 0145), though nothing is drawn on it.
#[test]
fn a_view_of_the_model_goes_along_with_it() {
    let mut h = in_model();
    h.c.still = true;
    let top = LVec3::new(ft(5.0), ft(0.25), ft(8.0));
    let eye = LVec3::new(ft(3.0), ft(-6.0), ft(15.0));
    h.c.camera = Camera::looking_at(eye, top, DVec3::Z, h.c.camera.projection, h.c.camera.size);
    h.s.key(&mut h.c, "v");
    let kept = h.s.take_changed().unwrap();
    assert_eq!((kept.views.len(), kept.pieces.len()), (1, 1), "the wall is there for the view to hold to");
    kept.check().unwrap();
    h.s.set_model(&mut h.c, walled(9.0), false);
    let up = h.c.camera.eye.rel(eye);
    assert!((up - DVec3::Z * q(ft(1.0))).length() < 4.0, "{up:?}");
}
