//! The beams and headers of the Bailey house (plan sheet S-2, B2-1 to B2-5,
//! B2-11 and B2-12; the sheet has no B2-6 to B2-10, and its beam schedule is
//! blank). Openings and spans are scaled from S-2 and A-1 (1/4 in. = 1 ft),
//! good to about 0.2 ft, except where a door size is scheduled.
//!
//! Snow and wind come from the shared house (`ses_criteria::examples`), so
//! they follow it when its values change.

use ses_calc::loads::{CaseAmount, TypedLoad};
use ses_criteria::examples::bailey;
use ses_wood::Species;
use ses_wood::beam::{BearsOn, MemberKind, PositionsTo, Support, WoodBeamInput, check_beam};

/// What a beam takes from the criteria sheets, psf and ft.
struct Site {
    values: Vec<(String, f64)>,
}

impl Site {
    fn new() -> Site {
        let c = bailey();
        let values = [ses_criteria::SNOW_ID, ses_criteria::WIND_BUILDING_ID]
            .iter()
            .flat_map(|id| ses_criteria::criteria_work(id, &c).expect("a criteria sheet").expect("the sheet works").pods)
            .flat_map(|p| p.lines)
            .filter_map(|l| Some((l.key, l.value?)))
            .collect();
        Site { values }
    }

    fn get(&self, key: &str) -> f64 {
        self.values.iter().find(|v| v.0 == key).unwrap_or_else(|| panic!("no {key}")).1
    }

    /// Roof dead, balanced snow and roof live load on `width` ft of `roof`.
    fn roof(&self, label: &str, roof: &str, width: f64) -> TypedLoad {
        area(label, width, &[("dead", 15.0), ("snow", self.get(&format!("roof/{roof}/ps"))), ("roof_live", 20.0)])
    }

    /// What unbalanced snow (ASCE 7 7.6.1) adds to the balanced snow at the
    /// outside support of a gable truss: the windward slope loses load and
    /// the leeward one gains the surcharge at the ridge. `a` ft from the
    /// support to the ridge, truss span `l` ft. plf. Never less than nothing:
    /// uniform snow is a case of its own, and governs a support the
    /// unbalanced case puts less on.
    fn unbalanced(&self, roof: &str, a: f64, l: f64) -> f64 {
        let v = |k: &str| self.get(&format!("roof/{roof}/{k}"));
        let (ps, wind, sur, w) = (v("ps"), v("pu_wind"), v("pu_sur"), v("pu_w").min(a));
        let b = l - a;
        let lee = ps * a * (l - a / 2.0) / l + sur * w * (l - a + w / 2.0) / l;
        (lee + wind * b * (b / 2.0) / l - ps * l / 2.0).max(0.0)
    }

    /// The same at the rear wall of the great room, where the truss (span
    /// `l`, ridge `a` from the front) meets the porch end (`porch` ft on):
    /// the rear slope is the leeward one. plf.
    fn unbalanced_rear(&self, a: f64, l: f64, porch: f64) -> f64 {
        let v = |k: &str| self.get(&format!("roof/great/{k}"));
        let (ps, wind, sur, w) = (v("ps"), v("pu_wind"), v("pu_sur"), v("pu_w"));
        let b = l - a;
        let on = w.min(b);
        let past = w - on;
        let truss = wind * a * (a / 2.0) / l + ps * b * (a + b / 2.0) / l + sur * on * (a + on / 2.0) / l;
        let end = ps * porch / 2.0 + sur * past * (porch - past / 2.0) / porch;
        (truss + end - ps * (l + porch) / 2.0).max(0.0)
    }

    /// Drift on a truss line `x` ft from the step, psf.
    fn drift(&self, step: &str, x: f64) -> f64 {
        let (pd, w) = (self.get(&format!("step/{step}/pd")), self.get(&format!("step/{step}/w")));
        pd * (1.0 - x / w).max(0.0)
    }
}

fn area(label: &str, width: f64, cases: &[(&str, f64)]) -> TypedLoad {
    TypedLoad { label: label.into(), width_ft: width, cases: cases.iter().map(|(c, v)| CaseAmount::new(c, *v, "psf")).collect(), ..Default::default() }
}

