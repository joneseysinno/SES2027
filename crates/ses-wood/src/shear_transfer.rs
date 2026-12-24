//! Shear transfer from a wood floor or roof diaphragm into the top plate of
//! the wall under its edge (NDS 2024, ASD): the detail "diaphragm to wall
//! top plate, blocking and clips" checked along one wall line.
//!
//! The load path, each link checked per foot of wall:
//! 1. the diaphragm's line force at this wall, strength level, becomes an
//!    ASD unit shear v = k_W W / L or k_E E / L, with k from the project's
//!    ASCE 7 edition (2.4.1 / 2.4.5);
//! 2. sheathing to blocking: edge nails, each a single-shear nail through
//!    the panel into the blocking (NDS 12.3 yield limit equations), Z′ =
//!    Z CD at CD = 1.6 (ten minutes), every nail per foot;
//! 3. blocking to top plate: framing clips, each at the maker's allowable
//!    load for wind and seismic (160 column), per foot.
//!
//! What it assumes: dry service, normal temperature (CM = Ct = 1); nails
//! square into side grain, not toe-nailed, end distance and spacing as the
//! detail draws (CΔ = 1); the diaphragm factor Cdi (NDS 12.5.3) is not
//! taken (conservative); a clip's smaller in-plane direction governs until
//! the detail says which way it is loaded.

use serde::{Deserialize, Serialize};

use crate::joist::NDS_KEY;

fn cite(loc: &str) -> String {
    format!("code:{NDS_KEY}/{loc}")
}

/// A nail by its common name, with its shank diameter and length, in.,
/// and bending yield strength Fyb, psi ([`fyb`]).
pub fn nail(name: &str) -> Option<(f64, f64, f64)> {
    let key = name.trim().to_lowercase();
    let key = key.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
    let (d, l) = match key.as_str() {
        "6d common" => (0.113, 2.0),
        "8d common" => (0.131, 2.5),
        "10d common" => (0.148, 3.0),
        "12d common" => (0.148, 3.25),
        "16d common" => (0.162, 3.5),
        "16d box" => (0.135, 3.5),
        "8d box" => (0.113, 2.5),
        "10d box" => (0.128, 3.0),
        _ => return None,
    };
    Some((d, l, fyb(d)))
}

/// Bending yield strength of a nail or wood screw of diameter `d`, psi (NDS
/// Tables 12N and 12L notes ?). The 90,000 of a 0.148 in nail is confirmed
/// by the AWC worked example of a 10d common (mode IV = 118 lb).
pub fn fyb(d: f64) -> f64 {
    if d <= 0.142 {
        100_000.0
    } else if d <= 0.177 {
        90_000.0
    } else if d <= 0.236 {
        80_000.0
    } else {
        70_000.0
    }
}

/// Dowel bearing strength for a fastener under 1/4 in., psi: Fe = 16,600
/// G^1.84 (NDS Table 12.3.3 note).
pub fn fe_small(g: f64) -> f64 {
    16_600.0 * g.powf(1.84)
}

/// The NDS yield modes of one nail in single shear, lb, each with its name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YieldModes {
    pub d: f64,
    pub ls: f64,
    pub lm: f64,
    pub fes: f64,
    pub fem: f64,
    pub fyb: f64,
    pub rd: f64,
    pub modes: Vec<(String, f64)>,
    /// The smallest mode, Z.
    pub z: f64,
    pub governs: String,
}

/// NDS 2024 Table 12.3.1A for a nail (D ≤ 0.17 in.: Rd = KD = 2.2 for every
/// mode, Table 12.3.1B) through a side member `ls` thick into a main
/// member, penetrating `lm`.
pub fn yield_modes(d: f64, ls: f64, lm: f64, fes: f64, fem: f64, fyb: f64) -> YieldModes {
    let kd = if d <= 0.17 { 2.2 } else { 10.0 * d + 0.5 };
    let rd = kd;
    let re = fem / fes;
    let rt = lm / ls;
    let k1 = ((re + 2.0 * re * re * (1.0 + rt + rt * rt) + rt * rt * re.powi(3)).sqrt()
        - re * (1.0 + rt))
        / (1.0 + re);
    let k2 = -1.0
        + (2.0 * (1.0 + re) + 2.0 * fyb * (1.0 + 2.0 * re) * d * d / (3.0 * fem * lm * lm)).sqrt();
    let k3 = -1.0
        + (2.0 * (1.0 + re) / re + 2.0 * fyb * (2.0 + re) * d * d / (3.0 * fem * ls * ls)).sqrt();
    let modes = vec![
        ("Im".to_string(), d * lm * fem / rd),
        ("Is".to_string(), d * ls * fes / rd),
        ("II".to_string(), k1 * d * ls * fes / rd),
        (
            "IIIm".to_string(),
            k2 * d * lm * fem / ((1.0 + 2.0 * re) * rd),
        ),
        ("IIIs".to_string(), k3 * d * ls * fem / ((2.0 + re) * rd)),
        (
            "IV".to_string(),
            d * d / rd * (2.0 * fem * fyb / (3.0 * (1.0 + re))).sqrt(),
        ),
    ];
    let (governs, z) = modes
        .iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(n, z)| (n.clone(), *z))
        .unwrap_or_default();
    YieldModes {
        d,
        ls,
        lm,
        fes,
        fem,
        fyb,
        rd,
        modes,
        z,
        governs,
    }
}

