//! Buildings to start from in the parts editor.

use super::{FoundationForm, Link, Overhangs, PartKind, Porch, Structure};
use crate::geometry::{Axis, RoofForm, Side};

fn roof(form: RoofForm, pitch: f64, ridge: Axis) -> PartKind {
    PartKind::Roof { form, pitch, ridge, reversed: false, heel_ft: 0.0, overhang: Overhangs::default(), surface: Some("roof".into()), open: false }
}

/// Footing, foundation and first floor; returns (foundation, floor 1).
fn base(s: &mut Structure, form: FoundationForm, length: f64, width: f64, top_ft: f64) -> (String, String) {
    let ftg = s.add("Footing", PartKind::Footing { width_ft: 1.67, thickness_ft: 0.83, bottom_ft: 3.0 });
    let fdn = s.add("Foundation", PartKind::Foundation { form, length, width, top_ft, at: None });
    s.sit_on(&fdn, &ftg);
    let f1 = s.add("Floor 1", PartKind::Floor { thickness_ft: if form == FoundationForm::Slab { 0.0 } else { 1.0 } });
    s.sit_on(&f1, &fdn);
    (fdn, f1)
}

/// One story, slab on grade, gable roof.
pub fn one_story() -> Structure {
    let mut s = Structure::default();
    let (_, f1) = base(&mut s, FoundationForm::Slab, 40.0, 30.0, 0.0);
    let walls = s.add_walls(&f1, 9.0, "Wall 1");
    let r = s.add("Roof", roof(RoofForm::Gable, 6.0, Axis::X));
    for w in &walls {
        s.sit_on(&r, w);
    }
    s.set_eaves(&r, 2.0);
    s.set_rake(&r, 1.0);
    s
}

/// Two stories on a stem wall, gable roof.
pub fn two_story() -> Structure {
    let mut s = Structure::default();
    let (_, f1) = base(&mut s, FoundationForm::StemWall, 40.0, 30.0, 1.0);
    let w1 = s.add_walls(&f1, 9.0, "Wall 1");
    let f2 = s.add("Floor 2", PartKind::Floor { thickness_ft: 1.0 });
    for w in &w1 {
        s.sit_on(&f2, w);
    }
    let w2 = s.add_walls(&f2, 8.0, "Wall 2");
    let r = s.add("Roof", roof(RoofForm::Gable, 6.0, Axis::X));
    for w in &w2 {
        s.sit_on(&r, w);
    }
    s.set_eaves(&r, 2.0);
    s.set_rake(&r, 1.0);
    s
}

/// aj's house (2026-12-05): two stories on ICF over a footing, 8:12 gable
/// roof with overhangs on the gable ends, and porch roofs at 5:12 on the
/// two eave-side upper walls, their top level with the main eave, their
/// free edge on a beam and posts. Plan sizes, wall heights and porch depth
/// are placeholders to change.
pub fn two_story_with_porches() -> Structure {
    let mut s = Structure::default();
    let (_, f1) = base(&mut s, FoundationForm::Icf, 40.0, 30.0, 0.67);
    let w1 = s.add_walls(&f1, 9.0, "Wall 1");
    let f2 = s.add("Floor 2", PartKind::Floor { thickness_ft: 1.0 });
    for w in &w1 {
        s.sit_on(&f2, w);
    }
    let w2 = s.add_walls(&f2, 8.0, "Wall 2");
    let r = s.add("Main roof", roof(RoofForm::Gable, 8.0, Axis::X));
    for w in &w2 {
        s.sit_on(&r, w);
    }
    s.set_rake(&r, 1.5);
    for side in [Side::South, Side::North] {
        let host = w2.iter().find(|w| matches!(s.part(w).map(|p| &p.kind), Some(PartKind::Wall { side: x, .. }) if *x == side)).cloned().unwrap_or_default();
        let name = format!("{} porch", if side == Side::South { "South" } else { "North" });
        let p = s.add(&format!("{name} roof"), PartKind::Roof { form: RoofForm::Mono, pitch: 5.0, ridge: Axis::X, reversed: false, heel_ft: 0.0, overhang: Overhangs::default(), surface: Some("roof".into()), open: false });
        s.links.push(Link::Attached { part: p.clone(), host, below_eave_ft: 0.0, depth_ft: 8.0, from_ft: 0.0, width_ft: 0.0 });
        let beam = s.add(&format!("{name} beam"), PartKind::Beam { depth_ft: 1.0 });
        s.links.push(Link::Held { part: p, support: beam.clone() });
        let posts = s.add(&format!("{name} posts"), PartKind::posts(2));
        s.links.push(Link::Held { part: beam, support: posts });
    }
    s
}

