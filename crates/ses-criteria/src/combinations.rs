//! ASCE 7 Chapter 2 load combinations, read from the code library in the
//! project's adopted edition ([`combinations_in`]).
//!
//! IBC §1605 adopts these. IRC engineered design (R301.1) uses the same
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

/// The transient case that governs wood CD: the shortest-duration load
/// in the combination.
fn transient_of(c: &Combination) -> TransientCase {
    if c.seismic != 0.0 {
        TransientCase::Seismic
    } else if c.wind != 0.0 {
        TransientCase::Wind
    } else if c.snow != 0.0 {
        TransientCase::Snow
    } else if c.live != 0.0 || c.roof_live != 0.0 || c.rain != 0.0 {
        TransientCase::Live
    } else {
        TransientCase::Dead
    }
}

fn term(f: f64, sym: &str) -> Option<String> {
    if f == 0.0 {
        return None;
    }
    let mut n = format!("{f:.3}");
    while n.ends_with('0') {
        n.pop();
    }
    if n.ends_with('.') {
        n.push('0');
    }
    Some(if n == "1.0" { sym.to_string() } else { format!("{n}{sym}") })
}

/// `1.2D + 1.6L + 0.3S`, from the factors.
fn name_of(c: &Combination, ev: Option<f64>) -> String {
    let mut parts: Vec<String> = Vec::new();
    match ev {
        Some(f) => {
            let base = c.dead - f;
            parts.extend(term(base, "D"));
            if f != 0.0 {
                parts.push(if f > 0.0 { format!("{}", term(f, "Ev").unwrap_or_default()) } else { format!("−{}", term(-f, "Ev").unwrap_or_default()) });
            }
        }
        None => parts.extend(term(c.dead, "D")),
    }
    let rest = [
        (c.seismic, "E"),
        (c.wind, "W"),
        (c.live, "L"),
        (c.roof_live, "Lr"),
        (c.snow, "S"),
        (c.rain, "R"),
    ];
    parts.extend(rest.iter().filter_map(|(f, s)| term(*f, s)));
    parts.join(" + ").replace("+ −", "− ")
}

/// The Chapter 2 combinations of `set` in the adopted edition of `frame`,
/// read from the code library (2.3.1 and 2.3.6, or 2.4.1 and 2.4.5). Each
/// table row is one combination with Lr, S and R already separate, so
/// [`expand_roof_slot`] leaves them alone.
///
/// Library factor 1.0 on L in strength combinations 3, 4 and 6 is the
/// general case; `opts.f1` (0.5 where Lo is 100 psf or less, except
/// garages and assembly) replaces it. Ev = 0.2 SDS D is folded into the
/// dead factor with the library's Ev factor.
pub fn combinations_in(frame: &crate::frame::Frame, set: CombinationSet, opts: ComboOptions) -> Vec<Combination> {
    let (basic, seismic, eh, eh_c) = match set {
        CombinationSet::Strength => ("2.3.1", "2.3.6", 1.6, 0.9),
        CombinationSet::Asd => ("2.4.1", "2.4.5", 1.0, 0.6),
    };
    let (eh, eh_c) = if opts.include_earth { (eh, eh_c) } else { (0.0, 0.0) };
    let mut out = Vec::new();
    for loc in [basic, seismic] {
        let Some((cite, table)) = frame.table("ASCE 7", loc) else { continue };
        let get = |row: &ses_codes::outline::Row, name: &str| -> f64 {
            table.outputs.iter().position(|o| o == name).and_then(|i| row.values.get(i).copied().flatten()).unwrap_or(0.0)
        };
        for row in &table.rows {
            let number = row.keys.first().cloned().unwrap_or_default();
            let mut c = Combination {
                name: String::new(),
                set,
                loc: format!("{} ({number})", cite.loc),
                dead: get(row, "fD"),
                live: get(row, "fL"),
                roof_live: get(row, "fLr"),
                snow: get(row, "fS"),
                rain: get(row, "fR"),
                wind: get(row, "fW"),
                seismic: get(row, "fEh"),
                earth: eh,
                earth_counteract: eh_c,
                transient: TransientCase::Dead,
            };
            if c.wind != 0.0 && !opts.include_wind || c.seismic != 0.0 && !opts.include_seismic {
                continue;
            }
            if set == CombinationSet::Strength && c.live == 1.0 && number != "2" {
                c.live = opts.f1;
            }
            let ev = (c.seismic != 0.0).then(|| get(row, "fEv") * 0.2 * opts.sds);
            if let Some(ev) = ev {
                c.dead = (c.dead + ev).max(0.0);
            }
            c.transient = transient_of(&c);
            c.name = name_of(&c, ev.filter(|e| *e != 0.0));
            out.push(c);
        }
    }
    out
}