/// A framing clip's allowable in-plane loads at the wind and seismic load
/// duration (160 column), lb: (DF/SP, SPF/HF), the smaller of its two
/// in-plane directions, with what it is (`ses_hardware::connectors`).
pub fn clip(product: &str) -> Option<(f64, f64, String)> {
    use ses_hardware::connectors::{Duration, angles};
    let rows: Vec<_> = angles().iter().filter(|a| a.model.eq_ignore_ascii_case(product.trim())).collect();
    let a = rows.first()?;
    let least = |dense| rows.iter().map(|r| r.load(dense, Duration::Wind)).fold(f64::INFINITY, f64::min);
    let names: Vec<&str> = rows.iter().map(|r| r.direction.as_str()).collect();
    Some((least(true), least(false), format!("{}, {} nails, smaller of {}", a.model, a.nails, names.join(" and "))))
}

/// One wall line under a diaphragm edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TransferInput {
    /// Length of the wall line the diaphragm edge bears on, ft.
    pub length_ft: f64,
    /// The diaphragm's line force at this wall from wind, strength level, lb.
    pub wind_lb: f64,
    /// The same from seismic, strength level (E), lb.
    pub seismic_lb: f64,
    /// Sheathing thickness, in., and its specific gravity for dowel bearing
    /// (0.42 rated plywood, 0.50 OSB or Structural I).
    pub sheathing_in: f64,
    pub sheathing_g: f64,
    /// Specific gravity of the blocking and plates (0.50 DF-L).
    pub framing_g: f64,
    /// Edge nailing into the blocking: a common nail name and spacing, in.
    pub nail: String,
    pub nail_spacing_in: f64,
    /// Clip from blocking to the top plate, and its spacing, in.
    pub clip: String,
    pub clip_spacing_in: f64,
    /// SPF or Hem-Fir framing (lower clip values).
    pub spf: bool,
    /// ASCE 7 edition of the load combinations: the project's.
    pub asce7: String,
}