/// The Rickert residence (Laketown, Utah; set dated 11-18), read from its
/// drawings: 38 x 28 ft on a basement, 9 ft main floor walls, 6 ft knee
/// walls upstairs, 8:12 gable roof (ridge 27'-10" above grade), and full
/// length 5:12 covered decks front (south) and back (north), 8 ft to the
/// post line, each on a beam and four posts on post screws, the roof
/// running about 1'-6" past the beam. Heights the set does not print
/// (floor depths, heel, beam depth, footing) are read from the elevations
/// or are placeholders.
pub fn rickert() -> Structure {
    let mut s = Structure::default();
    let ftg = s.add("Footing", PartKind::Footing { width_ft: 1.67, thickness_ft: 0.83, bottom_ft: 8.0 });
    let fdn = s.add("Basement wall", PartKind::Foundation { form: FoundationForm::Basement, length: 38.0, width: 28.0, top_ft: 1.0, at: None });
    s.sit_on(&fdn, &ftg);
    let f1 = s.add("Main floor", PartKind::Floor { thickness_ft: 1.0 });
    s.sit_on(&f1, &fdn);
    s.set_system(&f1, Some(rickert_main_floor())).expect("a floor");
    let w1 = s.add_walls(&f1, 9.0, "Main wall");
    let f2 = s.add("Second floor", PartKind::Floor { thickness_ft: 1.0 });
    for w in &w1 {
        s.sit_on(&f2, w);
    }
    let w2 = s.add_walls(&f2, 6.0, "Knee wall");
    let r = s.add("Main roof", PartKind::Roof { form: RoofForm::Gable, pitch: 8.0, ridge: Axis::X, reversed: false, heel_ft: 0.5, overhang: Overhangs::default(), surface: Some("roof".into()), open: false });
    for w in &w2 {
        s.sit_on(&r, w);
    }
    s.set_rake(&r, 1.0);
    // Front posts 10'-11 1/4", 15'-3 1/4", 10'-11 1/4"; back 12'-4 3/4",
    // 12'-4 1/4", 12'-4 3/4" (foundation plan).
    let ft = |f: f64, i: f64| f + i / 12.0;
    for (side, name, bays) in [
        (Side::South, "Front deck", vec![ft(10.0, 11.25), ft(15.0, 3.25), ft(10.0, 11.25)]),
        (Side::North, "Back deck", vec![ft(12.0, 4.75), ft(12.0, 4.25), ft(12.0, 4.75)]),
    ] {
        let wall = w2.iter().find(|w| matches!(s.part(w).map(|p| &p.kind), Some(PartKind::Wall { side: x, .. }) if *x == side)).cloned().unwrap_or_default();
        let porch = Porch { name: name.into(), pitch: 5.0, heel_ft: 0.5, depth_ft: 8.0, past_beam_ft: 1.5, ends_ft: 1.0, beam_depth_ft: 1.0, posts: 4, base_ft: 2.0, footing: true };
        let (_, _, posts) = s.add_porch(&wall, &porch).expect("knee wall");
        if let Some(p) = s.parts.iter_mut().find(|p| p.id == posts) {
            if let PartKind::Posts { bays_ft, .. } = &mut p.kind {
                *bays_ft = bays;
            }
        }
        if let Some(f) = s.parts.iter_mut().find(|p| p.name == format!("{name} post footings")) {
            f.name = format!("{name} post screws");
            f.kind = PartKind::Footing { width_ft: 0.5, thickness_ft: 0.0, bottom_ft: 5.0 };
        }
    }
    s
}

