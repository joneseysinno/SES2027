use crate::cloud;
use crate::fingerprint::{self, cosine};
use crate::index::{MemoryIndex, ShapeIndex};
use crate::relate::{self, JointForm, Options, Severity};
use crate::starters;

#[test]
fn bar_loads_with_every_part_and_bead() {
    let asm = starters::spreader_bar_100t();
    assert_eq!(asm.parts.len(), 25);
    assert_eq!(asm.beads.len(), 30);
    let web = asm.part("P1").unwrap();
    // The web is 2" thick and centred on y = 0.
    assert!((web.shape.dist([50.0, 0.0, 10.0]) + 1.0).abs() < 1e-6);
    // The main lift hole is empty.
    assert!(web.shape.dist([0.0, 0.0, 45.875]) > 1.8);
}

#[test]
fn bar_relations() {
    let asm = starters::spreader_bar_100t();
    let rel = relate::relate(&asm, &Options::default());
    let find = |a: &str, b: &str| {
        rel.contacts
            .iter()
            .find(|c| (c.a == a && c.b == b) || (c.a == b && c.b == a))
            .unwrap_or_else(|| panic!("no contact {a}-{b}"))
    };
    for c in &rel.contacts {
        println!(
            "{:6} {:6} {:?} L={:.2} W={:.2} welds={} bores={}",
            c.a,
            c.b,
            c.form,
            c.length,
            c.width,
            c.beads.len(),
            c.bores.len()
        );
    }
    // Every bead joins exactly two parts.
    for b in &rel.beads {
        assert_eq!(b.parts.len(), 2, "{} -> {:?}", b.bead, b.parts);
    }
    // Doublers and cheeks are lapped on the web.
    assert_eq!(find("P1", "P3-LN").form, JointForm::Lap);
    assert_eq!(find("P1", "P2-F").form, JointForm::Lap);
    assert_eq!(find("P1", "P4-N").form, JointForm::Lap);
    // Stiffeners and the tee stems stand on the web: tees, web through.
    let st = find("P1", "P5-N3");
    assert_eq!(st.form, JointForm::Tee);
    assert_eq!(st.a, "P1");
    let tee = find("P1", "T1-F");
    assert_eq!(tee.form, JointForm::Tee);
    assert_eq!(tee.a, "P1");
    assert!((tee.length - 372.0).abs() < 0.5, "{}", tee.length);
    // No clashes.
    assert!(
        rel.contacts
            .iter()
            .all(|c| c.form != JointForm::Interference)
    );
    // Bores: 1 main lift + 4 pick points + 30 bottom rigging holes.
    assert_eq!(rel.bores.len(), 35);
    let main = rel
        .bores
        .iter()
        .find(|b| b.point[0].abs() < 0.01 && b.point[2] > 40.0)
        .unwrap();
    assert_eq!(main.layers.len(), 3);
    assert!((main.grip - 4.5).abs() < 1e-3);
    // Zones: the assumed pin clears the bore by 1/8".
    let z1 = rel.zones.iter().find(|z| z.zone == "Z1").unwrap();
    assert!(z1.intruders.is_empty());
    assert!((z1.clearance - 0.125).abs() < 0.01, "{}", z1.clearance);
    let z2 = rel.zones.iter().find(|z| z.zone == "Z2").unwrap();
    assert!(z2.intruders.is_empty(), "{:?}", z2.intruders);
    // The model has no welds on the tees or stiffeners: flagged.
    let unjoined: Vec<_> = rel
        .findings
        .iter()
        .filter(|f| f.code == "unjoined")
        .collect();
    assert!(
        unjoined
            .iter()
            .any(|f| f.parts.contains(&"T1-N".to_string()))
    );
    assert!(unjoined.iter().all(|f| f.severity == Severity::Warn));
    for f in &rel.findings {
        println!("{:?} {} {}", f.severity, f.code, f.message);
    }
}

#[test]
fn similar_joints_find_each_other() {
    let asm = starters::spreader_bar_100t();
    let rel = relate::relate(&asm, &Options::default());
    let index = MemoryIndex::default();
    for c in &rel.contacts {
        let a = &asm.part(&c.a).unwrap().shape;
        let b = &asm.part(&c.b).unwrap().shape;
        index.upsert(
            &format!("{}|{}", c.a, c.b),
            "joint",
            fingerprint::joint_vector(c, a, b),
        );
    }
    let probe = rel
        .contacts
        .iter()
        .find(|c| c.a == "P1" && c.b == "P5-N4")
        .unwrap();
    let v = fingerprint::joint_vector(
        probe,
        &asm.part("P1").unwrap().shape,
        &asm.part("P5-N4").unwrap().shape,
    );
    let hits = index.nearest("joint", &v, 14);
    println!("{hits:?}");
    // The 14 nearest joints to one stiffener-to-web tee are the 14
    // stiffener-to-web tees.
    assert!(hits.iter().all(|h| h.key.starts_with("P1|P5-")), "{hits:?}");
    // And a lap joint is far away.
    let lap = rel
        .contacts
        .iter()
        .find(|c| c.b == "P4-N" || c.a == "P4-N")
        .unwrap();
    let lv = fingerprint::joint_vector(
        lap,
        &asm.part(&lap.a).unwrap().shape,
        &asm.part(&lap.b).unwrap().shape,
    );
    assert!(cosine(&v, &lv) < 0.9, "{}", cosine(&v, &lv));
}

#[test]
fn similar_parts_find_each_other() {
    let asm = starters::spreader_bar_100t();
    let index = MemoryIndex::default();
    for (i, p) in asm.parts.iter().enumerate() {
        let c = cloud::sample(&p.shape, 0.75, i as u64);
        index.upsert(&p.mark, "part", fingerprint::part_vector(&c, &p.shape, 1));
    }
    let p = asm.part("P5-F2").unwrap();
    let v = fingerprint::part_vector(&cloud::sample(&p.shape, 0.75, 99), &p.shape, 1);
    let hits = index.nearest("part", &v, 14);
    println!("{hits:?}");
    assert!(hits.iter().all(|h| h.key.starts_with("P5-")), "{hits:?}");
}
