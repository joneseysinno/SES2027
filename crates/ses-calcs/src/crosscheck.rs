//! The calculators' own tables against the code library. Where they agree
//! the test pins it; where they differ the difference is written down in
//! `docs/codes/verify.md` for aj to rule on (calculator numbers change only
//! with a major method version), and the test pins today's state so the
//! difference cannot drift silently.

use ses_codes::catalog;
use ses_codes::outline::LookupDef;
use ses_criteria::{LiveLoadOccupancy, RiskCategory, SnowCriteria, TransientCase};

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
fn flat_roof_snow_follows_7_16_not_7_22() {
    // ses-criteria labels its snow ASCE 7-22 but computes 0.7 Ce Ct Is pg
    // with the 7-16 minimum (Is pg up to 20 psf, then 20 Is). Pinned until
    // aj rules; see docs/codes/verify.md (finding F1).
    let f16 = &catalog()
        .edition("ASCE 7-16")
        .unwrap()
        .provision("Eq. 7.3-1")
        .unwrap()
        .formulas[0];
    let snow = SnowCriteria {
        ground_snow_psf: 40.0,
        snow_ce: 1.0,
        snow_ct: 1.1,
        snow_is: 1.1,
        flat_roof_snow_psf: None,
    };
    let vars = [("Ce", 1.0), ("Ct", 1.1), ("Is", 1.1), ("pg", 40.0)]
        .map(|(k, v)| (k.to_string(), v))
        .into();
    let pf16 = f16.formula.expr.eval(&vars).unwrap();
    assert!((snow.computed_flat_roof_psf() - pf16).abs() < 1e-9);
    // Under 7-22 (no Is) the same site gives a different pf.
    let f22 = &catalog()
        .edition("ASCE 7-22")
        .unwrap()
        .provision("Eq. 7.3-1")
        .unwrap()
        .formulas[0];
    let pf22 = f22.formula.expr.eval(&vars).unwrap();
    assert!((pf16 - pf22).abs() > 1.0);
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
fn seismic_strength_combination_uses_the_7_16_snow_factor() {
    // ses-criteria's "1.2D + 1.0E + f1 L + 0.2S" (cited 2.3.1 (5)) is the
    // ASCE 7-16 snow factor; 7-22 combination 6 (2.3.6) uses 0.15S (F2).
    let combos = ses_criteria::combinations::strength_combinations(Default::default());
    let e = combos
        .iter()
        .find(|c| c.seismic > 0.0 && c.dead > 1.0)
        .unwrap();
    let t22 = lookup("ASCE 7-22", "2.3.6");
    let t16 = lookup("ASCE 7-16", "2.3.6");
    assert_eq!(Some(e.snow), t16.value(&["6"], "fS"));
    assert_ne!(Some(e.snow), t22.value(&["6"], "fS"));
}
