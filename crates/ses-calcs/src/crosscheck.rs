//! The calculators' own tables against the code library. Where they agree
//! the test pins it; where they differ the difference is written down in
//! `docs/codes/verify.md` for aj to rule on (calculator numbers change only
//! with a major method version), and the test pins today's state so the
//! difference cannot drift silently.

use ses_codes::catalog;
use ses_codes::outline::LookupDef;
use ses_criteria::{LiveLoadOccupancy, RiskCategory, TransientCase};

fn lookup(edition: &str, loc: &str) -> &'static LookupDef {
    &catalog()
        .edition(edition)
        .unwrap()
        .provision(loc)
        .unwrap()
        .lookups[0]
}

#[test]
fn importance_factors_match_table_1_5_2() {
    for (rc, id) in [
        (RiskCategory::I, "I"),
        (RiskCategory::II, "II"),
        (RiskCategory::III, "III"),
        (RiskCategory::IV, "IV"),
    ] {
        assert_eq!(
            Some(rc.seismic_importance()),
            lookup("ASCE 7-22", "Table 1.5-2").value(&[id], "Ie")
        );
        assert_eq!(
            Some(rc.seismic_importance()),
            lookup("ASCE 7-16", "Table 1.5-2").value(&[id], "Ie")
        );
        // Is exists only in 7-16.
        assert_eq!(
            Some(rc.snow_importance()),
            lookup("ASCE 7-16", "Table 1.5-2").value(&[id], "Is")
        );
        assert_eq!(None, lookup("ASCE 7-22", "Table 1.5-2").value(&[id], "Is"));
    }
}

#[test]
fn residential_live_loads_match_table_4_3_1() {
    let t = lookup("ASCE 7-22", "Table 4.3-1");
    for (occ, row) in [
        (
            LiveLoadOccupancy::AtticNoStorage,
            "dwelling_uninhabitable_attic_no_storage",
        ),
        (
            LiveLoadOccupancy::AtticWithStorage,
            "dwelling_uninhabitable_attic_storage",
        ),
        (
            LiveLoadOccupancy::Sleeping,
            "dwelling_habitable_attic_sleeping",
        ),
        (LiveLoadOccupancy::DwellingOther, "dwelling_other"),
        (LiveLoadOccupancy::OrdinaryRoof, "roof_ordinary"),
        (LiveLoadOccupancy::DwellingStairs, "dwelling_stairs"),
        (LiveLoadOccupancy::PassengerGarage, "passenger_garage"),
    ] {
        assert_eq!(occ.table_live_psf(), t.value(&[row], "Lo"), "{occ:?}");
    }
}

#[test]
fn wood_load_duration_factors_match_nds_table_2_3_2() {
    let t = lookup("NDS 2024", "Table 2.3.2");
    for (case, row) in [
        (TransientCase::Dead, "permanent"),
        (TransientCase::Live, "ten_years"),
        (TransientCase::Snow, "two_months"),
        (TransientCase::Wind, "ten_minutes"),
        (TransientCase::Seismic, "ten_minutes"),
    ] {
        assert_eq!(Some(case.wood_cd()), t.value(&[row], "CD"), "{case:?}");
    }
}

#[test]
fn flat_roof_snow_follows_the_adopted_edition() {
    // Finding F1 (fixed 2026-12-05): ses-criteria used 7-16 math (Is) under
    // a 7-22 label. It now evaluates the adopted edition's Eq. 7.3-1 from
    // the library, so each frame matches its own formula.
    use ses_criteria::{Adoption, DesignCriteria};
    for (adoption, edition) in [(Adoption::Ibc2021, "ASCE 7-16"), (Adoption::Ibc2024, "ASCE 7-22")] {
        let mut c = DesignCriteria::default();
        c.adoption = adoption;
        c.snow.ground_snow_psf = 40.0;
        c.snow.snow_ce = 1.0;
        c.snow.snow_ct = 1.1;
        c.snow.snow_is = 1.1;
        let f = &catalog().edition(edition).unwrap().provision("Eq. 7.3-1").unwrap().formulas[0];
        let vars = [("Ce", 1.0), ("Ct", 1.1), ("Is", 1.1), ("pg", 40.0)]
            .map(|(k, v)| (k.to_string(), v))
            .into();
        let lib = f.formula.expr.eval(&vars).unwrap();
        let sheet = ses_criteria::flat_roof(&c, &c.frame());
        assert!((sheet.pf.value - lib).abs() < 1e-9, "{edition}");
        assert_eq!(sheet.pf.cite.edition, edition);
    }
}