fn line(label: &str, case: &str, plf: f64) -> TypedLoad {
    TypedLoad { label: label.into(), cases: vec![CaseAmount::new(case, plf, "plf")], ..Default::default() }
}

/// The 12 psf wall between the header and the plate.
fn wall_over(ft: f64) -> TypedLoad {
    area("Wall over", ft, &[("dead", 12.0)])
}

fn header(opening: f64, loads: Vec<TypedLoad>) -> WoodBeamInput {
    let studs = Support { on: BearsOn::JackStuds, species: Species::DougFirLarch, ..Support::default() };
    // 2x6 walls: nothing wider than the studs.
    WoodBeamInput { max_width_in: 5.5, loads, ..WoodBeamInput::simple(opening, studs.clone(), studs) }
}

/// A porch beam, one simple span between 6x6 posts.
fn porch(span: f64, loads: Vec<TypedLoad>) -> WoodBeamInput {
    let post = |x_ft| Support { x_ft, on: BearsOn::Post, length_in: 2.75, ..Support::default() };
    WoodBeamInput { supports: vec![post(0.0), post(span)], positions_to: PositionsTo::Center, max_width_in: 5.5, loads, ..WoodBeamInput::default() }
}

/// Every opening worked, by tag: `(tag, where, input)`, before a section is
/// picked.
fn openings() -> Vec<(&'static str, &'static str, WoodBeamInput)> {
    let s = Site::new();
    // The garage attic trusses: 27.2 ft with a 1 ft eave, and half the 13 ft
    // loft floor (12 + 40 psf) on each side. 10:12 is past the 30.2° where
    // unbalanced snow stops.
    let garage = |over: f64| vec![s.roof("Attic trusses", "garage", 14.6), area("Loft floor", 6.5, &[("dead", 12.0), ("live", 40.0)]), wall_over(over)];
    let master = |over: f64| vec![s.roof("Trusses", "master", 16.25), line("Unbalanced snow", "snow", s.unbalanced("master", 15.25, 30.5)), wall_over(over)];
    // Great room trusses bear on the front wall, the rear wall (24.9 ft
    // apart, the ridge 18.9 ft from the front) and the rear porch beam 12.9
    // ft past it; each length is taken as simply supported.
    let front = |over: f64| {
        vec![
            s.roof("Trusses", "great", 13.45),
            line("Unbalanced snow", "snow", s.unbalanced("great", 18.86, 24.9)),
            s.roof("Porch ledger", "porch", 3.7),
            area("Sliding onto the porch", 3.7, &[("snow", s.get("step/great-porch/sliding_psf"))]),
            wall_over(over),
        ]
    };
    // The low roofs beside the great room, with the drift against it. The
    // trusses run along the step, so the drift is even along a truss and
    // tapers along the wall.
    let beside = |step: &str, roof: &str, width: f64, x: f64, opening: f64| {
        let drift = TypedLoad {
            label: "Drift".into(),
            width_ft: width,
            taper: "load".into(),
            cases: vec![CaseAmount { to: Some(s.drift(step, x + opening)), ..CaseAmount::new("snow", s.drift(step, x), "psf") }],
            from_ft: Some(0.0),
            to_ft: Some(opening),
            ..Default::default()
        };
        vec![s.roof("Trusses", roof, width), drift, s.roof("Porch ledger", "porch", 3.7), wall_over(1.0)]
    };
    let rear = |unbalanced: f64, over: f64| vec![s.roof("Trusses and porch roof", "great", 18.9), line("Unbalanced snow", "snow", unbalanced), wall_over(over)];
    let up = -s.get("wind_building/porch/upE");
    vec![
        ("B2-1", "garage, 4 ft opening at the furnace closet", header(4.0, garage(4.0))),
        ("B2-1", "bedroom 2 front window, 2.5 ft", header(2.5, beside("great-east", "east", 18.0, 2.0, 2.5))),
        ("B2-1", "pantry window, 2.5 ft", header(2.5, beside("great-link", "link", 12.85, 2.7, 2.5))),
        ("B2-1", "great room front windows, 3 ft", header(3.0, front(6.0))),
        ("B2-1", "rear door of the master wing, 3 ft", header(3.0, master(4.0))),
        ("B2-2", "tub alcove, 7 ft", header(7.0, master(3.0))),
        ("B2-2", "front double door, 6 ft", header(6.0, front(6.0))),
        ("B2-3", "kitchen window, 6 ft", header(6.0, rear(s.unbalanced_rear(18.86, 27.7, 10.1), 6.0))),
        ("B2-4", "patio door, 14 ft as scheduled", header(14.0, rear(s.unbalanced_rear(18.86, 24.9, 12.9), 6.0))),
        ("B2-5", "garage door, 18 ft", header(18.0, garage(3.0))),
        ("B2-11", "rear porch beam, longest bay", porch(14.5, vec![s.roof("Porch end of the trusses", "great", 7.65), area("Wind uplift", 7.65, &[("wind", up)])])),
        (
            "B2-12",
            "front porch beam, end bay",
            porch(
                10.67,
                vec![
                    s.roof("Jack trusses", "porch", 5.1),
                    area("Sliding from the great room", 3.7, &[("snow", s.get("step/great-porch/sliding_psf"))]),
                    area("Wind uplift", 5.1, &[("wind", up)]),
                ],
            ),
        ),
        ("B2-12", "side return, 11 ft", porch(11.0, vec![s.roof("Jack trusses", "porch", 5.3), area("Wind uplift", 5.3, &[("wind", up)])])),
    ]
}

