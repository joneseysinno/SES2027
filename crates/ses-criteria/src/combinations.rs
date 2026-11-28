//! ASCE 7-22 Chapter 2 load combinations.
//!
//! IBC 2024 §1605 adopts these. IRC engineered design (R301.1) uses the same
//! path. Strength (§2.3) and ASD (§2.4) are both available; the receiving
//! calculator picks which set to apply to an unfactored [`CaseLoads`] link.

use serde::{Deserialize, Serialize};
use ses_check::{CaseLoad, CaseLoads, LoadCase};

/// Which Chapter 2 set is being applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombinationSet {
    /// ASCE 7-22 §2.3 strength design (LRFD).
    Strength,
    /// ASCE 7-22 §2.4 allowable stress design.
    Asd,
}

/// Transient case that controls wood CD when this combination governs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransientCase {
    Dead,
    Live,
    Snow,
    Wind,
    Seismic,
}

impl TransientCase {
    pub fn wood_cd(self) -> f64 {
        match self {
            Self::Dead => 0.9,
            Self::Live => 1.0,
            Self::Snow => 1.15,
            Self::Wind | Self::Seismic => 1.6,
        }
    }

    pub fn from_load(case: LoadCase) -> Self {
        match case {
            LoadCase::Dead => Self::Dead,
            LoadCase::Live | LoadCase::RoofLive | LoadCase::Rain | LoadCase::Earth => Self::Live,
            LoadCase::Snow => Self::Snow,
            LoadCase::Wind => Self::Wind,
            LoadCase::Seismic => Self::Seismic,
        }
    }
}

/// Factors applied to one unfactored [`CaseLoads`] set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Combination {
    pub name: String,
    pub set: CombinationSet,
    pub loc: String,
    pub dead: f64,
    pub live: f64,
    pub roof_live: f64,
    pub snow: f64,
    pub rain: f64,
    pub wind: f64,
    pub seismic: f64,
    /// Factor on H when earth pressure adds to the primary effect.
    pub earth: f64,
    /// Factor on H when permanent earth pressure counteracts (ASCE 7 / ACI 5.3.8).
    pub earth_counteract: f64,
    pub transient: TransientCase,
}

impl Combination {
    pub fn factor(&self, case: LoadCase) -> f64 {
        match case {
            LoadCase::Dead => self.dead,
            LoadCase::Live => self.live,
            LoadCase::RoofLive => self.roof_live,
            LoadCase::Snow => self.snow,
            LoadCase::Rain => self.rain,
            LoadCase::Wind => self.wind,
            LoadCase::Seismic => self.seismic,
            LoadCase::Earth => self.earth,
        }
    }