#[test]
fn tension_size_factors_differ_from_table_4a() {
    // ses-wood's Ft size factor for 2x6 to 2x12 does not match the library's
    // Table 4A row. Pinned until aj checks his supplement (finding F4).
    use ses_wood::{Nominal, tension_size_factor};
    let t = lookup("NDS 2024", "Table 4A");
    assert_eq!(
        Some(tension_size_factor(Nominal::N2x4)),
        t.value(&["2-4", "Ft"], "CF")
    );
    for (nom, width) in [
        (Nominal::N2x6, "6"),
        (Nominal::N2x8, "8"),
        (Nominal::N2x10, "10"),
        (Nominal::N2x12, "12"),
    ] {
        assert_ne!(
            Some(tension_size_factor(nom)),
            t.value(&[width, "Ft"], "CF"),
            "{nom:?} now agrees: update verify.md F4"
        );
    }
}

#[test]
fn seismic_strength_combination_reads_the_adopted_snow_factor() {
    // Finding F2 (fixed 2026-12-05): ses-criteria had 0.2S (7-16) under a
    // 7-22 label. Combinations now come from the library's 2.3.6 table.
    let combos = ses_criteria::combinations::strength_combinations(Default::default());
    let e = combos
        .iter()
        .find(|c| c.seismic > 0.0 && c.dead > 1.0)
        .unwrap();
    let t22 = lookup("ASCE 7-22", "2.3.6");
    assert_eq!(Some(e.snow), t22.value(&["6"], "fS"));
    assert_eq!(e.loc, "2.3.6 (6)");
}

fn lookups(edition: &str, loc: &str) -> &'static [LookupDef] {
    &catalog()
        .edition(edition)
        .unwrap()
        .provision(loc)
        .unwrap()
        .lookups
}

