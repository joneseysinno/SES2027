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