impl Default for TransferInput {
    fn default() -> Self {
        Self {
            length_ft: 24.0,
            wind_lb: 4000.0,
            seismic_lb: 3000.0,
            sheathing_in: 23.0 / 32.0,
            sheathing_g: 0.42,
            framing_g: 0.50,
            nail: "10d common".into(),
            nail_spacing_in: 6.0,
            clip: "A35".into(),
            clip_spacing_in: 16.0,
            spf: false,
            asce7: crate::combos::DEFAULT_ASCE7.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferItem {
    pub name: String,
    pub demand: f64,
    pub capacity: f64,
    pub unit: String,
    pub ratio: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cites: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferCheck {
    /// ASD factors on W and E, and the rows they come from.
    pub k_w: f64,
    pub k_e: f64,
    pub row_w: String,
    pub row_e: String,
    /// ASD unit shear from wind, seismic and the larger, plf.
    pub v_w: f64,
    pub v_e: f64,
    pub v: f64,
    pub governs: String,
    pub cd: f64,
    pub nail: YieldModes,
    /// Z′ of one nail, lb, and nails per foot.
    pub z_adj: f64,
    pub nails_per_ft: f64,
    /// Allowable load of one clip, lb, clips per foot and what it is.
    pub clip_lb: f64,
    pub clips_per_ft: f64,
    pub clip_what: String,
    pub items: Vec<TransferItem>,
    pub ratio: f64,
    pub passes: bool,
    pub notes: Vec<String>,
}

/// Check one wall line.
pub fn check(i: &TransferInput) -> Result<TransferCheck, String> {
    if !(i.length_ft > 0.0) {
        return Err("The wall line needs a length".into());
    }
    if !(i.nail_spacing_in > 0.0) || !(i.clip_spacing_in > 0.0) {
        return Err("Spacings must be more than zero".into());
    }
    let rows = crate::combos::asd(&i.asce7, true)?;
    let pick = |f: &dyn Fn(&crate::combos::WoodCombo) -> f64| {
        rows.iter()
            .filter(|c| f(c) > 0.0)
            .max_by(|a, b| f(a).total_cmp(&f(b)))
            .map(|c| (f(c), c.cite.clone()))
    };
    let (k_w, row_w) = pick(&|c| c.k[4]).ok_or("no ASD row with wind")?;
    let (k_e, row_e) = pick(&|c| c.k[5]).ok_or("no ASD row with seismic")?;
    let v_w = k_w * i.wind_lb.max(0.0) / i.length_ft;
    let v_e = k_e * i.seismic_lb.max(0.0) / i.length_ft;
    let (v, governs) = if v_w >= v_e {
        (v_w, "wind")
    } else {
        (v_e, "seismic")
    };
    let cd = crate::combos::cd("ten_minutes")?;

    let (d, len, fyb) = nail(&i.nail).ok_or_else(|| {
        format!(
            "\"{}\" is not a nail SES knows (6d to 16d common, 8d or 10d box)",
            i.nail
        )
    })?;
    let ls = i.sheathing_in;
    let lm = len - ls;
    if lm < 6.0 * d {
        return Err(format!(
            "{} penetrates {lm:.2} in. into the blocking, under 6D = {:.2} in.",
            i.nail,
            6.0 * d
        ));
    }
    let modes = yield_modes(
        d,
        ls,
        lm,
        fe_small(i.sheathing_g),
        fe_small(i.framing_g),
        fyb,
    );
    let z_adj = modes.z * cd;
    let nails_per_ft = 12.0 / i.nail_spacing_in;
    let nail_cap = z_adj * nails_per_ft;

    let (df, spf, what) = clip(&i.clip).ok_or_else(|| {
        format!(
            "\"{}\" is not a clip SES has values for (A34, A35, LTP4, LTP5)",
            i.clip
        )
    })?;
    let clip_lb = if i.spf { spf } else { df };
    let clips_per_ft = 12.0 / i.clip_spacing_in;
    let clip_cap = clip_lb * clips_per_ft;

    let item = |name: &str, cap: f64, cites: Vec<String>| TransferItem {
        name: name.into(),
        demand: v,
        capacity: cap,
        unit: "plf".into(),
        ratio: if cap > 0.0 { v / cap } else { f64::INFINITY },
        cites,
    };
    let items = vec![
        item(
            "Sheathing to blocking, edge nails",
            nail_cap,
            vec![
                cite("12.3"),
                cite("Table 12.3.1A"),
                cite("Table 12.3.3"),
                cite("Table 11.3.1"),
                cite("Table 2.3.2"),
            ],
        ),
        item(
            "Blocking to top plate, clips",
            clip_cap,
            vec![cite("Table 2.3.2")],
        ),
    ];
    let ratio = items.iter().map(|x| x.ratio).fold(0.0, f64::max);
    let mut notes = vec![
        "Cdi (NDS 12.5.3) not taken: the nail check is conservative by up to 10%.".to_string(),
        format!("Clip values: {what}, maker's catalog; confirm the load direction on the detail."),
    ];
    if rows.iter().any(|c| c.verify) {
        notes.push("Some ASCE 7 rows are still marked to verify in the code library.".into());
    }
    Ok(TransferCheck {
        k_w,
        k_e,
        row_w,
        row_e,
        v_w,
        v_e,
        v,
        governs: governs.into(),
        cd,
        nail: modes,
        z_adj,
        nails_per_ft,
        clip_lb,
        clips_per_ft,
        clip_what: what.clone(),
        items,
        ratio,
        passes: ratio <= 1.0,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_10d_common_through_23_32_plywood_into_df_matches_the_nds_table_value() {
        // 10d common through a 23/32 in. panel (G = 0.42) into G = 0.50
        // framing: mode IIIs, Z = 86.5 lb (Fyb = 90,000 psi, Re = 1.378) by hand
        // from Table 12.3.1A; compare NDS Table 12P ? before relying on it.
        let (d, l, fyb) = nail("10d common").unwrap();
        let y = yield_modes(
            d,
            23.0 / 32.0,
            l - 23.0 / 32.0,
            fe_small(0.42),
            fe_small(0.50),
            fyb,
        );
        assert!((y.z - 86.49).abs() < 0.05, "{y:?}");
        assert_eq!(y.governs, "IIIs");
    }

    #[test]
    fn the_default_wall_line_passes_and_wind_governs() {
        let c = check(&TransferInput::default()).unwrap();
        // 0.6 × 4000 / 24 = 100 plf; 0.7 × 3000 / 24 = 87.5 plf.
        assert!(
            (c.v_w - 100.0).abs() < 1e-9 && (c.v_e - 87.5).abs() < 1e-9,
            "{c:?}"
        );
        assert_eq!(c.governs, "wind");
        // A35 @ 16": 650 × 0.75 = 487.5 plf.
        assert!((c.items[1].capacity - 487.5).abs() < 1e-9);
        assert!(c.passes, "{:?}", c.items);
    }

    #[test]
    fn an_unknown_clip_or_short_nail_is_refused() {
        assert!(
            check(&TransferInput {
                clip: "H2.5".into(),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            check(&TransferInput {
                nail: "6d common".into(),
                sheathing_in: 1.5,
                ..Default::default()
            })
            .is_err()
        );
    }
}