fn eq(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn sdpws_diaphragm_tables_match_ses_wood() {
    use ses_wood::diaphragm::{
        CommonNail, FramingFace, LookupKey, NailSpacing, PanelCase, PanelGrade, PanelMaterial,
        PanelThickness, lookup as dia_lookup,
    };

    let thickness = |s: &str| match s {
        "3/8" => PanelThickness::T3_8,
        "7/16" => PanelThickness::T7_16,
        "15/32" => PanelThickness::T15_32,
        "19/32" => PanelThickness::T19_32,
        other => panic!("thickness {other}"),
    };
    let nail = |s: &str| match s {
        "6d" => CommonNail::N6d,
        "8d" => CommonNail::N8d,
        "10d" => CommonNail::N10d,
        other => panic!("nail {other}"),
    };
    let face = |s: &str| match s {
        "2in" => FramingFace::TwoInch,
        "3in" => FramingFace::ThreeInch,
        other => panic!("face {other}"),
    };
    let spacing = |s: &str| match s {
        "6in" => NailSpacing::S6,
        "4in" => NailSpacing::S4,
        "2.5in" => NailSpacing::S2_5,
        "2in" => NailSpacing::S2,
        other => panic!("spacing {other}"),
    };

    let tabs = lookups("SDPWS 2021", "Table 4.2A");
    assert_eq!(tabs.len(), 2);
    for row in &tabs[0].rows {
        let [t, n, f, s] = row.keys.as_slice() else {
            panic!("blocked row keys {:?}", row.keys);
        };
        let key = LookupKey {
            grade: PanelGrade::RatedSheathing,
            material: PanelMaterial::Osb,
            thickness: thickness(t),
            nail: nail(n),
            blocked: true,
            case: PanelCase::Case1,
            face: face(f),
            spacing: spacing(s),
            high_load: false,
        };
        let e = dia_lookup(key).unwrap_or_else(|err| panic!("{row:?}: {err}"));
        assert!(eq(e.vn, row.values[0].unwrap()), "vn {:?}", row.keys);
        assert!(eq(e.ga, row.values[1].unwrap()), "Ga_osb {:?}", row.keys);
        let ply = LookupKey {
            material: PanelMaterial::Plywood,
            ..key
        };
        let e = dia_lookup(ply).unwrap();
        assert!(eq(e.ga, row.values[2].unwrap()), "Ga_ply {:?}", row.keys);
    }
    for row in &tabs[1].rows {
        let [t, n, g] = row.keys.as_slice() else {
            panic!("unblocked row keys {:?}", row.keys);
        };
        let case = match g.as_str() {
            "case1" => PanelCase::Case1,
            "cases2-6" => PanelCase::Case3,
            other => panic!("case_group {other}"),
        };
        let key = LookupKey {
            grade: PanelGrade::RatedSheathing,
            material: PanelMaterial::Osb,
            thickness: thickness(t),
            nail: nail(n),
            blocked: false,
            case,
            face: FramingFace::TwoInch,
            spacing: NailSpacing::S6,
            high_load: false,
        };
        let e = dia_lookup(key).unwrap_or_else(|err| panic!("{row:?}: {err}"));
        assert!(eq(e.vn, row.values[0].unwrap()), "vn {:?}", row.keys);
        assert!(eq(e.ga, row.values[1].unwrap()), "Ga_osb {:?}", row.keys);
        let ply = LookupKey {
            material: PanelMaterial::Plywood,
            ..key
        };
        let e = dia_lookup(ply).unwrap();
        assert!(eq(e.ga, row.values[2].unwrap()), "Ga_ply {:?}", row.keys);
    }

    let high = &lookups("SDPWS 2021", "Table 4.2C")[0];
    for row in &high.rows {
        let [t, n, s] = row.keys.as_slice() else {
            panic!("high-load row keys {:?}", row.keys);
        };
        let key = LookupKey {
            grade: PanelGrade::RatedSheathing,
            material: PanelMaterial::Osb,
            thickness: thickness(t),
            nail: nail(n),
            blocked: true,
            case: PanelCase::Case1,
            face: FramingFace::ThreeInch,
            spacing: spacing(s),
            high_load: true,
        };
        let e = dia_lookup(key).unwrap_or_else(|err| panic!("{row:?}: {err}"));
        assert!(eq(e.vn, row.values[0].unwrap()), "vn {:?}", row.keys);
        assert!(eq(e.ga, row.values[1].unwrap()), "Ga_osb {:?}", row.keys);
        let ply = LookupKey {
            material: PanelMaterial::Plywood,
            ..key
        };
        let e = dia_lookup(ply).unwrap();
        assert!(eq(e.ga, row.values[2].unwrap()), "Ga_ply {:?}", row.keys);
    }
}

#[test]
fn sdpws_shearwall_tables_match_ses_wood() {
    use ses_wood::diaphragm::{CommonNail, FramingFace, PanelGrade, PanelMaterial, PanelThickness};
    use ses_wood::shearwall::{
        EdgeSpacing, FiberboardSpacing, FiberboardThickness, GypsumEdgeSpacing, GypsumFastener,
        GypsumOrientation, GypsumThickness, LumberLayout, PlasterFastener, PlasterSpacing,
        SheathingFace, lookup_face, perforated_co,
    };

    let thickness = |s: &str| match s {
        "3/8" => PanelThickness::T3_8,
        "7/16" => PanelThickness::T7_16,
        "15/32" => PanelThickness::T15_32,
        "19/32" => PanelThickness::T19_32,
        other => panic!("thickness {other}"),
    };
    let nail = |s: &str| match s {
        "6d" => CommonNail::N6d,
        "8d" => CommonNail::N8d,
        "10d" => CommonNail::N10d,
        other => panic!("nail {other}"),
    };
    let edge = |s: &str| match s {
        "6in" => EdgeSpacing::S6,
        "4in" => EdgeSpacing::S4,
        "3in" => EdgeSpacing::S3,
        "2in" => EdgeSpacing::S2,
        other => panic!("edge {other}"),
    };
    let grade = |s: &str| match s {
        "rated" => PanelGrade::RatedSheathing,
        "struct_I" => PanelGrade::StructuralI,
        other => panic!("grade {other}"),
    };

    let tabs = lookups("SDPWS 2021", "Table 4.3A");
    assert_eq!(tabs.len(), 2);
    for row in &tabs[0].rows {
        let [g, t, n, s, b] = row.keys.as_slice() else {
            panic!("wsp row keys {:?}", row.keys);
        };
        let blocked = b == "blocked";
        let spacing = edge(s);
        let framing = if matches!(spacing, EdgeSpacing::S3 | EdgeSpacing::S2) {
            FramingFace::ThreeInch
        } else {
            FramingFace::TwoInch
        };
        let make = |material| SheathingFace::WoodStructuralPanel {
            grade: grade(g),
            material,
            thickness: thickness(t),
            nail: nail(n),
            spacing,
            face: framing,
            blocked,
            inside_face_holdown: false,
        };
        let e = lookup_face(&make(PanelMaterial::Osb)).unwrap_or_else(|err| panic!("{row:?}: {err}"));
        assert!(eq(e.vn, row.values[0].unwrap()), "vn {:?}", row.keys);
        assert!(eq(e.ga, row.values[1].unwrap()), "Ga_osb {:?}", row.keys);
        let e = lookup_face(&make(PanelMaterial::Plywood)).unwrap();
        assert!(eq(e.ga, row.values[2].unwrap()), "Ga_ply {:?}", row.keys);
    }
    for row in &tabs[1].rows {
        let [t, s] = row.keys.as_slice() else {
            panic!("fiberboard row keys {:?}", row.keys);
        };
        let thickness = match t.as_str() {
            "1/2" => FiberboardThickness::Half,
            "25/32" => FiberboardThickness::TwentyFiveThirtySeconds,
            other => panic!("fb thickness {other}"),
        };
        let spacing = match s.as_str() {
            "4in" => FiberboardSpacing::S4,
            "3in" => FiberboardSpacing::S3,
            "2in" => FiberboardSpacing::S2,
            other => panic!("fb spacing {other}"),
        };
        let face = SheathingFace::Fiberboard { thickness, spacing };
        let e = lookup_face(&face).unwrap_or_else(|err| panic!("{row:?}: {err}"));
        assert!(eq(e.vn, row.values[0].unwrap()), "vn {:?}", row.keys);
        assert!(eq(e.ga, row.values[1].unwrap()), "Ga {:?}", row.keys);
        let wind_only = row.values[2].unwrap() > 0.5;
        assert_eq!(e.wind_only, wind_only, "wind_only {:?}", row.keys);
    }

    let tabs = lookups("SDPWS 2021", "Table 4.3C");
    assert_eq!(tabs.len(), 2);
    for row in &tabs[0].rows {
        let [t, f, e, b] = row.keys.as_slice() else {
            panic!("gypsum row keys {:?}", row.keys);
        };
        let thickness = match t.as_str() {
            "1/2" => GypsumThickness::Half,
            "5/8" => GypsumThickness::FiveEighths,
            other => panic!("gyp thickness {other}"),
        };
        let fastener = match f.as_str() {
            "nail" => GypsumFastener::Nail,
            "screw" => GypsumFastener::Screw,
            other => panic!("gyp fastener {other}"),
        };
        let edge = match e.as_str() {
            "7in" => GypsumEdgeSpacing::S7,
            "4in" => GypsumEdgeSpacing::S4,
            other => panic!("gyp edge {other}"),
        };
        let face = SheathingFace::Gypsum {
            thickness,
            fastener,
            edge_spacing: edge,
            blocked: b == "blocked",
            orientation: GypsumOrientation::Parallel,
        };
        let cap = lookup_face(&face).unwrap_or_else(|err| panic!("{row:?}: {err}"));
        assert!(eq(cap.vn, row.values[0].unwrap()), "vn {:?}", row.keys);
        assert!(eq(cap.ga, row.values[1].unwrap()), "Ga {:?}", row.keys);
    }
    for row in &tabs[1].rows {
        let [f, s] = row.keys.as_slice() else {
            panic!("plaster row keys {:?}", row.keys);
        };
        let fastener = match f.as_str() {
            "no11" => PlasterFastener::NailNo11,
            "no12" => PlasterFastener::NailNo12,
            other => panic!("plaster fastener {other}"),
        };
        let spacing = match s.as_str() {
            "6in" => PlasterSpacing::S6,
            "4in" => PlasterSpacing::S4,
            other => panic!("plaster spacing {other}"),
        };
        let face = SheathingFace::Plaster { fastener, spacing };
        let cap = lookup_face(&face).unwrap_or_else(|err| panic!("{row:?}: {err}"));
        assert!(eq(cap.vn, row.values[0].unwrap()), "vn {:?}", row.keys);
        assert!(eq(cap.ga, row.values[1].unwrap()), "Ga {:?}", row.keys);
    }

    let lumber = &lookups("SDPWS 2021", "Table 4.3D")[0];
    for row in &lumber.rows {
        let [layout] = row.keys.as_slice() else {
            panic!("lumber row keys {:?}", row.keys);
        };
        let layout = match layout.as_str() {
            "horizontal" => LumberLayout::Horizontal,
            "single_diagonal" => LumberLayout::SingleDiagonal,
            "double_diagonal" => LumberLayout::DoubleDiagonal,
            other => panic!("layout {other}"),
        };
        let face = SheathingFace::Lumber { layout };
        let cap = lookup_face(&face).unwrap_or_else(|err| panic!("{row:?}: {err}"));
        assert!(eq(cap.vn, row.values[0].unwrap()), "vn {:?}", row.keys);
        assert!(eq(cap.ga, row.values[1].unwrap()), "Ga {:?}", row.keys);
    }

    let co = &lookups("SDPWS 2021", "Table 4.3.5.6")[0];
    let opening_ratios = [1.0 / 3.0, 0.5, 2.0 / 3.0, 5.0 / 6.0, 1.0];
    for row in &co.rows {
        let pct: f64 = row.keys[0].parse().unwrap();
        for (i, &ratio) in opening_ratios.iter().enumerate() {
            let got = perforated_co(pct / 100.0, ratio).unwrap();
            let want = row.values[i].unwrap();
            assert!(
                eq(got, want),
                "Co at {pct}% opening {ratio}: wood {got} library {want}"
            );
        }
    }
}

/// Library expressions for the special wall, evaluated on the same inputs as
/// the Rust functions, so a coefficient cannot drift.
#[test]
fn special_wall_matches_aci_318_19() {
    use ses_concrete::rebar::Bar;
    use ses_concrete::wall::{
        alpha_c, ash_over_s, displacement_c_limit, drift_capacity, drift_width, ordinary_tie_spacing,
        rho_table_11_6, so,
    };
    use std::collections::HashMap;

    fn eval(loc: &str, output: &str, vars: &[(&str, f64)]) -> f64 {
        let ed = catalog().edition("ACI 318-19").unwrap();
        let p = ed.provision(loc).unwrap_or_else(|| panic!("no {loc}"));
        let f = p
            .formulas
            .iter()
            .find(|f| f.formula.output == output)
            .unwrap_or_else(|| panic!("{loc} has no {output}"));
        let map: HashMap<String, f64> = vars.iter().map(|(k, v)| ((*k).into(), *v)).collect();
        f.formula
            .expr
            .eval(&map)
            .unwrap_or_else(|e| panic!("{loc} {output}: {e}"))
    }

    for ratio in [1.0, 1.5, 1.75, 2.0, 3.0] {
        let got = alpha_c(ratio);
        let lib = eval("18.10.4.1", "alpha", &[("hw", ratio), ("lw", 1.0)]);
        assert!(eq(got, lib), "αc at {ratio}: rust {got} library {lib}");
    }
    let vn = eval(
        "18.10.4.1",
        "Vn",
        &[
            ("Acv", 100.0),
            ("alpha", 2.0),
            ("lambda", 1.0),
            ("fc", 4000.0),
            ("rho_t", 0.0025),
            ("fy", 60_000.0),
        ],
    );
    let rust_vn = 100.0 * (2.0 * 4000.0_f64.sqrt() + 0.0025 * 60_000.0);
    assert!(eq(vn, rust_vn), "{vn} vs {rust_vn}");
    let cap = eval("18.10.4.4", "Vnmax", &[("Acv", 100.0), ("fc", 4000.0)]);
    assert!(eq(cap, 8.0 * 100.0 * 4000.0_f64.sqrt()));
    assert!(eq(
        eval("18.10.4.3", "flag", &[("hw", 2.0), ("lw", 1.0)]),
        1.0
    ));
    assert!(eq(
        eval("18.10.4.3", "flag", &[("hw", 2.5), ("lw", 1.0)]),
        0.0
    ));
    let ash_a = eval(
        "Eq. 18.7.5.4a",
        "Ash_s",
        &[
            ("fc", 5000.0),
            ("fyt", 60_000.0),
            ("Ag", 288.0),
            ("Ach", 236.25),
            ("bc", 10.5),
        ],
    );
    let ash_b = eval(
        "Eq. 18.7.5.4b",
        "Ash_s",
        &[("fc", 5000.0), ("fyt", 60_000.0), ("bc", 10.5)],
    );
    assert!(eq(
        ash_over_s(5000.0, 60_000.0, 288.0, 236.25, 10.5),
        ash_a.max(ash_b)
    ));
    assert!(eq(so(8.0), eval("18.7.5.3", "so", &[("hx", 8.0)])));
    assert!(eq(
        eval("18.10.6.4", "lbe", &[("c", 40.0), ("lw", 240.0)]),
        (40.0 - 24.0_f64).max(20.0)
    ));
    assert!(eq(
        eval("18.10.6.2", "clim", &[("lw", 240.0), ("driftu", 0.01)]),
        displacement_c_limit(240.0, 0.01)
    ));
    assert!(eq(
        eval("18.10.6.2", "bdrift", &[("c", 30.0), ("lw", 144.0)]),
        drift_width(30.0, 144.0)
    ));
    for (lw, b, c, ve, fc, acv) in [
        (120.0, 24.0, 10.0, 50_000.0, 4000.0, 2880.0),
        (240.0, 6.0, 30.0, 0.0, 2500.0, 1440.0),
    ] {
        let lib = eval(
            "18.10.6.2",
            "dcap",
            &[
                ("lw", lw),
                ("b", b),
                ("c", c),
                ("Ve", ve),
                ("fc", fc),
                ("Acv", acv),
            ],
        );
        let rust = drift_capacity(lw, b, c, ve, fc, acv);
        assert!(eq(lib, rust), "δc/hw: library {lib} rust {rust}");
    }
    assert!(eq(
        eval(
            "18.10.6.4",
            "b12",
            &[("hw", 480.0), ("lw", 240.0), ("c", 90.0)]
        ),
        12.0
    ));
    // Strut-and-tie lintel (Chapter 23, 18.10.7.2).
    {
        use ses_concrete::wall::{LintelStmInput, MIN_ANGLE_DEG, SEISMIC_FCE, lintel_stm};
        let base = LintelStmInput {
            ln: 36.0,
            h: 24.0,
            t: 6.0,
            fc: 2500.0,
            fy: 60_000.0,
            fyt: 60_000.0,
            lambda: 1.0,
            cover: 1.5,
            chord_count: 2,
            chord_bar: Bar::N5,
            hook_bar: Bar::N4,
            hook_spacing: 8.0,
            rho_h: 0.003,
            rho_v: 0.003,
            vu: 10_000.0,
            seismic: false,
        };
        let m = lintel_stm(base);
        let betas = lookup("ACI 318-19", "Table 23.4.3a")
            .value(&["interior", "satisfies_23_5"], "betas")
            .unwrap();
        let betan = lookup("ACI 318-19", "Table 23.9.2").value(&["CCT"], "betan").unwrap();
        let fce = eval(
            "Eq. 23.4.3",
            "fce",
            &[("betac", 1.0), ("betas", betas.min(betan)), ("fc", 2500.0)],
        );
        assert!(eq(m.fce, fce), "fce rust {} library {fce}", m.fce);
        let seismic = lintel_stm(LintelStmInput { seismic: true, ..base });
        assert!(eq(seismic.fce, fce * SEISMIC_FCE));
        assert!(eq(eval("23.2.7", "thmin", &[]), MIN_ANGLE_DEG));
        assert!(eq(
            eval(
                "18.10.7.2",
                "Vdiag",
                &[("lambda", 1.0), ("fc", 2500.0), ("Acw", 24.0 * 6.0)]
            ),
            m.v_diagonal
        ));
        assert!(eq(
            eval("23.7", "Fnt", &[("As", m.chord_area), ("fy", 60_000.0)]) * 0.75,
            m.phi_fnt
        ));
    }
    let spacing = lookup("ACI 318-19", "Table 18.10.6.5b");
    for (fy, grade) in [(60_000.0, "g60"), (80_000.0, "g80"), (100_000.0, "g100")] {
        for (near, region) in [(true, "near"), (false, "other")] {
            let db = Bar::N5.dia();
            let n = spacing.value(&[grade, region], "ndb").unwrap();
            let cap = spacing.value(&[grade, region], "smax").unwrap();
            assert!(
                eq(ordinary_tie_spacing(fy, db, near), (n * db).min(cap)),
                "{grade} {region}"
            );
        }
    }
    assert!(eq(eval("18.10.6.2", "driftu", &[("drift", 0.001)]), 0.005));
    assert!(eq(
        eval(
            "21.2.4.1",
            "phiv",
            &[("Mn", 1000.0), ("Mu", 500.0), ("Vu", 400.0), ("Vn", 700.0)],
        ),
        0.60
    ));
    assert!(eq(eval("20.2.2.4", "fys", &[("fy", 80_000.0)]), 60_000.0));
    assert!(eq(eval("18.10.6.4", "hxmax", &[("h", 12.0)]), 8.0));
    assert!(eq(
        eval("18.10.6.5", "rhobe", &[("fy", 60_000.0)]),
        400.0 / 60_000.0
    ));

    let table = lookup("ACI 318-19", "Table 11.6.1");
    let (rl, rt) = rho_table_11_6(Bar::N5, 60_000.0);
    assert_eq!(
        Some(rl),
        table.value(&["no5_or_smaller", "ge60000"], "rho_l")
    );
    assert_eq!(
        Some(rt),
        table.value(&["no5_or_smaller", "ge60000"], "rho_t")
    );
    let (rl, rt) = rho_table_11_6(Bar::N6, 60_000.0);
    assert_eq!(Some(rl), table.value(&["larger_than_no5", "any"], "rho_l"));
    assert_eq!(Some(rt), table.value(&["larger_than_no5", "any"], "rho_t"));
}