/// The Rickert main floor framing, read from sheet S-1 (main floor
/// framing plan) and the general notes. The TJI series is not printed;
/// the template's TJI 210 stands until an engineer picks one.
pub fn rickert_main_floor() -> ses_framing::FloorSystem {
    use ses_framing::{Evidence, FloorSystem, Opening, Support, SupportKind};
    let ft = |f: f64, i: f64| f + i / 12.0;
    let s1 = "S-1 Main floor framing plan";
    let ev = |what: &str, sheet: &str, note: &str| Evidence { what: what.into(), sheet: sheet.into(), note: note.into() };
    let b1 = ft(17.0, 1.25);
    let b2 = b1 + ft(3.0, 11.5);
    FloorSystem {
        mark: "F1".into(),
        supports: vec![
            Support { at_ft: b1, kind: SupportKind::FlushBeam, mark: "B2-1".into() },
            Support { at_ft: b2, kind: SupportKind::FlushBeam, mark: "B2-1".into() },
        ],
        openings: vec![Opening { name: "Stair".into(), x0: b1, y0: 6.2, x1: b2, y1: 17.2 }],
        evidence: vec![
            ev("joists", s1, "11 7/8\" TJI floor joists @ 16\" o.c. (series not printed)"),
            ev("beams", s1, "B2-1 at 17'-1 1/4\" and 3'-11 1/2\" further, 16'-11 1/4\" to the east wall; drawn in the floor depth, so flush is assumed"),
            ev("opening Stair", s1, "Scaled at 1/4\" = 1'-0\": 6'-2\" to 17'-2\" from the south wall, between the beams"),
            ev("blocking", s1, "Provide blocking two bay 4-feet o.c.; attach blkg. to sill plate w/ A35 and floor sheathing to blkg. w/ 10d @ 4\" o.c. (per DTL. D/SD1)"),
            ev("sheathing", "General notes, sheathing schedule", "Floor: 3/4\" T&G, 5-ply plywood or OSB; 8d at 6\" o.c. at panel edges, 8d at 12\" o.c. at intermediate supports"),
            ev("loads", "General notes, design criteria", "Floor dead 12 psf, live 40 psf"),
        ],
        ..FloorSystem::new("floor-tji-1178-16")
    }
}

