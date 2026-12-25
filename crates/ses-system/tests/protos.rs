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

/// ADR 0189: the lines a sloped member follows are formulas in the library,
/// read inside the outline it was drawn on.
mod sloped {
    use super::*;
    use ses_system::{Body, Made, Upright, Worth, generate, prism, values_in};
    use ses_units::Length;

    fn sized(text: &str) -> Option<(Length, Length)> {
        // `(2) 2x6`: plies side by side.
        if let Some((n, one)) = text.strip_prefix('(').and_then(|t| t.split_once(") ")) {
            let (w, d) = sized(one)?;
            return Some((Length::from_quanta(w.quanta() * n.parse::<i64>().ok()?), d));
        }
        let deep = [("2x4", 7), ("2x6", 11), ("2x10", 0), ("2x12", 0)];
        let d = match deep.iter().find(|(n, _)| text.split(' ').next() == Some(n))? {
            ("2x10", _) => Length::inch_fraction(37, 4),
            ("2x12", _) => Length::inch_fraction(45, 4),
            (_, n) => Length::inch_fraction(*n, 2),
        };
        Some((Length::inch_fraction(3, 2), d))
    }

    fn lay(id: &str, x: f64, y: f64, set: &[(&str, &str)]) -> (Vec<Made>, Vec<String>, f64) {
        let r = builtin_protos().unwrap().resolve(&p(id)).unwrap();
        let l = Length::from_in_f64;
        let flat = Body::new_box(l(x * 12.0), l(y * 12.0), l(1.0));
        let set = set.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let vals = values_in(&r, &set, Some(flat.sizes()));
        for v in &vals {
            assert!(!matches!(v.worth, Worth::Bad(_)), "{id} {}: {:?}", v.name, v.worth);
        }
        let depth = vals.iter().find(|v| v.name == "depth").and_then(|v| v.number()).unwrap();
        let corners = [[0.0, 0.0], [x, 0.0], [x, y], [0.0, y]].map(|p| p.map(|v| l(v * 12.0)));
        let (_, host) = prism(&corners, l(depth)).unwrap();
        let (made, flags) = generate(&r, &vals, &host, &BTreeMap::new(), &sized);
        (made, flags, depth)
    }

