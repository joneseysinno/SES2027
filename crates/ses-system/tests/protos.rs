//! The shipped prototypes (ADR 0083): resolve, values, variations,
//! connections found by port kind, inner connections.

use std::collections::BTreeMap;

use ses_system::{
    KindRef, ProtoRef, Protos, Prototype, Source, Worth, builtin, builtin_protos, inner_overrides,
};

fn p(id: &str) -> ProtoRef {
    ProtoRef::new(id)
}

#[test]
fn the_shipped_library_reads_and_checks() {
    let protos = builtin_protos().unwrap();
    for id in [
        "wall/wood-2x6-16",
        "floor/wood-diaphragm",
        "connection/floor-to-wall-top",
        "connection/floor-to-wall-top-ltp4",
        "connection/nailing",
        "connection/clip",
    ] {
        assert!(protos.get(&p(id)).is_some(), "{id} missing");
        assert!(
            !protos.get(&p(id)).unwrap().checked,
            "{id} must start unchecked"
        );
    }
}

#[test]
fn a_wall_works_out_its_values_and_a_formula() {
    let protos = builtin_protos().unwrap();
    let vals = protos
        .values(&p("wall/wood-2x6-16"), &BTreeMap::new())
        .unwrap();
    let get = |n: &str| vals.iter().find(|v| v.name == n).unwrap();
    assert_eq!(get("height").number(), Some(109.125));
    assert!(matches!(get("stud").worth, Worth::Word(_)));
    // 9'-1 1/8" less three 1 1/2" plates.
    assert_eq!(get("stud_height").number(), Some(104.625));
    assert_eq!(get("height").source, Source::Proto(p("wall/wood-2x6-16")));
}

#[test]
fn an_override_is_the_only_thing_an_instance_holds() {
    let protos = builtin_protos().unwrap();
    let mut mine = BTreeMap::new();
    mine.insert("height".to_string(), "10'".to_string());
    let vals = protos.values(&p("wall/wood-2x6-16"), &mine).unwrap();
    let get = |n: &str| vals.iter().find(|v| v.name == n).unwrap();
    assert_eq!(get("height").source, Source::Here);
    assert_eq!(get("stud_height").number(), Some(120.0 - 4.5));
    mine.insert("colour".into(), "red".into());
    assert!(protos.values(&p("wall/wood-2x6-16"), &mine).is_err());
}

#[test]
fn a_variation_keeps_only_its_change_and_inherits_the_rest() {
    let protos = builtin_protos().unwrap();
    let r = protos
        .resolve(&p("connection/floor-to-wall-top-ltp4"))
        .unwrap();
    assert_eq!(r.chain.len(), 2);
    assert_eq!(r.kind, KindRef::new("connection"));
    assert!(r.is_connection());
    let clip = r.param("clip").unwrap();
    assert_eq!(clip.item.text, "LTP4");
    assert_eq!(clip.by, p("connection/floor-to-wall-top-ltp4"));
    assert_eq!(
        r.param("blocking").unwrap().by,
        p("connection/floor-to-wall-top")
    );
    assert_eq!(r.uses.len(), 2);
    assert_eq!(
        protos.variants_of(&p("connection/floor-to-wall-top")).len(),
        1
    );
}

#[test]
fn an_inner_connection_follows_its_holders_value() {
    let protos = builtin_protos().unwrap();
    for (id, want) in [
        ("connection/floor-to-wall-top", "A35"),
        ("connection/floor-to-wall-top-ltp4", "LTP4"),
    ] {
        let r = protos.resolve(&p(id)).unwrap();
        let vals = protos.values(&p(id), &BTreeMap::new()).unwrap();
        let clip = r
            .uses
            .iter()
            .find(|u| u.item.name == "$blocking_to_plate")
            .unwrap();
        let inner = inner_overrides(&vals, &clip.item);
        assert_eq!(inner["product"], want);
        assert_eq!(inner["spacing"], "16\"");
        let inner_vals = protos.values(&clip.item.proto, &inner).unwrap();
        assert_eq!(
            inner_vals
                .iter()
                .find(|v| v.name == "product")
                .unwrap()
                .source,
            Source::Here
        );
    }
}

