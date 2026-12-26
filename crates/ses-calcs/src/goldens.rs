//! Golden cases for every shipped method. Recorded in `goldens/`; see
//! `ses_calc::golden` for the rules. Record or re-record with
//! `SES_GOLDEN_UPDATE=1 cargo test -p ses-calcs`.

use std::path::PathBuf;

use serde_json::{Value, json};
use ses_calc::golden::{Case, check};
use ses_criteria::{DesignCriteria, SeismicSnapshot};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("goldens")
}

fn to<T: serde::Serialize>(v: T) -> Value {
    serde_json::to_value(v).unwrap()
}

/// A project in Seismic Design Category D.
fn bailey(out: &mut Vec<Case>) {
    out.push(Case::new("bailey", to(ses_criteria::examples::bailey())));
    out.push(Case::new("bailey_7_16", to(ses_criteria::examples::bailey_2021())));
}

/// The Bailey plans' door and window schedule: mark, width, height, ft.
const BAILEY_OPENINGS: [(&str, f64, f64); 13] = [
    ("Door A", 3.5, 8.0),
    ("Door B, C", 3.0, 80.0 / 12.0),
    ("Door D, slider", 8.0, 8.0),
    ("Door E, pano slider", 14.0, 8.0),
    ("Door Q, garage", 10.0, 9.0),
    ("Window 1", 2.0, 7.0),
    ("Window 2", 2.5, 4.5),
    ("Window 3", 3.0, 4.5),
    ("Window 4", 2.0, 4.0),
    ("Window 5", 4.0, 4.0),
    ("Window 6", 4.0, 4.5),
    ("Window 7", 4.0, 4.5),
    ("Window 8", 4.0, 5.0),
];

fn sdc_d() -> Value {
    let mut c = DesignCriteria::default();
    c.seismic = Some(SeismicSnapshot {
        ss: 1.5,
        s1: 0.6,
        sds: 1.0,
        sd1: 0.6,
        sms: 1.5,
        sm1: 0.9,
        sdc: "D".into(),
        pgam: 0.6,
        tl: 8.0,
        ts: 0.6,
        t0: 0.12,
        request_url: String::new(),
        response_date: String::new(),
        typed: None,
    });
    to(c)
}