    fn of<'a>(m: &'a [Made], maker: &str) -> Vec<&'a Made> {
        m.iter().filter(|m| m.maker == maker).collect()
    }

    fn ends(m: &Made) -> [[f64; 3]; 2] {
        let l = m.line.as_ref().unwrap();
        [l.from, l.to].map(|p| p.map(|v| (v.to_in_f64() * 100.0).round() / 100.0))
    }

    #[test]
    fn a_gable_rises_from_the_eave_to_the_ridge_at_its_pitch() {
        let (m, flags, depth) = lay("roof/gable-trusses", 40.0, 24.0, &[]);
        assert!(flags.is_empty(), "{flags:?}");
        // 6 in 12 over 12 ft is 6 ft, on a 10" heel.
        assert_eq!(depth, 82.0);
        let a = of(&m, "top_chords_a");
        // 40 ft at 24" o.c.: 20, and one at the far end.
        assert_eq!(a.len(), 21);
        assert_eq!(ends(a[1]), [[24.75, -18.0, 1.0], [24.75, 144.0, 82.0]]);
        let b = of(&m, "top_chords_b");
        assert_eq!(ends(b[1]), [[24.75, 306.0, 1.0], [24.75, 144.0, 82.0]]);
        // Cut upright at the ridge, its depth below the roof line.
        let Upright { outline, w, .. } = a[1].upright().unwrap();
        let q = Length::inches(1).quanta() as f64;
        assert!((outline[1][0] - outline[2][0]).abs() < 1.0 && (w / q - 1.5).abs() < 1e-6);
        assert!(((outline[2][1] - outline[1][1]) / q - 3.5 * 1.25_f64.sqrt()).abs() < 0.01);
        assert!((a[1].bounds().1[2].to_in_f64() - 82.0).abs() < 0.01);
    }

    #[test]
    fn the_ridge_runs_the_longer_way_unless_told_otherwise() {
        // Drawn 24 ft by 40 ft: the ridge runs the host's y.
        let (m, _, depth) = lay("roof/gable-trusses", 24.0, 40.0, &[]);
        assert_eq!(depth, 82.0);
        assert_eq!(ends(of(&m, "top_chords_a")[1]), [[-18.0, 24.75, 1.0], [144.0, 24.75, 82.0]]);
        let chord = of(&m, "bottom_chords")[1];
        assert_eq!(chord.body.sizes().map(|l| l.to_in_f64()), [288.0, 1.5, 3.5]);
        assert_eq!(chord.at.map(|l| l.to_in_f64()), [0.0, 24.0, 0.0]);
        let (_, _, tall) = lay("roof/gable-trusses", 24.0, 40.0, &[("along", "shorter")]);
        assert_eq!(tall, 130.0);
        // Turned end for end, a shed's low side is the other one.
        let (m, ..) = lay("roof/shed-rafters", 30.0, 12.0, &[("along", "longer turned")]);
        let [low, high] = ends(of(&m, "rafters")[0]);
        assert!(low[1] == 162.0 && high[1] == -18.0 && low[2] < high[2], "{low:?} {high:?}");
    }

    #[test]
    fn a_hips_rafters_stop_at_the_hips() {
        let (m, flags, depth) = lay("roof/hip-rafters", 40.0, 24.0, &[]);
        assert!(flags.is_empty(), "{flags:?}");
        assert_eq!(depth, 81.0);
        for m in of(&m, "rafters_a") {
            let [_, top] = ends(m);
            let want = top[0].min(480.0 - top[0]).min(143.25);
            assert!((top[1] - want).abs() < 0.02 && (top[2] - 9.0 - want / 2.0).abs() < 0.02, "{top:?}");
        }
        assert_eq!(ends(of(&m, "ridge")[0]), [[144.0, 144.0, 81.0], [336.0, 144.0, 81.0]]);
        assert_eq!(ends(of(&m, "hip_far_b")[0])[1], [336.0, 144.0, 81.0]);
        // A square one comes to a point: no ridge.
        let (m, ..) = lay("roof/hip-rafters", 24.0, 24.0, &[]);
        assert!(of(&m, "ridge").is_empty());
    }

    /// A girder 8 ft in from each end, jacks hung on it, stepped trusses
    /// between, and the corners stick framed.
    #[test]
    fn a_hip_on_trusses_has_a_girder_in_from_each_end() {
        for (x, y, set) in [(48.0, 28.0, vec![]), (47.3, 30.6, vec![("pitch", "5")]), (28.0, 48.0, vec![("girder_in", "7'")])] {
            let (m, flags, depth) = lay("roof/hip-trusses", x, y, &set);
            assert!(flags.is_empty(), "{flags:?}");
            let turned = y > x;
            let (l, w) = (x.max(y) * 12.0, x.min(y) * 12.0);
            let g = if turned { 84.0 } else { 96.0 };
            let slope = (depth - 10.0) / (w / 2.0);
            // Read along the ridge, across it, and up.
            let own = |p: [f64; 3]| if turned { [p[1], p[0], p[2]] } else { p };
            let at = |n: &str| of(&m, n).iter().map(|m| ends(m).map(own)).collect::<Vec<_>>();
            let near = |a: f64, b: f64| (a - b).abs() < 0.03;
            let girders = at("girder_bottom_chords");
            assert_eq!(girders.len(), 2);
            assert!(near(girders[0][0][0], g) && near(girders[1][0][0], l - g), "{girders:?}");
            assert!(near(of(&m, "girder_flat_chords")[0].bounds().1[2].to_in_f64(), 10.0 + g * slope));
            // Nothing pokes out of the roof: every member's top is under the
            // nearest eave's plane.
            for one in m.iter().filter(|m| m.role != "$fascia") {
                for p in one.line.as_ref().map(|l| [l.from, l.to]).into_iter().flatten() {
                    let p = own(p.map(|v| v.to_in_f64()));
                    let from_eave = p[0].min(l - p[0]).min(p[1]).min(w - p[1]);
                    assert!(p[2] <= 10.0 + from_eave * slope + 0.05, "{} {p:?}", one.maker);
                }
            }
            // Trusses no further apart than their spacing, girder to girder,
            // and no two in one place.
            let mut row: Vec<f64> = at("bottom_chords").iter().chain(&girders).map(|e| e[0][0]).collect();
            row.sort_by(f64::total_cmp);
            assert!(row.windows(2).all(|w| w[1] - w[0] > 5.0 && w[1] - w[0] < 24.1), "{row:?}");
            // Those that are clear of the hips come to the ridge.
            let flat = at("flat_chords").len();
            assert_eq!(flat, row.iter().filter(|x| x.min(l - **x) < w / 2.0 - 0.5).count() - 2);
            for end in ["start", "far"] {
                let (jacks, corner) = (at(&format!("jack_tops_{end}")), at(&format!("corner_rafters_{end}")));
                assert!(jacks.len() > 3 && corner.len() >= 6, "{} {}", jacks.len(), corner.len());
                assert!(jacks.iter().all(|j| j[0][1] > g && j[0][1] < w - g));
                let mut row: Vec<f64> = jacks.iter().chain(&corner).map(|e| e[0][1]).collect();
                row.sort_by(f64::total_cmp);
                assert!(row.windows(2).all(|w| near(w[1] - w[0], 24.0)) && near(row[0], w - row[row.len() - 1]), "even about the middle: {row:?}");
                assert_eq!(at(&format!("jack_bottoms_{end}")).len(), jacks.len());
                assert_eq!(at(&format!("corner_joists_{end}")).len(), corner.len());
                // The same corner on both sides.
                assert_eq!(at(&format!("side_rafters_{end}_a")).len(), at("side_rafters_start_b").len());
            }
            assert!(near(at("hip_start_a")[0][1][0], g - 1.5));
        }
    }

    #[test]
    fn an_attic_truss_leaves_the_room_clear() {
        let (m, flags, depth) = lay("roof/gable-attic-trusses", 40.0, 28.0, &[("room_width", "12'"), ("room_height", "8'")]);
        assert!(flags.is_empty(), "{flags:?}");
        assert_eq!(depth, 152.0);
        let (a, b) = (of(&m, "side_walls_a")[1].bounds(), of(&m, "side_walls_b")[1].bounds());
        assert!(((b.0[1] - a.1[1]).to_in_f64() - 144.0).abs() < 0.01, "12 ft between its walls");
        let tie = of(&m, "ceiling_ties")[1];
        assert!((tie.bounds().0[2].to_in_f64() - 9.25 - 96.0).abs() < 0.01, "8 ft over the floor chord");
        // The ceiling ends under the roof line, the same each side.
        let [l, r] = ends(tie);
        assert!((l[1] - (9.25 + 96.0 + 5.5 - 12.0) * 1.2).abs() < 0.02 && (l[1] + r[1] - 336.0).abs() < 0.02, "{l:?} {r:?}");
        // Nothing but the end wall's studs is inside the room.
        let inside = |m: &&Made| {
            let (lo, hi) = m.bounds();
            hi[1].to_in_f64() > 97.0 && lo[1].to_in_f64() < 239.0 && hi[2].to_in_f64() > 10.0 && lo[2].to_in_f64() < 100.0
        };
        let through: Vec<&str> = m.iter().filter(|m| m.line.as_ref().is_some_and(|l| l.from[0].to_in_f64() > 2.0 && l.from[0].to_in_f64() < 478.0)).filter(inside).map(|m| m.maker.as_str()).filter(|m| !m.starts_with("top_chords")).collect();
        assert!(through.is_empty(), "{through:?}");
        // Too high for the roof: no ceiling is drawn.
        let (m, ..) = lay("roof/gable-attic-trusses", 40.0, 28.0, &[("room_height", "12'")]);
        assert!(of(&m, "ceiling_ties").is_empty());
    }
}