/// Strength combinations in the default adoption (IBC 2024, ASCE 7-22).
/// Prefer [`combinations_in`] with the project's frame.
pub fn strength_combinations(opts: ComboOptions) -> Vec<Combination> {
    combinations_in(&crate::frame::Frame::release(Default::default()), CombinationSet::Strength, opts)
}

/// ASD combinations in the default adoption (IBC 2024, ASCE 7-22).
/// Prefer [`combinations_in`] with the project's frame.
pub fn asd_combinations(opts: ComboOptions) -> Vec<Combination> {
    combinations_in(&crate::frame::Frame::release(Default::default()), CombinationSet::Asd, opts)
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
    // Combinations read from the library are already one per alternative.
    if slot == 0.0 || !combo.name.contains("(Lr or S or R)") {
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
        let combo = Combination {
            name: "1.2D + 1.6(Lr or S or R) + f1 L".into(),
            set: CombinationSet::Strength,
            loc: "2.3.1 (3)".into(),
            dead: 1.2,
            live: 0.5,
            roof_live: 1.6,
            snow: 1.6,
            rain: 1.6,
            wind: 0.0,
            seismic: 0.0,
            earth: 0.0,
            earth_counteract: 0.0,
            transient: TransientCase::Snow,
        };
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
        let c = combos.iter().find(|c| c.loc.ends_with("(3)") && c.snow > 0.0).unwrap();
        assert!((c.live - 1.0).abs() < 1e-9);
        let usual = strength_combinations(ComboOptions { include_wind: false, include_seismic: false, ..Default::default() });
        let c = usual.iter().find(|c| c.loc.ends_with("(3)") && c.snow > 0.0).unwrap();
        assert!((c.live - 0.5).abs() < 1e-9);
    }

    fn in_frame(a: crate::frame::Adoption, set: CombinationSet) -> Vec<Combination> {
        combinations_in(&crate::frame::Frame::release(a), set, ComboOptions::default())
    }

    #[test]
    fn snow_factors_follow_the_adopted_edition() {
        use crate::frame::Adoption;
        let s22 = in_frame(Adoption::Ibc2024, CombinationSet::Strength);
        let s16 = in_frame(Adoption::Ibc2021, CombinationSet::Strength);
        let principal = |cs: &[Combination]| cs.iter().filter(|c| c.wind == 0.0 && c.seismic == 0.0).map(|c| c.snow).fold(0.0, f64::max);
        assert_eq!(principal(&s22), 1.0, "7-22 strength-level snow");
        assert_eq!(principal(&s16), 1.6);
        let e = |cs: &[Combination]| cs.iter().find(|c| c.seismic > 0.0 && c.dead > 1.0).unwrap().snow;
        assert_eq!(e(&s22), 0.15, "finding F2 fixed");
        assert_eq!(e(&s16), 0.2);
        let a22 = in_frame(Adoption::Ibc2024, CombinationSet::Asd);
        assert!(a22.iter().any(|c| c.name == "D + 0.7S" && c.loc == "2.4.1 (3)"));
        assert!(s22.iter().any(|c| c.name == "1.2D + 0.5L + S"), "{:?}", s22.iter().map(|c| &c.name).collect::<Vec<_>>());
    }

    #[test]
    fn vertical_seismic_folds_into_dead() {
        let cs = strength_combinations(ComboOptions { sds: 1.0, ..Default::default() });
        let six = cs.iter().find(|c| c.loc.ends_with("(6)")).unwrap();
        assert!((six.dead - 1.4).abs() < 1e-9);
        assert_eq!(six.name, "1.2D + 0.2Ev + E + 0.5L + 0.15S");
        let seven = cs.iter().find(|c| c.loc.ends_with("(7)")).unwrap();
        assert!((seven.dead - 0.7).abs() < 1e-9);
        assert_eq!(seven.name, "0.9D − 0.2Ev + E");
    }

    #[test]
    fn asd_set_exists() {
        let combos = asd_combinations(ComboOptions::default());
        assert!(combos.iter().any(|c| c.name == "D + L"));
        assert!(combos.iter().all(|c| c.set == CombinationSet::Asd));
    }
}