pub(crate) fn cases(id: &str, blank: Value) -> Vec<Case> {
    let criteria = to(DesignCriteria::default());
    let mut out = vec![Case::new("blank", blank).bind("criteria", criteria.clone())];
    match id {
        "retaining_wall" => {
            use calc_retaining_wall::{BaseFixity, Inputs, LateralMode, LoadKind, LoadLine, LoadPlace, Loads};
            out.push(
                Case::new("propped", to(Inputs::default().with_optimized_sizes()))
                    .bind("criteria", criteria.clone()),
            );
            out.push(
                Case::new(
                    "cantilever_sdc_d",
                    to(Inputs::cantilever_example().with_optimized_sizes()),
                )
                .bind("criteria", sdc_d()),
            );
            // A normal basement wall with the engineer's 3 ft footing (aj, 2026-12-09).
            let mut b = Inputs::default();
            b.wall.height = 10.0;
            b.wall.backfill = 9.5;
            b.wall.thickness = 8.0;
            b.wall.base = BaseFixity::Pinned;
            b.wall.fc = 2500.0;
            b.soil.gamma = 110.0;
            b.soil.q_allow = 1500.0;
            b.soil.lateral = LateralMode::EquivalentFluid;
            b.soil.efp = 40.0;
            b.loads = Loads {
                lines: vec![
                    LoadLine::new("Surcharge", LoadKind::Live, LoadPlace::Backfill, 40.0),
                    LoadLine::new("Roof and floor", LoadKind::Dead, LoadPlace::WallTop, 594.0),
                    LoadLine::new("Floor", LoadKind::Live, LoadPlace::WallTop, 480.0),
                ],
            };
            b.footing.width = 3.0;
            b.footing.thickness = 12.0;
            b.footing.heel = 14.0;
            out.push(Case::new("basement_3ft_footing", to(b.clone())).bind("criteria", criteria.clone()));
            // The engineer's own numbers in both kinds of wall.
            let mut own = Inputs::cantilever_example().with_optimized_sizes();
            own.own.k = Some(0.4);
            own.own.f_h = Some(1.7);
            own.own.rho_h = Some(0.004);
            own.own.ldh = Some(9.0);
            own.own.why = "report letter of 3 March; watertight wall".into();
            out.push(Case::new("cantilever_own_values", to(own)).bind("criteria", criteria.clone()));
            b.own.deflection = Some(360.0);
            b.own.lambda = Some(0.85);
            b.own.phi_v = Some(0.7);
            b.own.why = "tile finish; sand-lightweight mix".into();
            out.push(Case::new("basement_own_values", to(b)).bind("criteria", criteria.clone()));
            // Bailey residence, foundation wall table on SD1 with the F18
            // footing (18 x 10 in.). The table gives no bar size (#4 taken)
            // and the notes no soil class (SM taken). Grade is 6 in. below the
            // top of the wall. The roof of the garage bears on it: 14.8 ft of
            // tributary width; the snow is the shared example's flat roof load.
            use calc_retaining_wall::{Curtain, WallType, rebar::Bar};
            let site = ses_criteria::examples::bailey().snow;
            let pf = 0.7 * site.snow_ce * site.snow_ct * site.snow_is * site.ground_snow_psf;
            let snow = (pf * 14.8).round();
            let bailey = |kind: WallType, height: f64, thickness: f64, spacing: f64| {
                let mut i = Inputs::default();
                i.set_kind(kind);
                i.meta.project = "Bailey residence".into();
                i.wall.height = height;
                i.wall.backfill = height - 0.5;
                i.wall.thickness = thickness;
                i.wall.fc = 3000.0;
                i.wall.cover_inside = 1.5;
                i.wall.cover_outside = 1.5;
                i.soil.lateral = LateralMode::IbcTable;
                i.soil.q_allow = 1500.0;
                i.loads = Loads {
                    lines: vec![
                        LoadLine::new("Roof", LoadKind::Dead, LoadPlace::WallTop, 222.0),
                        LoadLine::new("Wall above", LoadKind::Dead, LoadPlace::WallTop, 120.0),
                        LoadLine::new("Roof live", LoadKind::RoofLive, LoadPlace::WallTop, 296.0),
                        LoadLine::new("Snow", LoadKind::Snow, LoadPlace::WallTop, snow),
                    ],
                };
                i.footing.width = 1.5;
                i.footing.thickness = 10.0;
                i.footing.heel = (18.0 - thickness) / 2.0;
                i.footing.gross_bearing = false;
                i.design.curtain = Some(Curtain::Center);
                i.design.utah_table = true;
                i.design.overrides.stem_soil.bar = Some(Bar::N4);
                i.design.overrides.stem_soil.spacing = Some(spacing);
                i.design.overrides.horiz.bar = Some(Bar::N4);
                i.design.overrides.horiz.spacing = Some(12.0);
                i.own.b_min = Some(18.0);
                i.own.proj_min = Some(5.0);
                i.own.why = "18 in. footing as drawn".into();
                i
            };
            let mut short = bailey(WallType::Cantilever, 4.0, 6.0, 24.0);
            short.own.h_min = Some(6.0);
            out.push(Case::new("bailey_4ft_free", to(short)).bind("criteria", to(ses_criteria::examples::bailey())));
            // The 4 ft wall at the 8 in. default, soil to its top, held by the
            // slab: 18 in. bars, since 24 in. is past the ACI limit.
            let mut eight = bailey(WallType::Propped, 4.0, 8.0, 18.0);
            eight.wall.backfill = 4.0;
            out.push(Case::new("bailey_4ft_held_8in", to(eight)).bind("criteria", to(ses_criteria::examples::bailey())));
            // The same wall free, with soil to its top on both sides (aj,
            // 2026-12-25: "Soil on both sides").
            let mut both = bailey(WallType::Cantilever, 4.0, 8.0, 18.0);
            both.wall.backfill = 4.0;
            both.cant.toe_soil = 4.0;
            both.cant.both_sides = true;
            out.push(Case::new("bailey_4ft_both_sides", to(both)).bind("criteria", to(ses_criteria::examples::bailey())));
            out.push(Case::new("bailey_6ft_held", to(bailey(WallType::Propped, 6.0, 8.0, 18.0))).bind("criteria", to(ses_criteria::examples::bailey())));
        }
        "floor_joist" => {
            use calc_members::joist::{FloorJoistInput, JoistKind};
            use ses_wood::beam::BearsOn;
            // Rickert main floor: 11 7/8" TJI at 16 in over the 17'-1 1/4" bay.
            let mut tji = FloorJoistInput { kind: JoistKind::IJoist, ..Default::default() };
            for e in &mut tji.beam.supports {
                e.length_in = 1.75;
            }
            tji.beam.supports[1].x_ft = 17.0 + 1.25 / 12.0 - 1.75 / 12.0;
            out.push(Case::new("tji_rickert_bay", to(tji.clone())));
            // Bailey loft, 13'-0" clear, 12 + 40 psf. The plans carry it on
            // attic trusses; this is the same floor in 2x10 joists.
            let loft = FloorJoistInput::default();
            out.push(Case::new("bailey_loft", to(loft.clone())).bind("criteria", criteria.clone()));
            // The same loft at the trusses' 24 in, in I-joists.
            let mut wide = FloorJoistInput { kind: JoistKind::IJoist, ijoist: "tji210-1178".into(), ..loft.clone() };
            wide.beam.spacing_in = Some(24.0);
            out.push(Case::new("bailey_loft_24_tji", to(wide)));
            // LSL joists over a bearing wall, with a wall across one span.
            let mut lsl = loft.clone();
            lsl.kind = JoistKind::Scl;
            lsl.beam.scl = ses_wood::beam::products::first_of("LSL").expect("an LSL").key.clone();
            lsl.beam.ply_width_in = 1.75;
            lsl.beam.depth_in = 9.5;
            lsl.beam.supports.push(lsl.beam.supports[1].clone());
            lsl.beam.supports[2].x_ft = 24.0;
            lsl.beam.loads.push(ses_calc::loads::TypedLoad {
                label: "Wall across the joists, 90 plf".into(),
                x_ft: Some(5.0),
                cases: vec![ses_calc::loads::CaseAmount::new("dead", 120.0, "lb")],
                ..Default::default()
            });
            out.push(Case::new("lsl_two_spans", to(lsl)));
            // I-joists hung from a flush beam, own weight added, tight live limit.
            let mut hung = tji;
            hung.beam.supports[1].on = BearsOn::Hanger;
            hung.beam.supports[1].length_in = 2.0;
            hung.beam.self_weight = true;
            hung.beam.live_limit = 480.0;
            out.push(Case::new("tji_hung_from_beam", to(hung)));
        }
        "concrete.beam" => {
            use ses_concrete::{Bar, ConcreteBeamInput};
            // StructurePoint / Chaallal, 25 ft simple span. d is set so the
            // section lands on the printed 17.56 in.
            let mut beam = ConcreteBeamInput {
                span_ft: 25.0,
                lintel: false,
                b_in: 12.0,
                h_in: 20.0,
                bar: Bar::N9,
                bar_count: 3.0,
                stirrup: Bar::N3,
                stirrup_legs: 2.0,
                stirrup_spacing_in: 8.0,
                fc: 4_350.0,
                fy: 60_000.0,
                dead_plf: 820.0,
                live_plf: 1_000.0,
                ..ConcreteBeamInput::default()
            };
            beam.cover_in = 20.0 - 17.56 - 0.375 - Bar::N9.dia() / 2.0;
            out.push(Case::new("simply_supported", to(beam)));
            // CMHA TEK 17-02A basement lintel, current strength factors.
            out.push(Case::new(
                "basement_lintel",
                to(ConcreteBeamInput {
                    span_ft: 101.9 / 12.0,
                    lintel: true,
                    bearing_in: 0.0,
                    b_in: 7.625,
                    h_in: 7.625,
                    cover_in: 1.5,
                    bar: Bar::N4,
                    bar_count: 2.0,
                    stirrup_legs: 0.0,
                    stirrup_spacing_in: 0.0,
                    fc: 4_000.0,
                    fy: 60_000.0,
                    dead_plf: 125.0,
                    live_plf: 300.0,
                    wall_above_in: 16.0,
                    wall_psf: 0.0,
                    self_weight_plf: 61.0,
                    running_bond: true,
                    bearing_held: true,
                    control_joint: false,
                    jambs_take_thrust: true,
                    ..ConcreteBeamInput::default()
                }),
            ));
            // The engineer's own values (2026-12-23): a wide shallow beam of
            // sand-lightweight concrete with no stirrups, then one with
            // stirrups of another steel and every worked property typed.
            use ses_concrete::beam::own::OwnValues;
            out.push(Case::new(
                "lightweight_with_own_factors",
                to(ConcreteBeamInput {
                    b_in: 36.0,
                    stirrup_spacing_in: 0.0,
                    dead_plf: 200.0,
                    live_plf: 200.0,
                    own_weight: true,
                    own: OwnValues {
                        lambda: Some(0.85),
                        lambda_s: Some(0.8),
                        wc_pcf: Some(115.0),
                        phi_v: Some(0.6),
                        phi_m: Some(0.85),
                        beta1: Some(0.8),
                        xi: Some(1.4),
                        rho_prime: Some(0.004),
                        sustained: Some(0.25),
                        deflection: Some(480.0),
                        why: "Sand-lightweight mix 4L".into(),
                        ..OwnValues::default()
                    },
                    ..ConcreteBeamInput::default()
                }),
            ));
            out.push(Case::new(
                "beam_with_own_section_and_limits",
                to(ConcreteBeamInput {
                    own: OwnValues {
                        d_in: Some(19.5),
                        fyt: Some(40_000.0),
                        x_in: Some(0.0),
                        ec: Some(3_200_000.0),
                        fr: Some(320.0),
                        as_min: Some(0.6),
                        et_min: Some(0.005),
                        deep: Some(5.0),
                        ..OwnValues::default()
                    },
                    ..ConcreteBeamInput::default()
                }),
            ));
        }
        "wood.beam" => {
            // The Bailey house, S-2: the place that governs each beam tag.
            for (name, i) in crate::bailey_beams::cases() {
                out.push(Case::new(name, to(i)).bind("criteria", to(ses_criteria::examples::bailey())));
            }
            use ses_calc::loads::{CaseAmount, TypedLoad};
            use ses_wood::beam::{BearsOn, MemberKind, PositionsTo, Support, TotalBasis, WoodBeamInput};
            let rows = |label: &str, width: f64, unit: &str, cases: &[(&str, f64)]| TypedLoad {
                label: label.into(),
                width_ft: width,
                cases: cases.iter().map(|(c, v)| CaseAmount::new(c, *v, unit)).collect(),
                ..TypedLoad::default()
            };
            let studs = |n: f64, species| Support { on: BearsOn::JackStuds, studs: n, species, ..Support::default() };
            let hard = |len: f64| Support { on: BearsOn::Hard, length_in: len, ..Support::default() };
            // The 2026-12-12 default header: 7 ft floor, 14 ft roof, a wall.
            let header_loads = || {
                vec![
                    rows("Floor", 7.0, "psf", &[("dead", 15.0), ("live", 40.0)]),
                    rows("Roof", 14.0, "psf", &[("dead", 15.0), ("snow", 30.0), ("roof_live", 20.0)]),
                    rows("Wall", 0.0, "plf", &[("dead", 100.0)]),
                ]
            };
            let spf2 = studs(2.0, ses_wood::Species::Spf);
            // A 16 ft LVL floor girder with a post from the floor above,
            // top edge braced only at the post (aj, 2026-12-12): 15'-7 1/2"
            // opening on three DF-L jack studs each end.
            let girder = |scl: &str| WoodBeamInput {
                member: MemberKind::Scl,
                kept: true,
                plies: 3.0,
                scl: scl.into(),
                ply_width_in: 1.75,
                depth_in: 16.0,
                unbraced_ft: 8.0,
                loads: vec![
                    rows("Floor", 14.0, "psf", &[("dead", 15.0), ("live", 40.0)]),
                    TypedLoad { x_ft: Some(8.0), ..rows("P1", 0.0, "lb", &[("dead", 1200.0), ("live", 1600.0), ("snow", 2000.0)]) },
                ],
                total_basis: TotalBasis::Creep,
                ..WoodBeamInput::simple(16.0 - 4.5 / 12.0, studs(3.0, ses_wood::Species::DougFirLarch), studs(3.0, ses_wood::Species::DougFirLarch))
            };
            out.push(Case::new("lvl_girder_with_post", to(girder("lvl-2.0e-2600"))));
            // The same girder in each maker's LVL from the code library
            // (true E plus shear deflection), 2026-12-14.
            for (name, key) in [("microllam_girder_with_post", "wy-tj-9020-2024/Microllam-2.0E"), ("versalam_girder_with_post", "boise-esr-1040-2023/VL-2.0-3100")] {
                out.push(Case::new(name, to(girder(key))));
            }
            let header = |opening: f64| WoodBeamInput { kept: true, loads: header_loads(), ..WoodBeamInput::simple(opening, spf2.clone(), spf2.clone()) };
            // A (3) 2x10 Southern Pine No.2 header (Table 4B, values by width).
            out.push(Case::new(
                "southern_pine_header",
                to(WoodBeamInput { species: ses_wood::Species::SouthernPine, nominal: ses_wood::Nominal::N2x10, plies: 3.0, ..header(7.75) }),
            ));
            // A (2) 2x12 MSR 2400f-2.0E header (Table 4C).
            out.push(Case::new(
                "msr_header",
                to(WoodBeamInput { grading: ses_wood::lumber::Grading::Msr, msr: "2400f-2.0E".into(), ..header(8.75) }),
            ));
            // A 6x12 DF-L No.1 beam (Table 4D beams and stringers), 12 ft
            // centre to centre on 3 in of steel or concrete.
            out.push(Case::new(
                "timber_6x12_beam",
                to(WoodBeamInput { member: MemberKind::Timber, timber: "6x12".into(), grade: ses_wood::Grade::No1, supports: WoodBeamInput::simple(11.75, hard(3.0), hard(3.0)).supports, ..header(11.75) }),
            ));
            // A 20 ft glulam ridge under snow, wet service.
            out.push(Case::new(
                "glulam_ridge_snow_wet",
                to(WoodBeamInput {
                    member: MemberKind::Glulam,
                    kept: true,
                    glulam: "24F-V4".into(),
                    width_in: 5.5,
                    depth_in: 16.5,
                    wet: true,
                    loads: vec![rows("Roof", 16.0, "psf", &[("dead", 15.0), ("snow", 35.0), ("roof_live", 20.0)])],
                    live_limit: 240.0,
                    total_limit: 180.0,
                    ..WoodBeamInput::simple(20.0 - 5.5 / 12.0, hard(5.5), hard(5.5))
                }),
            ));
            // A 6 ft door header beside a 4x6 post, and a hanger at the other
            // end: the opening, the bearing and the length (2026-12-15).
            out.push(Case::new(
                "header_on_studs_and_hanger",
                to(WoodBeamInput {
                    kept: true,
                    loads: {
                        let mut l = header_loads();
                        l.push(TypedLoad { from_ft: Some(1.0), to_ft: Some(3.0), ..rows("Deck ledger", 0.0, "plf", &[("dead", 60.0), ("live", 160.0)]) });
                        l.push(rows("Wind", 0.0, "plf", &[("wind", 80.0)]));
                        l
                    },
                    ..WoodBeamInput::simple(
                        6.0,
                        Support { on: BearsOn::JackStuds, studs: 0.0, ..Support::default() },
                        Support { on: BearsOn::Hanger, length_in: 3.0, ..Support::default() },
                    )
                }),
            ));
            // The engineer's own values (2026-12-23): a header in snow that
            // stays all winter, a factor for each kind of box.
            {
                use ses_wood::beam::own::OwnValues;
                let why = || "Snow stays all winter at 7,000 ft".to_string();
                let mut own = WoodBeamInput {
                    unbraced_ft: 6.25,
                    temperature: ses_wood::beam::Temperature::To125,
                    shear_at_d: false,
                    own: OwnValues { cd_snow: Some(1.0), ct_e: Some(1.0), cb: Some(1.1), other_fb: Some(0.95), other_fv: Some(0.9), fb: Some(1000.0), cr: Some(1.15), cf: Some(1.05), le_ft: Some(10.0), why: why(), ..OwnValues::default() },
                    ..header(6.0)
                };
                for (name, ..) in OwnValues::FIELDS {
                    own.claim(name);
                }
                out.push(Case::new("header_with_own_factors", to(own)));
                // Every edge and span choice on a beam of two spans.
                let mut two = WoodBeamInput {
                    supports: [0.0, 12.0, 20.0].map(|x| Support { x_ft: x, ..hard(5.5) }).to_vec(),
                    positions_to: PositionsTo::Center,
                    overhang_right_ft: 2.0,
                    plies: 4.0,
                    nominal: ses_wood::Nominal::N2x12,
                    pattern_live: false,
                    pattern_snow: false,
                    overhang_limit: 1.0,
                    own: OwnValues { fb_neg: Some(800.0), cl: Some(1.0), cl_bottom: Some(0.9), b_in: Some(5.75), density_pcf: Some(50.0), g_shear: Some(100_000.0), ..OwnValues::default() },
                    ..header(12.0)
                };
                for (name, ..) in OwnValues::FIELDS {
                    two.claim(name);
                }
                out.push(Case::new("two_spans_with_own_factors", to(two)));
            }
            // Tapered loads (2026-12-22): a header under a hip (its load
            // width runs out), drifted snow against a wall, and a gable
            // wall that rises and falls.
            out.push(Case::new(
                "header_under_a_hip_and_a_gable",
                to(WoodBeamInput {
                    kept: true,
                    plies: 3.0,
                    nominal: ses_wood::Nominal::N2x12,
                    loads: vec![
                        TypedLoad { taper: "width".into(), width_to_ft: Some(0.0), ..rows("Hip", 9.0, "psf", &[("dead", 15.0), ("snow", 30.0)]) },
                        TypedLoad { taper: "load".into(), to_ft: Some(5.0), cases: vec![CaseAmount { to: Some(0.0), ..CaseAmount::new("snow", 40.0, "psf") }], ..rows("Drift", 3.0, "psf", &[]) },
                        TypedLoad { taper: "load".into(), from_ft: Some(0.0), to_ft: Some(4.0), cases: vec![CaseAmount { to: Some(60.0), ..CaseAmount::new("dead", 0.0, "plf") }], ..rows("Gable", 0.0, "plf", &[]) },
                        TypedLoad { taper: "load".into(), from_ft: Some(4.0), to_ft: Some(8.0), cases: vec![CaseAmount { to: Some(0.0), ..CaseAmount::new("dead", 60.0, "plf") }], ..rows("Gable", 0.0, "plf", &[]) },
                    ],
                    ..WoodBeamInput::simple(8.0, spf2.clone(), spf2.clone())
                }),
            ));
            // A dropped floor girder over two posts, unequal spans, with an
            // overhang that carries a deck: a table of three supports
            // (2026-12-22). Positions are centre to centre.
            let post = |x: f64, d: f64| Support { x_ft: x, on: BearsOn::Post, length_in: d, ..Support::default() };
            out.push(Case::new(
                "three_supports_and_an_overhang",
                to(WoodBeamInput {
                    supports: vec![Support { x_ft: 0.0, ..hard(3.5) }, post(14.0, 5.5), Support { label: "Grid 3".into(), ..post(24.0, 5.5) }],
                    positions_to: PositionsTo::Center,
                    overhang_right_ft: 4.0,
                    member: MemberKind::Scl,
                    kept: true,
                    plies: 3.0,
                    ply_width_in: 1.75,
                    depth_in: 11.875,
                    scl: "wy-tj-9020-2024/Microllam-2.0E".into(),
                    loads: vec![
                        TypedLoad { from_ft: Some(0.0), to_ft: Some(24.0), ..rows("Floor", 10.0, "psf", &[("dead", 15.0), ("live", 40.0)]) },
                        TypedLoad { from_ft: Some(24.0), to_ft: Some(28.0), ..rows("Deck", 6.0, "psf", &[("dead", 10.0), ("live", 60.0), ("snow", 30.0)]) },
                        TypedLoad { x_ft: Some(5.0), ..rows("Post above", 0.0, "lb", &[("dead", 600.0), ("snow", 1500.0)]) },
                    ],
                    ..WoodBeamInput::default()
                }),
            ));
            // A two-span glulam under snow: partial loading (ASCE 7 7.5) and
            // the unbalanced layup over the middle support.
            out.push(Case::new(
                "two_span_glulam_snow",
                to(WoodBeamInput {
                    supports: vec![studs(0.0, ses_wood::Species::Spf), post(15.5, 5.5), Support { x_ft: 32.0, ..studs(0.0, ses_wood::Species::Spf) }],
                    member: MemberKind::Glulam,
                    kept: true,
                    glulam: "24F-V4".into(),
                    width_in: 5.5,
                    depth_in: 13.5,
                    bottom_unbraced_ft: Some(4.0),
                    loads: vec![rows("Roof", 14.0, "psf", &[("dead", 18.0), ("snow", 40.0), ("roof_live", 20.0)])],
                    live_limit: 240.0,
                    total_limit: 180.0,
                    ..WoodBeamInput::default()
                }),
            ));
        }
        "wood.column" => {
            use ses_check::{CaseLoad, CaseLoads, LoadCase};
            use ses_wood::column::{Base, ColumnKind, Ends, Ply, Post, WoodColumnInput};
            // A (3) 2x6 trimmer pack in a sheathed wall under a header's
            // reaction, as a force flow delivers it.
            out.push(Case::new(
                "built_up_trimmer_from_flow",
                to(WoodColumnInput {
                    height_ft: 9.0,
                    sheathed: true,
                    kind: ColumnKind::BuiltUp,
                    plies: 3.0,
                    ply: Ply::P2x6,
                    base: Base::SpfPlate,
                    loads: CaseLoads::new(vec![
                        CaseLoad::new(LoadCase::Dead, 2_400.0, 0.0, 0.0),
                        CaseLoad::new(LoadCase::Live, 2_800.0, 0.0, 0.0),
                        CaseLoad::new(LoadCase::Snow, 3_100.0, 0.0, 0.0),
                    ]),
                    areas: vec![],
                    ..WoodColumnInput::default()
                }),
            ));
            // A 12 ft 6x6 porch post with a beam on one side of its cap and
            // wind on its face, on a concrete pier.
            out.push(Case::new(
                "timber_post_eccentric_wind",
                to(WoodColumnInput {
                    height_ft: 12.0,
                    ends: Ends::Pinned,
                    kind: ColumnKind::Sawn,
                    post: Post::P6x6,
                    ecc_in: 2.0,
                    wind_psf: 30.0,
                    wind_width_ft: 2.0,
                    ..WoodColumnInput::default()
                }),
            ));
            // The engineer's own values (2026-12-23): a built-up post with
            // most of its boxes typed in, and one with CP and CL set.
            {
                use ses_wood::column::own::OwnValues;
                let mut own = WoodColumnInput {
                    kind: ColumnKind::BuiltUp,
                    base: Base::SpfPlate,
                    ecc_in: 1.0,
                    ecc_share: 0.5,
                    temperature: ses_wood::own::Temperature::To125,
                    own: OwnValues { cd_snow: Some(1.0), ct_e: Some(1.0), other_fc: Some(0.9), other_fb: Some(1.15), fc: Some(1300.0), e_min: Some(500_000.0), kf: Some(0.75), c: Some(0.85), cb: Some(1.1), d_in: Some(5.4), why: "Tested on site".into(), ..OwnValues::default() },
                    ..WoodColumnInput::default()
                };
                let mut held = WoodColumnInput { ecc_in: 1.0, wind_psf: 25.0, wind_width_ft: 3.0, own: OwnValues { cp: Some(0.8), cl: Some(0.95), cd_wind: Some(1.33), ..OwnValues::default() }, ..WoodColumnInput::default() };
                for (name, ..) in OwnValues::FIELDS {
                    own.claim(name);
                    held.claim(name);
                }
                out.push(Case::new("built_up_with_own_factors", to(own)));
                out.push(Case::new("post_with_own_cp_and_cl", to(held)));
            }
            // A Weyerhaeuser Parallam 1.8E column, 5 1/4 x 5 1/4, 14 ft.
            out.push(Case::new(
                "parallam_column",
                to(WoodColumnInput {
                    height_ft: 14.0,
                    kind: ColumnKind::Scl,
                    scl: "wy-tj-9020-2024/Parallam-1.8E".into(),
                    width_in: 5.25,
                    depth_in: 5.25,
                    ..WoodColumnInput::default()
                }),
            ));
            // A Southern Pine 6x6 No.2 post (Table 4D, wet or dry), wet.
            out.push(Case::new(
                "southern_pine_6x6_wet",
                to(WoodColumnInput { kind: ColumnKind::Sawn, post: Post::P6x6, species: ses_wood::Species::SouthernPine, wet: true, ..WoodColumnInput::default() }),
            ));
            // A (3) 2x4 pack standing free: the depth is the slenderer way,
            // and the plies' slip (Kf) still makes the other way govern.
            out.push(Case::new(
                "free_built_up_2x4",
                to(WoodColumnInput { kind: ColumnKind::BuiltUp, plies: 3.0, ply: Ply::P2x4, ..WoodColumnInput::default() }),
            ));
            // The 6x6 DF-L No.2 posts of the Bailey house (S-1, S-2). Snow is
            // read from its criteria, so it follows them. Wind lift is the
            // net uplift of an open porch roof on the wind sheet, 37.7 psf,
            // the same the porch beams B2-11 and B2-12 carry.
            {
                use ses_calc::loads::{CaseAmount, TypedLoad};
                use ses_criteria::examples::{bailey, bailey_2021};
                let of = |c: &DesignCriteria, key: &str| {
                    let w = ses_criteria::criteria_work(ses_criteria::SNOW_ID, c).expect("a criteria sheet").expect("the snow sheet works");
                    w.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key).and_then(|l| l.value).unwrap_or_else(|| panic!("no {key}"))
                };
                let row = |label: &str, width: f64, depth: f64, cases: &[(&str, f64)]| TypedLoad {
                    width_ft: width,
                    height_ft: Some(depth),
                    cases: cases.iter().map(|(k, v)| CaseAmount::new(k, (v * 100.0_f64).round() / 100.0, "psf")).collect(),
                    ..TypedLoad::entered(label)
                };
                let post = |height_ft: f64, areas: Vec<TypedLoad>| WoodColumnInput { height_ft, kind: ColumnKind::Sawn, post: Post::P6x6, areas, ..WoodColumnInput::default() };
                let (now, plans) = (bailey(), bailey_2021());
                // The second front post: 10'-8" and 9'-9" beams. The jack
                // trusses reach from the wall over the beam at 7'-0" to the
                // eave at 8.4 ft: 8.4² / (2 × 7.0) on the beam.
                let porch = |width: f64| {
                    vec![
                        row("Porch roof", width, 5.04, &[("dead", 15.0), ("roof_live", 20.0), ("snow", of(&now, "roof/porch/ps"))]),
                        row("Snow sliding off the great room", width, 5.04, &[("snow", of(&now, "step/great-porch/sliding_psf"))]),
                        row("Wind lift, open porch roof", width, 5.04, &[("wind", -37.7)]),
                    ]
                };
                out.push(Case::new("bailey_front_porch_post", to(post(9.0, porch(10.21)))).bind("criteria", to(&now)));
                // The corner: half of the 10'-8" beam and half of the 11 ft
                // side return, each on its own half of the cap (d/6 off both
                // ways).
                out.push(Case::new("bailey_porch_corner_post", to(WoodColumnInput { ecc_in: 0.92, ecc_weak_in: 0.92, ..post(9.0, porch(10.83)) })).bind("criteria", to(&now)));
                // The third patio post: 11'-11 1/2" and 14'-5 1/2" beams, 13 ft
                // under a 14 ft plate. The great room trusses bear on the back
                // wall 13'-6 1/2" in, or span clear to the front wall.
                let patio = |c: &DesignCriteria, depth: f64, lift: bool| {
                    let mut out = vec![row("Great room roof", 13.21, depth, &[("dead", 15.0), ("roof_live", 20.0), ("snow", of(c, "roof/great/ps"))])];
                    if lift {
                        out.push(row("Wind lift, open porch roof", 13.21, depth, &[("wind", -37.7)]));
                    }
                    out
                };
                out.push(Case::new("bailey_patio_post", to(WoodColumnInput { post_base: "ABU66Z".into(), ..post(13.0, patio(&now, 7.97, true)) })).bind("criteria", to(&now)));
                out.push(Case::new("bailey_patio_post_clear_span_trusses", to(post(13.0, patio(&now, 20.05, true)))).bind("criteria", to(&now)));
                out.push(Case::new("bailey_patio_post_clear_span_trusses_2021", to(WoodColumnInput { asce7: "asce-7-16".into(), ..post(13.0, patio(&plans, 20.05, false)) })).bind("criteria", to(&plans)));
            }
        }
        "foundation" => {
            use calc_members::foundation::{FootingInput, FootingKind, Support, WallPoint};
            use ses_calc::loads::{CaseAmount, TypedLoad};
            use ses_concrete::Bar;
            use ses_concrete::footing::own::OwnValues;
            let load = |label: &str, unit: &str, cases: &[(&str, f64)]| {
                let mut t = TypedLoad::entered(label);
                t.cases = cases.iter().map(|(c, v)| CaseAmount::new(*c, *v, unit)).collect();
                t
            };
            // Bailey's roof on a footing: dead from the plans, snow from the
            // shared example on its own edition, never typed.
            let roof = |c: &DesignCriteria, width: f64, length: Option<f64>| {
                let sheet = ses_criteria::criteria_work(ses_criteria::SNOW_ID, c).expect("a criteria sheet").expect("the sheet works");
                let ps = sheet.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == "roof/great/ps").and_then(|l| l.value).expect("Bailey's great room roof");
                let dead = c.surfaces.iter().find(|s| s.id == "roof").expect("a roof").dead_psf;
                let mut t = load("Truss roof", "psf", &[("dead", dead), ("snow", ps)]);
                t.width_ft = width;
                t.height_ft = length;
                t
            };
            let site = |c: &DesignCriteria| FootingInput {
                allowable_pressure_psf: c.materials.soil_bearing_psf,
                fc: c.materials.concrete_fc_psi,
                frost_in: c.soil.frost_depth_in.expect("Bailey's frost depth"),
                sds: Some(c.motion().values.expect("Bailey's seismic").sds),
                stem_ft: 26.0 / 12.0,
                areas: vec![],
                ..FootingInput::default()
            };
            for (s24, s24_clear, f18_name, main, c) in [
                ("bailey_s24_2024", "bailey_s24_clear_span_2024", "bailey_f18_2024", true, ses_criteria::examples::bailey()),
                ("bailey_s24_2021", "bailey_s24_clear_span_2021", "bailey_f18_2021", false, ses_criteria::examples::bailey_2021()),
            ] {
                let wall = c.surfaces.iter().find(|s| s.id == "wall").expect("a wall").dead_psf;
                // S24: 24 x 24 x 10 in, (3) #4 each way, under the third back
                // patio post. S-2 does not say if the great room trusses bear
                // on the back wall or span clear to the patio beam, so both
                // are here, and the front porch posts with them. The loads
                // are the post sheet's at its base (`wood.column`, the
                // bailey_*post* cases), post weight in. The 2021 pair is
                // the roof alone: 13.21 ft of beam by 7.97 or 20.05 ft.
                if main {
                    for (name, [d, s, lr, w]) in [
                        (s24, [1_675.0, 4_068.0, 2_106.0, -3_969.0]),
                        (s24_clear, [4_068.0, 10_234.0, 5_297.0, -9_985.0]),
                        ("bailey_s24_front_porch_2024", [838.0, 2_985.0, 1_029.0, -1_940.0]),
                        ("bailey_s24_porch_corner_2024", [885.0, 3_166.0, 1_092.0, -2_058.0]),
                    ] {
                        let axial = vec![load("6x6 post, from the post sheet", "lb", &[("dead", d), ("snow", s), ("roof_live", lr), ("wind", w)])];
                        // The wind given is the lift; it does not reverse.
                        out.push(Case::new(name, to(FootingInput { axial, both_ways: false, ..site(&c) })).bind("criteria", to(&c)));
                    }
                } else {
                    let post = |depth: f64| FootingInput { areas: vec![roof(&c, depth, Some(13.21))], axial: vec![load("6x6 post, 13 ft", "lb", &[("dead", 96.0)])], ..site(&c) };
                    out.push(Case::new(s24, to(post(7.97))).bind("criteria", to(&c)));
                    out.push(Case::new(s24_clear, to(post(20.05))).bind("criteria", to(&c)));
                }
                // F18: 18 x 10 in continuous, (2) #4, under the great room's
                // front wall: 16.25 ft of roof and 10 ft of wall.
                let f18 = FootingInput {
                    kind: FootingKind::Continuous,
                    width_ft: 1.5,
                    bars_l: 2.0,
                    support_b_in: 6.0,
                    areas: vec![roof(&c, 16.25, None)],
                    lines: vec![load("Wall", "plf", &[("dead", 10.0 * wall)])],
                    ..site(&c)
                };
                out.push(Case::new(f18_name, to(f18.clone())).bind("criteria", to(&c)));
                if main {
                    // The same wall with a hold-down near a corner. 3,000 lb
                    // is made up until the shear wall sheet gives it.
                    out.push(
                        Case::new("bailey_f18_hold_down_example", to(FootingInput { axial: vec![load("Hold-down", "lb", &[("seismic", 3_000.0)])], near_ft: 1.0, far_ft: 24.0, ..f18.clone() }))
                            .bind("criteria", to(&c)),
                    );
                    // A post beside an opening: made up too.
                    out.push(
                        Case::new("bailey_f18_post_example", to(FootingInput { axial: vec![load("Post beside an opening", "lb", &[("dead", 1_500.0), ("snow", 5_000.0)])], near_ft: 4.0, far_ft: 20.0, ..f18.clone() }))
                            .bind("criteria", to(&c)),
                    );
                    // The garage door header's ends and a pier between two
                    // windows, as the drawing gives them (ADR 0179).
                    let at = |label: &str, [dead, live, snow, roof_live]: [f64; 4], near_ft: f64, open_ft: f64| WallPoint { label: label.into(), dead, live, snow, roof_live, near_ft, far_ft: 38.0, open_ft, ..Default::default() };
                    let pier = WallPoint { pier_ft: 3.3, wall_here: Some([389.0, 0.0, 724.0, 375.0, 0.0, 0.0]), ..at("Pier between two windows", [1_359.0, 0.0, 3_076.0, 1_592.0], 3.14, 0.0) };
                    let points = vec![at("Garage door header, each end", [3_183.0, 2_657.0, 5_070.0, 2_624.0], 11.12, 18.0), pier];
                    out.push(Case::new("bailey_f18_header_ends_2024", to(FootingInput { points, ..f18 })).bind("criteria", to(&c)));
                }
            }
            // A carport post held up by its pedestal: wind across and up.
            let tipped = FootingInput {
                width_ft: 3.5,
                length_ft: 3.0,
                thickness_in: 12.0,
                shears: vec![load("Wind across", "lb", &[("wind", 450.0)])],
                moments: vec![load("Post fixed at its base", "ft·lb", &[("wind", 900.0)])],
                axial: vec![load("Wind uplift", "lb", &[("wind", -1_500.0)])],
                ..FootingInput::default()
            };
            out.push(Case::new("wind_moment_and_uplift", to(tipped.clone())).bind("criteria", criteria.clone()));
            // A heavy post on a base plate, off centre, on bars that count.
            let heavy = FootingInput {
                width_ft: 6.0,
                length_ft: 5.0,
                thickness_in: 16.0,
                bar: Bar::N5,
                bars_b: 7.0,
                bars_l: 8.0,
                support: Support::BasePlate,
                plate_b_in: 12.0,
                plate_l_in: 12.0,
                offset_in: 3.0,
                stem_ft: 0.0,
                allowable_pressure_psf: 3_000.0,
                net: true,
                axial: vec![load("Post", "lb", &[("dead", 25_000.0), ("live", 20_000.0)])],
                ..FootingInput::default()
            };
            out.push(Case::new("post_on_a_base_plate_with_bars", to(heavy.clone())).bind("criteria", criteria.clone()));
            // The engineer's own values (ADR 0138).
            let own = OwnValues {
                gamma_s: Some(120.0),
                stability: Some(1.5),
                mu: Some(0.35),
                phi_f: Some(0.85),
                phi_v: Some(0.7),
                lambda: Some(0.85),
                lambda_s: Some(0.9),
                ld_in: Some(18.0),
                why: "Soils report of 12/1; sand-lightweight concrete.".into(),
                ..OwnValues::default()
            };
            out.push(Case::new("tipped_with_own_values", to(FootingInput { own: own.clone(), ..tipped })).bind("criteria", criteria.clone()));
            out.push(Case::new("base_plate_with_own_values", to(FootingInput { own, ..heavy })).bind("criteria", criteria.clone()));
        }
        "concrete.column" => {
            use ses_calc::loads::{CaseAmount, TypedLoad};
            use ses_concrete::Bar;
            use ses_concrete::column::{ConcreteColumnInput, Shape, Transverse};
            // An 18 ft slender 14 x 14 at the office f'c, single curvature.
            out.push(Case::new(
                "slender_14x14",
                to(ConcreteColumnInput { height_ft: 18.0, b_in: 14.0, h_in: 14.0, bars_b: 3.0, bars_h: 3.0, ..ConcreteColumnInput::default() }),
            ));
            // A round spiral column with wind moments in a sway frame.
            let mut wind = TypedLoad::entered("Top");
            wind.x_ft = Some(12.0);
            wind.cases = vec![CaseAmount::new("dead", 3_000.0, "ft·lb"), CaseAmount::new("wind", 25_000.0, "ft·lb")];
            out.push(Case::new(
                "round_spiral_sway_wind",
                to(ConcreteColumnInput {
                    height_ft: 12.0,
                    k: 1.3,
                    sway: true,
                    shape: Shape::Round,
                    dia_in: 18.0,
                    bar: Bar::N7,
                    bars_round: 8.0,
                    transverse: Transverse::Spiral,
                    tie: Bar::N3,
                    tie_spacing_in: 2.5,
                    fc: 4_000.0,
                    moments: vec![wind],
                    ..ConcreteColumnInput::default()
                }),
            ));
            // The engineer's own values (2026-12-23): a tall tied column with
            // a girt on its weak side, then a lightweight spiral one.
            use ses_concrete::column::own::OwnValues;
            out.push(Case::new(
                "tied_with_own_slenderness_and_limits",
                to(ConcreteColumnInput {
                    height_ft: 18.0,
                    b_in: 12.0,
                    h_in: 18.0,
                    bars_h: 3.0,
                    own: OwnValues {
                        k_weak: Some(0.9),
                        lu_weak_ft: Some(9.0),
                        r_h: Some(0.289),
                        limit: Some(20.0),
                        limit_weak: Some(25.0),
                        ei: Some(0.35),
                        beta_dns: Some(0.6),
                        cm: Some(1.0),
                        phi_k: Some(0.7),
                        e_min_in: Some(1.5),
                        e_min_weak_in: Some(1.2),
                        ec: Some(3_000_000.0),
                        legs: Some(3.0),
                        d_h: Some(0.8),
                        rho_max: Some(0.04),
                        clear_in: Some(2.0),
                        s_max_in: Some(8.0),
                        why: "Girt at mid-height, S-201".into(),
                        ..OwnValues::default()
                    },
                    ..ConcreteColumnInput::default()
                }),
            ));
            out.push(Case::new(
                "lightweight_spiral_with_own_factors",
                to(ConcreteColumnInput {
                    height_ft: 14.0,
                    shape: Shape::Round,
                    dia_in: 18.0,
                    fc: 4_000.0,
                    bars_round: 8.0,
                    transverse: Transverse::Spiral,
                    tie_spacing_in: 2.0,
                    own: OwnValues {
                        phi_c: Some(0.7),
                        phi_t: Some(0.85),
                        cap: Some(0.8),
                        beta1: Some(0.8),
                        phi_v: Some(0.6),
                        lambda: Some(0.75),
                        wc_pcf: Some(115.0),
                        fyt: Some(40_000.0),
                        klu_max: Some(80.0),
                        rho_min: Some(0.005),
                        bars_min: Some(8.0),
                        pitch_min_in: Some(1.25),
                        pitch_max_in: Some(2.5),
                        ..OwnValues::default()
                    },
                    ..ConcreteColumnInput::default()
                }),
            ));
        }
        "wall_stud" => {
            use ses_calc::loads::{CaseAmount, TypedLoad};
            use ses_wood::stud::own::OwnValues;
            use ses_wood::stud::{Opening, StudInput};
            use ses_wood::{Nominal, Species};
            let load = |label: &str, width: f64, unit: &str, cases: &[(&str, f64)]| TypedLoad {
                label: label.into(),
                width_ft: width,
                cases: cases.iter().map(|(c, v)| CaseAmount::new(c, *v, unit)).collect(),
                ..TypedLoad::entered(label)
            };
            // A 2x4 SPF stud in a 10 ft wall under a floor and a roof.
            out.push(Case::new(
                "spf_2x4_floor_and_roof",
                to(StudInput {
                    height_ft: 10.0,
                    nominal: Nominal::N2x4,
                    species: Species::Spf,
                    areas: vec![],
                    lines: vec![load("Floor and roof", 0.0, "plf", &[("dead", 250.0), ("live", 400.0), ("snow", 300.0)])],
                    wall_psf: 0.0,
                    wind_psf: 20.0,
                    ..Default::default()
                }),
            ));
            // Bailey house, garage side wall: 2x6 DF-L No.2 at 16 in, 13 ft,
            // with the 18 ft door. Attic trusses span the 27.2 ft, and the
            // 13 ft loft hangs in the middle of them. Wind comes from
            // the wind sheet, zone 5. The snow is the example's. Trimmer counts are the jack studs the
            // beam sheet gives these headers (bailey_b2_2, 4 and 5).
            let bailey = |c: &ses_criteria::DesignCriteria, block: &str, roof_ft: f64, floor_ft: f64| {
                let w = ses_criteria::criteria_work(ses_criteria::SNOW_ID, c).expect("a criteria sheet").expect("the sheet works");
                let key = format!("roof/{block}/ps");
                let ps = w.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key).and_then(|l| l.value).expect("a roof snow");
                let mut areas = vec![load("Roof trusses", roof_ft, "psf", &[("dead", 15.0), ("snow", ps), ("roof_live", 20.0)])];
                if floor_ft > 0.0 {
                    areas.push(load("Attic loft", floor_ft, "psf", &[("dead", 12.0), ("live", 40.0)]));
                }
                let mut i = StudInput {
                    areas,
                    wall_psf: 12.0,
                    wind_block: block.into(),
                    sds: c.motion().values.map(|s| s.sds),
                    asce7: c.asce7_key(),
                    ..Default::default()
                };
                calc_members::stud::follow_wind(&mut i, c).expect("the wind sheet works");
                i
            };
            let garage = |c: &ses_criteria::DesignCriteria| StudInput {
                height_ft: 13.0,
                openings: vec![Opening { label: "garage door".into(), width_ft: 18.0, head_ft: 8.0, trimmers: 3.0, ..Default::default() }],
                ..bailey(c, "garage", 15.1, 6.5)
            };
            let (new, old) = (ses_criteria::examples::bailey(), ses_criteria::examples::bailey_2021());
            out.push(Case::new("bailey_garage_wall", to(garage(&new))).bind("criteria", to(&new)));
            out.push(Case::new("bailey_garage_wall_2021", to(garage(&old))).bind("criteria", to(&old)));
            // The same wall with the plans' largest pack, (2) kings and (2)
            // trimmers: what the schedule would give if it reached this far.
            let mut plans = garage(&new);
            (plans.openings[0].kings, plans.openings[0].trimmers) = (2.0, 2.0);
            out.push(Case::new("bailey_garage_door_with_two_kings", to(plans)));
            // Great room: a 14 ft plate, half of the 37.6 ft trusses, the
            // entry and the big slider. Header heights are scaled from the
            // elevations.
            out.push(Case::new(
                "bailey_great_room_wall",
                to(StudInput {
                    height_ft: 13.63,
                    openings: vec![
                        Opening { label: "entry".into(), width_ft: 6.0, head_ft: 8.0, trimmers: 1.0, ..Default::default() },
                        Opening { label: "slider".into(), width_ft: 14.0, head_ft: 10.0, trimmers: 2.0, ..Default::default() },
                    ],
                    ..bailey(&new, "great", 19.8, 0.0)
                }),
            ));
            // No sheathing: blocks at 4 ft, a wet treated wall with heavy
            // veneer, so the earthquake governs over a light wind.
            out.push(Case::new(
                "blocked_wet_veneer",
                to(StudInput {
                    height_ft: 8.0,
                    sheathed: false,
                    weak_unbraced_ft: 4.0,
                    wet: true,
                    incised: true,
                    wall_psf: 45.0,
                    wind_psf: 10.0,
                    sds: Some(1.0),
                    ..Default::default()
                }),
            ));
            // The engineer's own values, CP and CL among them.
            let own = StudInput {
                openings: vec![Opening { label: "window".into(), width_ft: 5.0, kings: 2.0, trimmers: 1.0, dead_lb: 300.0, snow_lb: 600.0, ..Default::default() }],
                own: OwnValues { fc: Some(1300.0), cp: Some(0.7), cl: Some(0.9), cb: Some(1.25), cd_wind: Some(1.33), why: "Site-graded studs.".into(), ..Default::default() },
                sds: Some(0.0),
                ..Default::default()
            };
            out.push(Case::new("engineers_own_values", to(own)));
        }
        "wood.shear_transfer" => {
            // A 24 ft wall under a floor edge, A35 @ 16" and 10d @ 6", and
            // a 16 ft one that needs the LTP4 variation's spacing checked.
            use ses_wood::shear_transfer::TransferInput;
            out.push(Case::new("a35_24ft", to(TransferInput::default())));
            out.push(Case::new(
                "ltp4_16ft_seismic",
                to(TransferInput { length_ft: 16.0, wind_lb: 3000.0, seismic_lb: 6500.0, clip: "LTP4".into(), clip_spacing_in: 24.0, ..Default::default() }),
            ));
        }
        "wood.roof_framing" => {
            use calc_members::roof_framing::{RoofInput as In, RoofKind};
            use ses_wood::roof::StepAt;
            use ses_wood::{Nominal, Species};
            // The Bailey house (S-2). Snow is read from its criteria sheet.
            // Wind is the wind sheet's
            // for ASCE 7-22: zone 2 for a truss close to a gable end, and
            // zone 3 at the roof corners.
            let snow = |c: ses_criteria::DesignCriteria| {
                let w = ses_criteria::criteria_work(ses_criteria::SNOW_ID, &c).expect("the snow sheet").expect("Bailey works");
                move |key: &str| {
                    let v = w.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key).and_then(|l| l.value).unwrap_or_else(|| panic!("no {key}"));
                    (v * 100.0).round() / 100.0
                }
            };
            let (s22, s16) = (snow(ses_criteria::examples::bailey()), snow(ses_criteria::examples::bailey_2021()));
            // The plans call for an H1 on every truss: H1A is today's.
            let bailey = In { tie: "H1A".into(), snow_psf: s22("roof/great/ps"), dead_psf: 15.0, roof_live_psf: 20.0, plate_species: Species::DougFirLarch, seat_in: 5.5, ..In::default() };
            let great = In {
                span_ft: 37.6,
                slope_in12: 6.0,
                surcharge_psf: Some(s22("roof/great/pu_sur")),
                surcharge_ft: Some(s22("roof/great/pu_w")),
                wind_up_psf: -29.4,
                wind_up_overhang_psf: Some(74.5), wind_corner_psf: Some(-33.6), wind_corner_overhang_psf: Some(85.1),
                ..bailey.clone()
            };
            out.push(Case::new("bailey_great_room_truss", to(great.clone())));
            // The same truss with the plans' own snow. Its wind is still the
            // 7-22 sheet's, so the two runs differ in snow alone.
            out.push(Case::new(
                "bailey_great_room_truss_2021",
                to(In { snow_psf: s16("roof/great/ps"), surcharge_psf: Some(s16("roof/great/pu_sur")), surcharge_ft: Some(s16("roof/great/pu_w")), asce7: "asce-7-16".into(), ..great.clone() }),
            ));
            // The first truss of the east wing, 2 ft off the great room's
            // wall and along it: all of it is in the drift.
            let east = In {
                span_ft: 34.3,
                surcharge_psf: Some(s22("roof/east/pu_sur")),
                surcharge_ft: Some(s22("roof/east/pu_w")),
                wind_up_psf: -27.7,
                wind_up_overhang_psf: Some(70.4), wind_corner_psf: Some(-31.8), wind_corner_overhang_psf: Some(80.4),
                step_at: StepAt::Beside,
                beside_ft: 2.0,
                drift_psf: s22("step/great-east/pd"),
                drift_ft: s22("step/great-east/w"),
                ..bailey.clone()
            };
            out.push(Case::new("bailey_east_truss_in_drift", to(east.clone())));
            out.push(Case::new(
                "bailey_garage_attic_truss",
                to(In { span_ft: 27.2, slope_in12: 10.0, attic_dead_psf: 10.0, attic_live_psf: Some(40.0), attic_from_ft: 7.0, attic_to_ft: Some(20.0), wind_up_psf: -24.5, wind_up_overhang_psf: Some(62.3), wind_corner_psf: Some(-24.5), wind_corner_overhang_psf: Some(72.7), ..bailey.clone() }),
            ));
            out.push(Case::new("bailey_wing_girder", to(In { kind: RoofKind::Girder, tie: "auto".into(), span_ft: 12.7, carried_ft: 34.0, plies: 2.0, step_at: StepAt::None, ..east.clone() })));
            // Too low a step for a drift on 7-22; the great room's snow
            // slides onto the porch instead.
            out.push(Case::new(
                "bailey_porch_jack",
                to(In {
                    kind: RoofKind::Jack,
                    span_ft: 7.4,
                    slope_in12: 4.0,
                    by_maker: true,
                    snow_psf: s22("roof/porch/ps"),
                    step_at: StepAt::High,
                    sliding_psf: s22("step/great-porch/sliding_psf"),
                    sliding_ft: 7.4,
                    wind_up_psf: 70.5,
                    wind_up_overhang_psf: None,
                    wind_corner_psf: Some(86.9),
                    ..bailey.clone()
                }),
            ));
            // A drift that runs into the member, on a step tall enough.
            out.push(Case::new("truss_into_a_drift", to(In { span_ft: 24.0, slope_in12: 4.0, step_at: StepAt::Low, drift_psf: 60.0, drift_ft: 11.0, ice_psf: 60.0, surcharge_psf: Some(0.0), ..In::default() })));
            // What a stick-framed roof needs: rafter, hanger, ridge beam.
            let rafter = In { kind: RoofKind::Rafter, span_ft: 12.0, slope_in12: 6.0, spacing_in: 16.0, ridge_span_ft: 14.0, surcharge_psf: Some(25.0), surcharge_ft: Some(6.0), snow_psf: 40.0, ..In::default() };
            out.push(Case::new("rafter_and_ridge", to(rafter.clone())));
            out.push(Case::new("rafter_kept_too_small", to(In { kept: true, nominal: Nominal::N2x6, wind_up_psf: 60.0, ridge_both_sides: false, ..rafter.clone() })));
            let mut own = In { kind: RoofKind::Jack, span_ft: 10.0, slope_in12: 3.0, lateral_along_lb: 60.0, lateral_across_lb: 40.0, overbuild_psf: 7.0, overbuild_from_ft: 4.0, step_at: StepAt::High, sliding_psf: 25.0, sliding_ft: 15.0, wind_up_psf: 45.0, ..In::default() };
            own.nails_per_stud = Some(2.0);
            own.own = ses_wood::roof::OwnValues { nail_z_lb: Some(405.0), lu_up_ft: Some(0.0), why: "5 in structural screws; gypsum on the soffit".into(), ..Default::default() };
            out.push(Case::new("porch_2x_jack_with_own_screws", to(own)));
        }
        "wood.connection" => {
            use ses_wood::connection::{ConnectionInput as In, Direction, Fastener, Kind, Layout, Main, Moisture, OwnValues, Side, typed};
            use ses_wood::Species;
            let forces = |cases: &[(&str, f64)]| vec![typed("Force on the joint", cases)];
            let up = |cases: &[(&str, f64)]| vec![typed("Uplift", cases)];
            let mut add = |name: &'static str, i: In| out.push(Case::new(name, to(i)));

            // Bailey 12-16, the details of sheet S-3 (plan pages 10, 11).
            // The plate nailing and the clips are asked to carry all of a
            // 7/16 in, 8d at 6 in wall: 670 / 2.8 = 239 plf in ASD, so
            // E = 239 × 10 ft / 0.7.
            let wall = forces(&[("seismic", 670.0 / 2.8 * 10.0 / 0.7)]);
            let line = In { layout: Layout::Line, run_ft: 10.0, forces: wall, ..In::default() };
            add("bailey_plate_nailing_16d_box_at_8", In { nail: "16d box".into(), spacing_in: 8.0, main_t_in: 3.0, side_w_in: 5.5, ..line.clone() });
            add("bailey_a34_at_24", In { kind: Kind::Angle, model: "A34".into(), direction: Direction::First, spacing_in: 24.0, ..line.clone() });
            // Details G and H: a drag strap at a beam pocket, 3.9 kips on S-2.
            add("bailey_drag_strap_mst37", In { kind: Kind::Strap, model: "MST37".into(), member_b_in: 3.5, forces: forces(&[("seismic", 3900.0)]), ..In::default() });
            // Detail J: a floor joist on the flush beam, 16 ft at 16 in.
            let joist = forces(&[("dead", 128.0), ("live", 427.0)]);
            add("bailey_joist_hanger", In { kind: Kind::Hanger, forces: joist, i_joist: true, member_b_in: 2.5, member_d_in: 11.875, ..In::default() });
            // The porch post between two bays of beam B2-11, twice the beam
            // sheet's reaction at one end (`bailey_beams`): the cap over it and,
            // on detail SD1-C, the base under it. The cap again if the great
            // room trusses clear-span to the porch beam.
            let bay = |v: f64| 2.0 * v;
            let porch = In {
                kind: Kind::PostCap,
                member_b_in: 3.5,
                forces: forces(&[("dead", bay(906.0)), ("snow", bay(2143.0)), ("roof_live", bay(1109.0))]),
                pull: up(&[("wind", bay(2090.0))]),
                ..In::default()
            };
            add("bailey_porch_post_cap", porch.clone());
            add("bailey_post_base", In { kind: Kind::PostBase, model: "ABU66Z".into(), ..porch.clone() });
            let clear = In { forces: forces(&[("dead", bay(2245.0)), ("snow", bay(5631.0)), ("roof_live", bay(2914.0))]), pull: up(&[("wind", bay(4832.0))]), ..porch };
            add("bailey_porch_post_cap_clear_span", clear.clone());
            add("bailey_post_base_clear_span", In { kind: Kind::PostBase, model: "ABU66Z".into(), ..clear });
            // Detail K: the end of the same beam on a notched post, two
            // bolts. The notch carries it down, so the bolts take only the
            // net uplift, 710 lb in ASD.
            add("bailey_beam_to_post_bolts", In { fastener: Fastener::Bolt, bolt: "1/2".into(), per_row: 2.0, spacing_in: 4.0, main_t_in: 3.5, side_t_in: 1.5, side_w_in: 11.25, end_in: 4.0, edge_in: 2.75, forces: forces(&[("wind", 1183.0)]), ..In::default() });
            // Detail A: three 16d toe-nails.
            add("bailey_toe_nails", In { nail: "16d common".into(), toe_nail: true, forces: forces(&[("wind", 400.0)]), pull: up(&[("wind", 120.0)]), ..In::default() });

            add("post_cap_end_uplift_and_side", In { kind: Kind::PostCap, beam_ends: true, member_b_in: 5.5, forces: forces(&[("dead", 1200.0), ("snow", 3000.0)]), pull: up(&[("wind", 2800.0)]), lateral_w_lb: 600.0, lateral_e_lb: 350.0, ..In::default() });
            add("hanger_on_a_single_2x", In { kind: Kind::Hanger, species: Species::HemFir, carrier_t_in: 1.5, pull: up(&[("wind", 500.0)]), ..In::default() });
            // A wet deck ledger: two rows of lags, down and out.
            add("deck_ledger_lags_wet", In { fastener: Fastener::Lag, lag: "1/2".into(), length_in: 5.0, rows: 2.0, per_row: 2.0, spacing_in: 4.0, row_spacing_in: 5.0, main_t_in: 3.0, main_w_in: 9.25, main_angle: 90.0, side_species: Species::HemFir, end_in: 4.0, edge_in: 2.0, toward_edge: true, moisture: Moisture::Wet, forces: forces(&[("dead", 200.0), ("live", 800.0)]), pull: up(&[("live", 300.0)]), ..In::default() });
            add("sill_anchor_bolts", In { fastener: Fastener::Bolt, main: Main::Concrete, main_t_in: 7.0, main_w_in: 8.0, side_species: Species::HemFir, side_w_in: 5.5, side_angle: 0.0, spacing_in: 32.0, end_in: 7.0, edge_in: 2.75, ..line.clone() });
            add("sheathing_in_suction", In { nail: "8d common".into(), side: Side::Osb, side_t_in: 0.4375, main_t_in: 5.5, layout: Layout::Line, spacing_in: 6.0, run_ft: 4.0, forces: forces(&[("wind", 100.0)]), pull: up(&[("wind", 250.0)]), ..In::default() });
            add("screws_through_a_steel_strap", In { fastener: Fastener::WoodScrew, length_in: 1.5, side: Side::Steel, side_t_in: 0.06, per_row: 4.0, forces: forces(&[("dead", -200.0), ("snow", 500.0)]), asce7: "asce-7-16".into(), ..In::default() });
            // Bolts in double shear with the engineer's own values, and
            // another maker's hanger.
            let mut own = In {
                fastener: Fastener::Bolt,
                bolt: "3/4".into(),
                double_shear: true,
                per_row: 3.0,
                end_in: 5.5,
                side_angle: 0.0,
                forces: forces(&[("dead", 1500.0), ("live", 3000.0)]),
                own: OwnValues { fyb: Some(92_000.0), fes: Some(5000.0), cg: Some(0.95), cd_live: Some(0.9), other: Some(0.9), why: "Bolt grade from the mill certificate".into(), ..OwnValues::default() },
                ..In::default()
            };
            let mut hung = In { kind: Kind::Hanger, model: "Another maker's 28".into(), own: OwnValues { hw_down: Some(900.0), hw_up: Some(400.0), ..OwnValues::default() }, ..In::default() };
            for (name, ..) in OwnValues::FIELDS {
                own.claim(name);
                hung.claim(name);
            }
            add("double_shear_bolts_own_values", own);
            add("another_makers_hanger", hung);
        }
        "wood_shearwall" => {
            use calc_wood_lateral::WoodShearwallInput as In;
            out.push(Case::new("simple", to(In::simple_example())));
            out.push(Case::new("perforated", to(In::perforated_example())));
            out.push(Case::new("force_transfer", to(In::force_transfer_example())));
            // Two windows with a narrow pier between them, so one strap runs
            // across it; and a strap of a fixed length that is too short.
            let window = |x_ft| calc_wood_lateral::shearwall::Opening { x_ft, width_ft: 4.0, sill_ft: 3.0, height_ft: 4.0 };
            let two = In { length_ft: 19.0, height_ft: 9.0, openings: vec![window(4.0), window(11.0)], wind_lb: 9000.0, seismic_lb: 6000.0, ..In::force_transfer_example() };
            out.push(Case::new("force_transfer_two_windows", to(two)));
            out.push(Case::new("force_transfer_short_strap", to(In { strap_model: Some("MSTA24".into()), ..In::force_transfer_example() })));
            // A line of three kinds of wall at two heights: they share by
            // equal deflection, and each is checked in full.
            let kind = |method, length_ft, height_ft| ses_wood::shearwall::LineWall { method, length_ft, height_ft, dead_plf: None };
            let hole = |wall| ses_wood::shearwall::LineOpening { wall, x_ft: 4.0, width_ft: 4.0, sill_ft: 3.0, height_ft: 4.0 };
            let line = In {
                length_ft: 8.0,
                height_ft: 9.0,
                wind_lb: 9000.0,
                seismic_lb: 7000.0,
                line_walls: vec![kind(ses_wood::shearwall::DesignMethod::Perforated, 16.0, 9.0), kind(ses_wood::shearwall::DesignMethod::ForceTransfer, 14.0, 11.0)],
                line_openings: vec![hole(1), hole(2)],
                ..In::perforated_example()
            };
            out.push(Case::new("line_of_three_kinds", to(In { method: ses_wood::shearwall::DesignMethod::Segmented, openings: Vec::new(), ..line })));
            out.push(Case::new("bailey_line_1_two_heights", to(calc_wood_lateral::shearwall::bailey_line_1_two_heights())));
            // The engineer's own values (2026-12-23) on a wall of narrow
            // piers, sheathed both sides, with a wet post.
            let mut own = In { length_ft: 8.0, height_ft: 9.0, wind_lb: 1500.0, seismic_lb: 2000.0, end_post_plies: 2, ..In::simple_example() };
            own.openings = vec![calc_wood_lateral::shearwall::Opening { x_ft: 2.7, width_ft: 2.6, sill_ft: 0.0, height_ft: 9.0 }];
            own.side_b = Some(own.side_a.clone());
            (own.cd, own.ie, own.allowable_drift_in, own.delta_a_in) = (Some(4.0), Some(1.0), Some(2.7), Some(0.125));
            (own.bolt_allowable_lb, own.bolt_spacing_in) = (Some(1376.0), Some(32.0));
            own.own = ses_wood::shearwall::own::OwnValues {
                f_e: Some(0.91),
                f_de: Some(0.46),
                vn_a: Some(700.0),
                vn_b: Some(700.0),
                slim_e: Some(0.6),
                cm_c: Some(0.8),
                cp: Some(0.9),
                section: own.sheathing(),
                stock: own.post(),
                why: "tested panel; SDS 1.0".into(),
                ..Default::default()
            };
            out.push(Case::new("two_sides_with_own_factors", to(own)));
            // A garage door wall that stands alone, as piers checked by hand
            // 2026-12-23, as a portal frame, and with screwed hold-downs.
            use calc_wood_lateral::shearwall::{DesignMethod, HoldownKind, bailey_line_1};
            let garage = In::garage_door_example();
            out.push(Case::new("garage_piers", to(garage.clone())));
            out.push(Case::new("garage_portal", to(In { method: DesignMethod::PortalFrame, ..garage.clone() })));
            out.push(Case::new("garage_screwed_holdown", to(In { holdown_kind: HoldownKind::Screwed, ..garage })));
            // The Bailey house's west side, its forces read from the roof
            // diaphragm through the port.
            out.push(Case::new("bailey_line_1", to(bailey_line_1())).bind("diaphragm", calc_wood_lateral::shearwall::bailey_roof_lines()));
        }
        "wood_diaphragm" => {
            use calc_wood_lateral::diaphragm::{Distribution, EarthLoad, WindLoad, WoodDiaphragmInput as In};
            out.push(Case::new("simple", to(In::simple_example())));
            // Earth alone: a known top reaction of 100 plf.
            let earth = In {
                wind: vec![],
                seismic: vec![],
                earth: vec![EarthLoad { gamma_pcf: 0.0, h_ft: 0.0, span_ft: 0.0, q_psf: 0.0, add_plf: 100.0, from_ft: None, to_ft: None }],
                ..In::simple_example()
            };
            out.push(Case::new("earth", to(earth)));
            let mut three = In::three_lines_earth_example();
            three.seismic.clear();
            three.earth.clear();
            three.wall_segments.clear();
            three.wind = vec![WindLoad { p_psf: 0.0, h_ft: 0.0, add_plf: 100.0, from_ft: None, to_ft: None }];
            out.push(Case::new("three_walls", to(three)));
            // Partial basement soil, wind and seismic over three lines, flexible and envelope.
            out.push(Case::new("three_lines_earth", to(In::three_lines_earth_example())));
            out.push(Case::new(
                "three_lines_earth_envelope",
                to(In { distribution: Distribution::Envelope, ..In::three_lines_earth_example() }),
            ));
            out.push(Case::new("open_front", to(In::open_front_example())));
            // Two nailing zones: 4 in near the wall lines, 6 in in the field,
            // with earth heavy enough that Zone A matters.
            let mut zones = In::three_lines_earth_example();
            zones.boundary_spacing = calc_wood_lateral::diaphragm::NailSpacing::S4;
            zones.zone_mode = calc_wood_lateral::diaphragm::NailingZoneMode::TwoZone;
            zones.zone_b_spacing = Some(calc_wood_lateral::diaphragm::NailSpacing::S6);
            zones.zone_a_length_ft = 4.0;
            zones.earth[0].gamma_pcf = 150.0;
            zones.drag_rows = 2.0;
            out.push(Case::new("two_zone", to(zones)));
            // The same basement on the conservative seismic earth basis.
            out.push(Case::new(
                "earth_seismic_basis",
                to(In { earth_basis: calc_wood_lateral::diaphragm::EarthBasis::Seismic, ..In::three_lines_earth_example() }),
            ));
            // The engineer's own values (2026-12-23), on a tested sheathing
            // schedule and a wet chord, both ways of sharing the load.
            let mut own = In { distribution: Distribution::Envelope, ..In::three_lines_earth_example() };
            own.own = ses_wood::diaphragm::own::OwnValues {
                f_e: Some(0.91),
                f_h_resist: Some(0.0),
                torsion: Some(0.075),
                omega_h: Some(2.4),
                cf: Some(1.0),
                ct: Some(0.9),
                aspect: Some(3.0),
                why: "Redundancy 1.3; soil may be dug away".into(),
                ..Default::default()
            };
            for (field, v) in [("vn", 760.0), ("ga", 20.0), ("ft", 500.0), ("cm", 0.95)] {
                *own.own.slot(field).expect("a field") = Some(v);
                own.claim(field);
            }
            out.push(Case::new("three_lines_with_own_factors", to(own)));
            // The Bailey residence roof, S-2 drag trusses.
            out.push(Case::new("bailey_roof", to(calc_wood_lateral::diaphragm::bailey())));
            out.push(Case::new("floor_with_a_stair", to(In::stair_example())));
            // The same drag through a strap, with an opening beside the
            // most loaded line, in the 2021 IBC's edition.
            let mut strap = calc_wood_lateral::diaphragm::bailey();
            strap.splice = calc_wood_lateral::diaphragm::SpliceKind::Strap;
            strap.drag_clips = None;
            strap.asce7 = "asce-7-16".into();
            strap.openings = vec![calc_wood_lateral::diaphragm::Opening { x_ft: 34.0, length_ft: 10.0, width_ft: 12.0, y_ft: 20.0, ..Default::default() }];
            out.push(Case::new("bailey_strap_and_opening_7_16", to(strap)));
        }
        // The Bailey house, on the office's code and on its plans' code.
        "site_criteria" | "building_loads" => bailey(&mut out),
        "snow_criteria" => {
            bailey(&mut out);
            // A two-story block with a gable roof sliding onto a flat
            // one-story wing, in each adopted edition.
            for (name, adoption) in [("step_7_16", ses_criteria::Adoption::Ibc2021), ("step_7_22", ses_criteria::Adoption::Ibc2024)] {
                let mut c = DesignCriteria::default();
                c.adoption = adoption;
                c.snow.ground_snow_psf = 40.0;
                c.snow.winter_wind_w2 = Some(0.5);
                let main = ses_criteria::Block {
                    length: 40.0,
                    width: 60.0,
                    eave_ft: 20.0,
                    pitch: 4.0,
                    ridge: ses_criteria::Axis::Y,
                    roof: ses_criteria::RoofForm::Gable,
                    ..ses_criteria::Block::new("b1", "Main")
                };
                let wing = ses_criteria::Block {
                    x: 40.0,
                    length: 50.0,
                    width: 60.0,
                    eave_ft: 10.0,
                    parapet_ft: 3.0,
                    roof: ses_criteria::RoofForm::Flat,
                    pitch: 0.0,
                    ..ses_criteria::Block::new("b2", "Wing")
                };
                c.building.blocks = vec![main, wing];
                out.push(Case::new(name, to(c)));
            }
        }
        "wind_building_criteria" => {
            // A two-story main block (low-rise: envelope) beside a tower
            // taller than the building is wide (directional), exposure C.
            let mut c = DesignCriteria::default();
            c.wind_site.wind_speed_mph = 115.0;
            c.wind_site.wind_exposure = ses_criteria::WindExposure::C;
            c.building.blocks = vec![
                ses_criteria::Block { length: 60.0, width: 40.0, eave_ft: 20.0, pitch: 6.0, ridge: ses_criteria::Axis::X, ..ses_criteria::Block::new("b1", "Main") },
                ses_criteria::Block { x: 60.0, length: 20.0, width: 20.0, eave_ft: 45.0, roof: ses_criteria::RoofForm::Flat, pitch: 0.0, ..ses_criteria::Block::new("b2", "Tower") },
            ];
            out.push(Case::new("main_and_tower", to(c)));
            out.push(Case::new("bailey", to(ses_criteria::examples::bailey())));
            out.push(Case::new("bailey_2021", to(ses_criteria::examples::bailey_2021())));
            // A steep gable by the directional procedure (Fig. 27.3-1).
            let mut c = DesignCriteria::default();
            c.wind_site.wind_speed_mph = 115.0;
            c.wind_building.method = ses_criteria::WindMethod::Directional;
            c.building.blocks = vec![ses_criteria::Block { length: 48.0, width: 32.0, eave_ft: 18.0, pitch: 6.0, stories: 2, ridge: ses_criteria::Axis::X, ..ses_criteria::Block::new("b1", "House") }];
            out.push(Case::new("gable_directional", to(c)));
        }
        "wind_cc_criteria" => {
            // The same main block and tower: a 6:12 gable and a flat roof.
            let mut c = DesignCriteria::default();
            c.wind_site.wind_speed_mph = 115.0;
            c.wind_site.wind_exposure = ses_criteria::WindExposure::C;
            c.building.blocks = vec![
                ses_criteria::Block { length: 60.0, width: 40.0, eave_ft: 20.0, pitch: 6.0, stories: 2, ridge: ses_criteria::Axis::X, ..ses_criteria::Block::new("b1", "Main") },
                ses_criteria::Block { x: 60.0, length: 20.0, width: 20.0, eave_ft: 40.0, roof: ses_criteria::RoofForm::Flat, pitch: 0.0, ..ses_criteria::Block::new("b2", "Tower") },
            ];
            out.push(Case::new("main_and_tower", to(c)));
            out.push(Case::new("bailey", to(ses_criteria::examples::bailey())));
            out.push(Case::new("bailey_2021", to(ses_criteria::examples::bailey_2021())));
            // The house's own door and window schedule.
            let mut c = ses_criteria::examples::bailey();
            for (name, w, h) in BAILEY_OPENINGS {
                let k = ses_criteria::wind_inputs::WindComponent::sized(&c.wind_building.components, name, w, h);
                c.wind_building.components.push(k);
            }
            out.push(Case::new("bailey_openings", to(c)));
        }
        "seismic_building" => {
            use ses_criteria::{BuildingSurface, LiveLoadOccupancy, SurfaceKind};
            let surface = |id: &str, kind: SurfaceKind, dead: f64| BuildingSurface {
                id: id.into(),
                name: id.into(),
                kind,
                dead_psf: dead,
                occupancy: LiveLoadOccupancy::NoLive,
                live_override_psf: None,
                serves: None,
                loads: Some(vec![]),
            };
            for (name, simplified) in [("two_story_elf", false), ("two_story_simplified", true)] {
                let mut c: DesignCriteria = serde_json::from_value(sdc_d()).unwrap();
                c.surfaces = vec![surface("roof", SurfaceKind::Roof, 15.0), surface("floor", SurfaceKind::Floor, 12.0), surface("wall", SurfaceKind::Wall, 10.0)];
                c.building.blocks = vec![ses_criteria::Block {
                    length: 40.0,
                    width: 30.0,
                    eave_ft: 20.0,
                    stories: 2,
                    roof: ses_criteria::RoofForm::Flat,
                    pitch: 0.0,
                    ..ses_criteria::Block::new("b1", "Main")
                }];
                c.seismic_building.use_simplified = simplified;
                out.push(Case::new(name, to(c)));
            }
            // The office story-weight spreadsheet's way: levels and component rows.
            {
                use ses_criteria::{StoryItem, StoryLevel, WeightFrom};
                let mut c: DesignCriteria = serde_json::from_value(sdc_d()).unwrap();
                c.surfaces = vec![
                    surface("roof", SurfaceKind::Roof, 15.0),
                    surface("floor", SurfaceKind::Floor, 12.0),
                    surface("veneer", SurfaceKind::Wall, 30.0),
                ];
                c.snow.ground_snow_psf = 60.0;
                let sb = &mut c.seismic_building;
                sb.weight_from = WeightFrom::Stories;
                sb.partitions_psf = Some(15.0);
                sb.levels = vec![
                    StoryLevel { id: "l1".into(), name: "Second floor".into(), elevation_ft: Some(10.0) },
                    StoryLevel { id: "l2".into(), name: "Roof".into(), elevation_ft: Some(20.0) },
                ];
                let row = |id: &str, level: &str, surface: Option<&str>, psf: Option<f64>, area: f64| StoryItem {
                    id: id.into(),
                    level: level.into(),
                    surface: surface.map(String::from),
                    psf,
                    area_ft2: Some(area),
                    ..StoryItem::default()
                };
                sb.items = vec![
                    row("i1", "l2", Some("roof"), None, 600.0),
                    row("i2", "l2", Some("veneer"), None, 135.0),
                    row("i3", "l2", None, Some(8.0), 40.0),
                    row("i4", "l1", Some("floor"), None, 600.0),
                    row("i5", "l1", Some("veneer"), None, 270.0),
                ];
                out.push(Case::new("story_table", to(c)));
            }
            // The Bailey house on both editions, and on typed SS and S1 with
            // no soils report (ASCE 7-16: Fa at least 1.2, 11.4.8 for Cs).
            out.push(Case::new("bailey_2024", to(ses_criteria::examples::bailey())));
            out.push(Case::new("bailey_2021", to(ses_criteria::examples::bailey_2021())));
            let mut c = ses_criteria::examples::bailey_2021();
            c.site.site_class = ses_criteria::SiteClass::Default;
            c.seismic = Some(SeismicSnapshot::typed(ses_criteria::seismic_motion::TypedMotion { ss: Some(0.80), s1: Some(0.26), ..Default::default() }));
            out.push(Case::new("bailey_2021_typed_ss_s1", to(c)));
        }
        "crane_pad_bearing" => {
            use calc_crane_pad::{CranePadInput, OwnValues};
            // A flexible mat with the outrigger off its middle and an impact
            // factor: first with the whole mat down, then with an end lifting.
            let mat = CranePadInput { outrigger_reaction_kips: 80.0, pad_length_ft: 12.0, pad_width_ft: 6.0, allowable_pressure_psf: 3000.0, pad_self_weight_kips: 3.6, ..CranePadInput::default() };
            let own = OwnValues { impact: Some(1.1), contact: Some(0.8), e_l_ft: Some(1.0), e_w_ft: Some(0.25), why: "lift plan rev 2".into(), ..Default::default() };
            out.push(Case::new("mat_off_centre", to(CranePadInput { own: own.clone(), ..mat.clone() })));
            out.push(Case::new("mat_with_an_end_lifting", to(CranePadInput { own: OwnValues { e_l_ft: Some(3.0), e_w_ft: None, ..own }, ..mat })));
        }
        "concrete.special_shearwall" => {
            use calc_concrete_lateral::{CoverCondition, LoadKind, SpecialWallInput, WallLoad};
            // The pre-v5 reference wall: 20 ft by 12 in, every design choice typed.
            out.push(Case::new("typed_reference_wall", to(SpecialWallInput::example())));
            // An exposed 6 in core with wind and seismic cases and a window: the
            // sheet picks web, cover and end zones, and each load type is checked alone.
            let mut exposed = SpecialWallInput::starter();
            exposed.cover_condition = CoverCondition::Exposed;
            exposed.loads.push(WallLoad {
                name: "Wind at roof".into(),
                kind: LoadKind::Wind,
                kips: 6.0,
                height_ft: None,
                ..WallLoad::default()
            });
            out.push(Case::new("icf_exposed_wind_and_seismic", to(exposed)));
            // A 12 in core is over the 6 in default: two curtains.
            let mut heavy = SpecialWallInput::starter();
            heavy.tw_in = 12.0;
            heavy.loads[0].kips = 25.0;
            out.push(Case::new("twelve_inch_two_curtains", to(heavy)));
            // A girder over the window and a post near the right end: gravity
            // reaches the lintel and piers, with bearing and 11.2.3.1 under each.
            let mut girder = SpecialWallInput::starter();
            let point = |name: &str, x: f64, b: f64, d: f64, l: f64, s: f64| calc_concrete_lateral::PointLoadInput {
                name: name.into(),
                x_ft: x,
                bearing_in: b,
                bearing_depth_in: None,
                dead_kips: d,
                live_kips: l,
                roof_live_kips: 0.0,
                snow_kips: s,
            };
            girder.point_loads = vec![point("Girder", 6.0, 5.5, 4.0, 6.0, 0.0), point("Post", 11.5, 3.5, 2.0, 0.0, 3.0)];
            out.push(Case::new("icf_point_loads", to(girder.clone())));
            // The same window wall with the lintel left out of the lateral
            // system: piers are separate cantilevers, the lintel gravity only.
            let mut uncoupled = SpecialWallInput::starter();
            uncoupled.lintel_role = calc_concrete_lateral::LintelRole::Gravity;
            out.push(Case::new("icf_gravity_lintel", to(uncoupled)));
            // The engineer's own values (2026-12-23): a wall pushed until it
            // needs special edges, with its own shear and confinement limits.
            let mut edges = SpecialWallInput::example();
            edges.drift = Some(0.02);
            edges.loads[0].kips = 200.0;
            edges.own = calc_concrete_lateral::OwnValues {
                phi_v: Some(0.6),
                alpha_c: Some(2.2),
                rho_t: Some(0.003),
                phi_t: Some(0.85),
                be_in: Some(24.0),
                s_tie_in: Some(3.5),
                zone_ft: Some(22.0),
                why: "peer review comment 4".into(),
                ..Default::default()
            };
            out.push(Case::new("special_edges_with_own_limits", to(edges)));
            // The girder wall as a storage floor (1.0L with E and W), a taller
            // free height and a wider spread under each load.
            let mut storage = girder;
            storage.point_loads[0].roof_live_kips = 3.0;
            storage.own = calc_concrete_lateral::OwnValues {
                f_l: Some(1.0),
                f_d: Some(1.3),
                phi_b: Some(0.6),
                root: Some(1.0),
                k: Some(0.8),
                lc_ft: Some(12.0),
                phi_s: Some(0.7),
                beta_s: Some(0.4),
                why: "storage floor".into(),
                ..Default::default()
            };
            out.push(Case::new("storage_floor_with_own_factors", to(storage)));
        }
        "building_criteria" => {
            bailey(&mut out);
            // SDC D, light-frame wood with flexible diaphragms: footnote g.
            out.push(Case::new("sdc_d_wood_flexible", sdc_d()));
            let mut c: DesignCriteria = serde_json::from_value(sdc_d()).unwrap();
            c.building_criteria.picks.insert("roof_diaphragm".into(), "rigid".into());
            c.building_criteria.picks.insert("seismic_system".into(), "A.2_ordinary_rc_shear_wall".into());
            c.building_criteria.numbers.insert("stories".into(), 2.0);
            out.push(Case::new("sdc_d_ordinary_concrete_not_permitted", to(c)));
        }
        "building_geometry" => {
            let mut c = DesignCriteria::default();
            let flat = |id: &str, x: f64, len: f64, eave: f64| ses_criteria::Block {
                x,
                length: len,
                width: 30.0,
                eave_ft: eave,
                roof: ses_criteria::RoofForm::Flat,
                ..ses_criteria::Block::new(id, id)
            };
            c.building.blocks = vec![flat("b1", 0.0, 40.0, 20.0), flat("b2", 40.0, 60.0, 10.0)];
            out.push(Case::new("two_story_beside_one", to(c)));
        }
        _ => {}
    }
    out
}

#[test]
fn every_method_matches_its_goldens() {
    let reg = crate::registry();
    let mut failures = String::new();
    for m in reg.iter() {
        if let Err(e) = check(m.as_ref(), &dir(), cases(m.id(), m.blank())) {
            failures.push_str(&e);
        }
    }
    assert!(failures.is_empty(), "\n{failures}");
}

#[test]
fn every_method_has_a_name_and_a_runnable_blank() {
    for m in crate::registry().iter() {
        assert!(!m.name().is_empty() && !m.description().is_empty(), "{}", m.id());
        let out = m.run(&m.blank(), &[]);
        assert!(out.is_ok(), "{}: {:?}", m.id(), out.err());
    }
    let _ = json!(null);
}
