//! Glulam combinations and structural composite lumber (SCL) products a
//! beam or column can be made of.
//!
//! Glulam values are code values (NDS Supplement Table 5A). SCL products are
//! read from the code library: every edition there with `tab LVL`, `tab PSL`
//! or `tab LSL` holding a `product -> Fb Ft Fc Fcp Fv E Emin ...` lookup is a
//! maker document (Weyerhaeuser TJ-9020, Boise Cascade ESR-1040), and each
//! row is a product. Adding a maker or a grade is a library edit, not code.
//! A row with any `?` is flagged `verify` on the sheet.
//!
//! The generic grades used before the maker library (`lvl-2.0e-2600` and
//! friends) stay readable so stored calcs keep their numbers, but they are
//! no longer offered.

use std::sync::OnceLock;

use serde::Serialize;

/// Reference values of an engineered product, psi, dry service.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Product {
    /// `edition key/product` for library products ("wy-tj-9020-2024/Microllam-2.0E").
    pub key: String,
    pub label: String,
    /// "Glulam", "LVL", "PSL", "LSL".
    pub family: String,
    /// Where the numbers come from (edition title).
    pub source: String,
    /// Bending, tension face in tension (Fbx+ for glulam), loaded on edge,
    /// at the reference depth (12 in. for SCL).
    pub fb: f64,
    /// Bending with the top face in tension (Fbx− for glulam), over an
    /// interior support. The same as `fb` unless the layup is unbalanced.
    pub fb_neg: f64,
    pub ft: f64,
    /// Compression parallel to grain.
    pub fc: f64,
    pub fv: f64,
    /// Bearing on the narrow face (the beam sits on its bottom edge).
    pub fc_perp: f64,
    /// Modulus of elasticity. For SCL with a shear modulus this is the true
    /// (bending) E, and deflection adds shear; otherwise it is apparent E.
    pub e: f64,
    pub e_min: f64,
    /// Emin for buckling about the weak axis (glulam Ey,min).
    pub e_min_y: f64,
    /// Shear modulus G, psi. Zero: E is apparent and no shear term is added.
    pub g_shear: f64,
    /// Weight for self-weight, pcf.
    pub density_pcf: f64,
    /// SCL depth effect: Fb × (12/d)^exp. Zero for glulam (glulam uses
    /// the NDS volume factor CV instead).
    pub depth_exp: f64,
    /// Offered for beams and for columns.
    pub beam: bool,
    pub column: bool,
    /// Some number is still `?` in the library (or a legacy generic grade).
    pub verify: bool,
    /// Generic grade from before the maker library: read, never offered.
    pub legacy: bool,
}

#[allow(clippy::too_many_arguments)]
fn glulam_row(key: &str, label: &str, fb_neg: f64) -> Product {
    // NDS Supplement Table 5A, western species (DF), bending about x-x;
    // Fc and Ft of the combination used as a column, Ey,min.
    Product {
        key: key.into(),
        label: label.into(),
        family: "Glulam".into(),
        source: "NDS Supplement Table 5A".into(),
        fb: 2400.0,
        fb_neg,
        ft: 1100.0,
        fc: 1650.0,
        fv: 265.0,
        fc_perp: 650.0,
        e: 1_800_000.0,
        e_min: 950_000.0,
        e_min_y: 850_000.0,
        g_shear: 0.0,
        density_pcf: 35.0,
        depth_exp: 0.0,
        beam: true,
        column: true,
        verify: false,
        legacy: false,
    }
}

/// NDS Supplement Table 5A combinations the office uses.
pub fn glulams() -> &'static [Product] {
    static G: OnceLock<Vec<Product>> = OnceLock::new();
    G.get_or_init(|| {
        vec![
            glulam_row("24F-V4", "24F-V4 DF", 1850.0),
            glulam_row("24F-V8", "24F-V8 DF (balanced)", 2400.0),
            glulam_row("24F-1.8E", "24F-1.8E stock", 1450.0),
        ]
    })
}

const FAMILIES: [&str; 3] = ["LVL", "PSL", "LSL"];

/// Every SCL product in the code library, maker by maker.
pub fn library_scl() -> &'static [Product] {
    static P: OnceLock<Vec<Product>> = OnceLock::new();
    P.get_or_init(|| {
        let mut out = Vec::new();
        for ed in &ses_codes::catalog().editions {
            let maker = ed.id.split_whitespace().next().unwrap_or("").to_string();
            for fam in FAMILIES {
                let Some(p) = ed.provision(&format!("Table {fam}")) else { continue };
                for l in p.lookups.iter().filter(|l| l.axes.len() == 1 && l.axes[0] == "product") {
                    let get = |r: &ses_codes::outline::Row, name: &str| -> f64 {
                        l.outputs.iter().position(|o| o == name).and_then(|i| r.values.get(i).copied().flatten()).unwrap_or(0.0)
                    };
                    for r in &l.rows {
                        let name = &r.keys[0];
                        let e_min = get(r, "Emin");
                        out.push(Product {
                            key: format!("{}/{}", ed.key, name),
                            label: format!("{} {} ({maker})", name.replace('-', " "), fam),
                            family: fam.into(),
                            source: ed.title.clone(),
                            fb: get(r, "Fb"),
                            fb_neg: get(r, "Fb"),
                            ft: get(r, "Ft"),
                            fc: get(r, "Fc"),
                            fv: get(r, "Fv"),
                            fc_perp: get(r, "Fcp"),
                            e: get(r, "E"),
                            e_min,
                            e_min_y: e_min,
                            g_shear: get(r, "Gs"),
                            density_pcf: get(r, "rho").max(30.0),
                            depth_exp: get(r, "n"),
                            beam: get(r, "beam") > 0.5,
                            column: get(r, "col") > 0.5,
                            verify: r.verify,
                            legacy: false,
                        });
                    }
                }
            }
        }
        out
    })
}

