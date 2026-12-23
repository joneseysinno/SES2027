use super::*;

fn ft(x: f64) -> Length {
    Length::from_ft_f64(x)
}
fn inch(x: f64) -> Length {
    Length::from_in_f64(x)
}
const O: Length = Length::ZERO;

fn column(shape: &str, x: f64, high: f64) -> Piece {
    Piece {
        id: 0,
        on: None,
        over: None,
        at: [ft(x), O],
        kept: [None; 2],
            upto: None,
            pins: [false; 3],
        lay: None,
        shape: Shape::Named(shape.into()),
        pull: ft(high),
    }
}

/// `n` columns 10 feet apart and a W12x26 over them that starts a foot
/// before the first one's middle.
fn row(n: usize) -> Drawing {
    let mut d = Drawing::default();
    for i in 0..n {
        d.add(column("W10x22", 10.0 * i as f64, 9.0));
    }
    d.add(Piece {
        on: Some(On { piece: 1, face: FaceId::End }),
        at: [ft(-1.5), O],
        kept: [None; 2],
            upto: None,
            pins: [false; 3],
        lay: Some([ft(1.0), O]),
        pull: ft(10.0 * (n - 1) as f64 + 3.0),
        ..column("W12x26", 0.0, 0.0)
    });
    d
}

fn made_at(d: &Drawing, id: u32) -> &Made {
    match &d.get(id).unwrap().shape {
        Shape::Joint { made: Ok(m), .. } => m,
        s => panic!("{s:?}"),
    }
}

/// aj's case: one detail joins the beam to every column under it, the plate
/// lifts the beam, and what is stored is one detail and a line for each.
#[test]
fn one_cap_plate_joins_every_column_a_beam_passes_over() {
    let mut d = row(3);
    let was = d.frames()[&4].pos;
    let offered = d.offered();
    assert_eq!(d.places(&offered[0]).len(), 3);
    assert_eq!(d.join(offered[0].id), 3);
    assert_eq!((d.details.len(), d.pieces.len()), (1, 7));
    assert_eq!(d.check(), Ok(()));

    // The beam sits on the first plate now, half an inch higher.
    assert_eq!(d.get(4).unwrap().on, Some(On { piece: 5, face: FaceId::End }));
    let now = d.frames()[&4].pos;
    assert_eq!((now.x, now.y, now.z - was.z), (was.x, was.y, inch(0.5)));
    for j in d.joints() {
        assert_eq!((j.own, j.old, j.wrong), (false, false, None));
        assert_eq!(made_at(&d, j.piece).bolts.len(), 4);
    }
    // Nowhere is left, and nothing is joined twice.
    assert!(d.places(&d.offered()[0]).is_empty());
    assert_eq!(d.join(1), 0);

    let stored = d.tidy();
    let text = serde_json::to_string(&stored.pieces[5]).unwrap();
    assert_eq!(
        text,
        r#"{"id":6,"on":{"piece":2,"face":"end"},"over":{"piece":4,"face":{"side":0}},"at":[0,0],"shape":{"joint":{"detail":1}},"pull":8128}"#
    );
    let mut back: Drawing = serde_json::from_str(&serde_json::to_string(&stored).unwrap()).unwrap();
    assert_eq!(back, stored);
    back.fit();
    assert_eq!(back, d);
}

/// The plate covers the column and the flange, and its bolts go through the
/// flange, clear of the column: here the beam runs along the column's width.
#[test]
fn the_plate_is_sized_by_the_faces_it_joins() {
    let mut d = row(1);
    d.join(0);
    let m = made_at(&d, 3);
    // W10x22: 5.75 wide, 10.2 deep. W12x26 has a 6.49 flange, 0.38 thick.
    let (a, b) = (5.75 / 2.0 + 1.5 + 1.25, 10.2 / 2.0);
    assert_eq!(m.plate, [[-a, -b], [a, -b], [a, b], [-a, b]].map(|p| p.map(inch)));
    let (x, y) = (5.75 / 2.0 + 1.5, 1.625);
    assert_eq!(m.bolts, [[-x, -y], [-x, y], [x, -y], [x, y]].map(|p| p.map(inch)));
    assert_eq!((m.flange, m.gap), (inch(0.38), inch(0.5)));

    // Turned to run along the column's depth, it turns with the beam.
    d.get_mut(2).unwrap().lay = Some([O, ft(1.0)]);
    d.get_mut(2).unwrap().at = [O, ft(-1.5)];
    d.fit();
    let m = made_at(&d, 3);
    let long = m.plate[1][1] - m.plate[0][1];
    assert!((long - inch(10.2 + 2.0 * 2.75)).abs() <= Length::from_quanta(2));

    // Another beam, another flange, the same record.
    d.get_mut(2).unwrap().shape = Shape::Named("W12x50".into());
    let record = d.tidy().pieces[2].clone();
    d.fit();
    assert_eq!(made_at(&d, 3).flange, inch(0.64));
    assert_eq!(d.tidy().pieces[2], record);
}

#[test]
fn a_beam_that_starts_on_the_column_is_bolted_on_its_own_side() {
    let mut d = row(1);
    d.get_mut(2).unwrap().at = [O, O];
    assert_eq!(d.join(0), 1);
    let m = made_at(&d, 3);
    assert_eq!(m.bolts.len(), 2);
    assert!(m.bolts.iter().all(|b| b[0] > O));
    assert_eq!(m.plate[0][0], inch(-5.75 / 2.0));
    // One that leaves no room for a bolt is not offered.
    let mut d = row(1);
    d.get_mut(2).unwrap().at = [ft(-0.1), O];
    d.get_mut(2).unwrap().pull = ft(0.2);
    assert!(d.places(&Detail::cap_plate()).is_empty());
}