/// The starters the editor offers: id, label, builder.
pub const ALL: [(&str, &str, fn() -> Structure); 4] = [
    ("one_story", "One story", one_story),
    ("two_story", "Two story", two_story),
    ("two_story_porches", "Two story with porches", two_story_with_porches),
    ("rickert", "Rickert residence (1.5 story, covered decks)", rickert),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{BuildingGeometry, steps};
    use crate::parts::Relation;

    #[test]
    fn every_starter_places_every_part() {
        for (id, _, make) in ALL {
            let s = make();
            let r = s.resolve();
            assert!(r.flags.is_empty(), "{id}: {:?}", r.flags);
            assert_eq!(r.placed.len(), s.parts.len(), "{id}");
        }
    }

    #[test]
    fn ajs_house_stacks_up_and_the_porches_meet_the_eave() {
        let s = two_story_with_porches();
        let r = s.resolve();
        let (blocks, _) = s.blocks();
        assert_eq!(blocks.len(), 3);
        let main = &blocks[0];
        // 0.67 ICF + 1 floor + 9 + 1 + 8
        assert!((main.eave_ft - 19.67).abs() < 1e-5, "{}", main.eave_ft);
        assert_eq!((main.stories, main.pitch), (2, 8.0));
        let south = blocks.iter().find(|b| b.name == "South porch roof").unwrap();
        assert!((south.ridge_ft() - main.eave_ft).abs() < 1e-5, "porch top level with the main eave");
        // 5:12 over 8 ft drops 3.33 ft; the beam hangs 1 ft under that, posts below.
        assert!((south.eave_ft - (19.67 - 40.0 / 12.0)).abs() < 1e-5);
        let beam = r.placed.iter().find(|(id, _)| s.part(id).unwrap().name == "South porch beam").unwrap().1;
        let posts = r.placed.iter().find(|(id, _)| s.part(id).unwrap().name == "South porch posts").unwrap().1;
        assert!((beam.top - south.eave_ft).abs() < 1e-5);
        assert!((posts.top - beam.bottom).abs() < 1e-9);
        assert_eq!(posts.rect.width, 0.0, "posts on a line along the free edge");
        // Footing under the ICF.
        let ftg = r.placed.iter().find(|(id, _)| id.starts_with("ftg")).unwrap().1;
        assert_eq!((ftg.bottom, ftg.rect.length), (-3.0, 40.0));
        // The porch top meets the eave: no roof step, so no drift there.
        assert!(steps(&BuildingGeometry { blocks, ..Default::default() }).is_empty());
        // Gable ends of an east-west ridge are east and west.
        let PartKind::Roof { overhang, .. } = &s.part("roof1").unwrap().kind else { panic!() };
        assert_eq!((overhang.east, overhang.west, overhang.north, overhang.south), (1.5, 1.5, 0.0, 0.0));
    }

    #[test]
    fn ranks_grow_up_the_load_path() {
        let s = two_story_with_porches();
        let rk = s.ranks();
        assert_eq!(rk["ftg1"], 0);
        assert_eq!(rk["fdn1"], 1);
        assert!(rk["roof1"] > rk["floor2"]);
        assert_eq!(rk["posts1"], 0);
        assert!(rk["roof2"] > rk["wall5"]);
    }

    #[test]
    fn rickert_reads_like_its_drawings() {
        let s = rickert();
        let r = s.resolve();
        assert!(r.flags.is_empty(), "{:?}", r.flags);
        let (blocks, _) = s.blocks();
        assert_eq!(blocks.len(), 3);
        let main = &blocks[0];
        // 1 basement wall + 1 floor + 9 + 1 + 6 + 0.5 heel.
        assert!((main.eave_ft - 18.5).abs() < 1e-6, "{}", main.eave_ft);
        // Ridge 27'-10" above grade on the front elevation.
        assert!((main.ridge_ft() - (27.0 + 10.0 / 12.0)).abs() < 0.01, "{}", main.ridge_ft());
        assert_eq!((main.length, main.width, main.stories), (38.0, 28.0, 2));
        let front = blocks.iter().find(|b| b.name == "Front deck roof").unwrap();
        assert_eq!((front.x, front.y, front.length, front.width), (0.0, -8.0, 38.0, 8.0));
        assert!((front.ridge_ft() - main.eave_ft).abs() < 1e-6, "the deck roof meets the main eave");
        assert_eq!((front.overhang.south, front.overhang.east, front.overhang.west, front.overhang.north), (1.5, 1.0, 1.0, 0.0));
        assert!(steps(&BuildingGeometry { blocks: blocks.clone(), ..Default::default() }).is_empty());
        // Beam under the roof framing at the post line; posts from the deck.
        let id = |name: &str| s.parts.iter().find(|p| p.name == name).unwrap().id.clone();
        let beam = r.placed[&id("Front deck beam")];
        assert!((beam.top - (18.5 - 40.0 / 12.0 - 0.5)).abs() < 1e-6);
        let posts = r.placed[&id("Front deck posts")];
        assert_eq!(posts.bottom, 2.0);
        // Drawn 11'-5 1/2"; the model has no rafter depth past the heel.
        assert!((posts.top - posts.bottom - 11.458).abs() < 0.25, "{}", posts.top - posts.bottom);
        assert_eq!(s.stations(&id("Front deck posts"), &r).len(), 4);
        let spans = s.beam_spans(&id("Front deck beam"), &r);
        assert_eq!(spans.len(), 3);
        assert!((spans[1] - 15.270833).abs() < 1e-5, "{spans:?}");
        let back = s.beam_spans(&id("Back deck beam"), &r);
        assert!((back[0] - 12.395833).abs() < 1e-5, "{back:?}");
        // Screws under the post line.
        let screws = r.placed[&id("Front deck post screws")];
        assert_eq!((screws.rect.y, screws.rect.width, screws.bottom), (-8.0, 0.0, -5.0));
    }

    /// Build the Rickert front deck the way an engineer clicks it, saying
    /// the connections in whichever direction reads naturally, and get the
    /// same building as the one-click porch.
    #[test]
    fn the_editor_builds_rickert_by_hand() {
        let mut s = rickert();
        let one_click = s.clone();
        for name in ["Front deck roof", "Front deck beam", "Front deck posts", "Front deck post screws"] {
            let id = s.parts.iter().find(|p| p.name == name).unwrap().id.clone();
            s.remove(&id);
        }
        let wall = s.parts.iter().find(|p| p.name == "Knee wall south").unwrap().id.clone();
        let roof = s.add("Front deck roof", PartKind::Roof { form: RoofForm::Mono, pitch: 5.0, ridge: Axis::X, reversed: false, heel_ft: 0.5, overhang: Overhangs::default(), surface: Some("roof".into()), open: false });
        s.connect(&roof, Relation::AttachedTo, &wall).unwrap();
        s.set_past_beam(&roof, 1.5);
        s.set_porch_ends(&roof, 1.0);
        let beam = s.add("Front deck beam", PartKind::Beam { depth_ft: 1.0 });
        // From the beam's panel: "holds up" the roof.
        s.connect(&beam, Relation::Holds, &roof).unwrap();
        let posts = s.add("Front deck posts", PartKind::Posts { count: 4, bays_ft: vec![10.0 + 11.25 / 12.0, 15.0 + 3.25 / 12.0, 10.0 + 11.25 / 12.0], base_ft: 2.0 });
        // "The beam sits on the posts" reads as held by.
        s.connect(&beam, Relation::SitsOn, &posts).unwrap();
        let screws = s.add("Front deck post screws", PartKind::Footing { width_ft: 0.5, thickness_ft: 0.0, bottom_ft: 5.0 });
        s.connect(&posts, Relation::SitsOn, &screws).unwrap();
        let (a, fa) = s.blocks();
        let (b, _) = one_click.blocks();
        assert!(fa.is_empty(), "{fa:?}");
        let mut a2 = a.clone();
        a2.sort_by(|x, y| x.name.cmp(&y.name));
        let mut b2 = b.clone();
        b2.sort_by(|x, y| x.name.cmp(&y.name));
        for (x, y) in a2.iter().zip(&b2) {
            assert_eq!((x.x, x.y, x.length, x.width, x.eave_ft, x.overhang, x.porch), (y.x, y.y, y.length, y.width, y.eave_ft, y.overhang, y.porch), "{}", x.name);
        }
        let (ra, rb) = (s.resolve(), one_click.resolve());
        let at = |st: &Structure, r: &crate::parts::Resolved, n: &str| r.placed[&st.parts.iter().find(|p| p.name == n).unwrap().id];
        for n in ["Front deck beam", "Front deck posts", "Front deck post screws"] {
            assert_eq!(at(&s, &ra, n), at(&one_click, &rb, n), "{n}");
        }
        // Wrong pairs say why.
        assert!(s.connect(&posts, Relation::SitsOn, &roof).is_err());
        assert!(s.connect(&wall, Relation::HeldBy, &posts).is_err());
    }

    #[test]
    fn posts_that_hold_nothing_say_so() {
        let mut s = one_story();
        s.add("Posts", PartKind::posts(3));
        assert!(s.resolve().flags.iter().any(|f| f.contains("hold nothing up")), "{:?}", s.resolve().flags);
    }

    #[test]
    fn connect_disconnect_and_remove() {
        let mut s = one_story();
        let r2 = s.add("Shed roof", roof(RoofForm::Mono, 3.0, Axis::X));
        assert!(s.connect(&r2, Relation::HeldBy, "wall1").is_err(), "a wall does not hold");
        s.connect(&r2, Relation::AttachedTo, "wall1").unwrap();
        let beam = s.add("Beam", PartKind::Beam { depth_ft: 1.0 });
        s.connect(&r2, Relation::HeldBy, &beam).unwrap();
        assert!(s.resolve().flags.is_empty(), "{:?}", s.resolve().flags);
        assert!(s.connections(&r2).iter().any(|c| c.label == "attached to" && c.other == "wall1"));
        s.disconnect(&r2, "wall1");
        assert!(s.resolve().flags.iter().any(|f| f.contains("Shed roof could not be placed")));
        s.remove("wall1");
        assert!(s.links.iter().all(|l| !matches!(l, Link::On { lower, .. } if lower.iter().any(|x| x == "wall1"))));
        // Sitting on more walls grows one hyperedge.
        let mut s = one_story();
        let n = s.links.len();
        s.sit_on("roof1", "wall1");
        assert_eq!(s.links.len(), n);
    }
}
