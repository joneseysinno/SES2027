use super::builtins::*;
use super::item::*;
use super::model::*;
use super::svg::to_svg;
use super::views::*;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn floor_depth_is_joist_plus_sheathing_and_finishes_do_not_count() {
    let f = floor_tji();
    let x = f.expand(&Default::default()).unwrap();
    assert!(near(x.env["depth"], 12.625));
    let top = |set: &std::collections::BTreeMap<String, String>| {
        let mut d = Drawing {
            name: "t".into(),
            items: vec![Placed::new("a1", f.clone())],
        };
        d.items[0].set = set.clone();
        d.resolve().items[0].clone()
    };
    let plain = top(&Default::default());
    assert!(near(plain.top, 12.625));
    let mut on = std::collections::BTreeMap::new();
    on.insert("finish".to_string(), "1".to_string());
    on.insert("ceiling".to_string(), "1".to_string());
    let finished = top(&on);
    assert!(
        near(finished.top, 12.625),
        "finishes never move the structure"
    );
    assert!(near(finished.finished_top, 13.375));
    // 240" at 16": joists at 0, 16, ... 224 and the end joist at 238.25.
    let joists = x.solids.iter().filter(|s| s.piece == "Joists").count();
    assert_eq!(joists, 16);
}

#[test]
fn heights_follow_the_members() {
    let d = sample_drawing();
    d.check().unwrap();
    let m = d.resolve();
    assert!(m.findings.is_empty(), "{:?}", m.findings);
    let get = |n: &str| m.items.iter().find(|r| r.name == n).unwrap();
    assert!(near(get("Main floor").top, 12.625));
    assert!(
        near(get("Upper floor").base, 120.625),
        "9' plate on a 12-5/8\" floor"
    );
    assert!(near(get("Upper floor").top, 133.25));
    let roof = get("Main roof");
    assert!(near(roof.base, 241.25));
    let t = (8.0f64 / 12.0).atan();
    let ridge = 95.25 * t.tan() + 9.25 / t.cos() + 1.5;
    assert!((roof.top - (241.25 + ridge)).abs() < 1e-6, "{}", roof.top);
    let (lo, hi) = m.height().unwrap();
    assert!(near(lo, -0.625f64.min(0.0)) || lo <= 0.0);
    assert!(near(hi, roof.top));
    // A deeper joist moves everything above it.
    let mut d2 = d.clone();
    d2.items[0].set.insert("joist_d".into(), "14".into());
    let m2 = d2.resolve();
    let roof2 = m2.items.iter().find(|r| r.name == "Main roof").unwrap();
    assert!(near(roof2.top - roof.top, 14.0 - 11.875));
}

#[test]
fn storeys_hold_their_supports_and_reference_walls() {
    let mut d = sample_drawing();
    let m = d.resolve();
    let st = m.storeys(&d);
    let names: Vec<&str> = st.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Main floor", "Deck", "Upper floor", "Main roof"]);
    let deck_r = m.items.iter().find(|r| r.name == "Deck").unwrap();
    assert!(
        (deck_r.top - 12.625).abs() < 1e-6,
        "deck top {}",
        deck_r.top
    );
    let upper = st.iter().find(|s| s.name == "Upper floor").unwrap();
    assert_eq!(upper.supports.len(), 4);
    assert!(upper.reference.is_empty());
    let deck = st.iter().find(|s| s.name == "Deck").unwrap();
    let mut held = deck.supports.clone();
    held.sort();
    assert_eq!(
        held,
        ["b1", "f1", "f2", "p1", "p2"],
        "beam, posts and their footings"
    );
    // Take one lower wall off the load path: it becomes a reference wall.
    let up = d
        .items
        .iter()
        .position(|p| p.name == "Upper floor")
        .unwrap();
    let gone = d.items[up].on.remove(0);
    let m = d.resolve();
    let st = m.storeys(&d);
    let upper = st.iter().find(|s| s.name == "Upper floor").unwrap();
    assert_eq!(upper.supports.len(), 3);
    assert_eq!(upper.reference, vec![gone]);
    let main = st.iter().find(|s| s.name == "Main floor").unwrap();
    assert_eq!(main.on_it.len(), 4);
}

#[test]
fn every_view_draws_and_names_its_nodes() {
    let d = sample_drawing();
    let m = d.resolve();
    let storeys = m.storeys(&d);
    let mut specs = vec![ViewSpec::Iso];
    for f in Face::ALL {
        specs.push(ViewSpec::Elevation {
            face: f,
            structural: false,
        });
    }
    for s in &storeys {
        for disc in [Discipline::Structural, Discipline::Architectural] {
            specs.push(ViewSpec::Plan {
                storey: s.id.clone(),
                discipline: disc,
                reference: true,
            });
        }
    }
    for spec in specs {
        let sh = sheet(&d, &m, &spec).unwrap();
        assert!(!sh.groups.is_empty(), "{spec:?}");
        let svg = to_svg(&sh, Some("a1"));
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(svg.contains("data-node=\""));
    }
    // The roof plan holds the roof and the four walls it bears on.
    let roof = storeys.iter().find(|s| s.name == "Main roof").unwrap();
    let sh = sheet(
        &d,
        &m,
        &ViewSpec::Plan {
            storey: roof.id.clone(),
            discipline: Discipline::Structural,
            reference: false,
        },
    )
    .unwrap();
    let nodes: std::collections::BTreeSet<&str> = sh
        .groups
        .iter()
        .map(|g| g.node.as_str())
        .filter(|n| !n.is_empty())
        .collect();
    assert_eq!(nodes.len(), 5);
}

#[test]
fn a_beam_is_made_of_plies_and_walls_of_parts() {
    let b = beam_lvl().expand(&Default::default()).unwrap();
    let keys: Vec<&str> = b.solids.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(keys, ["Beam / Ply #1", "Beam / Ply #2", "Beam / Ply #3"]);
    assert!(b.solids.iter().all(|s| s.level == Level::Part));
    let w = wall().expand(&Default::default()).unwrap();
    assert!(
        w.solids
            .iter()
            .any(|s| s.key == "Top plates / Upper top plate")
    );
    for i in all() {
        i.check().unwrap_or_else(|e| panic!("{}: {e}", i.key));
    }
}

#[test]
fn bad_input_is_named_not_guessed() {
    let mut f = floor_tji();
    f.pieces[2].size[1] = "W - nope".into();
    let e = f.check().unwrap_err();
    assert!(e.contains("Joists") && e.contains("nope"), "{e}");
    let mut d = Drawing {
        name: "loop".into(),
        items: vec![
            Placed::new("a1", post()).on(&["a2"]),
            Placed::new("a2", post()).on(&["a1"]),
        ],
    };
    let m = d.resolve();
    assert!(m.findings.iter().any(|f| f.contains("loop")));
    d.remove("a2");
    assert!(d.items[0].on.is_empty());
}