/// The section picked for a tag: one size works at every place the plan
/// gives that tag.
fn scheduled(tag: &str, i: WoodBeamInput) -> WoodBeamInput {
    // The plans call for 1.9E Microllam; Weyerhaeuser now lists 2.0E.
    let lvl = |i: WoodBeamInput, depth_in: f64| {
        let mut i = WoodBeamInput { member: MemberKind::Scl, plies: 2.0, scl: "wy-tj-9020-2024/Microllam-2.0E".into(), ply_width_in: 1.75, depth_in, ..i };
        i.own.e = Some(1_900_000.0);
        i.own.why = "the plans call for 1.9E LVL".into();
        i.claim("e");
        i
    };
    let glulam = |i, depth_in| WoodBeamInput { member: MemberKind::Glulam, glulam: "24F-V4".into(), width_in: 3.5, depth_in, ..i };
    let i = match tag {
        "B2-1" => WoodBeamInput { member: MemberKind::Sawn, plies: 2.0, nominal: ses_wood::Nominal::N2x8, ..i },
        "B2-2" | "B2-3" => lvl(i, 9.25),
        "B2-4" => lvl(i, 16.0),
        "B2-5" => lvl(i, 18.0),
        "B2-11" => glulam(i, 12.0),
        "B2-12" => glulam(i, 9.0),
        _ => panic!("{tag} is not on the plan"),
    };
    WoodBeamInput { kept: true, ..i }
}