#[test]
fn connections_are_found_by_what_they_join() {
    let protos = builtin_protos().unwrap();
    let kinds = builtin().unwrap();
    let wall = protos.resolve(&p("wall/wood-2x6-16")).unwrap();
    let floor = protos.resolve(&p("floor/wood-diaphragm")).unwrap();
    let found = protos.connections_for(
        &kinds,
        &floor.port("edge").unwrap().kind,
        &wall.port("top").unwrap().kind,
    );
    let ids: Vec<&str> = found.iter().map(|(id, _, _)| id.as_str()).collect();
    assert!(ids.contains(&"connection/floor-to-wall-top"));
    assert!(ids.contains(&"connection/floor-to-wall-top-ltp4"));
    // Either way round, with the roles the right way.
    let back = protos.connections_for(
        &kinds,
        &wall.port("top").unwrap().kind,
        &floor.port("edge").unwrap().kind,
    );
    let one = back
        .iter()
        .find(|(id, _, _)| id.as_str() == "connection/floor-to-wall-top")
        .unwrap();
    assert_eq!((one.1.as_str(), one.2.as_str()), ("$wall", "$floor"));
    // A wall bottom is not a floor edge.
    let none = protos.connections_for(
        &kinds,
        &wall.port("bottom").unwrap().kind,
        &wall.port("top").unwrap().kind,
    );
    assert!(
        none.iter()
            .all(|(id, _, _)| id.as_str() != "connection/floor-to-wall-top")
    );
}

#[test]
fn circles_and_holes_are_refused() {
    let kinds = builtin().unwrap();
    let mut a = Prototype::new("x/a");
    a.kind = Some(KindRef::new("thing"));
    a.from = Some(p("x/b"));
    let mut b = Prototype::new("x/b");
    b.from = Some(p("x/a"));
    assert!(Protos::new([a.clone(), b]).unwrap().check(&kinds).is_err());
    a.from = Some(p("x/missing"));
    assert!(Protos::new([a]).unwrap().resolve(&p("x/a")).is_err());
}

#[test]
fn a_formula_circle_is_reported_not_looped() {
    let mut a = Prototype::new("x/a");
    a.kind = Some(KindRef::new("thing"));
    a.params = vec![
        ses_system::Param {
            name: "m".into(),
            text: "= n + 1".into(),
        },
        ses_system::Param {
            name: "n".into(),
            text: "= m + 1".into(),
        },
    ];
    let protos = Protos::new([a]).unwrap();
    let vals = protos.values(&p("x/a"), &BTreeMap::new()).unwrap();
    assert!(vals.iter().all(|v| matches!(v.worth, Worth::Bad(_))));
}

fn lumber(text: &str) -> Option<(ses_units::Length, ses_units::Length)> {
    use ses_units::Length;
    // Enough of the dressed sizes for the test: 2x6 and a TJI.
    if text.starts_with("2x6") {
        Some((Length::inch_fraction(3, 2), Length::inch_fraction(11, 2)))
    } else if text.contains("TJI") {
        Some((Length::inch_fraction(7, 4), Length::inch_fraction(95, 8)))
    } else {
        None
    }
}

