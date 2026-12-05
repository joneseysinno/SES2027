//! Buildings to start from in the parts editor.

use super::{FoundationForm, Link, Overhangs, PartKind, Structure};
use crate::geometry::{Axis, RoofForm, Side};

fn roof(form: RoofForm, pitch: f64, ridge: Axis) -> PartKind {
    PartKind::Roof { form, pitch, ridge, reversed: false, heel_ft: 0.0, overhang: Overhangs::default(), surface: Some("roof".into()) }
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
        let p = s.add(&format!("{name} roof"), PartKind::Roof { form: RoofForm::Mono, pitch: 5.0, ridge: Axis::X, reversed: false, heel_ft: 0.0, overhang: Overhangs::default(), surface: Some("roof".into()) });
        s.links.push(Link::Attached { part: p.clone(), host, below_eave_ft: 0.0, depth_ft: 8.0, from_ft: 0.0, width_ft: 0.0 });
        let beam = s.add(&format!("{name} beam"), PartKind::Beam { depth_ft: 1.0 });
        s.links.push(Link::Held { part: p, support: beam.clone() });
        let posts = s.add(&format!("{name} posts"), PartKind::Posts);
        s.links.push(Link::Held { part: beam, support: posts });
    }
    s
}

/// The starters the editor offers: id, label, builder.
pub const ALL: [(&str, &str, fn() -> Structure); 3] = [
    ("one_story", "One story", one_story),
    ("two_story", "Two story", two_story),
    ("two_story_porches", "Two story with porches", two_story_with_porches),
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