/// The recorded cases: the place that governs each tag.
pub fn cases() -> Vec<(&'static str, WoodBeamInput)> {
    let mut out: Vec<(&'static str, f64, WoodBeamInput)> = Vec::new();
    for (tag, _, i) in openings() {
        let i = scheduled(tag, i);
        let ratio = check_beam(&i).expect("the beam runs").ratio;
        let name = match tag {
            "B2-1" => "bailey_b2_1",
            "B2-2" => "bailey_b2_2",
            "B2-3" => "bailey_b2_3",
            "B2-4" => "bailey_b2_4",
            "B2-5" => "bailey_b2_5",
            "B2-11" => "bailey_b2_11",
            _ => "bailey_b2_12",
        };
        match out.iter_mut().find(|o| o.0 == name) {
            Some(o) if o.1 >= ratio => {}
            Some(o) => *o = (name, ratio, i),
            None => out.push((name, ratio, i)),
        }
    }
    out.into_iter().map(|(n, _, i)| (n, i)).collect()
}

/// The other way to read S-2: great room trusses that clear-span from the
/// front wall to the rear porch beam (37.8 ft, the ridge at the middle) and
/// do not bear on the back wall. The front wall and the porch beam each
/// carry half; the back wall's headers carry no roof.
fn clear_span() -> Vec<(&'static str, WoodBeamInput)> {
    let s = Site::new();
    let (l, eave) = (37.8, 1.2);
    let unbalanced = || line("Unbalanced snow", "snow", s.unbalanced("great", l / 2.0, l));
    // Porch uplift on the last 12.9 ft and the eave, and the great room's
    // roof uplift with internal pressure on the 24.9 ft inside, each as
    // much of it as reaches the porch beam. End zone values throughout.
    let (porch_ft, inside_ft) = (12.9, 24.9);
    let on_porch = porch_ft * (l - porch_ft / 2.0) / l + eave;
    let on_inside = inside_ft * (inside_ft / 2.0) / l;
    let inside = s.get("wind_building/great/ew/z2E") - s.get("wind_building/great/pi");
    let front = |over: f64| {
        vec![
            s.roof("Trusses", "great", l / 2.0 + 1.0),
            unbalanced(),
            s.roof("Porch ledger", "porch", 3.7),
            area("Sliding onto the porch", 3.7, &[("snow", s.get("step/great-porch/sliding_psf"))]),
            wall_over(over),
        ]
    };
    vec![
        (
            "B2-11",
            porch(
                14.5,
                vec![
                    s.roof("Trusses", "great", l / 2.0 + eave),
                    unbalanced(),
                    area("Porch uplift", on_porch, &[("wind", -s.get("wind_building/porch/upE"))]),
                    area("Roof uplift inside", on_inside, &[("wind", inside)]),
                ],
            ),
        ),
        ("B2-1", header(3.0, front(6.0))),
        ("B2-2", header(6.0, front(6.0))),
        ("B2-3", header(6.0, vec![wall_over(6.0)])),
        ("B2-4", header(14.0, vec![wall_over(6.0)])),
    ]
}

/// Uniform snow and unbalanced snow are two cases, and a beam carries the
/// larger: never less than uniform snow on all it holds up.
#[test]
fn unbalanced_snow_never_takes_uniform_snow_off_a_beam() {
    let s = Site::new();
    assert!(s.unbalanced("great", 18.86, 24.9) >= 0.0 && s.unbalanced("great", 18.9, 37.8) >= 0.0);
    assert!(s.unbalanced("master", 15.25, 30.5) >= 0.0 && s.unbalanced_rear(18.86, 24.9, 12.9) >= 0.0);
    // Clear span: 0.7 x 1.2 x 46 psf on 20.1 ft of truss, half of 14.5 ft.
    let beam = clear_span().into_iter().find(|(tag, _)| *tag == "B2-11").expect("the porch beam").1;
    let snow = check_beam(&beam).expect("the beam runs").reactions.into_iter().find(|r| r.case == "Snow").expect("snow").all[0];
    assert!((snow - 38.64 * 20.1 * 7.25).abs() < 1.0, "{snow}");
}

/// The scheduled porch beam only works when the trusses bear on the back
/// wall. Clear-spanning, it needs the deeper glulam on a full 6x6 post; the
/// wall headers keep their sizes.
#[test]
fn clear_span_trusses_need_a_deeper_porch_beam() {
    use ses_wood::beam::check_beam;
    for (tag, i) in clear_span() {
        let r = check_beam(&scheduled(tag, i)).unwrap();
        assert_eq!(r.passes, tag != "B2-11", "{tag}");
    }
    let mut deep = scheduled("B2-11", clear_span().remove(0).1);
    for s in &mut deep.supports {
        s.length_in = 5.5;
    }
    let shallow = check_beam(&deep).unwrap();
    assert!(!shallow.passes);
    deep.depth_in = 16.5;
    let r = check_beam(&deep).unwrap();
    assert!(r.passes);
}

/// One size per tag, at every place the plan puts it.
#[test]
fn the_schedule_works_at_every_opening() {
    for (tag, at, i) in openings() {
        let r = check_beam(&scheduled(tag, i)).unwrap();
        println!("{tag} | {at} | {} | {:.2} | {} | R {:?} | up {:?} | jacks {:?}",
            r.section.label, r.ratio, r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)).unwrap().name,
            r.bearings.iter().map(|b| b.reaction.round()).collect::<Vec<_>>(),
            r.wind.as_ref().map(|w| w.uplift[0].0.round()), r.bearings[0].jacks);
        assert!(r.passes, "{tag}, {at}: {:?}", r.items);
    }
}