#[test]
fn a_wall_run_makes_its_studs_plates_and_opening_members() {
    use ses_system::{Body, generate};
    use ses_units::Length;
    let protos = builtin_protos().unwrap();
    let r = protos.resolve(&p("wall/wood-2x6-16")).unwrap();
    let vals = protos
        .values(&p("wall/wood-2x6-16"), &BTreeMap::new())
        .unwrap();
    let host = Body::new_box(
        Length::feet(12),
        Length::inch_fraction(11, 2),
        Length::inch_fraction(873, 8),
    );
    let mut features = BTreeMap::new();
    features.insert(
        "opening".to_string(),
        vec![(Length::feet(4), Length::feet(7))],
    );
    let (made, flags) = generate(&r, &vals, &host, &features, &lumber);
    let of = |g: &str| made.iter().filter(|m| m.maker == g).collect::<Vec<_>>();
    // 0, 16, ... 128, and one flush at the far end (144 - 1 1/2).
    let studs = of("studs");
    assert_eq!(studs.len(), 10);
    assert_eq!(studs[1].at[0], Length::inches(16));
    assert_eq!(studs.last().unwrap().at[0], Length::inch_fraction(285, 2));
    // Studs stand on the sole plate, stud_height tall (104 5/8" in a
    // 9'-1 1/8" wall with a sole plate and two top plates).
    assert_eq!(studs[0].body.sizes()[2], Length::inch_fraction(837, 8));
    assert_eq!(studs[0].at[2], Length::inch_fraction(3, 2));
    assert_eq!(studs[0].role, "$stud");
    // The sole plate lies flat under them: 12 ft x 5 1/2" x 1 1/2".
    let sole = of("sole");
    assert_eq!(sole.len(), 1);
    assert_eq!(
        sole[0].body.sizes(),
        [
            Length::feet(12),
            Length::inch_fraction(11, 2),
            Length::inch_fraction(3, 2)
        ]
    );
    // Two top plates stacked flat on the studs, the last flush with the top.
    let top = of("top");
    assert_eq!(top.len(), 2);
    assert_eq!(top[0].at[2], Length::inch_fraction(849, 8));
    assert_eq!(top[1].at[2], Length::inch_fraction(861, 8));
    assert_eq!(top[1].body.sizes()[2], Length::inch_fraction(3, 2));
    let headers = of("headers");
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].body.sizes()[0], Length::feet(3));
    assert_eq!(headers[0].at[0], Length::feet(4));
    assert_eq!(of("kings").len(), 1);
    // The header and the OSB are not in this little catalog.
    assert!(flags.iter().any(|f| f.contains("7/16")), "{flags:?}");
}

#[test]
fn a_floor_outline_makes_joists_across_it() {
    use ses_system::{generate, prism};
    use ses_units::Length;
    let protos = builtin_protos().unwrap();
    let id = p("floor/wood-diaphragm");
    let r = protos.resolve(&id).unwrap();
    let vals = protos.values(&id, &BTreeMap::new()).unwrap();
    let ft = |n| Length::feet(n);
    let (at, body) = prism(
        &[
            [ft(10), ft(5)],
            [ft(34), ft(5)],
            [ft(34), ft(29)],
            [ft(10), ft(29)],
        ],
        Length::inch_fraction(95, 8),
    )
    .unwrap();
    assert_eq!(at, [ft(10), ft(5)]);
    let (made, _) = generate(&r, &vals, &body, &BTreeMap::new(), &lumber);
    let joists: Vec<_> = made.iter().filter(|m| m.maker == "joists").collect();
    // 24 ft at 16": 0 .. 272 by 16 (18), plus one at the far edge.
    assert_eq!(joists.len(), 19);
    assert_eq!(
        joists[0].body.sizes()[0],
        ft(24),
        "each joist runs the outline's length"
    );
}

#[test]
fn a_path_becomes_square_runs() {
    use ses_system::runs;
    use ses_units::Length;
    let ft = |n| Length::feet(n);
    let r = runs(&[
        [ft(0), ft(0)],
        [ft(20), ft(0)],
        [ft(20), ft(12)],
        [ft(0), ft(12)],
    ])
    .unwrap();
    assert_eq!(r.iter().map(|x| x.turn).collect::<Vec<_>>(), vec![0, 1, 2]);
    assert_eq!(r[1].length, ft(12));
    assert_eq!(r[2].at, [ft(20), ft(12)]);
    assert!(runs(&[[ft(0), ft(0)], [ft(3), ft(4)]]).is_err());
}
