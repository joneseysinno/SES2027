//! Glulam combinations and structural composite lumber (SCL) products a
//! beam can be made of.
//!
//! Glulam values are code values (NDS Supplement Table 5A). SCL values
//! are each maker's own (evaluation reports), so every SCL line carries
//! `verify` until an engineer checks it against the current report.

use serde::Serialize;

/// Reference values of an engineered product, psi, dry service.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Product {
    pub key: &'static str,
    pub label: &'static str,
    /// Bending, tension face in tension (Fbx+ for glulam), loaded on edge.
    pub fb: f64,
    pub fv: f64,
    /// Bearing on the narrow face (the beam sits on its bottom edge).
    pub fc_perp: f64,
    pub e: f64,
    pub e_min: f64,
    /// Weight for self-weight, pcf.
    pub density_pcf: f64,
    /// SCL depth effect: Fb × (12/d)^exp. Zero for glulam (glulam uses
    /// the NDS volume factor CV instead).
    pub depth_exp: f64,
    /// Typed from maker literature; an engineer has not checked it.
    pub verify: bool,
}

/// NDS Supplement Table 5A, western species (DF), bending about x-x.
pub const GLULAM: &[Product] = &[
    Product { key: "24F-V4", label: "24F-V4 DF", fb: 2400.0, fv: 265.0, fc_perp: 650.0, e: 1_800_000.0, e_min: 950_000.0, density_pcf: 35.0, depth_exp: 0.0, verify: false },
    Product { key: "24F-V8", label: "24F-V8 DF (balanced)", fb: 2400.0, fv: 265.0, fc_perp: 650.0, e: 1_800_000.0, e_min: 950_000.0, density_pcf: 35.0, depth_exp: 0.0, verify: false },
    Product { key: "24F-1.8E", label: "24F-1.8E stock", fb: 2400.0, fv: 265.0, fc_perp: 650.0, e: 1_800_000.0, e_min: 950_000.0, density_pcf: 35.0, depth_exp: 0.0, verify: false },
];

/// SCL the office uses. Generic grades: the maker's report for the
/// product actually specified governs.
pub const SCL: &[Product] = &[
    Product { key: "lvl-2.0e-2600", label: "LVL 2.0E-2600Fb", fb: 2600.0, fv: 285.0, fc_perp: 750.0, e: 2_000_000.0, e_min: 1_016_000.0, density_pcf: 42.0, depth_exp: 0.136, verify: true },
    Product { key: "lvl-2.0e-2900", label: "LVL 2.0E-2900Fb", fb: 2900.0, fv: 285.0, fc_perp: 750.0, e: 2_000_000.0, e_min: 1_016_000.0, density_pcf: 42.0, depth_exp: 0.136, verify: true },
    Product { key: "psl-2.2e-2900", label: "PSL 2.2E-2900Fb", fb: 2900.0, fv: 290.0, fc_perp: 625.0, e: 2_200_000.0, e_min: 1_118_000.0, density_pcf: 45.0, depth_exp: 0.111, verify: true },
    Product { key: "lsl-1.55e-2325", label: "LSL 1.55E-2325Fb", fb: 2325.0, fv: 310.0, fc_perp: 800.0, e: 1_550_000.0, e_min: 788_000.0, density_pcf: 42.0, depth_exp: 0.092, verify: true },
];

/// SCL sold as columns only (not offered for beams). Generic grade.
pub const SCL_COLUMN: &[Product] = &[
    Product { key: "psl-1.8e-2400", label: "PSL 1.8E column", fb: 2400.0, fv: 190.0, fc_perp: 425.0, e: 1_800_000.0, e_min: 915_000.0, density_pcf: 45.0, depth_exp: 0.111, verify: true },
];

pub fn glulam(key: &str) -> Option<&'static Product> {
    GLULAM.iter().find(|p| p.key == key)
}

pub fn scl(key: &str) -> Option<&'static Product> {
    SCL.iter().find(|p| p.key == key)
}
