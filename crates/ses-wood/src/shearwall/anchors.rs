//! What holds a shear wall to the concrete: the hold-down picked from the
//! maker's table, and the sill bolts worked from the NDS yield equations.

use serde::{Deserialize, Serialize};
use ses_hardware::{Make, Product, Site, Table};

/// How the wall's ends are held down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldownKind {
    /// A bracket screwed to the end post, on an anchor bolt.
    Screwed,
    /// A strap cast into the concrete and nailed to the end post.
    #[default]
    CastStrap,
    /// The same, reaching past a rim joist.
    RimStrap,
}

impl HoldownKind {
    pub const ALL: [HoldownKind; 3] = [Self::Screwed, Self::CastStrap, Self::RimStrap];

    pub fn table(self) -> Table {
        match self {
            Self::Screwed => Table::Holdown,
            Self::CastStrap => Table::CastStrap,
            Self::RimStrap => Table::RimStrap,
        }
    }

    /// The models of its table the maker still sells, and the old ones.
    pub fn models(self) -> Vec<&'static Product> {
        ses_hardware::products().iter().filter(|p| p.table == self.table()).collect()
    }
}

/// Where along the concrete a cast-in strap stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrapPlace {
    #[default]
    EndOfWall,
    Corner,
    Midwall,
}

impl StrapPlace {
    pub fn label(self) -> &'static str {
        match self {
            Self::EndOfWall => "end of the concrete",
            Self::Corner => "corner",
            Self::Midwall => "midwall",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Midwall => 0,
            Self::Corner => 1,
            Self::EndOfWall => 2,
        }
    }
}

/// The place a hold-down is used.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoldownSite {
    pub kind: HoldownKind,
    /// The end post along the wall and across it, inches.
    pub post_in: f64,
    pub depth_in: f64,
    /// Framing of specific gravity 0.50 or more.
    pub dense: bool,
    pub stem_in: f64,
    pub place: StrapPlace,
    pub cracked: bool,
}

/// One hold-down of the maker's table at that place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Holdown {
    pub model: String,
    pub allow_wind_lb: f64,
    pub allow_seismic_lb: f64,
    /// Stretch at the allowable load, inches.
    pub stretch_in: f64,
    pub fasteners: String,
    /// From the end of the pier to where it pulls, inches.
    pub from_end_in: f64,
    /// The maker has replaced it by another.
    pub old: bool,
    /// A cast-in strap whose seismic load is its own column.
    pub cast: bool,
}

/// `model` at `site`, or why it has no value there.
pub fn rate(p: &Product, s: &HoldownSite) -> Result<Holdown, String> {
    let at = |seismic| Site {
        post: s.post_in,
        depth: s.depth_in,
        dense: s.dense,
        stem: s.stem_in,
        place: s.place.index(),
        seismic,
        cracked: s.cracked,
        clear: None,
        uplift: None,
    };
    let (w, e) = (p.rate(&at(false))?, p.rate(&at(true))?);
    // A bracket stands on the inside face of the end post; a strap is
    // nailed over the post's middle.
    let from_end_in = match &p.make {
        Make::Holdown { centerline, .. } => s.post_in + centerline,
        _ => s.post_in / 2.0,
    };
    Ok(Holdown {
        model: p.model.clone(),
        allow_wind_lb: w.allowable,
        allow_seismic_lb: e.allowable,
        stretch_in: w.deflection.unwrap_or(0.0),
        fasteners: if w.fasteners == e.fasteners { w.fasteners } else { format!("{} for wind, {} for seismic", w.fasteners, e.fasteners) },
        from_end_in,
        old: p.replaced_by.is_some(),
        cast: matches!(p.make, Make::Cast { .. }),
    })
}

/// Every hold-down of the kind that has a value at `site`, weakest first.
pub fn holdowns(s: &HoldownSite) -> Vec<Holdown> {
    let mut out: Vec<Holdown> = s.kind.models().into_iter().filter_map(|p| rate(p, s).ok()).collect();
    out.sort_by(|a, b| a.allow_seismic_lb.total_cmp(&b.allow_seismic_lb));
    out
}

/// Every strap for the corners of an opening, and its load in Douglas
/// fir-larch, lb.
pub fn strap_models() -> Vec<(String, f64)> {
    ses_hardware::opening_straps(true).into_iter().map(|s| (s.model, s.allowable)).collect()
}