    /// Combine unfactored effects. `earth_adds` picks `earth` vs `earth_counteract`.
    pub fn apply(&self, loads: &CaseLoads, earth_adds: bool) -> CombinedEffects {
        let mut axial = 0.0;
        let mut shear = 0.0;
        let mut moment = 0.0;
        for load in &loads.loads {
            let f = if load.case == LoadCase::Earth && !earth_adds {
                self.earth_counteract
            } else {
                self.factor(load.case)
            };
            axial += f * load.axial;
            shear += f * load.shear;
            moment += f * load.moment;
        }
        CombinedEffects {
            name: self.name.clone(),
            set: self.set,
            axial,
            shear,
            moment,
            transient: self.transient,
            earth_adds,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CombinedEffects {
    pub name: String,
    pub set: CombinationSet,
    pub axial: f64,
    pub shear: f64,
    pub moment: f64,
    pub transient: TransientCase,
    pub earth_adds: bool,
}

/// Live-load factor f1 from ASCE 7-22 §2.3.1: 1.0 for public assembly and
/// passenger-garage live loads, otherwise 0.5.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComboOptions {
    pub f1: f64,
    /// SDS for Ev = 0.2 SDS D vertical seismic. Zero skips Ev.
    pub sds: f64,
    pub include_wind: bool,
    pub include_seismic: bool,
    pub include_earth: bool,
}

impl Default for ComboOptions {
    fn default() -> Self {
        Self {
            f1: 0.5,
            sds: 0.0,
            include_wind: true,
            include_seismic: true,
            include_earth: true,
        }
    }
}

impl ComboOptions {
    pub fn garage() -> Self {
        Self {
            f1: 1.0,
            ..Self::default()
        }
    }
}

fn strength(
    name: &str,
    loc: &str,
    dead: f64,
    live: f64,
    roof: f64,
    snow: f64,
    rain: f64,
    wind: f64,
    seismic: f64,
    earth: f64,
    earth_c: f64,
    transient: TransientCase,
) -> Combination {
    Combination {
        name: name.into(),
        set: CombinationSet::Strength,
        loc: loc.into(),
        dead,
        live,
        roof_live: roof,
        snow,
        rain,
        wind,
        seismic,
        earth,
        earth_counteract: earth_c,
        transient,
    }
}

fn asd(
    name: &str,
    loc: &str,
    dead: f64,
    live: f64,
    roof: f64,
    snow: f64,
    rain: f64,
    wind: f64,
    seismic: f64,
    earth: f64,
    earth_c: f64,
    transient: TransientCase,
) -> Combination {
    Combination {
        name: name.into(),
        set: CombinationSet::Asd,
        loc: loc.into(),
        dead,
        live,
        roof_live: roof,
        snow,
        rain,
        wind,
        seismic,
        earth,
        earth_counteract: earth_c,
        transient,
    }
}

/// ASCE 7-22 §2.3.1 basic combinations. Lr, S, and R occupy one alternative
/// slot: callers expand with [`expand_roof_slot`].
pub fn strength_combinations(opts: ComboOptions) -> Vec<Combination> {
    let f1 = opts.f1;
    let eh = if opts.include_earth { 1.6 } else { 0.0 };
    let eh_c = if opts.include_earth { 0.9 } else { 0.0 };
    let mut out = vec![
        strength(
            "1.4D",
            "2.3.1 (1)",
            1.4,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            eh,
            eh_c,
            TransientCase::Dead,
        ),
        strength(
            "1.2D + 1.6L + 0.5(Lr or S or R)",
            "2.3.1 (2)",
            1.2,
            1.6,
            0.5,
            0.5,
            0.5,
            0.0,
            0.0,
            eh,
            eh_c,
            TransientCase::Live,
        ),
        strength(
            "1.2D + 1.6(Lr or S or R) + f1 L",
            "2.3.1 (3)",
            1.2,
            f1,
            1.6,
            1.6,
            1.6,
            0.0,
            0.0,
            eh,
            eh_c,
            TransientCase::Snow,
        ),
    ];
    if opts.include_wind {
        out.push(strength(
            "1.2D + 1.0W + f1 L + 0.5(Lr or S or R)",
            "2.3.1 (4)",
            1.2,
            f1,
            0.5,
            0.5,
            0.5,
            1.0,
            0.0,
            eh,
            eh_c,
            TransientCase::Wind,
        ));
        out.push(strength(
            "0.9D + 1.0W",
            "2.3.1 (6)",
            0.9,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            eh,
            eh_c,
            TransientCase::Wind,
        ));
    }
    if opts.include_seismic {
        // Ev = 0.2 SDS D is folded into the dead factor when SDS is known.
        let d_plus = 1.2 + 0.2 * opts.sds;
        let d_minus = 0.9 - 0.2 * opts.sds;
        out.push(strength(
            "1.2D + 1.0E + f1 L + 0.2S",
            "2.3.1 (5)",
            d_plus,
            f1,
            0.0,
            0.2,
            0.0,
            0.0,
            1.0,
            eh,
            eh_c,
            TransientCase::Seismic,
        ));
        out.push(strength(
            "0.9D + 1.0E",
            "2.3.1 (7)",
            d_minus.max(0.0),
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            eh,
            eh_c,
            TransientCase::Seismic,
        ));
    }
    out
}

/// ASCE 7-22 §2.4.1 basic combinations.
pub fn asd_combinations(opts: ComboOptions) -> Vec<Combination> {
    let eh = if opts.include_earth { 1.0 } else { 0.0 };
    let eh_c = if opts.include_earth { 0.6 } else { 0.0 };
    let mut out = vec![
        asd(
            "D",
            "2.4.1 (1)",
            1.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            eh,
            eh_c,
            TransientCase::Dead,
        ),
        asd(
            "D + L",
            "2.4.1 (2)",
            1.0,
            1.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            eh,
            eh_c,
            TransientCase::Live,
        ),
        asd(
            "D + (Lr or S or R)",
            "2.4.1 (3)",
            1.0,
            0.0,
            1.0,
            1.0,
            1.0,
            0.0,
            0.0,
            eh,
            eh_c,
            TransientCase::Snow,
        ),
        asd(
            "D + 0.75L + 0.75(Lr or S or R)",
            "2.4.1 (4)",
            1.0,
            0.75,
            0.75,
            0.75,
            0.75,
            0.0,
            0.0,
            eh,
            eh_c,
            TransientCase::Live,
        ),
    ];
    if opts.include_wind {
        out.push(asd(
            "D + 0.6W",
            "2.4.1 (5)",
            1.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.6,
            0.0,
            eh,
            eh_c,
            TransientCase::Wind,
        ));
        out.push(asd(
            "D + 0.75L + 0.75(0.6W) + 0.75(Lr or S or R)",
            "2.4.1 (6)",
            1.0,
            0.75,
            0.75,
            0.75,
            0.75,
            0.45,
            0.0,
            eh,
            eh_c,
            TransientCase::Wind,
        ));
        out.push(asd(
            "0.6D + 0.6W",
            "2.4.1 (8)",
            0.6,
            0.0,
            0.0,
            0.0,
            0.0,
            0.6,
            0.0,
            eh,
            eh_c,
            TransientCase::Wind,
        ));
    }
    if opts.include_seismic {
        out.push(asd(
            "D + 0.7E",
            "2.4.1 (5a)",
            1.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.7,
            eh,
            eh_c,
            TransientCase::Seismic,
        ));
        out.push(asd(
            "D + 0.75L + 0.75(0.7E) + 0.75S",
            "2.4.1 (6a)",
            1.0,
            0.75,
            0.0,
            0.75,
            0.0,
            0.0,
            0.525,
            eh,
            eh_c,
            TransientCase::Seismic,
        ));
        out.push(asd(
            "0.6D + 0.7E",
            "2.4.1 (8a)",
            0.6,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.7,
            eh,
            eh_c,
            TransientCase::Seismic,
        ));
    }
    out
}

/// Expand a combination that places Lr, S, and R in one slot into three
/// mutually exclusive combinations. Cases with a zero factor on that slot
/// are left unchanged.
pub fn expand_roof_slot(combo: &Combination, loads: &CaseLoads) -> Vec<Combination> {
    let has_lr = loads.axial(LoadCase::RoofLive) != 0.0
        || loads.shear(LoadCase::RoofLive) != 0.0
        || loads.moment(LoadCase::RoofLive) != 0.0;
    let has_s = loads.axial(LoadCase::Snow) != 0.0
        || loads.shear(LoadCase::Snow) != 0.0
        || loads.moment(LoadCase::Snow) != 0.0;
    let has_r = loads.axial(LoadCase::Rain) != 0.0
        || loads.shear(LoadCase::Rain) != 0.0
        || loads.moment(LoadCase::Rain) != 0.0;

    let slot = combo.roof_live.max(combo.snow).max(combo.rain);
    if slot == 0.0 {
        return vec![combo.clone()];
    }

    let mut alts = Vec::new();
    for (case, present, name_bit, transient) in [
        (LoadCase::RoofLive, has_lr || (!has_s && !has_r), "Lr", TransientCase::Live),
        (LoadCase::Snow, has_s || (!has_lr && !has_r), "S", TransientCase::Snow),
        (LoadCase::Rain, has_r, "R", TransientCase::Live),
    ] {
        if !present && case != LoadCase::Snow && case != LoadCase::RoofLive {
            continue;
        }
        if !present {
            continue;
        }
        let mut c = combo.clone();
        c.roof_live = 0.0;
        c.snow = 0.0;
        c.rain = 0.0;
        match case {
            LoadCase::RoofLive => c.roof_live = slot,
            LoadCase::Snow => c.snow = slot,
            LoadCase::Rain => c.rain = slot,
            _ => {}
        }
        c.name = combo.name.replace("(Lr or S or R)", name_bit);
        if c.transient == TransientCase::Snow || combo.name.contains("(Lr or S or R)") {
            c.transient = transient;
        }
        alts.push(c);
    }
    if alts.is_empty() {
        vec![combo.clone()]
    } else {
        alts
    }
}

/// Apply a combination set to unfactored loads, expanding the roof slot.
pub fn apply_all(
    combos: &[Combination],
    loads: &CaseLoads,
    earth_adds: bool,
) -> Vec<CombinedEffects> {
    let mut out = Vec::new();
    for combo in combos {
        for expanded in expand_roof_slot(combo, loads) {
            out.push(expanded.apply(loads, earth_adds));
        }
    }
    out
}

/// Sum unfactored axial (or any scalar) by case into a CaseLoads of axial-only.
pub fn axial_only(cases: &[(LoadCase, f64)]) -> CaseLoads {
    CaseLoads::new(
        cases
            .iter()
            .map(|&(case, axial)| CaseLoad::new(case, axial, 0.0, 0.0))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_loads() -> CaseLoads {
        CaseLoads::new(vec![
            CaseLoad::new(LoadCase::Dead, 10.0, 0.0, 100.0),
            CaseLoad::new(LoadCase::Live, 20.0, 0.0, 200.0),
            CaseLoad::new(LoadCase::Snow, 5.0, 0.0, 50.0),
            CaseLoad::new(LoadCase::Earth, 8.0, 40.0, 0.0),
        ])
    }

    #[test]
    fn strength_dead_only() {
        let combos = strength_combinations(ComboOptions {
            include_wind: false,
            include_seismic: false,
            include_earth: false,
            ..ComboOptions::default()
        });
        let effects = apply_all(&combos, &sample_loads(), true);
        let d = effects.iter().find(|e| e.name == "1.4D").unwrap();
        assert!((d.axial - 14.0).abs() < 1e-9);
        assert!((d.moment - 140.0).abs() < 1e-9);
    }

    #[test]
    fn roof_slot_is_exclusive() {
        let combo = strength(
            "1.2D + 1.6(Lr or S or R) + f1 L",
            "2.3.1 (3)",
            1.2,
            0.5,
            1.6,
            1.6,
            1.6,
            0.0,
            0.0,
            0.0,
            0.0,
            TransientCase::Snow,
        );
        let loads = sample_loads();
        let expanded = expand_roof_slot(&combo, &loads);
        // Sample loads have snow only in the Lr/S/R slot.
        assert_eq!(expanded.len(), 1);
        assert!(expanded.iter().any(|c| c.snow == 1.6 && c.roof_live == 0.0));
        for c in &expanded {
            let active = (c.roof_live > 0.0) as u8 + (c.snow > 0.0) as u8 + (c.rain > 0.0) as u8;
            assert_eq!(active, 1);
        }
    }

    #[test]
    fn earth_counteracts_at_point_nine() {
        let opts = ComboOptions {
            include_wind: false,
            include_seismic: false,
            include_earth: true,
            ..ComboOptions::default()
        };
        let combos = strength_combinations(opts);
        let dead = combos.iter().find(|c| c.name == "1.4D").unwrap();
        let loads = sample_loads();
        let add = dead.apply(&loads, true);
        let against = dead.apply(&loads, false);
        assert!((add.axial - (1.4 * 10.0 + 1.6 * 8.0)).abs() < 1e-9);
        assert!((against.axial - (1.4 * 10.0 + 0.9 * 8.0)).abs() < 1e-9);
    }

    #[test]
    fn garage_f1_is_one() {
        let opts = ComboOptions::garage();
        let combos = strength_combinations(ComboOptions {
            include_wind: false,
            include_seismic: false,
            include_earth: false,
            ..opts
        });
        let c = combos
            .iter()
            .find(|c| c.name.contains("1.6(Lr or S or R)"))
            .unwrap();
        assert!((c.live - 1.0).abs() < 1e-9);
    }

    #[test]
    fn asd_set_exists() {
        let combos = asd_combinations(ComboOptions::default());
        assert!(combos.iter().any(|c| c.name == "D + L"));
        assert!(combos.iter().all(|c| c.set == CombinationSet::Asd));
    }
}
