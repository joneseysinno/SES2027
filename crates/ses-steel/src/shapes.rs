//! Common W-shapes (AISC Manual). Not the full database.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WShape {
    pub name: &'static str,
    /// Weight, plf.
    pub weight: f64,
    /// Depth, in.
    pub d: f64,
    /// Web thickness, in.
    pub tw: f64,
    /// Area, in².
    pub area: f64,
    /// Plastic modulus about x, in³.
    pub zx: f64,
    /// Radius of gyration about y, in.
    pub ry: f64,
    /// Limiting unbraced length for full plastic moment, ft.
    pub lp: f64,
}

pub fn common_w_shapes() -> Vec<WShape> {
    vec![
        WShape {
            name: "W8×10",
            weight: 10.0,
            d: 7.89,
            tw: 0.170,
            area: 2.96,
            zx: 8.87,
            ry: 0.841,
            lp: 4.0,
        },
        WShape {
            name: "W8×18",
            weight: 18.0,
            d: 8.14,
            tw: 0.230,
            area: 5.26,
            zx: 18.8,
            ry: 1.23,
            lp: 4.8,
        },
        WShape {
            name: "W8×31",
            weight: 31.0,
            d: 8.00,
            tw: 0.285,
            area: 9.13,
            zx: 27.5,
            ry: 2.02,
            lp: 5.5,
        },
        WShape {
            name: "W12×19",
            weight: 19.0,
            d: 12.16,
            tw: 0.235,
            area: 5.57,
            zx: 24.5,
            ry: 0.822,
            lp: 3.5,
        },
        WShape {
            name: "W12×26",
            weight: 26.0,
            d: 12.22,
            tw: 0.230,
            area: 7.65,
            zx: 33.4,
            ry: 1.51,
            lp: 5.0,
        },
        WShape {
            name: "W16×26",
            weight: 26.0,
            d: 15.69,
            tw: 0.250,
            area: 7.68,
            zx: 44.2,
            ry: 1.12,
            lp: 4.0,
        },
        WShape {
            name: "W18×35",
            weight: 35.0,
            d: 17.70,
            tw: 0.300,
            area: 10.3,
            zx: 57.6,
            ry: 1.24,
            lp: 4.3,
        },
        WShape {
            name: "W21×44",
            weight: 44.0,
            d: 20.66,
            tw: 0.350,
            area: 13.0,
            zx: 84.1,
            ry: 1.26,
            lp: 4.6,
        },
    ]
}