/// A sill bolt in single shear, wood plate on concrete, loaded along the
/// grain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SillBolt {
    pub dia_in: f64,
    pub sill_in: f64,
    pub embed_in: f64,
    /// Specific gravity of the plate.
    pub g: f64,
    /// Dowel bearing strength of the concrete and yield strength of the
    /// bolt, psi.
    pub fem: f64,
    pub fyb: f64,
}

/// Spacings a schedule uses, inches.
pub const SPACINGS: [f64; 7] = [48.0, 32.0, 24.0, 16.0, 12.0, 8.0, 6.0];

impl SillBolt {
    /// Dowel bearing along the grain for bolts, 11200 G (NDS Table 12.3.3).
    pub fn fes(&self) -> f64 {
        11_200.0 * self.g
    }

    /// Every yield mode's Z, lb, with Rd of Table 12.3.1B at Kθ = 1.
    pub fn modes(&self) -> [(&'static str, f64); 6] {
        let (d, ls, lm, fem, fyb) = (self.dia_in, self.sill_in, self.embed_in, self.fem, self.fyb);
        let fes = self.fes();
        let (re, rt) = (fem / fes, lm / ls);
        let k1 = ((re + 2.0 * re * re * (1.0 + rt + rt * rt) + rt * rt * re.powi(3)).sqrt() - re * (1.0 + rt)) / (1.0 + re);
        let k2 = -1.0 + (2.0 * (1.0 + re) + 2.0 * fyb * (1.0 + 2.0 * re) * d * d / (3.0 * fem * lm * lm)).sqrt();
        let k3 = -1.0 + (2.0 * (1.0 + re) / re + 2.0 * fyb * (2.0 + re) * d * d / (3.0 * fem * ls * ls)).sqrt();
        [
            ("Im", d * lm * fem / 4.0),
            ("Is", d * ls * fes / 4.0),
            ("II", k1 * d * ls * fes / 3.6),
            ("IIIm", k2 * d * lm * fem / ((1.0 + 2.0 * re) * 3.2)),
            ("IIIs", k3 * d * ls * fem / ((2.0 + re) * 3.2)),
            ("IV", d * d / 3.2 * (2.0 * fem * fyb / (3.0 * (1.0 + re))).sqrt()),
        ]
    }

    /// The smallest mode.
    pub fn z(&self) -> (&'static str, f64) {
        self.modes().into_iter().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or(("", 0.0))
    }
}

/// The widest schedule spacing whose bolts hold `v` plf, or the closest.
pub fn spacing_for(v_plf: f64, bolt_lb: f64) -> f64 {
    let closest = SPACINGS[SPACINGS.len() - 1];
    SPACINGS.into_iter().find(|s| v_plf * s / 12.0 <= bolt_lb).unwrap_or(closest)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NDS Table 12E, DF-L plate 1 1/2 in. thick, 6 in. embedment: 650 lb
    /// for a 1/2 in. bolt, worked by hand from mode IIIs.
    #[test]
    fn a_half_inch_sill_bolt() {
        let b = SillBolt { dia_in: 0.5, sill_in: 1.5, embed_in: 6.0, g: 0.5, fem: 7500.0, fyb: 45_000.0 };
        let (mode, z) = b.z();
        assert_eq!(mode, "IIIs");
        assert!((z - 648.0).abs() < 2.0, "{z}");
        assert!(SillBolt { dia_in: 0.625, ..b }.z().1 > z);
    }

    #[test]
    fn spacing_is_the_widest_that_holds() {
        assert_eq!(spacing_for(100.0, 1037.0), 48.0);
        assert_eq!(spacing_for(335.0, 1037.0), 32.0);
        assert_eq!(spacing_for(9000.0, 1037.0), 6.0);
    }

    #[test]
    fn a_cast_strap_holds_less_at_the_end_of_a_thin_wall() {
        let end = HoldownSite { kind: HoldownKind::CastStrap, post_in: 3.0, depth_in: 5.5, dense: true, stem_in: 6.0, place: StrapPlace::EndOfWall, cracked: true };
        let p = ses_hardware::find("STHD14").unwrap();
        let r = rate(p, &end).unwrap();
        assert_eq!((r.allow_wind_lb, r.allow_seismic_lb, r.from_end_in), (3065.0, 2685.0, 1.5));
        assert_eq!(rate(p, &HoldownSite { stem_in: 8.0, ..end }).unwrap().allow_seismic_lb, 3500.0);
    }
}