/// Only faces that meet are joined.
#[test]
fn a_column_that_is_too_short_or_aside_is_not_joined() {
    let mut d = row(3);
    d.get_mut(2).unwrap().pull = ft(8.0);
    d.get_mut(3).unwrap().at[1] = ft(2.0);
    assert_eq!(d.join(0), 1);
    // Wood is not bolted this way, nor is a beam that is a tube.
    let mut d = row(1);
    d.get_mut(1).unwrap().shape = Shape::Named("6x6".into());
    assert!(d.places(&Detail::cap_plate()).is_empty());
    let mut d = row(1);
    d.get_mut(2).unwrap().shape = Shape::Named("HSS6x6x1/4".into());
    assert!(d.places(&Detail::cap_plate()).is_empty());
}

#[test]
fn what_stops_fitting_is_said() {
    let mut d = row(2);
    d.join(0);
    d.get_mut(2).unwrap().pull = ft(9.0) - inch(1.0);
    d.fit();
    let say = |d: &Drawing| d.joints().into_iter().map(|j| j.wrong).collect::<Vec<_>>();
    assert_eq!(say(&d)[0], None);
    assert!(say(&d)[1].as_ref().unwrap().starts_with("A gap of 1\""), "{:?}", say(&d));
    d.get_mut(2).unwrap().pull = ft(9.0) + inch(0.25);
    d.fit();
    assert!(say(&d)[1].as_ref().unwrap().contains("into the beam"), "{:?}", say(&d));
    d.get_mut(3).unwrap().pull = ft(5.0);
    d.fit();
    assert!(say(&d)[1].as_ref().unwrap().contains("no longer passes over"), "{:?}", say(&d));
}

/// A detail in use is not rewritten: its places are said to be on the old
/// one until they are moved over, all at once.
#[test]
fn a_changed_detail_waits_for_its_places_to_be_moved_over() {
    let mut d = row(3);
    d.join(0);
    d.get_mut(6).unwrap().pull = inch(1.0);
    let z = d.frames()[&4].pos.z;
    let new = Detail { thick: inch(0.75), ..d.details[0].clone() };
    d.edit(Edit::Change(new.clone())).unwrap();
    assert_eq!(d.frames()[&4].pos.z, z);
    assert_eq!(d.details.len(), 2);
    assert_eq!(d.offered().iter().map(|o| o.id).collect::<Vec<_>>(), [2]);
    assert!(d.joints().iter().all(|j| j.old));

    // Changed again before anything has it: no third one.
    d.edit(Edit::Change(Detail { id: 2, thick: inch(0.625), ..new })).unwrap();
    assert_eq!(d.details.len(), 2);

    assert_eq!(d.edit(Edit::Renew(2)), Ok(3));
    assert_eq!(d.frames()[&4].pos.z - z, inch(0.125));
    let own: Vec<_> = d.joints().iter().map(|j| (j.old, j.own)).collect();
    assert_eq!(own, [(false, false), (false, true), (false, false)]);
    // The old one goes when nothing has it.
    let d = d.tidy();
    assert_eq!((d.details.len(), d.details[0].was), (1, None));
    assert_eq!(d.check(), Ok(()));
    assert!(row(1).edit(Edit::Change(Detail { thick: O, ..Detail::cap_plate() })).is_err());
}

#[test]
fn taking_out_a_joint_lets_the_beam_down() {
    let mut d = row(2);
    let before = d.clone();
    d.join(0);
    let joined = d.clone();
    assert_eq!(d.remove(4), 1);
    assert_eq!(d.remove(5), 1);
    assert_eq!(d.pieces, before.pieces);
    // The beam goes: its plates go, the columns stay.
    let mut d = joined.clone();
    assert_eq!(d.remove(3), 3);
    assert_eq!(d.pieces.len(), 2);
    // The far column goes: only its plate goes with it.
    let mut d = joined;
    assert_eq!(d.remove(2), 2);
    assert_eq!(d.check(), Ok(()));
}

#[test]
fn two_people_joining_at_once_both_keep_their_work() {
    let base = row(2);
    let (mut mine, mut theirs) = (base.clone(), base.clone());
    mine.join(0);
    theirs.edit(Edit::Change(Detail { thick: inch(1.0), ..Detail::cap_plate() })).unwrap();
    theirs.add(column("W10x22", 30.0, 9.0));
    let mut out = Drawing::rebase(&base, &mine, &theirs);
    out.fit();
    assert_eq!(out.check(), Ok(()));
    assert_eq!(out.joints().len(), 2);
    for j in out.joints() {
        assert_eq!(out.detail(j.detail).unwrap().thick, inch(0.5));
        assert_eq!(j.wrong, None);
    }
    // Put into another drawing, it keeps its own details.
    let mut all = mine.clone();
    all.append(&mine);
    all.fit();
    assert_eq!(all.check(), Ok(()));
    assert_eq!((all.details.len(), all.joints().len()), (2, 4));
    assert!(all.joints().iter().all(|j| j.wrong.is_none()));
}

#[test]
fn the_graph_says_what_a_joint_joins() {
    let mut d = row(3);
    d.join(0);
    let g = d.graph();
    g.check().unwrap();
    let count = |k: &str| g.links.iter().filter(|l| l.kind == k).count();
    assert_eq!((count("joins"), count("made_to"), count("sits_on")), (3, 1, 4));
}