#[allow(clippy::too_many_arguments)]
fn legacy_row(key: &str, label: &str, family: &str, fb: f64, ft: f64, fc: f64, fv: f64, fc_perp: f64, e: f64, e_min: f64, density_pcf: f64, depth_exp: f64) -> Product {
    Product {
        key: key.into(),
        label: label.into(),
        family: family.into(),
        source: "generic grade (before the maker library)".into(),
        fb,
        fb_neg: fb,
        ft,
        fc,
        fv,
        fc_perp,
        e,
        e_min,
        e_min_y: e_min,
        g_shear: 0.0,
        density_pcf,
        depth_exp,
        beam: true,
        column: true,
        verify: true,
        legacy: true,
    }
}

/// The generic grades stored calcs may still name. Same numbers as before.
fn legacy() -> &'static [Product] {
    static L: OnceLock<Vec<Product>> = OnceLock::new();
    L.get_or_init(|| {
        vec![
            legacy_row("lvl-2.0e-2600", "LVL 2.0E-2600Fb (generic)", "LVL", 2600.0, 1555.0, 2510.0, 285.0, 750.0, 2_000_000.0, 1_016_000.0, 42.0, 0.136),
            legacy_row("lvl-2.0e-2900", "LVL 2.0E-2900Fb (generic)", "LVL", 2900.0, 1555.0, 2510.0, 285.0, 750.0, 2_000_000.0, 1_016_000.0, 42.0, 0.136),
            legacy_row("psl-2.2e-2900", "PSL 2.2E-2900Fb (generic)", "PSL", 2900.0, 2025.0, 2900.0, 290.0, 625.0, 2_200_000.0, 1_118_000.0, 45.0, 0.111),
            legacy_row("lsl-1.55e-2325", "LSL 1.55E-2325Fb (generic)", "LSL", 2325.0, 1070.0, 2050.0, 310.0, 800.0, 1_550_000.0, 788_000.0, 42.0, 0.092),
            legacy_row("psl-1.8e-2400", "PSL 1.8E column (generic)", "PSL", 2400.0, 1755.0, 2500.0, 190.0, 425.0, 1_800_000.0, 915_000.0, 45.0, 0.111),
        ]
    })
}

pub fn glulam(key: &str) -> Option<&'static Product> {
    glulams().iter().find(|p| p.key == key)
}

/// An SCL product by key: the maker library first, then a legacy generic grade.
pub fn scl(key: &str) -> Option<&'static Product> {
    library_scl().iter().find(|p| p.key == key).or_else(|| legacy().iter().find(|p| p.key == key))
}

/// SCL offered for beams.
pub fn beam_scl() -> impl Iterator<Item = &'static Product> {
    library_scl().iter().filter(|p| p.beam)
}

/// SCL offered for columns.
pub fn column_scl() -> impl Iterator<Item = &'static Product> {
    library_scl().iter().filter(|p| p.column)
}

/// The product a sizing table uses for a family: the first the library
/// lists for beams (Weyerhaeuser loads first).
pub fn first_of(family: &str) -> Option<&'static Product> {
    beam_scl().find(|p| p.family == family)
}

/// Default SCL key for a new beam: the first library LVL.
pub fn default_beam_scl() -> String {
    first_of("LVL").map(|p| p.key.clone()).unwrap_or_else(|| "lvl-2.0e-2600".into())
}

/// Default SCL key for a new column: the first library PSL column.
pub fn default_column_scl() -> String {
    column_scl().find(|p| p.family == "PSL" && !p.beam).or_else(|| column_scl().next()).map(|p| p.key.clone()).unwrap_or_else(|| "psl-1.8e-2400".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makers_come_from_the_library() {
        let ml = scl("wy-tj-9020-2024/Microllam-2.0E").expect("Microllam in the library");
        assert_eq!((ml.fb, ml.fv, ml.fc_perp, ml.e, ml.g_shear), (2600.0, 285.0, 750.0, 2.0e6, 125_000.0));
        assert_eq!(ml.family, "LVL");
        assert!(ml.label.contains("Weyerhaeuser"));
        let vl = scl("boise-esr-1040-2023/VL-2.0-3100").expect("VERSA-LAM in the library");
        assert_eq!((vl.fb, vl.ft, vl.fc), (3100.0, 2150.0, 3000.0));
        assert!((vl.depth_exp - 1.0 / 9.0).abs() < 1e-3);
        assert!(column_scl().any(|p| p.key.ends_with("Parallam-1.8E")));
        assert!(!beam_scl().any(|p| p.key.ends_with("Parallam-1.8E")));
        // Legacy generic keys still read, with their old numbers.
        assert_eq!(scl("lvl-2.0e-2900").unwrap().fb, 2900.0);
        assert!(!beam_scl().any(|p| p.legacy));
        assert!(default_beam_scl().contains("Microllam"));
    }
}
