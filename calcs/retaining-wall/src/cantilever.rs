//! Cantilever retaining wall: a stem fixed in a spread footing with a toe
//! (front) and a heel (under the backfill).
//!
//! Model, per 1 ft strip (Bowles 5th ed. §12-4 to §12-6, §12-17 examples):
//!
//! * Earth pressure acts on a vertical "virtual back" through the heel edge, of
//!   height H′ = Hₛ + heel·tan β + footing thickness. With a sloping backfill
//!   the Rankine thrust is parallel to the slope, so it has a vertical part P_av
//!   that helps stability. The soil above the heel moves with the wall and is
//!   counted as resisting weight.
//! * Stability is checked with service loads: overturning about the toe,
//!   sliding on the base, and bearing with the resultant in the middle third.
//! * The stem is a vertical cantilever designed as a one-way slab
//!   (ACI 318-19 13.3.7.1). Loads on top of the wall, such as a wall or building
//!   above, add axial load, an eccentric moment and P-Δ.
//! * The toe and heel are cantilevers from the stem faces, designed with
//!   factored loads and the factored bearing pressure (ACI 13.2.6.1, 13.2.7).
//!
//! x is measured from the heel (soil-side) edge of the footing, as in `calc`,
//! so x = B is the toe edge. y is measured up from the top of footing.

use crate::calc::{
    Bearing, Builder, Check, Combo, Group, Results, check_bool, check_le, check_worst, f0, f1, f2, f3, f4,
    factored_terms, icr_elastic, ie_table, long_steel, proportions_ok, soil_properties_step,
    strength_combos, fac, roof_factors,
};
use crate::own::{self, Vals, num, say, snow};
use crate::inputs::{
    Curtain, Factors, Inputs, LateralMode, LoadKind, LoadPlace, SeismicMethod, WallType,
};
use crate::rebar::Bar;
use crate::refs::{Source, aci, asce, bowles, bowles_confirm, cite, ibc};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Effective length factor of a stem fixed at the footing and free at the top.
/// 2.0 in theory; 2.1 is the usual design value for imperfect base fixity.
pub(crate) const K_CANTILEVER: f64 = 2.1;
/// Minimum stem thickness used by the designer, in. (practical, for the base dowels).
pub(crate) const MIN_STEM_THICKNESS: f64 = 8.0;

/// What the drawings need from a cantilever analysis.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CantSummary {
    /// Height of the virtual back, ft.
    pub h_virtual: f64,
    /// Soil height above top of footing at the virtual back, ft.
    pub h_heel: f64,
    /// Horizontal and vertical earth thrust, lb/ft; surcharge thrust, lb/ft.
    pub pah: f64,
    pub pav: f64,
    pub pqh: f64,
    /// Passive resistance counted, lb/ft (0 when not counted).
    pub pp: f64,
    pub fs_overturning: f64,
    pub fs_sliding: f64,
    /// Service base moment and shear in the stem, lb-ft/ft and lb/ft.
    pub m_stem: f64,
    pub v_stem: f64,
    /// Horizontal pressure at the virtual back base, psf (soil, surcharge).
    pub p_virtual: f64,
    pub p_virtual_q: f64,
    /// Service top deflection of the stem, in.
    pub defl_top: f64,
    /// Hooked development length required and available, in.
    pub ldh: f64,
    pub ldh_avail: f64,
    /// A floor slab holds the top of the footing; its service reaction, lb/ft.
    #[serde(default)]
    pub slab: bool,
    #[serde(default)]
    pub r_slab: f64,
    /// Service horizontal load at the top used in the diagrams (0.6W or 0.7E), and
    /// the strength-level W and E entered, lb/ft.
    #[serde(default)]
    pub p_top: f64,
    #[serde(default)]
    pub w_top: f64,
    #[serde(default)]
    pub e_top: f64,
    /// The governing overturning and sliding FS over every service case, with
    /// the FS each one needed.
    #[serde(default)]
    pub fs_ot_min: f64,
    #[serde(default)]
    pub fs_ot_req: f64,
    #[serde(default)]
    pub fs_sl_min: f64,
    #[serde(default)]
    pub fs_sl_req: f64,
    /// Seismic earth-pressure increment ΔP_AE (horizontal), lb/ft, and its arm, ft.
    #[serde(default)]
    pub delta_pah: f64,
    #[serde(default)]
    pub delta_arm: f64,
    /// Push from the soil on the other side of the wall, lb/ft, and how far
    /// one side may be filled ahead of the other, ft. 0 when one side is open.
    #[serde(default)]
    pub pbh: f64,
    #[serde(default)]
    pub fill_lead: f64,
}

/// A vertical load on the footing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum What {
    Stem,
    Footing,
    SoilHeel,
    SoilSlope,
    SoilToe,
    /// Index into `inp.loads.lines` (a load on top of the wall).
    Top(usize),
    /// Index into `inp.loads.lines` (a surcharge, over the heel only).
    Surcharge(usize),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Item {
    pub what: What,
    pub force: f64,
    pub x: f64,
    pub kind: LoadKind,
}

/// Geometry, earth pressure and the vertical loads, all service values.
#[derive(Debug, Clone)]
pub(crate) struct Model {
    /// Stem height (top of footing to top of wall), soil height at the stem, ft.
    pub l: f64,
    pub hs: f64,
    /// Stem thickness, ft.
    pub t: f64,
    /// Footing thickness and width, ft; heel and toe projections, ft.
    pub tf: f64,
    pub b: f64,
    pub heel: f64,
    pub toe: f64,
    pub geometry_ok: bool,
    /// Backfill slope, rad.
    pub beta: f64,
    /// Soil height over the heel edge, ft, and virtual back height, ft.
    pub hv: f64,
    pub hh: f64,
    /// Earth pressure coefficient K and its horizontal and vertical parts
    /// (psf per ft of depth for the soil, per psf for the surcharge).
    pub k: f64,
    /// K before any value of the engineer's.
    pub k_worked: f64,
    pub kh_g: f64,
    pub kv_g: f64,
    pub kh_q: f64,
    /// Service surcharge, psf.
    pub q: f64,
    /// Service earth thrust on the virtual back, lb/ft.
    pub pah: f64,
    pub pav: f64,
    pub pqh: f64,
    /// The soil on the other side, when it pushes back: its height on the
    /// stem and above the bottom of the footing, ft, its pressure, psf per ft,
    /// its service thrust, lb/ft, and the factors on it: service, against the
    /// backfill, and toward it.
    pub ho: f64,
    pub hb: f64,
    pub kh_b: f64,
    pub pbh: f64,
    pub fb: f64,
    pub fb_less: f64,
    pub fb_more: f64,
    /// Base friction coefficient and passive resistance.
    pub mu: f64,
    pub mu_default: bool,
    pub kp: f64,
    pub dp: f64,
    pub pp: f64,
    pub items: Vec<Item>,
    /// Eccentricity of the top loads, ft (+ toward the toe).
    pub ecc: f64,
    /// Strength-level horizontal wind and seismic loads at the top of the stem, plf.
    pub w_top: f64,
    pub e_top: f64,
    /// A floor slab holds the top of the footing horizontally.
    pub slab: bool,
    /// Seismic earth-pressure method and k_h used for the increment.
    pub seismic: SeismicMethod,
    pub kh: f64,
    /// Rankine K_a (level or sloping) used as the M–O static reference.
    pub ka_rankine: f64,
    /// Mononobe–Okabe K_AE when that method is selected; otherwise 0.
    pub kae: f64,
    /// Horizontal and vertical seismic earth-pressure increments ΔP_AE, lb/ft
    /// (service / strength-level force before load factors).
    pub delta_pah: f64,
    pub delta_pav: f64,
    /// Height above the base of the virtual back at which ΔP_AE acts (0.6 H), ft.
    pub delta_arm: f64,
    /// The increment on the stem over Hₛ as a trapezoid: psf at the top of the
    /// backfill and at the top of footing (unfactored).
    pub se_top: f64,
    pub se_bot: f64,
    /// Seismic inertia k_h W of the stem, footing and soil over the heel, lb/ft,
    /// and its moment about the bottom of the footing, lb-ft/ft (0 when off).
    pub pir: f64,
    pub mir: f64,
    /// Stem inertia k_h γ_c t, psf over the stem height.
    pub se_w: f64,
    /// True when Mononobe–Okabe has no real wedge (φ − β − ψ ≤ 0).
    pub seismic_unstable: bool,
    /// Service factors on W and E, and the reduced part of the two inertia
    /// cases.
    pub asd_w: f64,
    pub asd_e: f64,
    pub half: f64,
}

/// Factors on the horizontal loads for one combination: earth pressure `fh`,
/// surcharge thrust `fq`, the signed horizontal load at the top of the
/// stem `p`, and the seismic earth-pressure increments `pe` / `pev`, lb/ft
/// (+ toward the toe, already factored).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Lat {
    pub fh: f64,
    /// Factor on the soil of the other side, which pushes toward the backfill.
    pub fb: f64,
    pub fq: f64,
    pub p: f64,
    /// Factored horizontal ΔP_AE.
    pub pe: f64,
    /// Factored vertical ΔP_AE (Mononobe–Okabe with sloping backfill).
    pub pev: f64,
    /// Factored seismic inertia of the wall and the soil over the heel.
    pub pi: f64,
}

impl Lat {
    /// Service earth pressure and surcharge, nothing at the top.
    pub(crate) fn soil(m: &Model) -> Lat {
        Lat {
            fh: 1.0,
            fb: m.fb,
            fq: 1.0,
            p: 0.0,
            pe: 0.0,
            pev: 0.0,
            pi: 0.0,
        }
    }
    /// The horizontal loads of a strength combination.
    pub(crate) fn of(c: &Combo, m: &Model) -> Lat {
        // Soil seismic always acts toward the toe; reverse E is the top load only.
        let f_ae = if c.fe != 0.0 { c.fe.abs() } else { 0.0 };
        let share = m.ae_share(c.ae);
        Lat {
            fh: c.fh,
            fb: if c.rev { m.fb_more } else { m.fb_less },
            fq: if c.rev { 0.0 } else { c.fh },
            p: c.fw * m.w_top + c.fe * m.e_top,
            pe: f_ae * share * m.delta_pah,
            pev: f_ae * share * m.delta_pav,
            pi: f_ae * c.ir * m.pir,
        }
    }
}

/// The static coefficient K the lateral pressure setting gives.
pub(crate) fn static_k(inp: &Inputs) -> f64 {
    let s = &inp.soil;
    let phi = s.phi.to_radians();
    let cant = inp.kind == WallType::Cantilever;
    let beta = if cant { inp.cant.slope.max(0.0).to_radians() } else { 0.0 };
    match s.lateral {
        LateralMode::Active if cant => rankine_ka(phi, beta),
        LateralMode::Active => (PI / 4.0 - phi / 2.0).tan().powi(2),
        LateralMode::AtRest if cant => (1.0 - phi.sin()) * (1.0 + beta.sin()),
        LateralMode::AtRest => 1.0 - phi.sin(),
        LateralMode::EquivalentFluid | LateralMode::IbcTable if s.gamma > 0.0 => inp.fluid_pcf() / s.gamma,
        LateralMode::EquivalentFluid | LateralMode::IbcTable => 0.0,
    }
}

/// The most the two soil heights may differ for the stem to count as a wall
/// that retains nothing, ft (minimum vertical steel).
pub(crate) const BALANCED_FT: f64 = 0.5;

/// The soil on the other side pushes back against the backfill.
pub(crate) fn pushes_back(inp: &Inputs) -> bool {
    inp.kind == WallType::Cantilever && inp.cant.both_sides && inp.cant.toe_soil > 0.0
}

/// Filled to about the same height on both sides.
pub(crate) fn balanced(inp: &Inputs) -> bool {
    pushes_back(inp) && (inp.wall.backfill.min(inp.wall.height) - inp.cant.toe_soil).abs() <= BALANCED_FT + 1e-9
}

/// Rankine passive coefficient, tan²(45° + φ/2).
pub(crate) fn passive_k(inp: &Inputs) -> f64 {
    (PI / 4.0 + inp.soil.phi.to_radians() / 2.0).tan().powi(2)
}

/// Height the soil pushes over: the virtual back of a cantilever wall, the
/// retained height of a propped one, ft.
pub(crate) fn back_height(inp: &Inputs) -> f64 {
    let hs = inp.wall.backfill.clamp(0.0, inp.wall.height);
    match inp.kind {
        WallType::Propped => hs,
        WallType::Cantilever => hs + inp.footing.heel / 12.0 * inp.cant.slope.max(0.0).to_radians().tan() + inp.footing.thickness / 12.0,
    }
}

impl Model {
    pub(crate) fn new(inp: &Inputs) -> Model {
        let (w, s, ld, ft, c) = (&inp.wall, &inp.soil, &inp.loads, &inp.footing, &inp.cant);
        let vl = Vals::of(inp);
        let l = w.height;
        let hs = w.backfill.clamp(0.0, l);
        let h = w.thickness;
        let t = h / 12.0;
        let tf = ft.thickness / 12.0;
        let b = ft.width;
        let heel = ft.heel / 12.0;
        let toe_raw = b - heel - t;
        let geometry_ok = toe_raw >= -1e-9 && heel >= 0.0;
        let toe = toe_raw.max(0.0);
        let phi = s.phi.to_radians();
        let beta = c.slope.max(0.0).to_radians();
        let hv = hs + heel * beta.tan();
        let hh = hv + tf;

        // Earth pressure coefficient and the direction of the thrust.
        let ka_rankine = rankine_ka(phi, beta);
        let k_worked = static_k(inp);
        let k = inp.own.k.unwrap_or(k_worked);
        let kq = inp.own.kq.unwrap_or(k);
        let (kh_g, kv_g, kh_q) = match s.lateral {
            LateralMode::Active | LateralMode::AtRest => (
                k * s.gamma * beta.cos(),
                k * s.gamma * beta.sin(),
                kq * beta.cos(),
            ),
            LateralMode::EquivalentFluid | LateralMode::IbcTable => (
                inp.own.k.map_or(inp.fluid_pcf(), |k| k * s.gamma),
                0.0,
                kq,
            ),
        };
        let q = inp.service(LoadPlace::Backfill);
        let pah = 0.5 * kh_g * hh * hh;
        let pav = 0.5 * kv_g * hh * hh;
        let pqh = kh_q * q * hh;

        let kh = s.kh.max(0.0);
        let (kae, delta_pah, delta_pav, delta_arm, frac, seismic_unstable) = increment(inp, hh);
        // On the stem: the same method over Hₛ, as a trapezoid.
        let (dkh, _, _, _, _) = seismic_of(inp, hs);
        let (se_top, se_bot) = trapezoid(0.5 * s.gamma * hs * hs * dkh, hs, frac);

        let (mu, mu_default) = match c.friction {
            Some(m) if m > 0.0 => (m, false),
            _ => ((2.0 * phi / 3.0).tan(), true),
        };
        let kp = inp.own.kp.unwrap_or_else(|| passive_k(inp));
        let dp = c.toe_soil.max(0.0) + tf;
        // The other side is level and takes the same kind of pressure.
        let ho = if pushes_back(inp) { c.toe_soil.min(l) } else { 0.0 };
        let (hb, kh_b) = if ho > 0.0 {
            let mut flat = inp.clone();
            flat.cant.slope = 0.0;
            let pcf = match s.lateral {
                LateralMode::Active | LateralMode::AtRest => inp.own.k.unwrap_or(static_k(&flat)) * s.gamma,
                LateralMode::EquivalentFluid | LateralMode::IbcTable => kh_g,
            };
            (ho + tf, pcf)
        } else {
            (0.0, 0.0)
        };
        let pbh = 0.5 * kh_b * hb * hb;
        let pp = if c.passive {
            0.5 * kp * s.gamma * dp * dp
        } else {
            0.0
        };

        let ecc = c.top_ecc / 12.0;
        let x_stem = heel + t / 2.0;
        let mut items = vec![
            Item {
                what: What::Stem,
                force: w.gamma_c * t * l,
                x: x_stem,
                kind: LoadKind::Dead,
            },
            Item {
                what: What::Footing,
                force: w.gamma_c * tf * b,
                x: b / 2.0,
                kind: LoadKind::Dead,
            },
            Item {
                what: What::SoilHeel,
                force: s.gamma * hs * heel,
                x: heel / 2.0,
                kind: LoadKind::Dead,
            },
        ];
        if beta > 0.0 {
            items.push(Item {
                what: What::SoilSlope,
                force: 0.5 * s.gamma * heel * heel * beta.tan(),
                x: heel / 3.0,
                kind: LoadKind::Dead,
            });
        }
        if c.toe_soil > 0.0 {
            items.push(Item {
                what: What::SoilToe,
                force: s.gamma * c.toe_soil * toe,
                x: heel + t + toe / 2.0,
                kind: LoadKind::Dead,
            });
        }
        for (i, line) in ld.lines.iter().enumerate() {
            for (kind, value) in line.contributions() {
                match line.place {
                    LoadPlace::WallTop => items.push(Item {
                        what: What::Top(i),
                        force: value,
                        x: x_stem + ecc,
                        kind,
                    }),
                    LoadPlace::Backfill => items.push(Item {
                        what: What::Surcharge(i),
                        force: value * heel,
                        x: heel / 2.0,
                        kind,
                    }),
                }
            }
        }
        // Inertia of the wall and the soil moving with it (AASHTO 11.6.5.1).
        let (mut pir, mut mir, mut se_w) = (0.0, 0.0, 0.0);
        if s.inertia && s.seismic.computes() && kh > 0.0 {
            for it in &items {
                let y = match it.what {
                    What::Stem => tf + l / 2.0,
                    What::Footing => tf / 2.0,
                    What::SoilHeel => tf + hs / 2.0,
                    What::SoilSlope => tf + hs + heel * beta.tan() / 3.0,
                    _ => continue,
                };
                pir += kh * it.force;
                mir += kh * it.force * y;
            }
            se_w = kh * w.gamma_c * t;
        }
        Model {
            se_top,
            se_bot,
            pir,
            mir,
            se_w,
            w_top: c.wind_top.max(0.0),
            e_top: c.seismic_top.max(0.0),
            slab: c.slab,
            l,
            hs,
            t,
            tf,
            b,
            heel,
            toe,
            geometry_ok,
            beta,
            hv,
            hh,
            k,
            k_worked,
            kh_g,
            kv_g,
            kh_q,
            q,
            pah,
            pav,
            pqh,
            ho,
            hb,
            kh_b,
            pbh,
            fb: vl.asd_h,
            fb_less: vl.h_rev,
            fb_more: vl.h,
            mu,
            mu_default,
            kp,
            dp,
            pp,
            items,
            ecc,
            seismic: s.seismic,
            kh,
            ka_rankine,
            kae,
            delta_pah,
            delta_pav,
            delta_arm,
            seismic_unstable,
            asd_w: vl.asd_w,
            asd_e: vl.asd_e,
            half: vl.half,
        }
    }

    /// Net horizontal force on the wall, lb/ft (+ toward the toe). With a slab
    /// this is the slab reaction; without one, what base friction must resist.
    pub(crate) fn h_force(&self, l: Lat) -> f64 {
        l.fh * self.pah - l.fb * self.pbh + l.fq * self.pqh + l.p + l.pe + l.pi
    }

    /// The push back from the other side as the service checks take it, lb/ft.
    pub(crate) fn pbh_s(&self) -> f64 {
        self.fb * self.pbh
    }

    /// Service push of the soil and the surcharge, less the push back from
    /// the other side, lb/ft.
    pub(crate) fn h_net(&self) -> f64 {
        self.pah - self.fb * self.pbh + self.pqh
    }

    /// Multiplier on ΔP_AE when a combination takes `ae` of the total seismic
    /// thrust P_AE = P_A + ΔP_AE, not less than P_A (AASHTO LRFD 11.6.5.1).
    pub(crate) fn ae_share(&self, ae: f64) -> f64 {
        if self.delta_pah <= 0.0 {
            return ae.clamp(0.0, 1.0);
        }
        ((ae * (self.pah + self.delta_pah) - self.pah).max(0.0) / self.delta_pah).min(1.0)
    }

    /// Height of the inertia force above the bottom of the footing, ft.
    pub(crate) fn y_ir(&self) -> f64 {
        if self.pir > 0.0 {
            self.mir / self.pir
        } else {
            0.0
        }
    }

    /// Stem shear and moment at height y from the full (unfactored) increment
    /// on the stem, lb/ft and lb-ft/ft.
    pub(crate) fn stem_e(&self, y: f64) -> (f64, f64) {
        trapezoid_vm(self.se_top, self.se_bot, self.hs, (self.hs - y).max(0.0))
    }

    /// Overturning moment of the horizontal loads about the base, lb-ft/ft.
    /// A slab reaction at the top of footing takes the net horizontal force
    /// back at height h_f, which removes R × h_f. ΔP_AE acts at 0.6 H.
    pub(crate) fn m_lat(&self, l: Lat) -> f64 {
        let m = l.fh * self.pah * self.hh / 3.0 - l.fb * self.pbh * self.hb / 3.0
            + l.fq * self.pqh * self.hh / 2.0
            + l.p * (self.l + self.tf)
            + l.pe * self.delta_arm
            + l.pi * self.y_ir();
        if self.slab {
            m - self.h_force(l) * self.tf
        } else {
            m
        }
    }

    /// ΣV and the resultant position x_r (from the heel edge) for the factors
    /// and the horizontal loads.
    pub(crate) fn resultant(&self, f: &Factors, lat: Lat) -> (f64, f64) {
        let mut v = lat.fh * self.pav + lat.pev;
        let mut m = 0.0;
        for it in &self.items {
            let fac = f.of(it.kind);
            v += fac * it.force;
            m += fac * it.force * it.x;
        }
        m += self.m_lat(lat);
        (v, if v > 0.0 { m / v } else { 0.0 })
    }

    pub(crate) fn bearing(&self, f: &Factors, lat: Lat) -> Bearing {
        let (v, xr) = self.resultant(f, lat);
        Bearing {
            b: self.b,
            v,
            e: self.b / 2.0 - xr,
        }
    }

    /// Stem shear and moment from earth pressure at height y, less the push
    /// back from the other side, service, lb/ft and lb-ft/ft.
    pub(crate) fn stem_vm(&self, y: f64) -> (f64, f64) {
        let z = (self.hs - y).max(0.0);
        let v = 0.5 * self.kh_g * z * z + self.kh_q * self.q * z;
        let m = self.kh_g * z.powi(3) / 6.0 + self.kh_q * self.q * z * z / 2.0;
        let (vb, mb) = self.stem_back(y);
        (v - self.fb * vb, m - self.fb * mb)
    }

    /// Stem shear and moment at height y from the soil on the other side,
    /// service, both toward the backfill.
    pub(crate) fn stem_back(&self, y: f64) -> (f64, f64) {
        let z = (self.ho - y).max(0.0);
        (0.5 * self.kh_b * z * z, self.kh_b * z.powi(3) / 6.0)
    }

    /// Stem shear and moment at height y, split into earth pressure and
    /// surcharge parts: (V_γ, V_q, M_γ, M_q), service.
    pub(crate) fn stem_parts(&self, y: f64) -> (f64, f64, f64, f64) {
        let z = (self.hs - y).max(0.0);
        (
            0.5 * self.kh_g * z * z,
            self.kh_q * self.q * z,
            self.kh_g * z.powi(3) / 6.0,
            self.kh_q * self.q * z * z / 2.0,
        )
    }

    /// Factored stem shear and moment at height y from the horizontal loads
    /// (earth, surcharge, the load at the top, and ΔP_AE at 0.6H), lb/ft and lb-ft/ft.
    pub(crate) fn stem_lat(&self, y: f64, l: Lat) -> (f64, f64) {
        let (vg, vq, mg, mq) = self.stem_parts(y);
        let arm = (self.l - y).max(0.0);
        // ΔP_AE on the stem: the trapezoid over Hₛ, with the combination's factor.
        let fe = if self.delta_pah > 0.0 {
            l.pe / self.delta_pah
        } else {
            0.0
        };
        let (ve, me) = self.stem_e(y);
        let (vb, mb) = self.stem_back(y);
        // Stem inertia, with the combination's factor on P_IR.
        let fi = if self.pir > 0.0 { l.pi / self.pir } else { 0.0 };
        (
            l.fh * vg - l.fb * vb + l.fq * vq + l.p + fe * ve + fi * self.se_w * arm,
            l.fh * mg - l.fb * mb + l.fq * mq + l.p * arm + fe * me + fi * self.se_w * arm * arm / 2.0,
        )
    }

    /// Service horizontal load at the top of the stem toward the toe:
    /// the larger of 0.6W and 0.7E, lb/ft.
    pub(crate) fn p_top_service(&self) -> f64 {
        (self.asd_w * self.w_top).max(self.asd_e * self.e_top)
    }

    /// Σ factor × load on top of the wall, lb/ft.
    fn top_load(&self, inp: &Inputs, f: &Factors) -> f64 {
        inp.loads.factored(LoadPlace::WallTop, f)
    }
}

/// Strength combinations for a cantilever wall: the gravity combinations of
/// ACI 318-19 Table 5.3.1 with 1.6H, plus, when there is a horizontal load at
/// the top of the stem or a seismic earth-pressure increment, the wind (c, d, f)
/// and seismic (e, g) combinations in both directions. Acting toward the backfill
/// the top load works against the soil, so the earth pressure is taken at 0.9H
/// and the surcharge is left out (5.3.8(b) and (c)). ΔP_AE is included whenever
/// the combination's seismic factor is non-zero.
pub(crate) fn cant_combos(inp: &Inputs) -> Vec<Combo> {
    let ld = &inp.loads;
    let sn = snow(inp);
    let vl = Vals::of(inp);
    let mut v = strength_combos(ld, &sn, true, &vl);
    let hh = format!("{}H", fac(vl.h));
    let (fd, f9, fl) = (fac(vl.d), fac(vl.d_min_f), fac(vl.l_with));
    let has_delta = inp.soil.shakes();
    let (w, e) = (
        inp.cant.wind_top > 0.0,
        inp.cant.seismic_top > 0.0 || has_delta,
    );
    let roofs: Vec<LoadKind> = [LoadKind::RoofLive, LoadKind::Snow]
        .into_iter()
        .filter(|k| ld.has(*k))
        .collect();
    let f = |d: f64, l: f64, lr: f64, s: f64| Factors { d, l, lr, s };
    let roof = |base: Factors, k: LoadKind, fr: f64| {
        if k == LoadKind::RoofLive {
            Factors { lr: fr, ..base }
        } else {
            Factors { s: fr, ..base }
        }
    };
    // With the wall inertia on, AASHTO 11.6.5.1 runs two seismic cases: the
    // full seismic thrust with half the inertia, and half the total thrust (not
    // less than P_A) with the full inertia.
    let inertia = has_delta && inp.soil.inertia;
    let e_cases: &[(f64, f64, String)] = if inertia {
        &[
            (1.0, vl.half, format!(" (P_AE + {}P_IR)", num(vl.half))),
            (vl.half, 1.0, format!(" ({}P_AE + P_IR)", num(vl.half))),
        ]
    } else {
        &[(1.0, 0.0, String::new())]
    };
    let mut add_e = |name: String,
                     loc: &'static str,
                     f: Factors,
                     fw: f64,
                     fe: f64,
                     rev: bool,
                     ae: f64,
                     ir: f64| {
        v.push(Combo {
            name,
            loc,
            f,
            fh: if rev { vl.h_rev } else { vl.h },
            fw,
            fe,
            rev,
            ae,
            ir,
        })
    };
    let mut add = |name: String, loc: &'static str, f: Factors, fw: f64, fe: f64, rev: bool| {
        add_e(name, loc, f, fw, fe, rev, 1.0, 0.0)
    };
    if w {
        for &k in &roofs {
            let r = roof_factors(k, &sn, &vl).1;
            add(
                format!("{fd}D + {}{} + {}W + {hh}", fac(r), k.symbol(), fac(vl.w_with)),
                "Eq. (5.3.1c), 5.3.8",
                roof(f(vl.d, 0.0, 0.0, 0.0), k, r),
                vl.w_with,
                0.0,
                false,
            );
        }
        if roofs.is_empty() {
            add(
                format!("{fd}D + {}W + {fl}L + {hh}", fac(vl.w)),
                "Eq. (5.3.1d), 5.3.8",
                f(vl.d, vl.l_with, 0.0, 0.0),
                vl.w,
                0.0,
                false,
            );
        }
        for &k in &roofs {
            let r = roof_factors(k, &sn, &vl).2;
            add(
                format!("{fd}D + {}W + {fl}L + {}{} + {hh}", fac(vl.w), fac(r), k.symbol()),
                "Eq. (5.3.1d), 5.3.8",
                roof(f(vl.d, vl.l_with, 0.0, 0.0), k, r),
                vl.w,
                0.0,
                false,
            );
        }
        add(
            format!("{f9}D + {}W + {hh}", fac(vl.w)),
            "Eq. (5.3.1f), 5.3.8",
            f(vl.d_min_f, 0.0, 0.0, 0.0),
            vl.w,
            0.0,
            false,
        );
        add(
            format!("{f9}D + {}W toward the backfill + {}H", fac(vl.w), fac(vl.h_rev)),
            "Eq. (5.3.1f), 5.3.8(b)",
            f(vl.d_min_f, 0.0, 0.0, 0.0),
            -vl.w,
            0.0,
            true,
        );
    }
    if e {
        let s = if ld.has(LoadKind::Snow) { sn.seismic } else { 0.0 };
        for (ae, ir, tag) in e_cases {
            let (ae, ir) = (*ae, *ir);
            add_e(
                format!(
                    "{fd}D + {}E + {fl}L{} + {hh}{tag}",
                    fac(vl.e),
                    if s > 0.0 { format!(" + {}S", fac(s)) } else { String::new() }
                ),
                "Eq. (5.3.1e), 5.3.8",
                f(vl.d, vl.l_with, 0.0, s),
                0.0,
                vl.e,
                false,
                ae,
                ir,
            );
            add_e(
                format!("{f9}D + {}E + {hh}{tag}", fac(vl.e)),
                "Eq. (5.3.1g), 5.3.8",
                f(vl.d_min_f, 0.0, 0.0, 0.0),
                0.0,
                vl.e,
                false,
                ae,
                ir,
            );
        }
        if inp.cant.seismic_top > 0.0 {
            add_e(
                format!("{f9}D + {}E toward the backfill + {}H", fac(vl.e), fac(vl.h_rev)),
                "Eq. (5.3.1g), 5.3.8(b)",
                f(vl.d_min_f, 0.0, 0.0, 0.0),
                0.0,
                -vl.e,
                true,
                e_cases[0].0,
                e_cases[0].1,
            );
        }
    }
    if pushes_back(inp) {
        v.push(Combo {
            name: format!("{f9}D + {}H + {}H from the other side", fac(vl.h_rev), fac(vl.h)),
            loc: "Eq. (5.3.1f), 5.3.8",
            f: f(vl.d_min_f, 0.0, 0.0, 0.0),
            fh: vl.h_rev,
            fw: 0.0,
            fe: 0.0,
            rev: true,
            ae: 0.0,
            ir: 0.0,
        });
    }
    v
}

/// Rankine active coefficient for a backfill sloping at β (Bowles §11-5):
/// Kₐ = cos β (cos β − √(cos²β − cos²φ)) / (cos β + √(cos²β − cos²φ)).
pub(crate) fn rankine_ka(phi: f64, beta: f64) -> f64 {
    let (cb, cp) = (beta.cos(), phi.cos());
    let r = (cb * cb - cp * cp).max(0.0).sqrt();
    cb * (cb - r) / (cb + r)
}

/// Mononobe–Okabe active coefficient for a vertical back (α = 0), wall friction δ,
/// backfill slope β, and horizontal seismic coefficient k_h (k_v = 0).
/// Returns `None` when φ − β − ψ ≤ 0 (no real wedge).
pub(crate) fn mononobe_okabe_kae(phi: f64, beta: f64, delta: f64, kh: f64) -> Option<f64> {
    let psi = kh.atan();
    if phi - beta - psi <= 1e-12 {
        return None;
    }
    // K_AE = cos²(φ − ψ − θ) / [cos ψ cos²θ cos(δ + θ + ψ)
    //        (1 + √(sin(φ + δ) sin(φ − β − ψ) / (cos(δ + θ + ψ) cos(β − θ))))²]
    // with θ = 0 (Kramer 1996, Eq. 11.33; AASHTO LRFD Eq. A11.3.1-1).
    let num = (phi - psi).cos().powi(2);
    let den_cos = psi.cos() * (delta + psi).cos();
    if den_cos <= 0.0 {
        return None;
    }
    let ratio = (phi + delta).sin() * (phi - beta - psi).sin() / ((delta + psi).cos() * beta.cos());
    if ratio < 0.0 {
        return None;
    }
    let den = den_cos * (1.0 + ratio.sqrt()).powi(2);
    if den <= 0.0 {
        return None;
    }
    Some(num / den)
}

#[cfg(test)]
/// Seed–Whitman dynamic increment ΔP_AE = (3/8) k_h γ H², lb/ft.
pub(crate) fn seed_whitman_delta(kh: f64, gamma: f64, h: f64) -> f64 {
    (3.0 / 8.0) * kh * gamma * h * h
}

/// Coefficients of the seismic increment for a method: (horizontal dk_h,
/// vertical dk_v, K_AE, resultant height as a fraction of H, unstable), so that
/// ΔP_h = ½ γ H² dk_h over the height `h` (a constant report pressure is the
/// only method whose coefficient depends on it).
#[allow(clippy::too_many_arguments)]
pub(crate) fn seismic_coefs(
    method: SeismicMethod,
    kh: f64,
    gamma: f64,
    phi: f64,
    beta: f64,
    ka_rankine: f64,
    coef: f64,
    h: f64,
) -> (f64, f64, f64, f64, bool) {
    match method {
        SeismicMethod::None | SeismicMethod::IncludedInReport => (0.0, 0.0, 0.0, 0.6, false),
        SeismicMethod::SeedWhitman => (0.75 * kh.max(0.0), 0.0, 0.0, 0.6, false),
        SeismicMethod::Wood => (2.0 * kh.max(0.0), 0.0, 0.0, 0.58, false),
        SeismicMethod::ReportPressure => {
            let dk = if gamma > 0.0 {
                2.0 * coef.max(0.0) / gamma
            } else {
                0.0
            };
            (dk, 0.0, 0.0, 0.5, false)
        }
        SeismicMethod::ReportUniform => {
            // ΔP = p h = ½ γ h² dk.
            let dk = if gamma > 0.0 && h > 0.0 {
                2.0 * coef.max(0.0) / (gamma * h)
            } else {
                0.0
            };
            (dk, 0.0, 0.0, 0.5, false)
        }
        SeismicMethod::MononobeOkabe => {
            if kh <= 0.0 {
                return (0.0, 0.0, 0.0, 0.6, false);
            }
            // δ = β so the thrust is parallel to the slope, matching Rankine.
            match mononobe_okabe_kae(phi, beta, beta, kh) {
                None => (0.0, 0.0, 0.0, 0.6, true),
                Some(kae) => {
                    let dk = (kae - ka_rankine).max(0.0);
                    (dk * beta.cos(), dk * beta.sin(), kae, 0.6, false)
                }
            }
        }
    }
}

/// [`seismic_coefs`] for this wall over a height `h`, with the engineer's
/// ΔK and height of the push in place of the method's.
pub(crate) fn seismic_of(inp: &Inputs, h: f64) -> (f64, f64, f64, f64, bool) {
    let s = &inp.soil;
    let phi = s.phi.to_radians();
    let (beta, ka) = match inp.kind {
        WallType::Cantilever => {
            let beta = inp.cant.slope.max(0.0).to_radians();
            (beta, rankine_ka(phi, beta))
        }
        WallType::Propped => (0.0, (PI / 4.0 - phi / 2.0).tan().powi(2)),
    };
    let (dkh, dkv, kae, frac, unstable) =
        seismic_coefs(s.seismic, s.kh.max(0.0), s.gamma, phi, beta, ka, s.seismic_input(), h);
    if !s.shakes() {
        return (dkh, dkv, kae, frac, unstable);
    }
    let arm = inp.own.arm.unwrap_or(frac);
    match inp.own.dk {
        // The thrust keeps the direction the method gives it.
        Some(dk) => (dk, if dkh > 0.0 { dk * dkv / dkh } else { 0.0 }, kae, arm, unstable),
        None => (dkh, dkv, kae, arm, unstable),
    }
}

/// Seismic earth-pressure increment over a height `h` (the virtual back, or
/// the soil against a propped wall): (K_AE, ΔP_ah, ΔP_av, arm above the
/// base, resultant fraction, unstable).
pub(crate) fn increment(inp: &Inputs, h: f64) -> (f64, f64, f64, f64, f64, bool) {
    let (dkh, dkv, kae, frac, unstable) = seismic_of(inp, h);
    let h2 = 0.5 * inp.soil.gamma * h.max(0.0).powi(2);
    (kae, h2 * dkh, h2 * dkv, frac * h, frac, unstable)
}

/// Trapezoid of total `dp` over height h with its resultant `frac`·h above the
/// base: (pressure at the top, at the bottom), psf. 0.6 gives p_top = 4 p_bot;
/// 0.5 a uniform block.
pub(crate) fn trapezoid(dp: f64, h: f64, frac: f64) -> (f64, f64) {
    if h <= 0.0 {
        return (0.0, 0.0);
    }
    let f = frac.clamp(1.0 / 3.0 + 1e-6, 2.0 / 3.0 - 1e-6);
    let r = (3.0 * f - 1.0) / (2.0 - 3.0 * f); // p_top / p_bot
    let p_bot = 2.0 * dp / (h * (1.0 + r));
    (r * p_bot, p_bot)
}

/// Shear and moment at depth z below the top of a trapezoid (p_top → p_bot over h).
pub(crate) fn trapezoid_vm(p_top: f64, p_bot: f64, h: f64, z: f64) -> (f64, f64) {
    if h <= 0.0 {
        return (0.0, 0.0);
    }
    let z = z.clamp(0.0, h);
    let g = (p_bot - p_top) / h;
    (
        p_top * z + g * z * z / 2.0,
        p_top * z * z / 2.0 + g * z.powi(3) / 6.0,
    )
}

/// One service bearing case.
#[derive(Debug, Clone)]
pub(crate) struct BrgCase {
    pub name: String,
    pub v: f64,
    pub xr: f64,
    pub brg: Bearing,
    /// Wind or seismic: the resultant may leave the middle third but must stay
    /// in the middle half (e ≤ B/4, ¾ of the base in contact).
    pub transient: bool,
    /// Largest eccentricity allowed, ft, and the increase of q_a.
    pub e_limit: f64,
    pub q_up: f64,
}

impl BrgCase {
    pub(crate) fn ok(&self, q_allow: f64) -> bool {
        !self.brg.off_footing()
            && self.brg.e.abs() <= self.e_limit + 1e-9
            && self.brg.q_max() <= q_allow * self.q_up * 1.0000001
    }
}

/// Overturning and sliding with a service horizontal load at the top of the
/// stem (0.6W or 0.7E, ASCE 7 §2.4), acting toward the toe.
#[derive(Debug, Clone)]
pub(crate) struct LatCase {
    pub name: String,
    /// The case's service horizontal loads: top load, seismic earth increment
    /// and inertia, lb/ft.
    pub l: Lat,
    pub m_o: f64,
    pub fs_ot: f64,
    pub f_d: f64,
    pub fs_sl: f64,
    /// Seismic: IBC 1807.2.3 lets the safety factors drop to 1.1.
    pub seismic: bool,
    pub fs_seismic: f64,
}

impl LatCase {
    pub(crate) fn fs_ot_req(&self, fs: f64) -> f64 {
        if self.seismic { fs.min(self.fs_seismic) } else { fs }
    }
    pub(crate) fn fs_sl_req(&self, fs: f64) -> f64 {
        if self.seismic { fs.min(self.fs_seismic) } else { fs }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Stability {
    /// Moments about the toe, lb-ft/ft (soil and surcharge only).
    pub m_r: f64,
    pub m_o: f64,
    pub fs_ot: f64,
    /// Normal force, resisting and driving horizontal forces, lb/ft.
    pub n: f64,
    pub f_r: f64,
    pub f_d: f64,
    pub fs_sl: f64,
    pub fs_sl_req: f64,
    /// Cases with the horizontal load at the top (empty when there is none).
    pub lat: Vec<LatCase>,
    /// The slab carries the horizontal force: sliding is not a failure mode.
    pub slab: bool,
    /// Before the slab is placed: overturning and sliding FS with the backfill
    /// in place and no slab, surcharge or load at the top.
    pub free_fs_ot: f64,
    pub free_fs_sl: f64,
    pub cases: Vec<BrgCase>,
    /// Case with the largest q_max.
    pub gov: usize,
}

impl Stability {
    pub(crate) fn overturning_ok(&self, fs: f64) -> bool {
        self.fs_ot >= fs - 1e-9 && self.lat.iter().all(|c| c.fs_ot >= c.fs_ot_req(fs) - 1e-9)
    }
    pub(crate) fn sliding_ok(&self) -> bool {
        self.slab
            || (self.fs_sl >= self.fs_sl_req - 1e-9
                && self
                    .lat
                    .iter()
                    .all(|c| c.fs_sl >= c.fs_sl_req(self.fs_sl_req) - 1e-9))
    }
    pub(crate) fn bearing_ok(&self, q_allow: f64) -> bool {
        self.cases.iter().all(|c| c.ok(q_allow))
    }
    /// The lowest overturning FS relative to its requirement: (FS, required).
    pub(crate) fn worst_ot(&self, fs: f64) -> (f64, f64) {
        self.lat.iter().fold((self.fs_ot, fs), |(a, ar), c| {
            let r = c.fs_ot_req(fs);
            if c.fs_ot / r < a / ar {
                (c.fs_ot, r)
            } else {
                (a, ar)
            }
        })
    }
    /// The lowest sliding FS relative to its requirement: (FS, required).
    pub(crate) fn worst_sl(&self) -> (f64, f64) {
        self.lat
            .iter()
            .fold((self.fs_sl, self.fs_sl_req), |(a, ar), c| {
                let r = c.fs_sl_req(self.fs_sl_req);
                if c.fs_sl / r < a / ar {
                    (c.fs_sl, r)
                } else {
                    (a, ar)
                }
            })
    }
}

/// The service cases with a transient horizontal load toward the toe:
/// D + H + 0.6W, and D + H + 0.7E with the seismic earth pressure (both
/// AASHTO 11.6.5.1 inertia cases when the wall inertia is on).
pub(crate) fn service_lat_cases(m: &Model) -> Vec<(String, Lat, bool)> {
    let soil = Lat::soil(m);
    let mut v = vec![];
    if m.w_top > 0.0 {
        v.push((
            format!("D + H + {}W", num(m.asd_w)),
            Lat {
                p: m.asd_w * m.w_top,
                ..soil
            },
            false,
        ));
    }
    let (p, name) = (m.asd_e * m.e_top, format!("D + H + {}E", num(m.asd_e)));
    let (half, part) = (m.half, num(m.half));
    let e = |ae: f64, ir: f64| {
        let sh = m.ae_share(ae);
        Lat {
            p,
            pe: m.asd_e * sh * m.delta_pah,
            pev: m.asd_e * sh * m.delta_pav,
            pi: m.asd_e * ir * m.pir,
            ..soil
        }
    };
    if m.pir > 0.0 {
        v.push((format!("{name} (P_AE + {part}P_IR)"), e(1.0, half), true));
        v.push((format!("{name} ({part}P_AE + P_IR)"), e(half, 1.0), true));
    } else if p > 0.0 || m.delta_pah > 0.0 {
        v.push((name, e(1.0, 0.0), true));
    }
    v
}

/// A safety factor this large says there is next to nothing to resist.
pub(crate) const FS_MOST: f64 = 99.0;

fn ratio(num: f64, den: f64) -> f64 {
    if den > 0.0 { (num / den).min(FS_MOST) } else { FS_MOST }
}

/// Service stability. Overturning and sliding use dead load only for the
/// resisting side (live load on the wall or the heel may be absent) and the full
/// service surcharge for the driving side.
pub(crate) fn stability(inp: &Inputs, m: &Model) -> Stability {
    let vl = Vals::of(inp);
    let dead = Factors {
        d: 1.0,
        l: 0.0,
        lr: 0.0,
        s: 0.0,
    };
    let mut m_r = m.pav * m.b;
    let mut n = m.pav;
    for it in m.items.iter().filter(|it| it.kind == LoadKind::Dead) {
        m_r += it.force * (m.b - it.x);
        n += it.force;
    }
    let f_r = m.mu * n + m.pp;
    let m_o = m.m_lat(Lat::soil(m));
    let fs_ot = ratio(m_r, m_o);
    let f_d = m.h_net();
    let fs_sl = ratio(f_r, f_d);
    let fs_sl_req = if inp.cant.passive {
        inp.cant.fs_sliding.max(vl.fs_passive)
    } else {
        inp.cant.fs_sliding
    };
    let mut lat = vec![];
    for (name, l, seismic) in service_lat_cases(m) {
        let m_r_case = m_r + l.pev * m.b;
        let f_r_case = m.mu * (n + l.pev) + m.pp;
        let m_o = m.m_lat(l);
        let f_d = m.h_force(l);
        lat.push(LatCase {
            name,
            l,
            m_o,
            fs_ot: ratio(m_r_case, m_o),
            f_d,
            fs_sl: ratio(f_r_case, f_d),
            seismic,
            fs_seismic: vl.fs_seismic,
        });
    }
    // Before the slab: soil only, no slab reaction.
    let free_m_o = m.pah * m.hh / 3.0 - m.fb * m.pbh * m.hb / 3.0;
    let free_fs_ot = ratio(m_r, free_m_o);
    let free_fs_sl = ratio(f_r, m.pah - m.fb * m.pbh);

    let ld = &inp.loads;
    let roof = ld.has(LoadKind::RoofLive) || ld.has(LoadKind::Snow);
    let snow = own::service_snow(inp);
    let soil = Lat::soil(m);
    let mut options: Vec<(String, Factors, Lat)> = vec![("D + H".into(), dead, soil)];
    if ld.has(LoadKind::Live) || roof {
        if roof {
            options.push((
                "D + L + Lr + H".into(),
                Factors {
                    d: 1.0,
                    l: 1.0,
                    lr: 1.0,
                    s: 0.0,
                },
                soil,
            ));
            options.push((
                format!("D + L + {}S + H", if (snow - 1.0).abs() < 1e-9 { String::new() } else { num(snow) }),
                Factors {
                    d: 1.0,
                    l: 1.0,
                    lr: 0.0,
                    s: snow,
                },
                soil,
            ));
        } else {
            options.push((
                "D + L + H".into(),
                Factors {
                    d: 1.0,
                    l: 1.0,
                    lr: 0.0,
                    s: 0.0,
                },
                soil,
            ));
        }
    }
    // The load at the top, both ways. Toward the backfill the surcharge is left out.
    // Soil seismic ΔP_AE always acts toward the toe.
    for (name, l, _) in service_lat_cases(m) {
        options.push((name, dead, l));
    }
    // Toward the backfill: only the load at the top reverses.
    for (back, p, seismic) in [
        (format!("D + H + {}W toward the backfill", num(m.asd_w)), m.asd_w * m.w_top, false),
        (format!("D + H + {}E toward the backfill", num(m.asd_e)), m.asd_e * m.e_top, true),
    ] {
        if p > 0.0 {
            let e = if seismic {
                service_lat_cases(m)
                    .into_iter()
                    .find(|c| c.2)
                    .map(|c| c.1)
                    .unwrap_or(soil)
            } else {
                soil
            };
            options.push((
                back,
                dead,
                Lat {
                    fh: 1.0,
                    fq: 0.0,
                    p: -p,
                    ..e
                },
            ));
        }
    }
    let cases: Vec<BrgCase> = options
        .into_iter()
        .map(|(name, f, l)| {
            let (v, xr) = m.resultant(&f, l);
            let transient = name.contains('W') || name.contains('E');
            BrgCase {
                name,
                v,
                xr,
                brg: Bearing {
                    b: m.b,
                    v,
                    e: m.b / 2.0 - xr,
                },
                transient,
                e_limit: m.b / if transient { vl.e_div_t } else { vl.e_div },
                q_up: if transient { vl.q_up } else { 1.0 },
            }
        })
        .collect();
    let gov = (0..cases.len()).fold(0, |best, i| {
        if cases[i].brg.q_max() / cases[i].q_up > cases[best].brg.q_max() / cases[best].q_up {
            i
        } else {
            best
        }
    });
    Stability {
        m_r,
        m_o,
        fs_ot,
        n,
        f_r,
        f_d,
        fs_sl,
        fs_sl_req,
        lat,
        slab: m.slab,
        free_fs_ot,
        free_fs_sl,
        cases,
        gov,
    }
}

/// Stem strength at the top of footing for one combination.
#[derive(Debug, Clone)]
pub(crate) struct StemRes {
    pub pu: f64,
    /// |M_ua|, lb-in/ft, before magnification.
    pub mua: f64,
    pub pc: f64,
    pub delta: f64,
    pub mu: f64,
    pub ase: f64,
    pub a: f64,
    pub c: f64,
    pub mn: f64,
    pub et: f64,
    pub phi: f64,
    pub ratio: f64,
    /// The exposed (front) face is in tension: the load at the top pushes
    /// toward the backfill harder than the soil pushes out.
    pub front: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Stem {
    pub combos: Vec<Combo>,
    pub res: Vec<StemRes>,
    /// Governing combination with the soil face in tension.
    pub gov: usize,
    /// Governing combination with the exposed face in tension, if any.
    pub gov_front: Option<usize>,
    pub d: f64,
    pub as_t: f64,
    /// Effective depth and steel of the exposed-face bars, in. and in²/ft.
    pub d_front: f64,
    pub as_front: f64,
    pub ec: f64,
    pub ig: f64,
    pub ei_eff: f64,
    pub vu: f64,
    /// Combination giving V_u.
    pub vu_combo: usize,
    pub vc: f64,
    pub lam_s: f64,
    pub rho_w: f64,
    pub as_min: f64,
    pub rho_min: f64,
    /// Some combination puts the exposed face in tension.
    pub reversed: bool,
    pub phi_v: f64,
}

impl Stem {
    pub(crate) fn g(&self) -> &StemRes {
        &self.res[self.gov]
    }
    /// The exposed face is in tension under a load at the top, and not only
    /// because the two soil sides take different load factors.
    pub(crate) fn front_cracks(&self) -> bool {
        self.combos.iter().zip(&self.res).any(|(c, r)| r.front && (!c.rev || c.fw != 0.0 || c.fe != 0.0))
    }
    pub(crate) fn flexure_ok(&self) -> bool {
        self.res.iter().all(|r| r.ratio <= 1.0000001)
    }
    pub(crate) fn shear_ok(&self) -> bool {
        self.vu <= self.phi_v * self.vc * 1.0000001
    }
}

/// As,min for a one-way slab, ACI 318-19 Table 7.6.1.1, as a ratio of A_g.
pub(crate) fn slab_rho_min(fy: f64) -> f64 {
    if fy < 60000.0 {
        0.0020
    } else {
        (0.0018 * 60000.0 / fy).max(0.0014)
    }
}

/// The wall has one curtain of vertical bars (`vert_outside`), not two. A
/// propped wall may have one only at mid-thickness.
pub(crate) fn single(inp: &Inputs) -> bool {
    match inp.kind {
        WallType::Cantilever => inp.wall.curtain.single(),
        WallType::Propped => inp.wall.curtain == Curtain::Center,
    }
}

/// A propped wall with one centered curtain written as a wall whose two
/// layers are that curtain, so its depth is the same from either face. Steel
/// ratios and bar counts still take it once ([`single`]). Any other wall is
/// returned as it is.
pub(crate) fn centered(inp: &Inputs) -> Inputs {
    let mut d = inp.clone();
    if inp.kind == WallType::Propped && single(inp) {
        let w = &mut d.wall;
        let cover = (w.thickness - w.vert_outside.bar.dia()) / 2.0;
        w.vert_inside = w.vert_outside;
        w.cover_inside = cover;
        w.cover_outside = cover;
        w.base_bars = None;
    }
    d
}

/// Number of horizontal bar layers in the stem.
pub(crate) fn horiz_layers(inp: &Inputs) -> f64 {
    if single(inp) { 1.0 } else { 2.0 }
}

/// Distance from the soil face to the centre of the soil-face (or only) layer, in.
pub(crate) fn soil_layer_pos(inp: &Inputs) -> f64 {
    let w = &inp.wall;
    if single(inp) && w.curtain == Curtain::Center {
        w.thickness / 2.0
    } else {
        w.cover_outside + w.vert_outside.bar.dia() / 2.0
    }
}

/// Clear cover from (soil face, exposed face) to the vertical bars nearest it, in.
pub(crate) fn clear_covers(inp: &Inputs) -> (f64, f64) {
    let w = &inp.wall;
    if single(inp) {
        let p = soil_layer_pos(inp);
        let r = w.vert_outside.bar.dia() / 2.0;
        (p - r, w.thickness - p - r)
    } else {
        (w.cover_outside, w.cover_inside)
    }
}

/// Effective depth of the exposed-face (tension) steel, in.: the exposed-face
/// bars, or with one curtain the depth of that curtain from the soil face.
pub(crate) fn front_depth(inp: &Inputs) -> f64 {
    let w = &inp.wall;
    if single(inp) {
        soil_layer_pos(inp)
    } else {
        w.thickness - w.cover_inside - w.vert_inside.bar.dia() / 2.0
    }
}

/// Steel that resists exposed-face tension, in²/ft.
pub(crate) fn front_steel(inp: &Inputs) -> f64 {
    if single(inp) {
        inp.wall.vert_outside.as_per_ft()
    } else {
        inp.wall.vert_inside.as_per_ft()
    }
}

pub(crate) fn stem(inp: &Inputs, m: &Model) -> Stem {
    let w = &inp.wall;
    let (fc, fy, h) = (w.fc, w.fy, w.thickness);
    let d = h - soil_layer_pos(inp);
    let as_t = w.vert_outside.as_per_ft();
    let d_front = front_depth(inp);
    let as_front = front_steel(inp);
    let vl = Vals::of(inp);
    let ec = vl.ec;
    let ig = 12.0 * h.powi(3) / 12.0;
    // (EI)eff = 0.4 Ec Ig / (1 + β), β = 1.0: the lateral earth pressure is sustained.
    let ei_eff = 0.4 * ec * ig / (1.0 + vl.bdns);
    let pc = PI * PI * ei_eff / (vl.k_stem * m.l * 12.0).powi(2);
    let b1 = vl.beta1;
    let ety = fy / vl.es;
    let combos = cant_combos(inp);
    let res: Vec<StemRes> = combos
        .iter()
        .map(|cb| {
            let lat = Lat::of(cb, m);
            let pu = cb.f.d * w.gamma_c * m.t * m.l + m.top_load(inp, &cb.f);
            let (_, m_h) = m.stem_lat(0.0, lat);
            let mua_signed = (m_h + m.top_load(inp, &cb.f) * m.ecc) * 12.0;
            let front = mua_signed < -1e-6;
            let (as_, dd) = if front {
                (as_front, d_front)
            } else {
                (as_t, d)
            };
            let mua = mua_signed.abs();
            let delta = if pu < vl.phi_k * pc {
                (1.0 / (1.0 - pu / (vl.phi_k * pc))).max(1.0)
            } else {
                f64::INFINITY
            };
            let mu = mua * delta;
            let ase = as_ + pu / fy * (h / 2.0) / dd;
            let a = ase * fy / (vl.block * fc * 12.0);
            let c = a / b1;
            let mn = ase * fy * (dd - a / 2.0);
            let et = if c > 0.0 {
                vl.ecu * (dd - c) / c
            } else {
                f64::INFINITY
            };
            let phi = vl.phi(et, ety);
            let ratio = if mu <= 0.0 {
                0.0
            } else if phi * mn > 0.0 {
                mu / (phi * mn)
            } else {
                f64::INFINITY
            };
            StemRes {
                pu,
                mua,
                pc,
                delta,
                mu,
                ase,
                a,
                c,
                mn,
                et,
                phi,
                ratio,
                front,
            }
        })
        .collect();
    let pick = |front: bool| {
        (0..res.len())
            .filter(|&i| res[i].front == front)
            .fold(None, |best: Option<usize>, i| match best {
                Some(b) if res[b].ratio >= res[i].ratio => Some(b),
                _ => Some(i),
            })
    };
    let gov = pick(false).unwrap_or(0);
    let gov_front = pick(true);
    let reversed = gov_front.is_some();
    // Shear at d above the footing, the worst combination either way.
    let yd = (d.max(0.0) / 12.0).min(m.l);
    let (vu_combo, vu) = combos
        .iter()
        .enumerate()
        .fold((0, 0.0f64), |(bi, bv), (i, cb)| {
            let v = m.stem_lat(yd, Lat::of(cb, m)).0.abs();
            if v > bv { (i, v) } else { (bi, bv) }
        });
    let lam_s = own::lambda_s(inp, d);
    let rho_w = if d > 0.0 { as_t / (12.0 * d) } else { 0.0 };
    let sqrt_fc = vl.root;
    let vc = (8.0 * lam_s * rho_w.powf(1.0 / 3.0) * sqrt_fc).min(5.0 * sqrt_fc) * 12.0 * d.max(0.0);
    let rho_min = own::rho_v(inp);
    Stem {
        phi_v: vl.phi_v,
        combos,
        res,
        gov,
        gov_front,
        d,
        as_t,
        d_front,
        as_front,
        ec,
        ig,
        ei_eff,
        vu,
        vu_combo,
        vc,
        lam_s,
        rho_w,
        as_min: rho_min * 12.0 * h,
        rho_min,
        reversed,
    }
}

/// A safety factor against the one needed. One that falls short by less than
/// two decimals show gets a third, so 1.499 does not read as 1.50.
fn fs_text(fs: f64, needed: f64) -> String {
    if fs >= FS_MOST {
        return format!("FS over {} ≥ {}: next to no net push", f0(FS_MOST), f2(needed));
    }
    if fs < needed && f2(fs) == f2(needed) {
        format!("FS = {} ≥ {}", f3(fs), f3(needed))
    } else {
        format!("FS = {} ≥ {}", f2(fs), f2(needed))
    }
}

/// Maximum bar spacing for crack control at bar stress fₛ, ACI 318-19 Table 24.3.2.
pub(crate) fn crack_spacing(fs: f64, cc: f64) -> f64 {
    (15.0 * 40000.0 / fs - 2.5 * cc).min(12.0 * 40000.0 / fs)
}

/// Service stress in the bars for crack control: ⅔f_y (24.3.2.1).
pub(crate) fn crack_stress(inp: &Inputs) -> f64 {
    Vals::of(inp).fs_share * inp.wall.fy
}

/// Service stress in the soil-face bars, psi, from the unfactored moment at the
/// base on the cracked section (24.3.2.1). Axial compression, which lowers it,
/// is left out. Returns (stress, service moment in lb-ft/ft, j).
pub(crate) fn soil_bar_stress(inp: &Inputs, m: &Model) -> (f64, f64, f64) {
    let (w, vl) = (&inp.wall, Vals::of(inp));
    let d = w.thickness - soil_layer_pos(inp);
    let a_s = w.vert_outside.as_per_ft();
    if d <= 0.0 || a_s <= 0.0 {
        return (f64::INFINITY, 0.0, 0.0);
    }
    let top = inp.service(LoadPlace::WallTop) * m.ecc;
    let m_s = m.stem_vm(0.0).1 + top.max(0.0) + m.p_top_service() * m.l;
    let rn = a_s / (12.0 * d) * vl.es / vl.ec;
    let j = 1.0 - ((rn * rn + 2.0 * rn).sqrt() - rn) / 3.0;
    (m_s.max(0.0) * 12.0 / (a_s * j * d), m_s, j)
}

/// Bar stress for crack control of the soil face: the engineer's share of f_y,
/// or else the calculated stress, not more than the ⅔f_y that 24.3.2.1 permits
/// in its place.
pub(crate) fn soil_crack_stress(inp: &Inputs) -> f64 {
    let cap = crack_stress(inp);
    if inp.own.fs_share.is_some() {
        return cap;
    }
    soil_bar_stress(inp, &Model::new(inp)).0.clamp(1.0, cap)
}

/// Does some combination put the exposed face in tension?
///
/// Soil heights that differ only by their load factors do not count: crack
/// control is for the unfactored moment (24.3.2.1).
pub(crate) fn front_tension(inp: &Inputs) -> bool {
    (inp.cant.wind_top > 0.0 || inp.cant.seismic_top > 0.0 || inp.cant.top_ecc < 0.0)
        && stem(inp, &Model::new(inp)).front_cracks()
}

/// Largest spacing allowed for the exposed-face vertical bars, in.: crack
/// control applies too when that face is in tension.
pub(crate) fn front_spacing_max(inp: &Inputs, tension: bool) -> f64 {
    let s_max = own::s_wall(inp);
    if tension {
        s_max.min(crack_spacing(crack_stress(inp), clear_covers(inp).1))
    } else {
        s_max
    }
}

/// Largest spacing allowed for the soil-face (or only) vertical layer, in.:
/// crack control from the soil face, and with one curtain also from the
/// exposed face when that face is in tension.
pub(crate) fn soil_spacing_max(inp: &Inputs, front_tension: bool) -> f64 {
    let s = own::s_wall(inp).min(crack_spacing(soil_crack_stress(inp), clear_covers(inp).0));
    if single(inp) && front_tension {
        s.min(front_spacing_max(inp, true))
    } else {
        s
    }
}

/// Required stem spacing limits: (crack control, 3h/18 in.).
pub(crate) fn stem_spacing_ok(inp: &Inputs) -> bool {
    let w = &inp.wall;
    let s_max = own::s_wall(inp);
    let ft = front_tension(inp);
    w.vert_outside.spacing <= soil_spacing_max(inp, ft) + 1e-9
        && (single(inp) || w.vert_inside.spacing <= front_spacing_max(inp, ft) + 1e-9)
        && w.horiz.spacing <= s_max + 1e-9
}

/// Cover required on a formed face exposed to earth or weather, Table 20.5.1.3.1.
pub(crate) fn exposed_cover(bar: Bar) -> f64 {
    if bar.number() >= 6 { 2.0 } else { 1.5 }
}

/// Cover on both stem faces, Table 20.5.1.3.1.
pub(crate) fn covers_ok(inp: &Inputs) -> bool {
    let w = &inp.wall;
    let (c_soil, c_front) = clear_covers(inp);
    let front_bar = if single(inp) {
        w.vert_outside.bar
    } else {
        w.vert_inside.bar
    };
    c_soil >= own::face_cover(inp, w.vert_outside.bar) - 1e-9 && c_front >= own::face_cover(inp, front_bar) - 1e-9
}

pub(crate) fn stem_detailing_ok(inp: &Inputs) -> bool {
    let w = &inp.wall;
    let rho_t_min = own::rho_h(inp, w.horiz.bar);
    let rho_t = horiz_layers(inp) * w.horiz.as_per_ft() / (12.0 * w.thickness);
    let st_min = own::rho_v(inp) * 12.0 * w.thickness;
    w.vert_outside.as_per_ft() >= st_min - 1e-9
        && rho_t >= rho_t_min - 1e-9
        && stem_spacing_ok(inp)
        && covers_ok(inp)
        && w.thickness >= Vals::of(inp).h_min - 1e-9
}

/// Hooked development of the soil-face bars into the footing, ACI 318-19 25.4.3.1.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Hook {
    pub db: f64,
    /// Centre-to-centre spacing of the hooked bars, in.
    pub s: f64,
    /// ψ_r, Table 25.4.3.2: 1.0 for No. 11 and smaller bars spaced s ≥ 6d_b, else 1.6.
    pub psi_r: f64,
    pub psi_c: f64,
    /// ℓ_dh by the equation, before the least lengths, in.
    pub eq: f64,
    pub ldh: f64,
    pub avail: f64,
}

pub(crate) fn hook(inp: &Inputs) -> Hook {
    hook_for(inp, inp.wall.vert_outside)
}

/// Hooked development into the footing of the layer `l` (any wall type).
pub(crate) fn hook_for(inp: &Inputs, l: crate::rebar::Layer) -> Hook {
    let (w, ft) = (&inp.wall, &inp.footing);
    let db = l.bar.dia();
    let psi_c = if w.fc < 6000.0 {
        w.fc / 15000.0 + 0.6
    } else {
        1.0
    };
    // ψe = 1.0 (uncoated); ψo = 1.0 (side cover along the wall is large).
    // ψr = 1.0 for No. 11 and smaller bars spaced at least 6d_b apart; closer
    // hooks without confining ties take 1.6 (Table 25.4.3.2). No ties are assumed.
    let s = l.spacing;
    let psi_r = psi_r(l.bar.number(), db, s);
    let ldh_eq = w.fy * 1.0 * psi_r * 1.0 * psi_c / (55.0 * Vals::of(inp).root) * db.powf(1.5);
    let ldh = inp.own.ldh.unwrap_or(ldh_eq.max(8.0 * db).max(6.0));
    let avail = ft.thickness - ft.cover - ft.bars.bar.dia();
    Hook {
        db,
        s,
        psi_r,
        psi_c,
        eq: ldh_eq,
        ldh,
        avail,
    }
}

/// ψ_r for a hooked bar, ACI 318-19 Table 25.4.3.2, with no confining ties:
/// 1.0 for No. 11 and smaller bars at s ≥ 6d_b, otherwise 1.6.
pub(crate) fn psi_r(bar_number: u32, db: f64, s: f64) -> f64 {
    if bar_number <= 11 && s >= 6.0 * db - 1e-9 {
        1.0
    } else {
        1.6
    }
}

/// Tension development length of the soil-face bars, ACI 318-19 Eq. (25.4.2.4a),
/// for the lap splice of the footing dowels with the stem bars (Class B, 25.5.2.1).
pub(crate) fn lap(inp: &Inputs) -> (f64, f64, f64) {
    let w = &inp.wall;
    let p = soil_layer_pos(inp);
    let (ld, conf, _) = own::straight(inp, w.vert_outside, p.min(w.thickness - p));
    (ld, Vals::of(inp).lap * ld, conf)
}

/// Factored footing results for one combination.
#[derive(Debug, Clone)]
pub(crate) struct FootRes {
    pub vu: f64,
    pub qu_heel: f64,
    pub qu_toe: f64,
    pub off: bool,
    /// Toe moment at the stem front face (+ bottom tension) and shear at d, lb-ft/ft and lb/ft.
    pub mu_toe: f64,
    pub vu_toe: f64,
    /// Heel moment at the stem back face (+ top tension) and shear at the face.
    pub mu_heel: f64,
    pub vu_heel: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct Foot {
    pub combos: Vec<Combo>,
    pub res: Vec<FootRes>,
    /// Bottom (toe) and top (heel) effective depths, in.
    pub d_bot: f64,
    pub d_top: f64,
}

impl Foot {
    pub(crate) fn any_off(&self) -> bool {
        self.res.iter().any(|r| r.off)
    }
    fn worst(&self, f: impl Fn(&FootRes) -> f64) -> (usize, f64) {
        (0..self.res.len()).fold((0, f(&self.res[0])), |(bi, bv), i| {
            let v = f(&self.res[i]);
            if v.abs() > bv.abs() { (i, v) } else { (bi, bv) }
        })
    }
    pub(crate) fn toe_m(&self) -> (usize, f64) {
        self.worst(|r| r.mu_toe)
    }
    pub(crate) fn toe_v(&self) -> (usize, f64) {
        self.worst(|r| r.vu_toe)
    }
    pub(crate) fn heel_m(&self) -> (usize, f64) {
        self.worst(|r| r.mu_heel)
    }
    pub(crate) fn heel_v(&self) -> (usize, f64) {
        self.worst(|r| r.vu_heel)
    }
}

pub(crate) fn footing(inp: &Inputs, m: &Model) -> Foot {
    let (w, s, ld, ft) = (&inp.wall, &inp.soil, &inp.loads, &inp.footing);
    let combos = cant_combos(inp);
    let d_bot = ft.thickness - ft.cover - ft.bars.bar.dia() / 2.0;
    let d_top = ft.thickness - ft.top_cover - ft.top_bars.bar.dia() / 2.0;
    let x_front = m.heel + m.t;
    let res = combos
        .iter()
        .map(|c| {
            let brg = m.bearing(&c.f, Lat::of(c, m));
            let w_ftg = c.f.d * w.gamma_c * m.tf; // psf
            // Toe: up = bearing; down = footing weight. Soil over the toe is
            // neglected here (it reduces the toe moment and may be removed).
            let (_, m_up) = brg.integrate(x_front, m.b, x_front);
            let mu_toe = m_up - w_ftg * m.toe * m.toe / 2.0;
            let xd = (x_front + d_bot / 12.0).min(m.b);
            let (f_up, _) = brg.integrate(xd, m.b, xd);
            let vu_toe = f_up - w_ftg * (m.b - xd);
            // Heel: down = footing, soil (with slope wedge), surcharge, and the
            // vertical earth thrust at the heel edge; up = bearing.
            let q_u = ld.factored(LoadPlace::Backfill, &c.f);
            let w_rect = w_ftg + c.f.d * s.gamma * m.hs + q_u; // psf over the heel
            let tb = m.beta.tan();
            let soil_tri_m = c.f.d * s.gamma * tb * m.heel.powi(3) / 3.0;
            let soil_tri_v = c.f.d * s.gamma * tb * m.heel * m.heel / 2.0;
            let pav_u = c.fh * m.pav;
            let (fh_up, mh_up) = brg.integrate(0.0, m.heel, m.heel);
            let mu_heel = w_rect * m.heel * m.heel / 2.0 + soil_tri_m + pav_u * m.heel - mh_up;
            let vu_heel = w_rect * m.heel + soil_tri_v + pav_u - fh_up;
            FootRes {
                vu: brg.v,
                qu_heel: brg.q(0.0),
                qu_toe: brg.q(m.b),
                off: brg.off_footing(),
                mu_toe,
                vu_toe,
                mu_heel,
                vu_heel,
            }
        })
        .collect();
    Foot {
        combos,
        res,
        d_bot,
        d_top,
    }
}

/// Flexural strength of a 12 in. strip with one layer, lb-in/ft: (φ, M_n, a).
pub(crate) fn strip_strength(as_: f64, d: f64, fc: f64, fy: f64, vl: &Vals) -> (f64, f64, f64) {
    let a = as_ * fy / (vl.block * fc * 12.0);
    let c = a / vl.beta1;
    let et = if c > 0.0 {
        vl.ecu * (d - c) / c
    } else {
        f64::INFINITY
    };
    (vl.phi(et, fy / vl.es), as_ * fy * (d - a / 2.0), a)
}

/// One-way shear strength of a footing strip, lb/ft (λ_s = 1, ACI 13.2.6.2).
pub(crate) fn footing_vc(as_: f64, d: f64, vl: &Vals) -> f64 {
    let rho = if d > 0.0 { as_ / (12.0 * d) } else { 0.0 };
    (8.0 * rho.powf(1.0 / 3.0) * vl.root).min(5.0 * vl.root) * 12.0 * d.max(0.0)
}

/// Plain-concrete flexural strength φM_n = 0.60 × 5λ√f′c S_m, lb-in/ft.
fn plain_strength(vl: &Vals, tf_in: f64) -> f64 {
    vl.phi_p * 5.0 * vl.root * 12.0 * tf_in * tf_in / 6.0
}

/// Does a footing moment pass? Positive moments use `as_pos` at depth `d_pos`;
/// negative ones the opposite face (`as_neg`, `d_neg`, or plain concrete if none).
fn moment_ok(
    mu: f64,
    pos: (f64, f64),
    neg: Option<(f64, f64)>,
    fc: f64,
    fy: f64,
    tf_in: f64,
    vl: &Vals,
) -> bool {
    let mu_in = mu.abs() * 12.0;
    let (as_, d) = if mu >= 0.0 {
        pos
    } else {
        match neg {
            Some(n) => n,
            None => return mu_in <= plain_strength(vl, tf_in) * 1.0000001,
        }
    };
    let (phi, mn, _) = strip_strength(as_, d, fc, fy, vl);
    mu_in <= phi * mn * 1.0000001
}

pub(crate) fn footing_ok(inp: &Inputs, m: &Model, f: &Foot) -> bool {
    footing_fails(inp, m, f).is_empty()
}

/// The footing checks that fail, by name (empty when the footing passes).
pub(crate) fn footing_fails(inp: &Inputs, m: &Model, f: &Foot) -> Vec<&'static str> {
    let (w, ft) = (&inp.wall, &inp.footing);
    let (fc, fy, tf) = (w.fc, w.fy, ft.thickness);
    let as_b = ft.bars.as_per_ft();
    let as_t = ft.top_bars.as_per_ft();
    let vl = &Vals::of(inp);
    let as_min = own::rho_f(inp) * 12.0 * tf;
    let (as_long, as_long_req) = long_steel(inp);
    let hk = hook(inp);
    let mut out = vec![];
    if f.any_off() {
        out.push("bearing off the footing");
        return out;
    }
    if m.toe > 1e-6 {
        let (_, mt) = f.toe_m();
        let (_, vt) = f.toe_v();
        if !moment_ok(mt, (as_b, f.d_bot), Some((as_t, f.d_top)), fc, fy, tf, vl) {
            out.push("toe flexure");
        }
        if vt > vl.phi_v * footing_vc(as_b, f.d_bot, vl) * 1.0000001 {
            out.push("toe shear");
        }
    }
    if m.heel > 1e-6 {
        let (_, mh) = f.heel_m();
        let (_, vh) = f.heel_v();
        if !moment_ok(mh, (as_t, f.d_top), Some((as_b, f.d_bot)), fc, fy, tf, vl) {
            out.push("heel flexure");
        }
        if vh.abs() > vl.phi_v * footing_vc(as_t, f.d_top, vl) * 1.0000001 {
            out.push("heel shear");
        }
    }
    if as_b < as_min - 1e-9 || as_t < as_min - 1e-9 {
        out.push("minimum steel");
    }
    if f.d_bot < vl.d_min {
        out.push("least effective depth");
    }
    if ft.cover < vl.cover_ground || ft.top_cover < own::face_cover(inp, ft.top_bars.bar) - 1e-9 {
        out.push("cover");
    }
    if ft.bars.spacing > own::s_ftg(inp) + 1e-9
        || ft.top_bars.spacing > own::s_ftg(inp) + 1e-9
    {
        out.push("bar spacing");
    }
    if !proportions_ok(inp) {
        out.push("practical proportions");
    }
    if as_long < as_long_req - 1e-9 {
        out.push("longitudinal steel");
    }
    if hk.avail < hk.ldh - 1e-9 {
        out.push("hook development of the stem bars");
    }
    out
}

/// What sets the footing thickness: the checks that would fail 1 in. thinner,
/// with the same width, toe, heel and bars.
pub(crate) fn thickness_governs(inp: &Inputs) -> String {
    let t = inp.footing.thickness;
    let least = Vals::of(inp).hf_min;
    if t - 1.0 < least - 1e-9 {
        return format!("the {} in. practical minimum", f1(least));
    }
    let mut thin = inp.clone();
    thin.footing.thickness = t - 1.0;
    let m = Model::new(&thin);
    let st = stability(&thin, &m);
    let mut why: Vec<&str> = vec![];
    if !st.overturning_ok(thin.cant.fs_overturning) {
        why.push("overturning");
    }
    if !st.sliding_ok() {
        why.push("sliding");
    }
    if !st.bearing_ok(thin.soil.q_allow) {
        why.push("bearing");
    }
    why.extend(footing_fails(&thin, &m, &footing(&thin, &m)));
    if why.is_empty() {
        "nothing (it would pass)".to_string()
    } else {
        why.join(", ")
    }
}

/// Service deflection at the top of the stem, in., with I_e at the base section.
pub(crate) fn top_deflection(inp: &Inputs, m: &Model, st: &Stem) -> (f64, f64, f64, f64) {
    let w = &inp.wall;
    let h = w.thickness;
    let vl = Vals::of(inp);
    let mcr = vl.fr * st.ig / (h / 2.0);
    let n_mod = (vl.es / st.ec).max(6.0);
    let icr = icr_elastic(n_mod, st.as_t, st.d);
    let p_s = inp.service(LoadPlace::WallTop);
    let p_t = m.p_top_service();
    let m_s = |y: f64| m.stem_vm(y).1 + p_s * m.ecc + p_t * (m.l - y).max(0.0);
    let ma = m_s(0.0).max(0.0) * 12.0;
    let ie = ie_table(ma, mcr, st.ig, icr);
    let n = 400;
    let dy = m.l / n as f64;
    let mut sum = 0.0;
    for i in 0..n {
        let y = (i as f64 + 0.5) * dy;
        sum += m_s(y) * (m.l - y) * dy;
    }
    let defl = if ie > 0.0 {
        sum * 1728.0 / (st.ec * ie)
    } else {
        f64::INFINITY
    };
    (defl, ie, icr, mcr)
}

/// Everything about a cantilever design that the designer needs to decide on it.
pub(crate) struct Eval {
    pub model: Model,
    pub stab: Stability,
    pub stem: Stem,
    pub foot: Foot,
}

impl Eval {
    pub(crate) fn new(inp: &Inputs) -> Eval {
        let model = Model::new(inp);
        let stab = stability(inp, &model);
        let stem = stem(inp, &model);
        let foot = footing(inp, &model);
        Eval {
            model,
            stab,
            stem,
            foot,
        }
    }
}

/// Exposed-face flexure only: every combination that puts the exposed face
/// in tension passes with the exposed-face bars.
pub(crate) fn front_passes(inp: &Inputs) -> bool {
    let m = Model::new(inp);
    let st = stem(inp, &m);
    st.res
        .iter()
        .filter(|r| r.front)
        .all(|r| r.ratio <= 1.0000001)
        && (single(inp)
            || inp.wall.vert_inside.spacing
                <= front_spacing_max(inp, st.front_cracks()) + 1e-9)
}

/// Stem checks only (flexure, shear, reinforcement limits). Independent of the footing.
pub(crate) fn stem_passes(inp: &Inputs) -> bool {
    let m = Model::new(inp);
    let st = stem(inp, &m);
    st.flexure_ok() && st.shear_ok() && stem_detailing_ok(inp) && st.d > 0.0
}

pub(crate) fn what_label(inp: &Inputs, w: What) -> String {
    let title = |i: usize| {
        let t = inp.loads.lines[i].title.trim();
        if t.is_empty() {
            "Untitled load".to_string()
        } else {
            t.to_string()
        }
    };
    match w {
        What::Stem => "Stem".into(),
        What::Footing => "Footing".into(),
        What::SoilHeel => "Soil over heel".into(),
        What::SoilSlope => "Sloping soil wedge over heel".into(),
        What::SoilToe => "Soil over toe".into(),
        What::Top(i) => format!("{} on wall", title(i)),
        What::Surcharge(i) => format!("{} over heel", title(i)),
    }
}

// ------------------------------------------------------------------------ the calculation sheet

/// The engineer's own values beside the calculator's, and a warning for any
/// that has no part in this wall.
pub(crate) fn own_values_step(b: &mut Builder, inp: &Inputs, warnings: &mut Vec<String>) {
    let set = own::replaced(inp);
    let unused = own::unused(inp);
    if !unused.is_empty() {
        warnings.push(format!("Not used in this wall, so your value has no effect: {}.", unused.join("; ")));
    }
    if set.is_empty() {
        return;
    }
    let (title, formula, was, now) = ses_calc::own::own_step(&set, &inp.own.why);
    b.add(Group::Soil, &title, vec![], &formula, was, now, None, "");
    warnings.push(ses_calc::own::own_note(&set, &inp.own.why));
}

/// The cover rule in words, or the engineer's one cover.
pub(crate) fn cover_eq(inp: &Inputs, rule: &str) -> String {
    inp.own.cover_face.map_or(rule.to_string(), |c| format!("cover ≥ {} in. (set by the engineer)", num(c)))
}

/// Sheet steps for the seismic earth-pressure increment (both wall types use this shape).
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_seismic_earth_steps(
    b: &mut Builder,
    inp: &Inputs,
    method: SeismicMethod,
    kh: f64,
    gamma: f64,
    phi_deg: f64,
    beta_deg: f64,
    ka_rankine: f64,
    kae: f64,
    h: f64,
    delta_pah: f64,
    delta_pav: f64,
    delta_arm: f64,
    coef: f64,
    warnings: &mut Vec<String>,
) {
    let code = || {
        vec![
            ibc(
                "1803.5.12",
                "Lateral earth pressures due to earthquake motions (SDC D, E, F)",
            ),
            asce(
                "11.8.3",
                "Geotechnical investigation, SDC D to F: dynamic earth pressure; PGA_M = F_PGA PGA",
            ),
        ]
    };
    let kh_note = "k_h is prefilled from the project PGA_M as the design-earthquake PGA (⅔ PGA_M, ASCE 7 §11.4.5), halved for a wall that can move 1 to 2 in. (AASHTO LRFD 11.6.5.2.2); the stored value is what the sheet uses.";
    match method {
        SeismicMethod::None => {}
        SeismicMethod::IncludedInReport => {
            b.add(
                Group::Soil,
                "Seismic earth pressure included in the reported lateral pressure",
                vec![ibc("1803.5.12", "Additional geotechnical investigation requirements for seismic design categories D through F")],
                "ΔP_AE = 0 (no added force)",
                "The geotechnical EFP or K already includes earthquake earth pressure".into(),
                "ΔP_AE = 0".into(),
                None,
                "No seismic increment is added, so the static pressure is not double-counted. Confirm the report covers Seismic Design Category D, E or F when that applies.",
            );
        }
        SeismicMethod::SeedWhitman => {
            let mut refs = code();
            refs.push(cite(
                Source::SeedWhitman,
                "",
                "ΔK_AE ≈ ¾ k_h, resultant about 0.6H above the base",
            ));
            refs.push(cite(
                Source::Aashto,
                "11.6.5",
                "Seismic earth pressure on walls",
            ));
            b.add(
                Group::Soil,
                "Seed–Whitman seismic earth-pressure increment",
                refs,
                "ΔK_AE = ¾ k_h ;  ΔP_AE = ½ γ H² ΔK_AE = ⅜ k_h γ H²  acting at 0.6 H above the base",
                format!(
                    "ΔK_AE = ¾ × {} ;  ΔP_AE = ⅜ × {} × {} × {}²",
                    f3(kh),
                    f3(kh),
                    f0(gamma),
                    f2(h)
                ),
                format!(
                    "ΔK_AE = {} ;  ΔP_AE = {} lb/ft at {} ft above the base",
                    f4(0.75 * kh),
                    f0(delta_pah),
                    f2(delta_arm)
                ),
                None,
                &format!("Seed & Whitman's simplification of Mononobe–Okabe for a level backfill and φ near 35°. Classed as earthquake load E (factor 1.0 in strength seismic combinations; 0.7E for service stability), not as H. k_v = 0. {kh_note}"),
            );
            if beta_deg > 0.0 {
                warnings.push(
                    "Seed–Whitman with a sloping backfill: the static slope term is kept, but Mononobe–Okabe is the method that includes β in the seismic coefficient.".into(),
                );
            }
        }
        SeismicMethod::MononobeOkabe => {
            let mut refs = code();
            refs.push(cite(
                Source::MononobeOkabe,
                "",
                "Coulomb wedge with the pseudo-static force k_h W",
            ));
            refs.push(cite(Source::Aashto, "A11.3.1", "Mononobe–Okabe K_AE"));
            refs.push(cite(
                Source::Nchrp611,
                "Ch. 7",
                "Seismic earth pressure on retaining walls; M–O and its limits",
            ));
            b.add(
                Group::Soil,
                "Mononobe–Okabe seismic earth-pressure coefficient",
                refs,
                "ψ = atan k_h ;  K_AE = cos²(φ − ψ) / [cos ψ cos(δ + ψ) (1 + √(sin(φ + δ) sin(φ − β − ψ) / (cos(δ + ψ) cos β)))²] ;  ΔP_AE = ½ (K_AE − Kₐ) γ H² at 0.6 H",
                format!(
                    "ψ = atan {} ;  ΔP_AE = ½ × ({} − {}) × {} × {}²",
                    f3(kh),
                    f4(kae),
                    f4(ka_rankine),
                    f0(gamma),
                    f2(h)
                ),
                format!(
                    "ψ = {}° ;  K_AE = {}  (φ {}°, δ and β {}°) ;  ΔP_AE = {} lb/ft horizontal at {} ft above the base ;  ΔP_Av = {} lb/ft",
                    f2(kh.atan().to_degrees()),
                    f4(kae),
                    f1(phi_deg),
                    f1(beta_deg),
                    f0(delta_pah),
                    f2(delta_arm),
                    f0(delta_pav)
                ),
                None,
                &format!("Vertical back (θ = 0), wall friction δ = β on the soil-to-soil virtual back, k_v = 0. The increment is (K_AE − Kₐ) so an at-rest or EFP static pressure is not reduced. The resultant is placed at 0.6H (Seed & Whitman), not H/3. Classed as E, not H. Al Atik & Sitar (2010) found M–O conservative for cantilever walls. {kh_note}"),
            );
        }
        SeismicMethod::Wood => {
            let mut refs = code();
            refs.push(cite(
                Source::Wood,
                "",
                "Nonyielding wall on a rigid base: ΔP ≈ k_h γ H², resultant about 0.58H",
            ));
            b.add(
                Group::Soil,
                "Wood seismic earth-pressure increment (wall that cannot yield)",
                refs,
                "ΔP_E = k_h γ H²  acting at 0.58 H above the base",
                format!("ΔP_E = {} × {} × {}²", f3(kh), f0(gamma), f2(h)),
                format!(
                    "ΔP_E = {} lb/ft at {} ft above the base",
                    f0(delta_pah),
                    f2(delta_arm)
                ),
                None,
                &format!("A wall braced at the top cannot move enough to develop the active wedge that Mononobe–Okabe and Seed–Whitman assume; Wood's elastic solution gives roughly twice their force. Classed as E. {kh_note}"),
            );
        }
        SeismicMethod::ReportPressure => {
            b.add(
                Group::Soil,
                "Seismic earth pressure from the geotechnical report",
                code(),
                "p_E = c H (uniform) ;  ΔP_E = c H²  acting at 0.5 H",
                format!("p_E = {} × {} ;  ΔP_E = {} × {}²", f1(coef), f2(h), f1(coef), f2(h)),
                format!(
                    "p_E = {} psf ;  ΔP_E = {} lb/ft at {} ft above the base",
                    f0(coef * h),
                    f0(delta_pah),
                    f2(delta_arm)
                ),
                None,
                "The geotechnical engineer's seismic increment, added to the static pressure as a uniform block. Classed as E.",
            );
        }
        SeismicMethod::ReportUniform => {
            b.add(
                Group::Soil,
                "Seismic earth pressure from the geotechnical report",
                code(),
                "p_E = constant (uniform over H) ;  ΔP_E = p_E H  acting at 0.5 H",
                format!("p_E = {} psf ;  ΔP_E = {} × {}", f0(coef), f0(coef), f2(h)),
                format!(
                    "ΔP_E = {} lb/ft at {} ft above the base",
                    f0(delta_pah),
                    f2(delta_arm)
                ),
                None,
                "The geotechnical engineer's seismic increment as a constant pressure, added to the static pressure as a uniform block over the retained height (the virtual back for stability, the stem for its own design). Classed as E.",
            );
        }
    }
    if inp.soil.shakes()
        && let Some(step) = b.steps.last_mut()
    {
        step.result += &own::instead("ΔK", inp.own.dk);
        step.result += &own::instead("y/H", inp.own.arm);
    }
}

/// The bare wall part-way through backfilling: soil `high` ft up one face and
/// `low` ft up the other, nothing on top, no slab, no surcharge, level ground.
/// `mirrored` puts the higher side on the toe side of the footing.
fn while_filling(inp: &Inputs, high: f64, low: f64, mirrored: bool) -> Inputs {
    let mut i = inp.clone();
    i.loads.lines.clear();
    i.soil.seismic = SeismicMethod::None;
    i.wall.backfill = high;
    i.cant = crate::inputs::Cantilever { slope: 0.0, toe_soil: low, both_sides: low > 0.0, passive: false, slab: false, wind_top: 0.0, seismic_top: 0.0, top_ecc: 0.0, ..i.cant };
    if mirrored {
        let w = &mut i.wall;
        i.footing.heel = (i.footing.width * 12.0 - i.footing.heel - w.thickness).max(0.0);
        match w.curtain {
            Curtain::Double => {
                std::mem::swap(&mut w.vert_inside, &mut w.vert_outside);
                std::mem::swap(&mut w.cover_inside, &mut w.cover_outside);
            }
            Curtain::SoilFace => w.cover_outside = w.thickness - w.cover_outside - w.vert_outside.bar.dia(),
            Curtain::Center => {}
        }
    }
    i
}

/// Does the bare wall stand, bear and bend within its limits at that moment?
fn stands_while_filling(i: &Inputs) -> bool {
    let m = Model::new(i);
    let stab = stability(i, &m);
    let st = stem(i, &m);
    stab.overturning_ok(i.cant.fs_overturning) && stab.sliding_ok() && stab.bearing_ok(i.soil.q_allow) && st.flexure_ok() && st.shear_ok()
}

/// How far one side may be filled ahead of the other, ft, whichever side leads
/// and at whatever height, in steps of 6 in. up to the full fill.
fn fill_lead(inp: &Inputs) -> f64 {
    const STEP: f64 = 0.5;
    let full = inp.wall.backfill.min(inp.wall.height);
    let steps = (full / STEP + 1e-9).floor() as usize;
    let ok = |d: f64| {
        let n = ((full - d) / STEP - 1e-9).ceil().max(0.0) as usize;
        (0..=n).all(|k| {
            let low = (k as f64 * STEP).min(full - d);
            [false, true].iter().all(|&mirrored| stands_while_filling(&while_filling(inp, low + d, low, mirrored)))
        })
    };
    (1..=steps).map(|k| k as f64 * STEP).take_while(|&d| ok(d)).last().unwrap_or(0.0)
}

pub fn analyze_cantilever(inp: &Inputs) -> Results {
    analyze_cantilever_for(inp, None)
}

pub fn analyze_cantilever_for(inp: &Inputs, sdc: Option<&str>) -> Results {
    let mut b = Builder::new(WallType::Cantilever);
    let mut warnings: Vec<String> = vec![];
    let (w, s, ld, ft, cp) = (&inp.wall, &inp.soil, &inp.loads, &inp.footing, &inp.cant);

    let bad = w.height <= 0.0
        || w.thickness <= 0.0
        || w.fc <= 0.0
        || w.fy <= 0.0
        || s.gamma <= 0.0
        || ft.width <= 0.0
        || ft.thickness <= 0.0
        || w.vert_inside.spacing <= 0.0
        || w.vert_outside.spacing <= 0.0
        || w.horiz.spacing <= 0.0
        || ft.bars.spacing <= 0.0
        || ft.top_bars.spacing <= 0.0;
    if bad {
        return Results {
            warnings: vec!["Enter positive values for wall, soil, footing and bar spacing.".into()],
            kind: WallType::Cantilever,
            ..Default::default()
        };
    }
    if !matches!(s.lateral, LateralMode::EquivalentFluid | LateralMode::IbcTable) && cp.slope >= s.phi - 1e-9 && cp.slope > 0.0 {
        return Results {
            warnings: vec![format!(
                "The backfill slope β = {}° must be flatter than the friction angle φ = {}°: a steeper slope is not stable on its own and has no Rankine solution.",
                f1(cp.slope),
                f1(s.phi)
            )],
            kind: WallType::Cantilever,
            ..Default::default()
        };
    }
    if w.backfill > w.height {
        warnings
            .push("Soil height exceeds the stem height; it was limited to the stem height.".into());
    }

    let ev = Eval::new(inp);
    if ev.model.seismic_unstable {
        return Results {
            warnings: vec![format!(
                "Mononobe–Okabe has no real wedge for φ = {}°, β = {}°, k_h = {}: φ − β − ψ ≤ 0 with ψ = arctan k_h. Reduce k_h or the backfill slope.",
                f1(s.phi),
                f1(cp.slope),
                f3(s.kh)
            )],
            kind: WallType::Cantilever,
            ..Default::default()
        };
    }
    let (m, stab, st, fo) = (&ev.model, &ev.stab, &ev.stem, &ev.foot);
    let vl = Vals::of(inp);
    own_values_step(&mut b, inp, &mut warnings);
    if !m.geometry_ok {
        warnings.push(
            "Footing is narrower than the stem plus the heel. Increase the footing width.".into(),
        );
    }
    let beta_deg = cp.slope.max(0.0);

    // ------------------------------------------------------------------ 1. Soil
    soil_properties_step(&mut b, s, &mut warnings);
    let phi_deg = s.phi;
    let k_own = own::instead("K", inp.own.k) + &own::instead("K for the surcharge", inp.own.kq);
    match s.lateral {
        LateralMode::Active => {
            if beta_deg > 0.0 {
                b.add(
                    Group::Soil,
                    "Rankine active pressure coefficient, sloping backfill",
                    vec![bowles("§11-5", "Rankine earth pressures (sloping backfill)"), bowles_confirm("§12-5", "Cantilever retaining walls: Rankine pressure on the vertical plane through the heel")],
                    "Kₐ = cos β (cos β − √(cos²β − cos²φ)) / (cos β + √(cos²β − cos²φ))",
                    format!("Kₐ = cos {}° (cos {}° − √(cos²{}° − cos²{}°)) / (cos {}° + √(cos²{}° − cos²{}°))", f1(beta_deg), f1(beta_deg), f1(beta_deg), f1(phi_deg), f1(beta_deg), f1(beta_deg), f1(phi_deg)),
                    format!("Kₐ = {} ;  thrust parallel to the slope: horizontal Kₐ cos β = {}, vertical Kₐ sin β = {}{k_own}", f3(m.k_worked), f3(m.k_worked * m.beta.cos()), f3(m.k_worked * m.beta.sin())),
                    None,
                    "The pressure acts on a vertical plane through the heel edge (the virtual back), inclined at β. Its vertical part bears on the heel and helps stability. Cohesion is neglected.",
                );
            } else {
                b.add(
                    Group::Soil,
                    "Rankine active pressure coefficient",
                    vec![bowles("§11-5", "Rankine earth pressures"), bowles_confirm("Eq. (2-55)", "Mohr's circle: σ₃ = σ₁ tan²(45° − φ/2) − 2c tan(45° − φ/2)")],
                    "Kₐ = tan²(45° − φ/2)",
                    format!("Kₐ = tan²(45° − {}°/2)", f1(phi_deg)),
                    format!("Kₐ = {}{k_own}", f3(m.k_worked)),
                    None,
                    "Level backfill, cohesion neglected. A cantilever wall rotates and slides forward enough to mobilise the active state (roughly 0.001H to 0.004H of top movement in sand), so active pressure is the usual design basis.",
                );
            }
        }
        LateralMode::AtRest => {
            b.add(
                Group::Soil,
                "At-rest pressure coefficient",
                vec![bowles_confirm("§2-8, Eq. (2-18a)", "At-rest coefficient K₀ (Jaky)"), bowles("§11-2", "Lateral earth pressure at rest")],
                if beta_deg > 0.0 { "K₀ = (1 − sin φ)(1 + sin β)" } else { "K₀ = 1 − sin φ" },
                if beta_deg > 0.0 { format!("K₀ = (1 − sin {}°)(1 + sin {}°)", f1(phi_deg), f1(beta_deg)) } else { format!("K₀ = 1 − sin({}°)", f1(phi_deg)) },
                format!("K₀ = {}{k_own}", f3(m.k_worked)),
                None,
                "At-rest pressure is conservative for a cantilever wall. Use it when the wall cannot yield: founded on rock or piles, or where movement must be limited. The (1 + sin β) factor for a sloping backfill is an approximation in common use.",
            );
        }
        LateralMode::IbcTable => {}
        LateralMode::EquivalentFluid => {
            b.add(
                Group::Soil,
                "Equivalent fluid pressure from geotechnical report",
                vec![bowles("§11-10", "Soil properties for lateral earth pressure computations")],
                "p = γ_eq z ;  K = γ_eq / γ (for the surcharge)",
                format!("γ_eq = {} pcf ;  K = {} / {}", f1(s.efp), f1(s.efp), f0(s.gamma)),
                format!("K = {}{k_own}", f3(m.k_worked)),
                None,
                "The report value is used as horizontal pressure on the virtual back. Confirm that it covers the backfill slope and the wall's expected movement.",
            );
            if beta_deg > 0.0 {
                warnings.push("Equivalent fluid pressure with a sloping backfill: the report value is applied as given, horizontally, with no vertical component.".into());
            }
        }
    }
    if s.lateral == LateralMode::IbcTable {
        crate::calc::ibc_table_step(&mut b, inp, &k_own);
        if beta_deg > 0.0 {
            warnings.push("IBC Table 1610.1 is for level backfill. With a slope, use the Rankine pressure or a report value.".into());
        }
    }
    let mu_ref = if m.mu_default {
        format!("μ = tan(⅔φ) = tan({}°)", f1(2.0 * phi_deg / 3.0))
    } else {
        format!("μ = {} (entered)", f3(m.mu))
    };
    b.add(
        Group::Soil,
        "Base friction and passive resistance",
        vec![bowles_confirm("§12-6", "Wall stability: sliding resistance R = V tan δ + c_a B + P_p"), bowles("§11-5", "Rankine passive pressure Kₚ = tan²(45° + φ/2)")],
        "μ = tan δ ;  Kₚ = tan²(45° + φ/2) ;  Pₚ = ½ Kₚ γ Dₚ²,  Dₚ = soil over toe + footing thickness",
        format!("{} ;  {} ;  Dₚ = {} + {} ft", mu_ref, match inp.own.kp { Some(_) => "Kₚ set by the engineer".to_string(), None => format!("Kₚ = tan²(45° + {}°/2)", f1(phi_deg)) }, f2(cp.toe_soil.max(0.0)), f2(m.tf)),
        if cp.passive { format!("μ = {} ;  Kₚ = {} ;  Pₚ = ½ × {} × {} × {}² = {} lb/ft (counted)", f3(m.mu), f3(m.kp), f3(m.kp), f0(s.gamma), f2(m.dp), f0(m.pp)) } else { format!("μ = {} ;  Kₚ = {} ;  passive resistance not counted", f3(m.mu), f3(m.kp)) },
        None,
        if cp.passive {
            say("Passive resistance needs the soil in front of the toe to stay in place for the life of the wall and develops only after more movement than the active state, so the sliding safety factor required is raised to at least 2.0. Base adhesion c_a is neglected.", &[("2.0", vl.fs_passive)])
        } else {
            "Passive resistance in front of the toe is neglected (the soil may be excavated or eroded); this is the conservative choice. Base adhesion c_a is neglected. δ = ⅔φ is a common choice for concrete cast on soil; use the geotechnical report value where given.".to_string()
        },
    );
    add_seismic_earth_steps(
        &mut b,
        inp,
        m.seismic,
        m.kh,
        s.gamma,
        s.phi,
        beta_deg,
        m.ka_rankine,
        m.kae,
        m.hh,
        m.delta_pah,
        m.delta_pav,
        m.delta_arm,
        s.seismic_input(),
        &mut warnings,
    );
    if m.pir > 0.0 && m.kh > 0.0 {
        let w_sum = m.pir / m.kh;
        b.add(
            Group::Soil,
            "Inertia of the wall and the soil over the heel (E)",
            vec![
                cite(Source::Aashto, "11.6.5.1", "Wall inertia P_IR = kₕ(W_w + W_s); combine P_AE + 0.5P_IR and 0.5P_AE (≥ Pₐ) + P_IR"),
                cite(Source::Nchrp611, "Ch. 7", "Inertia of the wall and the soil block above the heel"),
            ],
            "P_IR = kₕ Σ W (stem, footing, soil over the heel) at ȳ = Σ W y / Σ W ;  stem: w_IR = kₕ γ_c t per ft of height",
            format!("P_IR = {} × {} ;  stem: w_IR = {} × {} × {}", f3(m.kh), f0(w_sum), f3(m.kh), f0(inp.wall.gamma_c), f3(m.t)),
            format!("P_IR = {} lb/ft at ȳ = {} ft above the bottom of the footing ;  w_IR = {} psf", f0(m.pir), f2(m.y_ir()), f1(m.se_w)),
            None,
            "The soil over the heel moves with the wall, so its inertia is added to that of the concrete. The peak soil thrust and the peak inertia do not happen at the same instant, so two cases are run (AASHTO 11.6.5.1): the full seismic thrust with half the inertia, and half the total seismic thrust (not less than the static Pₐ) with the full inertia. The stem's own inertia is included in the stem design.",
        );
    }

    // ------------------------------------------------------------------ 2. Loads
    let listing = if ld.lines.is_empty() {
        "No loads entered".to_string()
    } else {
        ld.entries()
            .iter()
            .map(|l| {
                format!(
                    "{} ({}, {}) = {} {}",
                    l.title,
                    l.kind.symbol(),
                    l.place.name().to_lowercase(),
                    f0(l.value),
                    l.place.unit()
                )
            })
            .collect::<Vec<_>>()
            .join(" ;  ")
    };
    let p_top_s = inp.service(LoadPlace::WallTop);
    b.add(
        Group::Loads,
        "Applied loads",
        vec![aci("Table 5.3.1", "Load combinations; Lr, S and R are alternatives"), aci("5.3.8", "H included with factor 1.6 where it adds to the primary effect")],
        "P = Σ P_i on top of the wall at eccentricity e ;  q = q_D + q_L + max(q_Lr, q_S) on the backfill",
        listing,
        format!("Top of wall: service P = {} plf at e = {} in. ;  service surcharge q = {} psf", f0(p_top_s), f2(cp.top_ecc), f0(m.q)),
        None,
        "A wall or building above bears on the stem as a line load on top of the wall: give it its own line (dead, live, roof live, snow) and set the eccentricity on the Design criteria tab. Positive e is toward the exposed face and adds to the soil moment. Self-weight of stem, footing and soil is computed.",
    );
    if m.w_top > 0.0 || m.e_top > 0.0 {
        b.add(
            Group::Loads,
            "Horizontal load at the top of the stem (wind and seismic from above)",
            vec![
                aci("Table 5.3.1", "W and E are strength-level loads: factor 1.0 in Eqs. (5.3.1d) to (5.3.1g), 0.5W in (5.3.1c)"),
                asce("2.4.1", "Service (allowable stress) level: 0.6W and 0.7E"),
                aci("5.3.8", "H at 1.6 where it adds; 0.9 where permanent and it counteracts"),
            ],
            &if vl.w == vl.e { say("P_t = W or E at ℓ above the top of footing ;  strength: 1.0 P_t (0.5W with roof live or snow) ;  service: 0.6W, 0.7E ;  both directions", &[("1.0", vl.w), ("0.5", vl.w_with), ("0.6", vl.asd_w), ("0.7", vl.asd_e)]) } else { format!("P_t = W or E at ℓ above the top of footing ;  strength: {}W ({}W with roof live or snow), {}E ;  service: {}W, {}E ;  both directions", num(vl.w), num(vl.w_with), num(vl.e), num(vl.asd_w), num(vl.asd_e)) },
            format!("W = {} plf ;  E = {} plf ;  ℓ = {} ft", f0(m.w_top), f0(m.e_top), f2(m.l)),
            format!("service P_t = {} plf (wind), {} plf (seismic) ;  strength {} combinations added", f0(m.asd_w * m.w_top), f0(m.asd_e * m.e_top), cant_combos(inp).iter().filter(|c| c.fw != 0.0 || c.fe != 0.0).count()),
            None,
            &say("The out-of-plane reaction of the wall above, entered at strength level as ASCE 7 gives it, acts as a point load at the top of the stem. It reverses, so it is checked both ways. Toward the exposed face it adds to the soil; toward the backfill it works against the soil, which is then taken at 0.9H with no surcharge (5.3.8(b), (c)), and it can put the exposed face of the stem in tension.", &[("0.9", vl.h_rev)]),
        );
    }
    b.add(
        Group::Loads,
        "Height of the virtual back",
        vec![bowles_confirm("§12-5", "Cantilever retaining walls: pressure on the vertical plane through the heel"), bowles("§12-6", "Wall stability")],
        "H′ = Hₛ + a_h tan β + h_f",
        format!("H′ = {} + {} × tan {}° + {}", f2(m.hs), f2(m.heel), f1(beta_deg), f2(m.tf)),
        format!("H′ = {} ft  (soil over the heel edge {} ft)", f3(m.hh), f3(m.hv)),
        None,
        "The soil above the heel is treated as part of the wall. The stem itself is designed for the pressure over its own height Hₛ.",
    );
    b.add(
        Group::Loads,
        "Earth thrust on the virtual back (service)",
        vec![bowles("Eq. (11-9)", "Lateral earth pressure σₕ = K γ z"), bowles("§11-13", "Surcharge loads"), bowles("§12-6", "Wall stability")],
        "Pₐₕ = ½ K γ H′² cos β at H′/3 ;  Pₐᵥ = ½ K γ H′² sin β at the heel edge ;  P_q = K q H′ cos β at H′/2",
        format!("Pₐₕ = ½ × {} × {}² ;  Pₐᵥ = ½ × {} × {}² ;  P_q = {} × {} × {}", f2(m.kh_g), f3(m.hh), f2(m.kv_g), f3(m.hh), f4(m.kh_q), f0(m.q), f3(m.hh)),
        format!("Pₐₕ = {} lb/ft ;  Pₐᵥ = {} lb/ft ;  P_q = {} lb/ft ;  base pressure {} + {} psf", f0(m.pah), f0(m.pav), f0(m.pqh), f0(m.kh_g * m.hh), f0(m.kh_q * m.q)),
        None,
        if m.delta_pah > 0.0 {
            "Drained backfill assumed: no hydrostatic pressure. Provide weep holes or a drain (Bowles §12-8). The vertical part of the surcharge thrust is neglected (conservative). Seismic earth-pressure increment ΔP_AE is included in the seismic combinations (see Soil steps)."
        } else if m.seismic == SeismicMethod::IncludedInReport {
            "Drained backfill assumed: no hydrostatic pressure. Provide weep holes or a drain (Bowles §12-8). The vertical part of the surcharge thrust is neglected (conservative). Seismic earth pressure is taken as included in the reported lateral pressure."
        } else {
            "Drained backfill assumed: no hydrostatic pressure. Provide weep holes or a drain (Bowles §12-8). The vertical part of the surcharge thrust is neglected (conservative)."
        },
    );

    // ------------------------------------------------------------------ 3. Stability
    let toe_arm = |x: f64| m.b - x;
    let mut list: Vec<String> = m
        .items
        .iter()
        .filter(|it| it.kind == LoadKind::Dead && it.force != 0.0)
        .map(|it| {
            format!(
                "{} {} × {}",
                what_label(inp, it.what),
                f0(it.force),
                f2(toe_arm(it.x))
            )
        })
        .collect();
    if m.pav > 0.0 {
        list.push(format!("Pₐᵥ {} × {}", f0(m.pav), f2(m.b)));
    }
    let slab_term = if m.slab { " − R h_f" } else { "" };
    if m.pbh > 0.0 {
        b.add(
            Group::Stability,
            "Push back from the soil on the other side",
            vec![bowles("Eq. (11-9)", "Lateral earth pressure σₕ = K γ z"), ibc("1807.2.3", "Safety factors are on the net lateral force")],
            "P_b = ½ p_b H_b² ;  H_b = h_s + t_f ;  P_net = Pₐₕ + P_q − α_H P_b",
            format!("P_b = ½ × {} × {}² ;  P_net = {} + {} − {} × {}", f2(m.kh_b), f3(m.hb), f0(m.pah), f0(m.pqh), num(m.fb), f0(m.pbh)),
            format!("P_b = {} lb/ft at H_b/3 = {} ft ;  P_net = {} lb/ft", f0(m.pbh), f3(m.hb / 3.0), f0(m.h_net())),
            if cp.toe_soil > w.backfill.min(w.height) + 1e-9 {
                check_bool(false, "The soil on the other side is higher than the backfill: enter the higher side as the backfill".into())
            } else if cp.passive {
                check_bool(false, "Passive resistance is also on: it is the same soil, counted twice".into())
            } else {
                None
            },
            "The soil on the other side is level and pushes at the same pressure per foot of depth as the backfill, the least it can give: if the wall leans into it, it pushes harder. The net push is not the push of a wall as high as the difference, because the extra pressure of the higher side acts all the way down. This needs the soil on the other side to stay.",
        );
    }
    // What the other side takes off, written into the steps that use it.
    let back = m.pbh > 0.0;
    let (less_m, less_m_n, less_h, less_h_n) = if back {
        (" − P_b H_b/3", format!(" − {} × {}/3", f0(m.pbh_s()), f3(m.hb)), " − P_b", format!(" − {}", f0(m.pbh_s())))
    } else {
        ("", String::new(), "", String::new())
    };
    b.add(
        Group::Stability,
        "Overturning about the toe",
        vec![bowles_confirm("§12-6", "Wall stability: overturning, FS = ΣM_R / ΣM_O ≥ 1.5 (granular) to 2.0 (cohesive)"), ibc("1807.2.3", "Safety factor 1.5 against overturning and sliding of retaining walls")],
        &format!("ΣM_R = Σ W (B − x) + Pₐᵥ B ;  ΣM_O = Pₐₕ H′/3 + P_q H′/2{less_m}{slab_term} ;  FS = ΣM_R / ΣM_O"),
        if m.slab {
            format!("ΣM_R = {} ;  ΣM_O = {} × {}/3 + {} × {}/2{less_m_n} − {} × {}", list.join(" + "), f0(m.pah), f3(m.hh), f0(m.pqh), f3(m.hh), f0(m.h_net()), f3(m.tf))
        } else {
            format!("ΣM_R = {} ;  ΣM_O = {} × {}/3 + {} × {}/2{less_m_n}", list.join(" + "), f0(m.pah), f3(m.hh), f0(m.pqh), f3(m.hh))
        },
        format!("ΣM_R = {} lb-ft/ft ;  ΣM_O = {} lb-ft/ft ;  FS = {}", f0(stab.m_r), f0(stab.m_o), f2(stab.fs_ot)),
        check_le(cp.fs_overturning, stab.fs_ot, fs_text(stab.fs_ot, cp.fs_overturning)),
        if m.slab {
            "Resisting moments use dead load only: live load on the wall or the heel may be absent when the soil pushes hardest. The surcharge still drives the wall. Arms are to the toe edge. The slab pushes back on the stem at the top of the footing with R = Pₐₕ + P_q, which takes R × h_f off the overturning moment."
        } else {
            "Resisting moments use dead load only: live load on the wall or the heel may be absent when the soil pushes hardest. The surcharge still drives the wall. Arms are to the toe edge."
        },
    );
    if !stab.lat.is_empty() {
        let arm = m.l + m.tf;
        // One tagged chain per case: ΣM_O,W = … = 16,025 ;  FS_OT,W = ΣM_R / ΣM_O,W = 2.58 ≥ 1.50
        let n_e = stab.lat.iter().filter(|c| c.seismic).count();
        let mut k_e = 0;
        let mut tags = vec![];
        for c in &stab.lat {
            tags.push(if !c.seismic {
                "W".to_string()
            } else if n_e > 1 {
                k_e += 1;
                format!("E{k_e}")
            } else {
                "E".to_string()
            });
        }
        let m_o_soil = stab.m_o + if m.slab { m.h_net() * m.tf } else { 0.0 };
        let mut rows = vec![];
        let mut res = vec![];
        for (c, t) in stab.lat.iter().zip(&tags) {
            let l = c.l;
            let mut terms = format!("{} + {} × {}", f0(m_o_soil), f0(l.p), f3(arm));
            if l.pe > 0.0 {
                terms += &format!(" + {} × {}", f0(l.pe), f3(m.delta_arm));
            }
            if l.pi > 0.0 {
                terms += &format!(" + {} × {}", f0(l.pi), f3(m.y_ir()));
            }
            let slab = if m.slab {
                format!(" − {} × {}", f0(c.f_d), f3(m.tf))
            } else {
                String::new()
            };
            rows.push(format!("ΣM_O,{t} = {terms}{slab}"));
            rows.push(format!(
                "FS_OT,{t} = {} / {}",
                f0(stab.m_r + l.pev * m.b),
                f0(c.m_o)
            ));
            let parts = if c.seismic {
                format!(
                    "P_t = {} ;  ΔP_E = {} ;  P_IR = {} plf",
                    f0(l.p),
                    f0(l.pe),
                    f0(l.pi)
                )
            } else {
                format!("P_t = {} plf", f0(l.p))
            };
            res.push(format!(
                "ΣM_O,{t} = {} lb-ft/ft  ({}, {})",
                f0(c.m_o),
                c.name,
                parts
            ));
            res.push(format!(
                "FS_OT,{t} = {} ≥ {}",
                f2(c.fs_ot),
                f2(c.fs_ot_req(cp.fs_overturning))
            ));
            if !m.slab {
                let mut d = format!("{} + {}{less_h_n} + {}", f0(m.pah), f0(m.pqh), f0(l.p));
                if l.pe > 0.0 {
                    d += &format!(" + {}", f0(l.pe));
                }
                if l.pi > 0.0 {
                    d += &format!(" + {}", f0(l.pi));
                }
                rows.push(format!(
                    "FS_SL,{t} = {} / ({d})",
                    f0(m.mu * (stab.n + l.pev) + m.pp)
                ));
                res.push(format!(
                    "FS_SL,{t} = {} ≥ {}",
                    f2(c.fs_sl),
                    f2(c.fs_sl_req(stab.fs_sl_req))
                ));
            }
        }
        let rows = rows.join(" ;  ");
        let res = res.join(" ;  ");
        let ok = stab.lat.iter().all(|c| {
            c.fs_ot >= c.fs_ot_req(cp.fs_overturning) - 1e-9
                && (m.slab || c.fs_sl >= c.fs_sl_req(stab.fs_sl_req) - 1e-9)
        });
        b.add(
            Group::Stability,
            "Overturning and sliding with the horizontal load at the top",
            vec![asce("2.4.1", "Allowable stress combinations: D + H + 0.6W and D + H + 0.7E"), ibc("1807.2.3", "Safety factor 1.5; 1.1 where earthquake loads are included"), cite(Source::Aashto, "11.6.5.1", "Two seismic cases: P_AE + 0.5P_IR and 0.5P_AE (≥ Pₐ) + P_IR")],
            &if m.slab {
                format!("ΣM_O = Pₐₕ H′/3 + P_q H′/2 + P_t (ℓ + h_f) + ΔP_E y_E + P_IR ȳ{slab_term} ;  FS_OT = ΣM_R / ΣM_O")
            } else {
                "ΣM_O = Pₐₕ H′/3 + P_q H′/2 + P_t (ℓ + h_f) + ΔP_E y_E + P_IR ȳ ;  FS_OT = ΣM_R / ΣM_O ;  FS_SL = (μ ΣV + Pₚ) / (Pₐₕ + P_q + P_t + ΔP_E + P_IR)".to_string()
            },
            rows,
            res,
            check_bool(ok, if ok { "every case meets its safety factor".into() } else { "a case with the load at the top does not meet its safety factor".into() }),
            &say("The service load at the top, P_t = 0.6W or 0.7E, pushes toward the toe here: that is the direction that adds to the soil. It acts ℓ + h_f above the base. In the E cases the seismic earth increment ΔP_E (0.7 × its share of ΔP_AE, at y_E above the base) and the inertia P_IR (0.7 × its share of kₕW, at ȳ) are added. With the wall inertia on there are two E cases (AASHTO 11.6.5.1): the full seismic thrust with half the inertia, and half the total seismic thrust (not less than Pₐ) with the full inertia. With earthquake load the code lets the safety factor drop to 1.1. The other direction, toward the backfill, is checked for bearing below and for the stem.", &[("0.6", vl.asd_w), ("0.7", vl.asd_e), ("1.1", vl.fs_seismic)]),
        );
    }
    if m.slab {
        // Largest factored horizontal force either way: the slab force.
        let combos = cant_combos(inp);
        let (mut push, mut pull, mut push_name, mut pull_name) =
            (0.0f64, 0.0f64, String::new(), String::new());
        for c in &combos {
            let r = m.h_force(Lat::of(c, m));
            if r > push {
                push = r;
                push_name = c.name.clone();
            }
            if -r > pull {
                pull = -r;
                pull_name = c.name.clone();
            }
        }
        let r_s = m.h_net();
        let dowel = pull / (vl.phi_t * w.fy);
        b.add(
            Group::Stability,
            "Sliding held by the floor slab",
            vec![bowles_confirm("§12-6", "Wall stability: sliding resisted at the base"), aci("Table 5.3.1", "Factored horizontal force for the slab and its connection")],
            &format!("R = Pₐₕ + P_q{less_h} (+ P_t) at the top of the footing ;  R_u = max over the strength combinations"),
            format!("R = {} + {}{less_h_n} ;  R_u from {}", f0(m.pah), f0(m.pqh), if push_name.is_empty() { "no combination" } else { push_name.as_str() }),
            if pull > 0.0 {
                format!("R = {} lb/ft (service) ;  R_u = {} lb/ft pushing on the slab ;  T_u = {} lb/ft pulling the slab ({}) ;  dowels A_s ≥ T_u/({} f_y) = {} in²/ft", f0(r_s), f0(push), f0(pull), pull_name, num(vl.phi_t), f3(dowel))
            } else {
                format!("R = {} lb/ft (service) ;  R_u = {} lb/ft pushing on the slab ;  the slab is never pulled", f0(r_s), f0(push))
            },
            None,
            "The slab is cast against the exposed face of the stem and acts as a horizontal pin at the base (its reaction is taken at the top of the footing, which is conservative where the slab sits higher, on soil over the toe), so the base does not need friction: sliding is not checked. The stem stays fixed in the footing; with a free top, a pinned base would be a mechanism. The slab must carry R_u to something that resists it (the opposite wall, a thickened slab edge, or friction under the slab), and joints between the slab and the wall must not be filled with compressible material. Where the load at the top can pull the wall away from the slab, dowel the slab into the stem for T_u.",
        );
        let free_ok =
            stab.free_fs_ot >= cp.fs_overturning - 1e-9 && stab.free_fs_sl >= cp.fs_sliding - 1e-9;
        b.add(
            Group::Stability,
            "Before the slab is placed (construction stage)",
            vec![bowles_confirm("§12-6", "Wall stability: overturning and sliding")],
            &format!("FS_OT = ΣM_R / (Pₐₕ H′/3{less_m}) ;  FS_SL = (μ ΣV + Pₚ) / (Pₐₕ{less_h})   (backfill only, no slab, surcharge or load at the top)"),
            format!("FS_OT = {} / ({} × {}/3{less_m_n}) ;  FS_SL = {} / ({}{less_h_n})", f0(stab.m_r), f0(m.pah), f3(m.hh), f0(stab.f_r), f0(m.pah)),
            format!("FS_OT = {} ;  FS_SL = {}", f2(stab.free_fs_ot), f2(stab.free_fs_sl)),
            None,
            if free_ok {
                "For information. The wall stands on its own with the backfill in place before the slab is cast."
            } else {
                "For information, not a design check. The wall cannot stand on its own with the backfill in place: place and cure the slab before backfilling, or brace the wall until it is in. Put this on the drawings."
            },
        );
        if !free_ok {
            warnings.push("Before the slab is placed the wall is not stable with the backfill in place: note on the drawings that the slab goes in before backfilling, or brace the wall.".into());
        }
        if pull > 0.0 {
            warnings.push(format!("The load at the top can pull the wall away from the slab (T_u = {} lb/ft): dowel the slab into the stem.", f0(pull)));
        }
    } else {
        b.add(
            Group::Stability,
            "Sliding on the base",
            vec![ibc("1807.2.3", "Safety factor against sliding"), bowles_confirm("§12-6", "Wall stability: sliding, FS = (ΣV tan δ + Pₚ) / ΣP_h ≥ 1.5")],
            &format!("FS = (μ ΣV + Pₚ) / (Pₐₕ + P_q{less_h})"),
            format!("FS = ({} × {} + {}) / ({} + {}{less_h_n})", f3(m.mu), f0(stab.n), f0(m.pp), f0(m.pah), f0(m.pqh)),
            format!("Resisting = {} lb/ft ;  driving = {} lb/ft ;  FS = {}", f0(stab.f_r), f0(stab.f_d), f2(stab.fs_sl)),
            check_le(stab.fs_sl_req, stab.fs_sl, fs_text(stab.fs_sl, stab.fs_sl_req)),
            "ΣV is dead load plus Pₐᵥ. If sliding governs, a shear key below the footing, a wider heel or a rougher base (higher μ from the report) are the usual fixes; a key is not designed here. A basement floor slab cast against the stem can hold the base instead: turn on the slab option.",
        );
    }
    let gc = &stab.cases[stab.gov];
    let worst_e = stab
        .cases
        .iter()
        .map(|c| c.brg.e.abs())
        .fold(0.0f64, f64::max);
    let cases_txt = stab
        .cases
        .iter()
        .map(|c| {
            if c.brg.off_footing() {
                format!("{}: resultant off the footing", c.name)
            } else {
                format!(
                    "{}: ΣV = {}, x̄ = {} ft from toe, e = {} ft, q_max = {} psf",
                    c.name,
                    f0(c.v),
                    f3(m.b - c.xr),
                    f3(c.brg.e.abs()),
                    f0(c.brg.q_max())
                )
            }
        })
        .collect::<Vec<_>>()
        .join(" ;  ");
    b.add(
        Group::Stability,
        "Resultant location and bearing pressure",
        vec![aci("13.3.1.1", "Base area from unfactored loads and permissible bearing pressure"), bowles("§8-10", "Eccentrically loaded spread footings, q = (V/B)(1 ± 6e/B)"), bowles("§12-11", "Allowable bearing capacity (retaining walls)"), bowles_confirm("§12-6", "Wall stability: resultant within the middle third")],
        "x̄ = (ΣM_R − ΣM_O)/ΣV from the toe ;  e = B/2 − x̄ ;  q = (ΣV/B)(1 ± 6e/B) for e ≤ B/6",
        cases_txt,
        if gc.brg.off_footing() { "The resultant falls outside the footing".to_string() } else { format!("Governing {}: q_toe = {} psf, q_heel = {} psf ;  B/{} = {} ft ;  q_a = {} psf{}", gc.name, f0(gc.brg.q(m.b)), f0(gc.brg.q(0.0)), num(vl.e_div), f3(m.b / vl.e_div), f0(s.q_allow), if vl.q_up == 1.0 { String::new() } else { format!(" (× {} with wind or earthquake)", num(vl.q_up)) }) },
        {
            let ok = stab.bearing_ok(s.q_allow);
            // The case nearest its own limit: q_a may be raised for W or E.
            let (qmax, qa) = (gc.brg.q_max(), s.q_allow * gc.q_up);
            let e_txt = if stab.cases.iter().any(|c| c.transient) {
                let we = stab.cases.iter().filter(|c| c.transient).map(|c| c.brg.e.abs()).fold(0.0f64, f64::max);
                let se = stab.cases.iter().filter(|c| !c.transient).map(|c| c.brg.e.abs()).fold(0.0f64, f64::max);
                format!("e = {} ≤ B/{} = {} ft ;  with W or E e = {} ≤ B/{} = {} ft", f3(se), num(vl.e_div), f3(m.b / vl.e_div), f3(we), num(vl.e_div_t), f3(m.b / vl.e_div_t))
            } else {
                format!("e = {} ≤ B/{} = {} ft", f3(worst_e), num(vl.e_div), f3(m.b / vl.e_div))
            };
            let mut c = check_le(qmax, qa, format!("q_max = {} ≤ q_a = {} psf ;  {}", f0(qmax), f0(qa), e_txt)).unwrap();
            c.ok = ok;
            // Failing on the place of the resultant alone: say by how much.
            if !ok && c.ratio.is_some_and(|x| x <= 1.0) {
                c.ratio = stab.cases.iter().map(|x| x.brg.e.abs() / x.e_limit).max_by(f64::total_cmp);
            }
            Some(c)
        },
        if stab.cases.iter().any(|c| c.transient) {
            if vl.e_div_t == 4.0 && vl.q_up == 1.0 { "Every service case is checked: dead load only (the lightest, which puts the resultant nearest the toe), with live, roof live or snow, and with the load at the top both ways (toward the backfill the transient surcharge is left out). The resultant in the middle third keeps the whole base in compression; for the short-duration wind and seismic cases it is held to the middle half (¾ of the base in contact). No increase in q_a is taken for wind or seismic; use one only if the geotechnical report allows it. Settlement is not evaluated.".to_string() } else { format!("Every service case is checked: dead load only, with live, roof live or snow, and with the load at the top both ways (toward the backfill the transient surcharge is left out). For the short wind and seismic cases the resultant may reach B/{} from the centre and q_a is taken × {}, as the engineer set. Settlement is not evaluated.", num(vl.e_div_t), num(vl.q_up)) }
        } else {
            "Every service case is checked: dead load only (the lightest, which puts the resultant nearest the toe) and with live, roof live or snow. The resultant in the middle third keeps the whole base in compression and limits tilting. Settlement is not evaluated.".to_string()
        },
    );
    if !stab.overturning_ok(cp.fs_overturning) || !stab.bearing_ok(s.q_allow) {
        warnings.push("Stability or bearing is not satisfied: lengthen the heel (more soil weight) or widen the footing.".into());
    }
    if !m.slab && m.pir > 0.0 {
        let (fs, req) = stab.worst_sl();
        if stab.lat.iter().any(|c| c.seismic && c.fs_sl == fs)
            && fs / req < stab.fs_sl / stab.fs_sl_req
        {
            warnings.push("Seismic sliding governs the footing. The inertia of the soil over the heel grows with the heel, so a longer heel helps only slowly: a shear key, a floor slab against the stem, or a displacement-based kₕ from the geotechnical engineer is usually cheaper.".into());
        }
    }
    if !stab.sliding_ok() {
        warnings.push("Sliding is not satisfied: widen the heel, count passive resistance if the toe soil is permanent, or add a shear key.".into());
    }

    // ------------------------------------------------------------------ While backfilling
    let lead = back.then(|| fill_lead(inp));
    if let Some(lead) = lead {
        let full = w.backfill.min(w.height);
        let one = while_filling(inp, full, 0.0, false);
        let om = Model::new(&one);
        let os = stability(&one, &om);
        b.add(
            Group::Stability,
            "While backfilling: one side ahead of the other",
            vec![ibc("1807.2.3", "Safety factor 1.5 against overturning and sliding of retaining walls")],
            "One side only, nothing on top, no slab:  FS_OT = ΣM_R / (Pₐₕ H′/3) ;  FS_SL = μ ΣV / Pₐₕ",
            format!("FS_OT = {} / ({} × {}/3) ;  FS_SL = {} / {}", f0(os.m_r), f0(om.pah), f3(om.hh), f0(os.f_r), f0(om.pah)),
            format!(
                "Filled on one side only to {} ft: FS_OT = {}, FS_SL = {}, bearing {} ;  largest lead of one side over the other = {} ft",
                f1(full),
                f2(os.fs_ot),
                f2(os.fs_sl),
                if os.bearing_ok(s.q_allow) { "within q_a".to_string() } else { "over q_a".to_string() },
                f1(lead)
            ),
            None,
            "For information, not a design check. The other side is not there yet while the first side is being filled, so the wall has to stand the difference by itself. The lead was found by trying every 6 in. of difference at every height, with either side ahead, for overturning, sliding, bearing and the strength of the stem. Filling only one side is the same as this sheet with 'Filled on both sides' off.",
        );
        if lead + 1e-9 < full {
            warnings.push(if lead > 0.0 {
                format!("Backfill both sides together, neither side more than {} ft ahead of the other: note it on the drawings.", f1(lead))
            } else {
                "Backfill both sides together in thin, even lifts, or brace the wall: it cannot stand 6 in. of difference on its own. Note it on the drawings.".into()
            });
        }
    }

    // ------------------------------------------------------------------ 4. Stem forces
    let (v_soil, m0) = m.stem_vm(0.0);
    let p_t = m.p_top_service();
    let v0 = v_soil + p_t;
    if p_t > 0.0 {
        b.add(
            Group::Analysis,
            "Stem shear and moment at the top of footing (service)",
            vec![bowles_confirm("§12-5", "Cantilever retaining walls: stem as a vertical cantilever"), aci("13.3.7.1", "Stem of a cantilever retaining wall designed as a one-way slab")],
            "V = ½ Kₕ γ Hₛ² + Kₕ q Hₛ + P_t ;  M_H = Kₕ γ Hₛ³/6 + Kₕ q Hₛ²/2 ;  M_e = P e ;  M_t = P_t ℓ",
            format!("V = ½ × {} × {}² + {} × {} × {} + {} ;  M_H = {} × {}³/6 + {} × {} × {}²/2 ;  M_e = {} × {}/12 ;  M_t = {} × {}", f2(m.kh_g), f2(m.hs), f4(m.kh_q), f0(m.q), f2(m.hs), f0(p_t), f2(m.kh_g), f2(m.hs), f4(m.kh_q), f0(m.q), f2(m.hs), f0(p_top_s), f2(cp.top_ecc), f0(p_t), f2(m.l)),
            format!("V = {} lb/ft ;  M_H = {} lb-ft/ft ;  M_e = {} lb-ft/ft ;  M_t = {} lb-ft/ft  (tension on the soil face)", f0(v0 + m.fb * m.stem_back(0.0).0), f0(m0 + m.fb * m.stem_back(0.0).1), f0(p_top_s * m.ecc), f0(p_t * m.l)),
            None,
            &say("Kₕ = K cos β is the horizontal coefficient. The stem is loaded only over its retained height Hₛ (not H′). P_t is the larger service load at the top, 0.6W or 0.7E, toward the exposed face; the reverse direction is checked with the factored loads below.", &[("0.6", vl.asd_w), ("0.7", vl.asd_e)]),
        );
    } else {
        b.add(
            Group::Analysis,
            "Stem shear and moment at the top of footing (service)",
            vec![bowles_confirm("§12-5", "Cantilever retaining walls: stem as a vertical cantilever"), aci("13.3.7.1", "Stem of a cantilever retaining wall designed as a one-way slab")],
            "V = ½ Kₕ γ Hₛ² + Kₕ q Hₛ ;  M_H = Kₕ γ Hₛ³/6 + Kₕ q Hₛ²/2 ;  M_e = P e",
            format!("V = ½ × {} × {}² + {} × {} × {} ;  M_H = {} × {}³/6 + {} × {} × {}²/2 ;  M_e = {} × {}/12", f2(m.kh_g), f2(m.hs), f4(m.kh_q), f0(m.q), f2(m.hs), f2(m.kh_g), f2(m.hs), f4(m.kh_q), f0(m.q), f2(m.hs), f0(p_top_s), f2(cp.top_ecc)),
            format!("V = {} lb/ft ;  M_H = {} lb-ft/ft ;  M_e = {} lb-ft/ft  (tension on the soil face)", f0(v0 + m.fb * m.stem_back(0.0).0), f0(m0 + m.fb * m.stem_back(0.0).1), f0(p_top_s * m.ecc)),
            None,
            "Kₕ = K cos β is the horizontal coefficient. The stem is loaded only over its retained height Hₛ (not H′).",
        );
    }
    if back {
        let (vb, mb) = m.stem_back(0.0);
        b.add(
            Group::Analysis,
            "Stem: the push from the other side taken off (service)",
            vec![bowles("Eq. (11-9)", "Lateral earth pressure σₕ = K γ z")],
            "V_b = ½ p_b h_s² ;  M_b = p_b h_s³/6 ;  net V and M = backfill side − other side",
            format!("V_b = ½ × {} × {}² ;  M_b = {} × {}³/6", f2(m.kh_b), f2(m.ho), f2(m.kh_b), f2(m.ho)),
            format!("V_b = {} lb/ft ;  M_b = {} lb-ft/ft ;  net V = {} lb/ft, net M_H = {} lb-ft/ft (used from here on)", f0(vb), f0(mb), f0(v0), f0(m0)),
            None,
            "",
        );
    }
    let m_service = m0 + p_top_s * m.ecc + p_t * m.l;

    // ------------------------------------------------------------------ 5. Stem flexure
    let lat_any = m.w_top > 0.0 || m.e_top > 0.0;
    // "1.6 × 11,520 + 1.0 × 300 × 12.00 + …" for one combination, zero terms left out.
    let mua_subst = |cb: &Combo| {
        let lat = Lat::of(cb, m);
        let (_, _, mg, mq) = m.stem_parts(0.0);
        let mut t = vec![];
        if lat.fq == lat.fh {
            t.push(format!("{} × {}", lat.fh, f0(mg + mq)));
        } else {
            t.push(format!("{} × {}", lat.fh, f0(mg)));
        }
        if back {
            t.push(format!("− {} × {}", lat.fb, f0(m.stem_back(0.0).1)));
        }
        if lat.p != 0.0 {
            let sign = if lat.p < 0.0 { "−" } else { "+" };
            t.push(format!("{sign} {} × {}", f0(lat.p.abs()), f2(m.l)));
        }
        let pt = m.top_load(inp, &cb.f);
        if pt != 0.0 && cp.top_ecc != 0.0 {
            t.push(format!("+ {} × {}/12", f0(pt), f2(cp.top_ecc)));
        }
        t.join(" ")
    };
    let g = st.g();
    let cb = &st.combos[st.gov];
    let ratios = st
        .combos
        .iter()
        .zip(&st.res)
        .map(|(c, r)| format!("{} gives {}", c.name, f2(r.ratio)))
        .collect::<Vec<_>>()
        .join(", ");
    let pu_subst = {
        let rest = factored_terms(ld, LoadPlace::WallTop, &Factors { d: 0.0, ..cb.f });
        let dead = format!(
            "{} × ({} + {})",
            cb.f.d,
            f0(ld.total(LoadPlace::WallTop, LoadKind::Dead)),
            f0(w.gamma_c * m.t * m.l)
        );
        if rest.is_empty() {
            dead
        } else {
            format!("{dead} + {rest}")
        }
    };
    b.add(
        Group::WallFlexure,
        "Effective depth and steel, soil face",
        vec![aci("22.2.1", "Flexural strength: design assumptions"), aci("13.3.7.3", "Flexural reinforcement at the base of the stem developed into the footing")],
        if w.curtain == Curtain::Center { "d = h/2 (single curtain, centered) ;  A_s = A_b × 12 / s" } else { "d = h − cover − d_b/2 ;  A_s = A_b × 12 / s" },
        if w.curtain == Curtain::Center {
            format!("d = {}/2 ;  A_s = {} × 12 / {}", f2(w.thickness), f2(w.vert_outside.bar.area()), f2(w.vert_outside.spacing))
        } else {
            format!("d = {} − {} − {}/2 ;  A_s = {} × 12 / {}", f2(w.thickness), f2(w.cover_outside), f3(w.vert_outside.bar.dia()), f2(w.vert_outside.bar.area()), f2(w.vert_outside.spacing))
        },
        format!("d = {} in. ;  A_s = {} in²/ft  ({})", f2(st.d), f3(st.as_t), w.vert_outside.label()),
        check_bool(st.d > 0.0, "effective depth is positive".into()),
        "The soil-face vertical bars are the tension steel of the stem. They run full height here; cutting half of them off up the stem is a common economy that is not calculated.",
    );
    b.add(
        Group::WallFlexure,
        "Factored axial load and moment at the base",
        vec![
            aci(
                "Table 5.3.1",
                &format!("{}; load factor on H", cb.loc),
            ),
            aci("13.2.6.1", "Factored loads and induced reactions"),
        ],
        if lat_any {
            "P_u = γ_D (P_D + stem weight) + Σ γ_i P_i ;  M_ua = γ_H M_H + γ_t P_t ℓ + Σ γ_i P_i e".replace("γ_H M_H", if back { "γ_H M_H − γ_b M_b" } else { "γ_H M_H" })
        } else {
            say("P_u = γ_D (P_D + stem weight) + Σ γ_i P_i ;  M_ua = 1.6 M_H + Σ γ_i P_i e", &[("1.6", vl.h)]).replace(" M_H +", if back { " M_H − γ_b M_b +" } else { " M_H +" })
        },
        format!("P_u = {} ;  M_ua = {}", pu_subst, mua_subst(cb)),
        format!(
            "P_u = {} lb/ft ;  M_ua = {} kip-ft/ft   [governing: {}]",
            f0(g.pu),
            f2(g.mua / 12000.0),
            cb.name
        ),
        None,
        &format!("Every combination was run; M_u/φM_n: {}.", ratios),
    );
    b.add(
        Group::WallFlexure,
        "Slenderness: moment magnifier for the cantilever stem",
        vec![
            aci("6.2.5", "Slenderness effects may be neglected only for small kℓu/r"),
            aci("6.6.4.4.2", "P_c = π²(EI)eff / (kℓu)²"),
            aci("6.6.4.4.4", "(EI)eff = 0.4 E_c I_g / (1 + β)"),
            aci("6.6.4.6.2", "Sway magnifier δ = 1 / (1 − P_u / (0.75 P_c)) ≥ 1"),
        ],
        &say("(EI)eff = 0.4 E_c I_g / (1 + β) with β = 1.0 ;  P_c = π²(EI)eff/(k ℓu)², k = 2.1 ;  δ = 1/(1 − P_u/(0.75 P_c))", &[("1.0", vl.bdns), ("2.1", vl.k_stem), ("0.75", vl.phi_k)]),
        format!("E_c = {} ksi ;  I_g = {} in⁴/ft ;  (EI)eff = {} kip-in²/ft ;  P_c = π² × {} / ({} × {} × 12)²", f0(st.ec / 1000.0), f0(st.ig), f0(st.ei_eff / 1000.0), f0(st.ei_eff), num(vl.k_stem), f2(m.l)),
        format!("P_c = {} lb/ft ;  δ = 1/(1 − {}/({} × {})) = {} ;  M_u = {} kip-ft/ft", f0(g.pc), f0(g.pu), num(vl.phi_k), f0(g.pc), f3(g.delta), f2(g.mu / 12000.0)),
        check_bool(g.delta.is_finite(), say("P_u < 0.75 P_c: the stem is stable under the load from above", &[("0.75", vl.phi_k)])),
        &say("A stem free at the top sways like a flagpole, so the sway magnifier with k = 2.1 (fixed base, free top, allowing for a footing that rotates slightly) is used. The lateral earth pressure is permanent, so the sustained-load factor β is 1.0. With little load on top δ is close to 1; a heavy wall above makes it matter.", &[("2.1", vl.k_stem), ("1.0", vl.bdns)]),
    );
    let ety = w.fy / vl.es;
    b.add(
        Group::WallFlexure,
        "Design flexural strength at the base",
        vec![aci("7.5.1.1", "φM_n ≥ M_u"), aci("R11.8.3.1", "A_se = A_s + (P_u/f_y)(h/2)/d: axial load as extra tension steel"), aci("22.2.2.4.1", "Equivalent rectangular stress block"), aci("Table 21.2.2", "φ for moment and axial force")],
        &say("A_se = A_s + (P_u/f_y)(h/2)/d ;  a = A_se f_y/(0.85 f′c b) ;  M_n = A_se f_y (d − a/2) ;  φM_n ≥ M_u", &[("0.85", vl.block)]),
        format!("A_se = {} + ({}/{})({}/{}) = {} ;  a = {} in. ;  c = {} in. ;  ε_t = {}", f3(st.as_t), f0(g.pu), f0(w.fy), f2(w.thickness / 2.0), f2(st.d), f3(g.ase), f3(g.a), f3(g.c), f4(g.et)),
        format!("M_n = {} kip-ft/ft ;  φ = {} ;  φM_n = {} kip-ft/ft", f2(g.mn / 12000.0), f2(g.phi), f2(g.phi * g.mn / 12000.0)),
        check_le(g.mu, g.phi * g.mn, format!("M_u = {} ≤ φM_n = {} kip-ft/ft", f2(g.mu / 12000.0), f2(g.phi * g.mn / 12000.0))),
        &format!(
            "The A_se treatment of axial load is accurate for light compression (P_u = {} lb/ft is {}% of f′c A_g). {}",
            f0(g.pu),
            f1(100.0 * g.pu / (w.fc * 12.0 * w.thickness)),
            if g.et >= ety + 0.003 { "The section is tension-controlled." } else { "The section is not tension-controlled, so φ is reduced." }
        ),
    );
    if lat_any || st.reversed {
        // Only the soil on the other side bends the stem back in this one.
        let other = |c: &Combo| c.fw == 0.0 && c.fe == 0.0 && back;
        const OTHER_FACE: &str = "Exposed-face flexure: the soil on the other side toward the backfill";
        match st.gov_front {
            Some(gi) => {
                let r = &st.res[gi];
                let c = &st.combos[gi];
                b.add(
                    Group::WallFlexure,
                    if other(c) { OTHER_FACE } else { "Exposed-face flexure: load at the top toward the backfill" },
                    vec![aci("Table 5.3.1", &format!("{}; H at 0.9 where it counteracts", c.loc)), aci("22.2.2.4.1", "Equivalent rectangular stress block"), aci("R11.8.3.1", "A_se = A_s + (P_u/f_y)(h/2)/d")],
                    if other(c) { say("M_ua = |0.9 M_H − 1.6 M_b| ;  d′ = depth of these bars from the backfill face ;  A_se = A_s + (P_u/f_y)(h/2)/d′ ;  φM_n = φ A_se f_y (d′ − a/2) ≥ δ M_ua", &[("0.9", vl.h_rev), ("1.6", vl.h)]) } else if single(inp) { say("M_ua = |0.9 M_γ − γ_t P_t ℓ| ;  d′ = depth of the single curtain from the soil face ;  A_se = A_s + (P_u/f_y)(h/2)/d′ ;  φM_n = φ A_se f_y (d′ − a/2) ≥ δ M_ua", &[("0.9", vl.h_rev)]) } else { say("M_ua = |0.9 M_γ − γ_t P_t ℓ| ;  d′ = h − cover − d_b/2 ;  A_se = A′_s + (P_u/f_y)(h/2)/d′ ;  φM_n = φ A_se f_y (d′ − a/2) ≥ δ M_ua", &[("0.9", vl.h_rev)]) },
                    if single(inp) {
                        format!("M_ua = {} ;  d′ = {} in. (single curtain) ;  A_s = {} in²/ft ({}) ;  A_se = {} ;  a = {} in. ;  δ = {}", mua_subst(c), f2(st.d_front), f3(st.as_front), w.vert_outside.label(), f3(r.ase), f3(r.a), f3(r.delta))
                    } else {
                        format!("M_ua = {} ;  d′ = {} − {} − {}/2 = {} in. ;  A′_s = {} in²/ft ({}) ;  A_se = {} ;  a = {} in. ;  δ = {}", mua_subst(c), f2(w.thickness), f2(w.cover_inside), f3(w.vert_inside.bar.dia()), f2(st.d_front), f3(st.as_front), w.vert_inside.label(), f3(r.ase), f3(r.a), f3(r.delta))
                    },
                    format!("M_u = {} kip-ft/ft (exposed face in tension) ;  φM_n = {} × {} = {} kip-ft/ft   [{}]", f2(r.mu / 12000.0), f2(r.phi), f2(r.mn / 12000.0), f2(r.phi * r.mn / 12000.0), c.name),
                    check_le(r.mu, r.phi * r.mn, format!("M_u = {} ≤ φM_n = {} kip-ft/ft", f2(r.mu / 12000.0), f2(r.phi * r.mn / 12000.0))),
                    &if other(c) { say("The two sides push against each other. Neither can be counted on to be at its full pressure, so the stem is also checked the other way: the backfill at 0.9 and the soil on the other side at 1.6 (5.3.8). These bars must be developed into the footing like the soil-face bars.", &[("0.9", vl.h_rev), ("1.6", vl.h)]) } else { say("Pushed toward the backfill, the stem bends the other way once the load at the top beats the soil, and the exposed-face vertical bars become the tension steel. The surcharge is left out (it may be absent) and the earth pressure is taken at 0.9H because it counteracts the load (5.3.8(b)). The passive resistance of the backfill to the stem moving into it is neglected. These bars must be developed into the footing like the soil-face bars.", &[("0.9", vl.h_rev)]) },
                );
            }
            None => {
                let rev: Vec<usize> = (0..st.combos.len()).filter(|&i| st.combos[i].rev).collect();
                if let Some(&gi) = rev.first() {
                    let c = &st.combos[gi];
                    b.add(
                        Group::WallFlexure,
                        if other(c) { OTHER_FACE } else { "Exposed-face flexure: load at the top toward the backfill" },
                        vec![aci("Table 5.3.1", &format!("{}; H at 0.9 where it counteracts", c.loc))],
                        &if other(c) { say("M_ua = 0.9 M_H − 1.6 M_b  (+ = soil face still in tension)", &[("0.9", vl.h_rev), ("1.6", vl.h)]) } else { say("M_ua = 0.9 M_γ − γ_t P_t ℓ  (+ = soil face still in tension)", &[("0.9", vl.h_rev)]) },
                        format!("M_ua = {}", mua_subst(c)),
                        format!("M_ua = {} kip-ft/ft: the soil face stays in tension  [{}]", f2(st.res[gi].mua / 12000.0), c.name),
                        check_bool(true, "the exposed face is not in tension".into()),
                        &if other(c) { say("The backfill is enough higher that it still outweighs the other side, even at 0.9 against 1.6, so the exposed-face bars carry no calculated moment.", &[("0.9", vl.h_rev), ("1.6", vl.h)]) } else { say("The soil holds the stem against the load at the top even with the earth pressure at 0.9H and no surcharge, so the exposed-face bars carry no calculated moment.", &[("0.9", vl.h_rev)]) },
                    );
                }
            }
        }
    }
    if g.pu > 0.10 * w.fc * 12.0 * w.thickness {
        warnings.push("Axial load on the stem exceeds 0.10 f′c A_g: check the base section with a full P–M interaction diagram.".into());
    }
    let (defl, ie, icr, mcr) = top_deflection(inp, m, st);
    b.add(
        Group::WallFlexure,
        "Service deflection at the top of the stem",
        vec![aci("Table 24.2.3.5", "Effective moment of inertia I_e"), aci("19.2.2.1(b)", "E_c = 57,000 √f′c")],
        "Δ_top = ∫ M(y)(ℓ − y) dy / (E_c I_e) ;  I_e from M_a at the base",
        format!("M_a = {} kip-ft/ft ;  M_cr = {} kip-ft/ft ;  I_cr = {} in⁴/ft ;  I_e = {} in⁴/ft", f2(m_service / 1000.0), f2(mcr / 12000.0), f1(icr), f1(ie)),
        format!("Δ_top = {} in. = ℓ/{}", f3(defl), if defl > 0.0 { f0(m.l * 12.0 / defl) } else { "∞".into() }),
        None,
        "Stem bending only: footing rotation on the soil adds to this and usually dominates. For reference only. Some forward movement is needed to reach the active state assumed above; if movement must be limited, design for at-rest pressure.",
    );

    // ------------------------------------------------------------------ 6. Stem shear
    let yd = (st.d / 12.0).min(m.l);
    let shear_eq = say("V_u = 1.6 V(y = d) ;  λ_s = √(2/(1 + d/10)) ≤ 1 ;  V_c = 8 λ_s ρ_w^(1/3) √f′c b d ≤ 5 √f′c b d", &[("1.6", vl.h)]);
    b.add(
        Group::WallShear,
        "Stem shear at d above the footing",
        vec![aci("7.4.3.2", "Critical section at d from the face of support"), aci("7.5.1.1", "φV_n ≥ V_u"), aci("Table 22.5.5.1(c)", "V_c for A_v < A_v,min"), aci("22.5.5.1.3", "Size effect factor λ_s"), aci("Table 21.2.1", "φ = 0.75 for shear")],
        if back { "V_u = γ_H V(y = d) − γ_b V_b(y = d) + γ_t P_t ;  λ_s = √(2/(1 + d/10)) ≤ 1 ;  V_c = 8 λ_s ρ_w^(1/3) √f′c b d ≤ 5 √f′c b d" } else if lat_any { "V_u = γ_H V(y = d) + γ_t P_t ;  λ_s = √(2/(1 + d/10)) ≤ 1 ;  V_c = 8 λ_s ρ_w^(1/3) √f′c b d ≤ 5 √f′c b d" } else { &shear_eq },
        format!("V_u = {} at y = {} ft  [{}] ;  λ_s = {} ;  ρ_w = {} ;  V_c = 8 × {} × {}^(1/3) × √{} × 12 × {}{}", {
            let c = &st.combos[st.vu_combo];
            let l = Lat::of(c, m);
            let (vg, vq, _, _) = m.stem_parts(yd);
            let mut t = if l.fq == l.fh { format!("{} × {}", l.fh, f0(vg + vq)) } else { format!("{} × {}", l.fh, f0(vg)) };
            if back {
                t.push_str(&format!(" − {} × {}", l.fb, f0(m.stem_back(yd).0)));
            }
            if l.p != 0.0 {
                t.push_str(&format!(" {} {}", if l.p < 0.0 { "−" } else { "+" }, f0(l.p.abs())));
            }
            t
        }, f2(yd), st.combos[st.vu_combo].name, f3(st.lam_s), f4(st.rho_w), f3(st.lam_s), f4(st.rho_w), f0(w.fc), f2(st.d), vl.lam()),
        format!("V_u = {} lb/ft ;  φV_c = {} lb/ft", f0(st.vu), f0(vl.phi_v * st.vc)),
        check_le(st.vu, vl.phi_v * st.vc, format!("V_u = {} ≤ φV_c = {} lb/ft", f0(st.vu), f0(vl.phi_v * st.vc))),
        "No shear reinforcement. The footing reaction puts the base of the stem in compression, so the section at d governs. Axial compression would raise V_c and is neglected (conservative).",
    );

    // ------------------------------------------------------------------ 7. Stem detailing
    let h = w.thickness;
    let level = balanced(inp);
    b.add(
        Group::WallDetailing,
        "Minimum flexural reinforcement, soil face",
        if level {
            vec![aci("11.6.1", "Minimum vertical reinforcement of walls (Table 11.6.1)")]
        } else {
            vec![aci("13.3.7.1", "Stem designed as a one-way slab"), aci("7.6.1.1", "A_s,min for one-way slabs (Table 7.6.1.1)")]
        },
        if inp.own.rho_v.is_some() { "A_s,min = ρ_min × 12 h ;  ρ_min set by the engineer" } else if level { "A_s,min = ρ_min × 12 h ;  ρ_min = 0.0012 for bars up to #5, 0.0015 for larger" } else { "A_s,min = ρ_min × 12 h ;  ρ_min = 0.0018 × 60,000/f_y ≥ 0.0014 (f_y ≥ 60 ksi)" },
        format!("A_s,min = {} × 12 × {}", f4(st.rho_min), f2(h)),
        format!(
            "A_s,min = {} in²/ft ;  A_s = {} in²/ft",
            f3(st.as_min),
            f3(st.as_t)
        ),
        check_le(
            st.as_min,
            st.as_t,
            format!("A_s = {} ≥ {} in²/ft", f3(st.as_t), f3(st.as_min)),
        ),
        if level { "With the soil within 6 in. of the same height on both sides the stem retains nothing, so it is a wall and Chapter 11 sets its least steel. A stem that retains soil on one side takes the higher one-way slab amount." } else { "" },
    );
    let rho_t_min = own::rho_h(inp, w.horiz.bar);
    let nl = horiz_layers(inp);
    let rho_t = nl * w.horiz.as_per_ft() / (12.0 * h);
    b.add(
        Group::WallDetailing,
        "Horizontal reinforcement",
        vec![aci("Table 11.6.1", "Minimum horizontal wall reinforcement"), aci("24.4.3.2", "Shrinkage and temperature reinforcement ≥ 0.0018 A_g")],
        if nl > 1.5 { "ρ_t = 2 A_s,horiz / (12 h) ≥ ρ_t,min   (bars each face)" } else { "ρ_t = A_s,horiz / (12 h) ≥ ρ_t,min   (one layer, with the single curtain)" },
        format!("ρ_t = {} × {} / (12 × {})", f0(nl), f3(w.horiz.as_per_ft()), f2(h)),
        format!("ρ_t = {} ;  ρ_t,min = {}", f4(rho_t), f4(rho_t_min)),
        check_le(rho_t_min, rho_t, format!("ρ_t = {} ≥ {}", f4(rho_t), f4(rho_t_min))),
        "The wall minimum of Table 11.6.1 is used. It is above the slab shrinkage minimum and suits a long exposed wall, which cracks from restrained shrinkage. Provide vertical control joints (Bowles §12-7).",
    );
    let s_max = own::s_wall(inp);
    let s_max_t = if inp.own.s_wall.is_some() { "s_max".to_string() } else { format!("s_max = min(3 × {}, 18)", f2(h)) };
    let (f_s, f_front) = (soil_crack_stress(inp), crack_stress(inp));
    let share = inp.own.fs_share.map_or("⅔f_y".to_string(), |v| format!("{} f_y", num(v)));
    // How the soil-face bar stress was found, for the substitution line.
    let (f_calc, m_bar, j) = soil_bar_stress(inp, m);
    let f_t = if inp.own.fs_share.is_some() {
        format!("fₛ = {share} = {} psi", f0(f_s))
    } else {
        format!("fₛ = {} × 12 / ({} × {} × {}) = {} psi{}", f0(m_bar), f3(w.vert_outside.as_per_ft()), f3(j), f2(st.d), f0(f_calc), if f_calc > f_front { format!(", taken as ⅔f_y = {}", f0(f_front)) } else { format!(" ≤ ⅔f_y = {}", f0(f_front)) })
    };
    let (cc_soil, cc_front) = clear_covers(inp);
    let s_cr = crack_spacing(f_s, cc_soil);
    if single(inp) {
        let tens = st.front_cracks();
        let lim = soil_spacing_max(inp, tens);
        b.add(
            Group::WallDetailing,
            "Maximum bar spacing and crack control",
            vec![aci("7.7.2.3", "Flexural bar spacing ≤ lesser of 3h and 18 in."), aci("7.7.2.2", "Spacing closest to the tension face per 24.3"), aci("Table 24.3.2", "s ≤ 15(40,000/fₛ) − 2.5c_c ≤ 12(40,000/fₛ)"), aci("24.3.2.1", "fₛ from the unfactored moment, or ⅔f_y")],
            &if inp.own.s_wall.is_none() && inp.own.fs_share.is_none() { "s ≤ min(3h, 18 in.) ;  s ≤ min[15(40,000/fₛ) − 2.5c_c, 12(40,000/fₛ)] ;  fₛ = M_service / (A_s j d) ≤ ⅔f_y ;  c_c = clear cover from the tension face to the curtain".to_string() } else { format!("s ≤ s_max = {} in. ;  tension face also s ≤ 15(40,000/fₛ) − 2.5c_c, fₛ = {share}", f2(s_max)) },
            format!("{s_max_t} = {} in. ;  {f_t} ;  {}{} ;  curtain {} in., horizontal {} in.", f2(s_max), if back && s_cr > 1000.0 { "soil face not in tension under service loads".to_string() } else { format!("soil face in tension: c_c = {} in., s = {} in.", f2(cc_soil), f2(s_cr)) }, if tens { format!(" ;  exposed face in tension: c_c = {} in., s = {} in.", f2(cc_front), f2(crack_spacing(f_front, cc_front))) } else { String::new() }, f2(w.vert_outside.spacing), f2(w.horiz.spacing)),
            format!("curtain s_max = {} in. ;  horizontal s_max = {} in.", f2(lim), f2(s_max)),
            check_worst(&[(w.vert_outside.spacing, lim), (w.horiz.spacing, s_max)], format!("curtain {} ≤ {} in., horizontal {} ≤ {} in.", f2(w.vert_outside.spacing), f2(lim), f2(w.horiz.spacing), f2(s_max))),
            "With one curtain the clear cover c_c to the tension face is larger than with a bar at each face, so crack control asks for closer bars. A centered curtain is measured from both faces. The soil-face bar stress is worked out from the service moment on the cracked section, without the relief from the load above; the code lets ⅔f_y stand in for it, and that is used for an exposed face in tension. The calculated stress lets a lightly loaded wall keep a normal spacing.",
        );
    } else {
        b.add(
        Group::WallDetailing,
        "Maximum bar spacing and crack control",
        vec![aci("7.7.2.3", "Flexural bar spacing ≤ lesser of 3h and 18 in."), aci("7.7.2.2", "Spacing closest to the tension face per 24.3"), aci("Table 24.3.2", "s ≤ 15(40,000/fₛ) − 2.5c_c ≤ 12(40,000/fₛ)"), aci("24.3.2.1", "fₛ from the unfactored moment, or ⅔f_y")],
        &if inp.own.s_wall.is_none() && inp.own.fs_share.is_none() { "s ≤ min(3h, 18 in.) ;  soil face also s ≤ min[15(40,000/fₛ) − 2.5c_c, 12(40,000/fₛ)] ;  fₛ = M_service / (A_s j d) ≤ ⅔f_y".to_string() } else { format!("s ≤ s_max = {} in. ;  tension face also s ≤ 15(40,000/fₛ) − 2.5c_c, fₛ = {share}", f2(s_max)) },
        format!("{s_max_t} = {} in. ;  {f_t} ;  crack control: min(15 × 40,000/{} − 2.5 × {}, 12 × 40,000/{}) = {} in. ;  soil face {} in., front face {} in., horizontal {} in.", f2(s_max), f0(f_s), f2(w.cover_outside), f0(f_s), f2(s_cr), f2(w.vert_outside.spacing), f2(w.vert_inside.spacing), f2(w.horiz.spacing)),
        if st.front_cracks() {
            format!("soil face s_max = {} in. ;  exposed face (also in tension) s_max = {} in. ;  horizontal s_max = {} in.", f2(s_max.min(s_cr)), f2(front_spacing_max(inp, true)), f2(s_max))
        } else {
            format!("soil face s_max = {} in. ;  other layers s_max = {} in.", f2(s_max.min(s_cr)), f2(s_max))
        },
        check_worst(&[(w.vert_outside.spacing, s_max.min(s_cr)), (w.vert_inside.spacing, front_spacing_max(inp, st.front_cracks())), (w.horiz.spacing, s_max)], format!("soil face {} ≤ {} in., exposed face {} ≤ {} in., horizontal ≤ {} in.", f2(w.vert_outside.spacing), f2(s_max.min(s_cr)), f2(w.vert_inside.spacing), f2(front_spacing_max(inp, st.front_cracks())), f2(s_max))),
        "Crack control applies to each face of the stem that is in tension. It is not applied to the buried footing here. The soil-face bar stress is worked out from the service moment on the cracked section, without the relief from the load above, and is not taken above the ⅔f_y that the code permits in its place; an exposed face in tension uses ⅔f_y.",
    );
    }
    let cov_req_out = own::face_cover(inp, w.vert_outside.bar);
    let cov_req_in = own::face_cover(inp, w.vert_inside.bar);
    let cover_eq = cover_eq(inp, "cover ≥ 2 in. for No. 6 and larger, 1½ in. for No. 5 and smaller (formed surfaces)");
    if single(inp) {
        b.add(
            Group::WallDetailing,
            "Concrete cover, both faces",
            vec![aci("Table 20.5.1.3.1", "Specified cover: exposed to weather or in contact with ground")],
            &cover_eq,
            format!("single curtain {} at {} in. from the soil face ;  clear cover: soil face {} in., exposed face {} in.", w.vert_outside.label(), f2(soil_layer_pos(inp)), f2(cc_soil), f2(cc_front)),
            String::new(),
            check_bool(covers_ok(inp), format!("soil face {} ≥ {} in. ;  exposed face {} ≥ {} in.", f2(cc_soil), f2(cov_req_out), f2(cc_front), f2(cov_req_out))),
            "Both faces of a free-standing retaining wall are exposed: one to earth, one to weather.",
        );
    } else {
        b.add(
        Group::WallDetailing,
        "Concrete cover, both faces",
        vec![aci(
            "Table 20.5.1.3.1",
            "Specified cover: exposed to weather or in contact with ground",
        )],
        &cover_eq,
        format!(
            "soil face {} bars: {} in. ;  exposed face {} bars: {} in.",
            w.vert_outside.bar.label(),
            f2(w.cover_outside),
            w.vert_inside.bar.label(),
            f2(w.cover_inside)
        ),
        String::new(),
        check_bool(
            w.cover_outside >= cov_req_out - 1e-9 && w.cover_inside >= cov_req_in - 1e-9,
            format!(
                "soil face {} ≥ {} in. ;  exposed face {} ≥ {} in.",
                f2(w.cover_outside),
                f2(cov_req_out),
                f2(w.cover_inside),
                f2(cov_req_in)
            ),
        ),
        "Both faces of a free-standing retaining wall are exposed: one to earth, one to weather.",
    );
    }
    b.add(
        Group::WallDetailing,
        "Stem thickness and curtains",
        vec![aci("11.7.2.3", "Two layers for walls thicker than 10 in., except single-story basement walls and cantilever retaining walls")],
        &format!("h ≥ {} in. (practical minimum for the base dowels) ;  one or two curtains (cantilever retaining walls are exempt from two layers)", num(vl.h_min)),
        if single(inp) {
            format!("h = {} in. ;  {}: {} at d = {} in.", f2(h), w.curtain.name().to_lowercase(), w.vert_outside.label(), f2(st.d))
        } else {
            format!("h = {} in. ;  vertical bars at both faces: soil face {}, exposed face {}", f2(h), w.vert_outside.label(), w.vert_inside.label())
        },
        String::new(),
        check_le(vl.h_min, h, format!("h = {} in. ≥ {} in.", f2(h), f2(vl.h_min))),
        if single(inp) {
            "A cantilever retaining wall may have one curtain at any thickness (11.7.2.3). With no bars at the exposed face, that face relies on the horizontal bars and control joints for shrinkage cracking; many engineers keep two curtains on walls that are seen."
        } else if st.gov_front.is_some() { "The exposed-face vertical bars are designed above for the load at the top toward the backfill; they also hold the horizontal bars." } else { "The exposed-face vertical bars hold the horizontal bars and control cracking; they carry no calculated moment." },
    );
    let hk = hook(inp);
    b.add(
        Group::WallDetailing,
        "Development of the stem bars into the footing (standard hook)",
        vec![aci("13.3.7.3", "Stem flexural reinforcement developed into the footing"), aci("25.4.3.1", "ℓ_dh = (f_y ψ_e ψ_r ψ_o ψ_c / (55 λ √f′c)) d_b^1.5 ≥ 8d_b, 6 in."), aci("Table 25.4.3.2", "Modification factors for hooked bars")],
        "ℓ_dh = f_y ψ_e ψ_r ψ_o ψ_c d_b^1.5 / (55 √f′c) ;  available = h_f − bottom cover − d_b,footing",
        if inp.own.ldh.is_some() {
            format!("ℓ_dh set by the engineer ;  available = {} − {} − {}", f2(ft.thickness), f2(ft.cover), f3(ft.bars.bar.dia()))
        } else {
            format!("s = {} in. {} 6d_b = {} in. → ψ_r = {} ;  ℓ_dh = {} × 1.0 × {} × 1.0 × {} × {}^1.5 / (55 × √{}{}) ;  available = {} − {} − {}", f2(hk.s), if hk.psi_r < 1.5 { "≥" } else { "<" }, f2(6.0 * hk.db), f1(hk.psi_r), f0(w.fy), f1(hk.psi_r), f3(hk.psi_c), f3(hk.db), f0(w.fc), vl.lam(), f2(ft.thickness), f2(ft.cover), f3(ft.bars.bar.dia()))
        },
        if inp.own.ldh.is_some() { format!("ℓ_dh = {} in. (set by the engineer) ;  available = {} in.", f2(hk.ldh), f2(hk.avail)) } else { if hk.eq < hk.ldh - 1e-9 {
            format!("ℓ_dh = {} in., less than the least length max(8d_b, 6 in.) = {} in., which is used ;  available = {} in.", f2(hk.eq), f2(hk.ldh), f2(hk.avail))
        } else {
            format!("ℓ_dh = {} in. (≥ 8d_b = {} in., 6 in.) ;  available = {} in.", f2(hk.ldh), f2(8.0 * hk.db), f2(hk.avail))
        } },
        check_le(hk.ldh, hk.avail, format!("ℓ_dh = {} ≤ {} in. available", f2(hk.ldh), f2(hk.avail))),
        "ℓ_dh is the straight embedment from the top of the footing to the outside of the bend; the 12d_b tail is not part of it. No confining ties are assumed, so ψ_r = 1.0 needs the hooked bars at least 6d_b apart, else 1.6. ψ_o = 1.0 because the side cover along the wall is large. Hooks rest on the bottom mat and turn toward the toe. If this fails, thicken the footing or use smaller bars at closer spacing (ℓ_dh grows with d_b^1.5).",
    );
    let (ld_t, lap_b, conf) = lap(inp);
    b.add(
        Group::WallDetailing,
        "Lap splice of the dowels with the stem bars",
        vec![aci("25.4.2.4", "ℓ_d = (3/40)(f_y/(λ√f′c))(ψ_t ψ_e ψ_s ψ_g / ((c_b + K_tr)/d_b)) d_b"), aci("25.5.2.1", "Class B tension lap = 1.3 ℓ_d")],
        &say("ℓ_d = (3/40)(f_y/√f′c)(ψ_s / ((c_b + K_tr)/d_b)) d_b ≥ 12 in. ;  lap = 1.3 ℓ_d", &[("1.3", vl.lap)]),
        format!("(c_b + K_tr)/d_b = {} (K_tr = 0, ≤ 2.5) ;  ψ_t = ψ_e = ψ_g = 1.0, ψ_s = {}", f2(conf), if w.vert_outside.bar.number() <= 6 { "0.8" } else { "1.0" }),
        format!("ℓ_d = {} in.{} ;  Class B lap = {} in.", f1(ld_t), if inp.own.ld.is_some() { " (set by the engineer)" } else { "" }, f1(lap_b)),
        None,
        "For detailing: the footing dowels lap with the stem bars at the base, where the moment is largest, so a Class B splice is used. Staggering laps or running the bars through the footing avoids it.",
    );

    // ------------------------------------------------------------------ 8. Footing
    let fc = w.fc;
    let fy = w.fy;
    let tf_in = ft.thickness;
    let (gi_t, mt) = fo.toe_m();
    let (gi_tv, vt) = fo.toe_v();
    let (gi_h, mh) = fo.heel_m();
    let (gi_hv, vh) = fo.heel_v();
    let any_off = fo.any_off();
    let off_names = fo
        .combos
        .iter()
        .zip(&fo.res)
        .filter(|(_, r)| r.off)
        .map(|(c, _)| c.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let fr0 = &fo.res[gi_t];
    b.add(
        Group::Footing,
        "Factored bearing pressure",
        vec![aci("Table 5.3.1", &format!("{}, load combinations", fo.combos[gi_t].loc)), aci("13.2.6.1", "Foundations designed for factored loads and induced reactions"), aci("5.3.8", "H factor 1.6 where it adds")],
        &say("ΣV_u = Σ γ W + 1.6 Pₐᵥ ;  x_u = [Σ γ W x + 1.6 (Pₐₕ H′/3 + P_q H′/2)] / ΣV_u ;  q_u = (ΣV_u/B)(1 ± 6e_u/B)", &[("1.6", vl.h)]),
        fo.combos.iter().zip(&fo.res).map(|(c, r)| if r.off { format!("{}: off the footing", c.name) } else { format!("{}: ΣV_u = {}, q_toe = {}, q_heel = {} psf", c.name, f0(r.vu), f0(r.qu_toe), f0(r.qu_heel)) }).collect::<Vec<_>>().join(" ;  "),
        if fr0.off { "No factored bearing distribution: the resultant falls outside the footing".into() } else { format!("Governing for the toe ({}): q_u,toe = {} psf, q_u,heel = {} psf", fo.combos[gi_t].name, f0(fr0.qu_toe), f0(fr0.qu_heel)) },
        if any_off { check_bool(false, format!("factored resultant outside the footing for {off_names}")) } else { check_bool(true, "factored resultant within the footing for every combination".into()) },
        &say("Soil weight is treated as dead load (factor 1.2, 1.4 or 0.9). Some designers factor the heel soil as H (1.6), which raises the heel moment; the dead-load treatment follows the usual reading of 5.3.8, where H is lateral pressure.", &[("1.2", vl.d), ("1.4", vl.d_only), ("0.9", vl.d_min_f), ("1.6", vl.h)]),
    );
    let as_b = ft.bars.as_per_ft();
    let as_t = ft.top_bars.as_per_ft();
    let (phi_b, mn_b, _) = strip_strength(as_b, fo.d_bot, fc, fy, &vl);
    let (phi_t, mn_t, _) = strip_strength(as_t, fo.d_top, fc, fy, &vl);
    let not_eval = || {
        check_bool(
            false,
            "not evaluated: factored resultant outside the footing".into(),
        )
    };
    if m.toe > 1e-6 {
        b.add(
            Group::Footing,
            "Toe flexure at the front face of the stem",
            vec![aci("Table 13.2.7.1", "Critical section for M_u at the face of a concrete wall"), aci("13.3.2.1", "One-way shallow foundations designed per Chapters 7 and 9"), aci("22.2.2.4.1", "Equivalent rectangular stress block")],
            "M_u = ∫ q_u(x)(x − x_face) dx − γ_D w_ftg a_t²/2 ;  φM_n = φ A_s f_y (d − a/2)",
            format!("a_t = {} ft ;  d = {} − {} − {}/2 = {} in. ;  A_s = {} in²/ft ({}, bottom)  [{}]", f2(m.toe), f2(tf_in), f2(ft.cover), f3(ft.bars.bar.dia()), f2(fo.d_bot), f3(as_b), ft.bars.label(), fo.combos[gi_t].name),
            format!("M_u = {} kip-ft/ft (bottom tension) ;  φM_n = {} × {} = {} kip-ft/ft", f2(mt / 1000.0), f2(phi_b), f2(mn_b / 12000.0), f2(phi_b * mn_b / 12000.0)),
            if any_off { not_eval() } else { check_le(mt.max(0.0) * 12.0, phi_b * mn_b, format!("M_u = {} ≤ φM_n = {} kip-ft/ft", f2(mt / 1000.0), f2(phi_b * mn_b / 12000.0))) },
            "Upward bearing less the toe's own weight. The soil over the toe is neglected: it would reduce the moment and may be removed.",
        );
        b.add(
            Group::Footing,
            "Toe shear at d from the stem",
            vec![aci("13.2.7.2", "Critical section for one-way shear at d from the face of the wall (7.4.3)"), aci("Table 22.5.5.1(c)", "V_c for A_v < A_v,min"), aci("13.2.6.2", "λ_s may be taken as 1.0 for one-way shallow foundations")],
            "V_u = ∫ q_u dx − γ_D w_ftg (a_t − d)  beyond d ;  V_c = 8 ρ_w^(1/3) √f′c b d ≤ 5 √f′c b d",
            format!("ρ_w = {} ;  d = {} in.  [{}]", f4(as_b / (12.0 * fo.d_bot)), f2(fo.d_bot), fo.combos[gi_tv].name),
            format!("V_u = {} lb/ft ;  φV_c = {} lb/ft", f0(vt.max(0.0)), f0(vl.phi_v * footing_vc(as_b, fo.d_bot, &vl))),
            if any_off { not_eval() } else { check_le(vt.max(0.0), vl.phi_v * footing_vc(as_b, fo.d_bot, &vl), format!("V_u = {} ≤ φV_c = {} lb/ft", f0(vt.max(0.0)), f0(vl.phi_v * footing_vc(as_b, fo.d_bot, &vl)))) },
            if m.toe * 12.0 <= fo.d_bot { "The critical section falls beyond the toe, so V_u = 0." } else { "" },
        );
    }
    if m.heel > 1e-6 {
        let pos = mh >= 0.0;
        b.add(
            Group::Footing,
            "Heel flexure at the back face of the stem",
            vec![aci("Table 13.2.7.1", "Critical section for M_u at the face of a concrete wall"), aci("13.3.2.1", "One-way shallow foundations designed per Chapters 7 and 9"), bowles_confirm("§12-10", "General considerations: the heel carries the soil weight as a cantilever with top tension")],
            &say("M_u = (γ_D w_ftg + γ_D γ Hₛ + Σ γ_i q_i) a_h²/2 + γ_D γ tan β a_h³/3 + 1.6 Pₐᵥ a_h − ∫ q_u(x)(a_h − x) dx", &[("1.6", vl.h)]),
            format!("a_h = {} ft ;  top d = {} − {} − {}/2 = {} in. ;  A_s = {} in²/ft ({}, top)  [{}]", f2(m.heel), f2(tf_in), f2(ft.top_cover), f3(ft.top_bars.bar.dia()), f2(fo.d_top), f3(as_t), ft.top_bars.label(), fo.combos[gi_h].name),
            if pos { format!("M_u = {} kip-ft/ft (top tension) ;  φM_n = {} × {} = {} kip-ft/ft", f2(mh / 1000.0), f2(phi_t), f2(mn_t / 12000.0), f2(phi_t * mn_t / 12000.0)) } else { format!("M_u = {} kip-ft/ft (bottom tension) ;  φM_n = {} kip-ft/ft with the bottom bars", f2(-mh / 1000.0), f2(phi_b * mn_b / 12000.0)) },
            if any_off {
                not_eval()
            } else if pos {
                check_le(mh * 12.0, phi_t * mn_t, format!("M_u = {} ≤ φM_n = {} kip-ft/ft", f2(mh / 1000.0), f2(phi_t * mn_t / 12000.0)))
            } else {
                check_le(-mh * 12.0, phi_b * mn_b, format!("M_u = {} ≤ φM_n = {} kip-ft/ft", f2(-mh / 1000.0), f2(phi_b * mn_b / 12000.0)))
            },
            "The soil on the heel pushes it down harder than the bearing pressure pushes it up, so the heel bends with tension on top: it needs its own top bars, developed past the stem into the toe.",
        );
        let vc_h = footing_vc(as_t, fo.d_top, &vl);
        b.add(
            Group::Footing,
            "Heel shear at the back face of the stem",
            vec![aci("7.4.3.2", "Section at d only where the support reaction puts the end region in compression"), aci("Table 22.5.5.1(c)", "V_c for A_v < A_v,min"), aci("13.2.6.2", "λ_s may be taken as 1.0 for one-way shallow foundations")],
            "V_u = (down − up) over the heel, at the stem face ;  V_c = 8 ρ_w^(1/3) √f′c b d ≤ 5 √f′c b d",
            format!("ρ_w = {} ;  d = {} in.  [{}]", f4(as_t / (12.0 * fo.d_top)), f2(fo.d_top), fo.combos[gi_hv].name),
            format!("V_u = {} lb/ft ;  φV_c = {} lb/ft", f0(vh.abs()), f0(vl.phi_v * vc_h)),
            if any_off { not_eval() } else { check_le(vh.abs(), vl.phi_v * vc_h, format!("V_u = {} ≤ φV_c = {} lb/ft", f0(vh.abs()), f0(vl.phi_v * vc_h))) },
            "The stem hangs the heel load in tension rather than bearing on it, so the critical section is taken at the face of the stem, not at d.",
        );
    }
    let as_min = own::rho_f(inp) * 12.0 * tf_in;
    b.add(
        Group::Footing,
        "Footing minimum reinforcement, depth and cover",
        vec![aci("7.6.1.1", "A_s,min for one-way slabs and footings"), aci("13.3.1.2", "Depth so that d of bottom reinforcement ≥ 6 in."), aci("Table 20.5.1.3.1", "3 in. cover cast against earth; 1½ to 2 in. formed and in contact with ground"), aci("7.7.2.3", "s ≤ min(3h, 18 in.)")],
        &if inp.own.s_ftg.is_some() { format!("A_s,min = ρ_min × 12 h_f for each tension layer ;  d ≥ {} in. ;  s ≤ {} in.", num(vl.d_min), f2(own::s_ftg(inp))) } else { say("A_s,min = ρ_min × 12 h_f for each tension layer ;  d ≥ 6 in. ;  s ≤ min(3h_f, 18 in.)", &[("6", vl.d_min)]) },
        format!("A_s,min = {} × 12 × {} ;  bottom {} = {} in²/ft ;  top {} = {} in²/ft ;  d = {} in. ;  covers {} / {} in.", f4(own::rho_f(inp)), f2(tf_in), ft.bars.label(), f3(as_b), ft.top_bars.label(), f3(as_t), f2(fo.d_bot), f2(ft.cover), f2(ft.top_cover)),
        format!("A_s,min = {} in²/ft", f3(as_min)),
        {
            let s_lim = own::s_ftg(inp);
            let cover_ok = ft.cover >= vl.cover_ground && ft.top_cover >= own::face_cover(inp, ft.top_bars.bar) - 1e-9;
            let ok = as_b >= as_min - 1e-9 && as_t >= as_min - 1e-9 && fo.d_bot >= vl.d_min && cover_ok && ft.bars.spacing <= s_lim + 1e-9 && ft.top_bars.spacing <= s_lim + 1e-9;
            let mut parts = vec![];
            parts.push(if as_b >= as_min - 1e-9 && as_t >= as_min - 1e-9 { "both layers ≥ A_s,min".to_string() } else { "a layer is below A_s,min".to_string() });
            parts.push(if fo.d_bot >= vl.d_min { format!("d ≥ {} in.", num(vl.d_min)) } else { format!("d = {} in. < {} in.", f2(fo.d_bot), num(vl.d_min)) });
            parts.push(if cover_ok { "covers OK".to_string() } else { "cover too small".to_string() });
            parts.push(if ft.bars.spacing <= s_lim + 1e-9 && ft.top_bars.spacing <= s_lim + 1e-9 { "spacing OK".to_string() } else { "spacing too wide".to_string() });
            check_bool(ok, parts.join("; "))
        },
        "Bottom bars span the full width (toe tension); top bars span the heel and extend past the stem (heel tension).",
    );
    let (proj_heel, proj_toe) = (ft.heel, ft.width * 12.0 - ft.heel - w.thickness);
    let b_min = vl.min_width(w.thickness);
    b.add(
        Group::Footing,
        "Footing proportions",
        vec![bowles_confirm("§12-4", "Concrete retaining walls: trial proportions (base 0.4H to 0.7H, toe about B/3)")],
        &format!("B ≥ max(h + {} in., {} in.) ;  toe and heel ≥ {} in. ;  h_f ≥ {} in.", num(2.0 * vl.proj_min), num(vl.b_min), num(vl.proj_min), num(vl.hf_min)),
        format!("B = {} ft = {} H′ ;  heel {} in., toe {} in. (toe = {} B) ;  h_f = {} in.", f2(ft.width), f2(ft.width / m.hh), f1(proj_heel), f1(proj_toe), f2(proj_toe / 12.0 / ft.width), f1(tf_in)),
        format!("B_min = {} in. ;  h_f = {} in.: 1 in. thinner, with the same bars, fails {}", f1(b_min), f1(tf_in), thickness_governs(inp)),
        check_bool(proportions_ok(inp), if proportions_ok(inp) { "proportions within practical limits".into() } else { format!("check B ≥ {} in., projections ≥ {} in., h_f ≥ {} in.", f1(b_min), f1(vl.proj_min), f1(vl.hf_min)) }),
        "Bowles' trial proportions are shown as a ratio for comparison; they are a starting point, not a requirement.",
    );
    let (as_long, as_long_req) = long_steel(inp);
    b.add(
        Group::Footing,
        "Footing longitudinal reinforcement",
        vec![aci(
            "24.4.3.2",
            "Shrinkage and temperature reinforcement ≥ 0.0018 A_g",
        )],
        &format!("n A_b ≥ {} B h_f", num(vl.rho_long)),
        format!(
            "{} {} : n A_b = {} × {} ;  {} × {} × {}",
            ft.long_count,
            ft.long_bar.label(),
            ft.long_count,
            f2(ft.long_bar.area()),
            num(vl.rho_long),
            f1(ft.width * 12.0),
            f1(tf_in)
        ),
        format!(
            "n A_b = {} in² ;  required = {} in²",
            f3(as_long),
            f3(as_long_req)
        ),
        check_le(
            as_long_req,
            as_long,
            format!("n A_b = {} ≥ {} in²", f3(as_long), f3(as_long_req)),
        ),
        "Bars run along the wall, split between the top and bottom mats.",
    );

    // ------------------------------------------------------------------ results
    let n = 120;
    let diagram: Vec<(f64, f64, f64)> = (0..=n)
        .map(|i| {
            let y = m.l * i as f64 / n as f64;
            let (v, mm) = m.stem_vm(y);
            (y, v + p_t, -(mm + p_top_s * m.ecc + p_t * (m.l - y)))
        })
        .collect();
    crate::calc::append_sdc_seismic_check(&mut b, s.seismic, sdc, w.backfill.min(w.height));
    crate::empirical::step(&mut b, inp);

    let gcase = &stab.cases[stab.gov];
    let all_ok = m.geometry_ok
        && b.steps
            .iter()
            .all(|s| s.check.as_ref().map(|c: &Check| c.ok).unwrap_or(true));
    let summary = CantSummary {
        h_virtual: m.hh,
        h_heel: m.hv,
        pah: m.pah,
        pav: m.pav,
        pqh: m.pqh,
        pp: m.pp,
        fs_overturning: stab.fs_ot,
        fs_sliding: stab.fs_sl,
        m_stem: m_service,
        v_stem: v0,
        slab: m.slab,
        p_top: p_t,
        w_top: m.w_top,
        e_top: m.e_top,
        r_slab: if m.slab { m.h_net() } else { 0.0 },
        fs_ot_min: stab.worst_ot(cp.fs_overturning).0,
        fs_ot_req: stab.worst_ot(cp.fs_overturning).1,
        fs_sl_min: stab.worst_sl().0,
        fs_sl_req: stab.worst_sl().1,
        p_virtual: m.kh_g * m.hh,
        p_virtual_q: m.kh_q * m.q,
        defl_top: defl,
        ldh: hk.ldh,
        ldh_avail: hk.avail,
        delta_pah: m.delta_pah,
        delta_arm: m.delta_arm,
        pbh: m.pbh,
        fill_lead: lead.unwrap_or(0.0),
    };
    Results {
        steps: b.steps,
        warnings,
        k: m.k,
        p_soil: m.kh_g * m.hs,
        p_sur: m.kh_q * m.q,
        r_top: 0.0,
        r_bot: v0,
        fixed: true,
        m_base: m_service,
        y_max: 0.0,
        m_max: m_service,
        diagram,
        q_heel: gcase.brg.q(0.0),
        q_toe: gcase.brg.q(m.b),
        d_wall: st.d,
        all_ok,
        kind: WallType::Cantilever,
        cant: Some(summary),
        delta_pah: m.delta_pah,
        delta_arm: m.delta_arm,
        mu_span: 0.0,
        magnifier: 0.0,
        base_bar_top: 0.0,
        r_top_e: 0.0,
        r_bot_e: 0.0,
        flex: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::analyze;
    use crate::design::{design_wall, solve};
    use crate::detail::{detail_svg, loads_svg};
    use crate::inputs::LoadLine;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1.0)
    }

    /// Bailey's 4 ft wall, by hand: 45 pcf, 8 in. stem, 18 x 10 in. footing.
    fn both(low: f64) -> Inputs {
        let mut i = Inputs::both_sides_example();
        i.wall.height = 4.0;
        i.wall.backfill = 4.0;
        i.cant.toe_soil = low;
        i.soil.lateral = LateralMode::EquivalentFluid;
        i.soil.efp = 45.0;
        i.footing.width = 1.5;
        i.footing.thickness = 10.0;
        i.footing.heel = 5.0;
        i.loads.lines.retain(|l| l.place == LoadPlace::WallTop);
        i
    }

    #[test]
    fn equal_soil_on_both_sides_leaves_no_net_push() {
        let i = both(4.0);
        let m = Model::new(&i);
        assert!((m.pah - 525.6).abs() < 0.2, "½ × 45 × 4.833² = {}", m.pah);
        assert!(m.h_net().abs() < 1e-9 && m.stem_vm(0.0).1.abs() < 1e-9);
        let s = stability(&i, &m);
        assert!(s.overturning_ok(1.5) && s.sliding_ok());
        assert!(balanced(&i));
        // The exposed face is checked with 1.6 against 0.9: 0.7 × 480 lb-ft.
        let st = stem(&i, &m);
        let worst = st.res.iter().filter(|r| r.front).map(|r| r.mua.abs() / 12.0).fold(0.0, f64::max);
        assert!((worst - 0.7 * 45.0 * 64.0 / 6.0).abs() < 1.0, "{worst}");
    }

    #[test]
    fn unequal_soil_pushes_by_the_trapezoid_not_the_difference() {
        let m = Model::new(&both(3.0));
        // 45 (4 × 1 − 1/2) = 157.5 lb/ft on the stem, 45 (4³ − 3³)/6 lb-ft/ft.
        let (v, mm) = m.stem_vm(0.0);
        assert!((v - 157.5).abs() < 1e-6 && (mm - 45.0 * 37.0 / 6.0).abs() < 1e-6, "{v} {mm}");
        assert!(!balanced(&both(3.0)));
        // Switched off, the same soil is weight only.
        let mut off = both(3.0);
        off.cant.both_sides = false;
        assert_eq!(Model::new(&off).pbh, 0.0);
    }

    #[test]
    fn both_sides_refuses_a_higher_other_side_and_counting_it_twice() {
        assert!(crate::design::validate_cantilever(&both(4.5)).is_err());
        let mut i = both(3.0);
        i.cant.passive = true;
        assert!(crate::design::validate_cantilever(&i).is_err());
        // A sheet typed that way cannot pass either.
        assert!(analyze(&i).steps.iter().any(|s| s.title.starts_with("Push back") && !s.check.as_ref().unwrap().ok));
        i.cant.passive = false;
        assert!(crate::design::validate_cantilever(&i).is_ok());
    }

    /// Rankine Kₐ: level 1/3 for φ = 30°; 0.3729 for β = 15° (textbook table value).
    #[test]
    fn rankine_coefficients() {
        assert!(close(rankine_ka(30f64.to_radians(), 0.0), 1.0 / 3.0, 1e-12));
        assert!(close(
            rankine_ka(30f64.to_radians(), 15f64.to_radians()),
            0.37295,
            1e-4
        ));
        // β = φ: the square root vanishes and Kₐ = cos β.
        assert!(close(
            rankine_ka(30f64.to_radians(), 30f64.to_radians()),
            30f64.to_radians().cos(),
            1e-9
        ));
    }

    /// Hand calculation of the example as entered: 12 ft stem 12 in. thick,
    /// 8 ft × 14 in. footing, 5 ft heel, 2 ft toe, 2 ft soil over the toe,
    /// γ = 120 pcf, φ = 30°, q = 100 psf.
    #[test]
    fn stability_hand_check() {
        let i = Inputs::cantilever_example();
        let m = Model::new(&i);
        let st = stability(&i, &m);
        let hh = 12.0 + 14.0 / 12.0;
        assert!(close(m.hh, hh, 1e-12));
        assert!(close(m.pah, 0.5 * 40.0 * hh * hh, 1e-9), "Pah {}", m.pah);
        assert!(close(m.pqh, 100.0 / 3.0 * hh, 1e-9));
        assert_eq!(m.pav, 0.0);
        // M_R: stem 1800 × 2.5 + footing 1400 × 4 + soil 7200 × 5.5 + toe soil 480 × 1 = 50,180
        assert!(close(st.m_r, 50180.0, 1e-9), "M_R {}", st.m_r);
        let m_o = 0.5 * 40.0 * hh * hh * hh / 3.0 + 100.0 / 3.0 * hh * hh / 2.0;
        assert!(close(st.m_o, m_o, 1e-9));
        assert!(close(st.fs_ot, 50180.0 / m_o, 1e-9));
        // Sliding: N = 10,880 ; μ = tan 20°.
        assert!(close(st.n, 10880.0, 1e-12));
        assert!(close(
            st.fs_sl,
            10880.0 * 20f64.to_radians().tan() / (m.pah + m.pqh),
            1e-9
        ));
        // Bearing, D + H: x̄ from the toe = (M_R − M_O)/N ; q_toe = (N/B)(1 + 6e/B).
        let c = &st.cases[0];
        assert_eq!(c.name, "D + H");
        let xbar = (50180.0 - m_o) / 10880.0;
        let e = 4.0 - xbar;
        assert!(close(m.b - c.xr, xbar, 1e-9));
        assert!(close(
            c.brg.q(m.b),
            10880.0 / 8.0 * (1.0 + 6.0 * e / 8.0),
            1e-9
        ));
        // The live surcharge over the heel adds load at the heel side: a second case.
        assert_eq!(st.cases.len(), 2);
    }

    /// Stem: V = ½Kγ H² + KqH and M = KγH³/6 + KqH²/2 at the base, zero at the top.
    #[test]
    fn stem_statics() {
        let i = Inputs::cantilever_example();
        let r = analyze(&i);
        let c = r.cant.as_ref().unwrap();
        assert!(close(c.v_stem, 2880.0 + 400.0, 1e-9));
        assert!(close(c.m_stem, 11520.0 + 2400.0, 1e-9));
        let top = r.diagram.last().unwrap();
        assert!(top.1.abs() < 1e-9 && top.2.abs() < 1e-9);
        // dM/dy = −V: check numerically at mid-height.
        let m = Model::new(&i);
        let (v, _) = m.stem_vm(6.0);
        let dm = (m.stem_vm(6.0 + 1e-5).1 - m.stem_vm(6.0 - 1e-5).1) / 2e-5;
        assert!(close(-dm, v, 1e-6));
    }

    /// A sloping backfill tilts the thrust: Pₐᵥ/Pₐₕ = tan β, and the soil wedge adds weight.
    #[test]
    fn sloping_backfill() {
        let mut i = Inputs::cantilever_example();
        i.cant.slope = 15.0;
        let m = Model::new(&i);
        assert!(close(m.pav / m.pah, 15f64.to_radians().tan(), 1e-9));
        assert!(close(m.hv, 12.0 + 5.0 * 15f64.to_radians().tan(), 1e-12));
        assert!(m.items.iter().any(|it| it.what == What::SoilSlope));
        let level = Model::new(&Inputs::cantilever_example());
        assert!(m.pah > level.pah);
        // Slope at or above φ has no solution and is reported, not computed.
        i.cant.slope = 30.0;
        let r = analyze(&i);
        assert!(r.steps.is_empty() && !r.warnings.is_empty());
        assert!(!solve(&i).ok);
    }

    /// A wall above: dead load helps stability; its eccentricity adds P·e to the stem.
    #[test]
    fn load_from_wall_above() {
        let base = Inputs::cantilever_example();
        let mut i = base.clone();
        i.loads.lines.push(LoadLine::new(
            "Wall above",
            LoadKind::Dead,
            LoadPlace::WallTop,
            1000.0,
        ));
        i.cant.top_ecc = 6.0;
        let r0 = analyze(&base);
        let r1 = analyze(&i);
        let (c0, c1) = (r0.cant.unwrap(), r1.cant.unwrap());
        assert!(close(c1.m_stem - c0.m_stem, 1000.0 * 0.5, 1e-9));
        assert!(c1.fs_overturning > c0.fs_overturning && c1.fs_sliding > c0.fs_sliding);
        // Factored: 1.4D governs P_u; the magnifier is above one.
        let m = Model::new(&i);
        let st = stem(&i, &m);
        let g = st.res.iter().find(|r| r.pu > 1.4 * 1000.0).unwrap();
        assert!(g.delta > 1.0 && g.delta < 1.5);
        // Live load on the wall does not help overturning.
        let mut j = base.clone();
        j.loads.lines.push(LoadLine::new(
            "Floor live",
            LoadKind::Live,
            LoadPlace::WallTop,
            2000.0,
        ));
        assert!(close(
            analyze(&j).cant.unwrap().fs_overturning,
            c0.fs_overturning,
            1e-12
        ));
    }

    /// The factored bearing distribution balances the loads: ∫q = ΣV_u and ∫q x = ΣV_u x_r.
    #[test]
    fn factored_bearing_balances() {
        let d = design_wall(&Inputs::cantilever_example()).unwrap();
        let m = Model::new(&d);
        for c in cant_combos(&d) {
            let brg = m.bearing(&c.f, Lat::of(&c, &m));
            let (v, xr) = m.resultant(&c.f, Lat::of(&c, &m));
            let (f, mom) = brg.integrate(0.0, m.b, 0.0);
            assert!(close(f, v, 1e-4), "{}: {f} vs {v}", c.name);
            assert!(close(mom, v * xr, 1e-4));
        }
    }

    /// Hooked development: #8 bars at 4 in. (< 6d_b), f′c = 4000 psi:
    /// ℓ_dh = 60000 × 1.6 × 0.8667 / (55 √4000) = 23.92 in.
    #[test]
    fn hook_length() {
        let mut i = Inputs::cantilever_example();
        i.wall.vert_outside = crate::rebar::Layer {
            bar: Bar::N8,
            spacing: 4.0,
        };
        let hk = hook(&i);
        assert_eq!(hk.psi_r, 1.6);
        assert!(close(
            hk.ldh,
            60000.0 * 1.6 * (4000.0 / 15000.0 + 0.6) / (55.0 * 4000f64.sqrt()),
            1e-9
        ));
        assert!(close(hk.ldh, 23.92, 1e-3));
        // At 8 in. = 8d_b ≥ 6d_b, ψ_r = 1.0: 23.92 / 1.6 = 14.95 in.
        i.wall.vert_outside.spacing = 8.0;
        assert_eq!(hook(&i).psi_r, 1.0);
        assert!(close(hook(&i).ldh, 14.95, 1e-3));
        // #4 at 4 in. ≥ 6d_b = 3 in.: ψ_r = 1.0, and the 6 in. minimum governs.
        i.wall.vert_outside.spacing = 4.0;
        i.wall.vert_outside.bar = Bar::N4;
        assert_eq!(hook(&i).psi_r, 1.0);
        assert!(close(
            hook(&i).ldh,
            6.0f64.max(
                60000.0 * (4000.0 / 15000.0 + 0.6) / (55.0 * 4000f64.sqrt()) * 0.5f64.powf(1.5)
            ),
            1e-9
        ));
        assert!(close(hook(&i).ldh, 6.0, 1e-12));
    }

    /// The thread's hand check: #5 at 12 in., f′c = 2500 psi, f_y = 60 ksi.
    /// ψ_c = 2500/15000 + 0.6 = 0.7667 ; ℓ_dh = 60000 × 0.7667 / (55 × 50) × 0.625^1.5 = 8.27 in.
    #[test]
    fn hook_length_no5_2500_psi() {
        let mut i = Inputs::cantilever_example();
        i.wall.fc = 2500.0;
        i.wall.vert_outside = crate::rebar::Layer {
            bar: Bar::N5,
            spacing: 12.0,
        };
        let hk = hook(&i);
        assert_eq!(hk.psi_r, 1.0);
        assert!(close(hk.psi_c, 0.7667, 1e-3));
        assert!(close(hk.ldh, 8.265, 1e-3));
        // A 12 in. footing with 3 in. cover and #4 bottom bars has 8.5 in.: it fits; 11 in. does not.
        i.footing.bars.bar = Bar::N4;
        i.footing.thickness = 12.0;
        assert!(hook(&i).avail >= hook(&i).ldh);
        i.footing.thickness = 11.0;
        assert!(hook(&i).avail < hook(&i).ldh);
    }

    #[test]
    fn crack_control_spacing() {
        // fₛ = 40 ksi, c_c = 2 in.: 15 − 5 = 10 in. ; c_c = 0: capped at 12 in.
        assert!(close(crack_spacing(40000.0, 2.0), 10.0, 1e-12));
        assert!(close(crack_spacing(40000.0, 0.0), 12.0, 1e-12));
    }

    #[test]
    fn designs_a_passing_cantilever() {
        let d = design_wall(&Inputs::cantilever_example()).unwrap();
        let r = analyze(&d);
        assert!(
            r.all_ok,
            "{:?}",
            r.steps
                .iter()
                .filter(|s| s.check.as_ref().is_some_and(|c| !c.ok))
                .map(|s| &s.title)
                .collect::<Vec<_>>()
        );
        assert_eq!(r.kind, WallType::Cantilever);
        let c = r.cant.unwrap();
        assert!(c.fs_overturning >= 1.5 && c.fs_sliding >= 1.5 - 1e-9);
        // Taller wall: wider footing.
        let mut tall = Inputs::cantilever_example();
        tall.wall.height = 16.0;
        tall.wall.backfill = 16.0;
        let dt = design_wall(&tall).unwrap();
        assert!(dt.footing.width > d.footing.width);
        // Counting passive resistance raises the sliding FS required to 2.0
        // (so it can need a wider footing); the design meets it.
        let mut pas = Inputs::cantilever_example();
        pas.cant.passive = true;
        let dp = design_wall(&pas).unwrap();
        let cp = analyze(&dp).cant.unwrap();
        assert!(cp.fs_sliding >= 2.0 - 1e-9);
        // An entered stem thickness is kept.
        let mut fixed = Inputs::cantilever_example();
        fixed.design.thickness = Some(12.0);
        assert_eq!(design_wall(&fixed).unwrap().wall.thickness, 12.0);
    }

    #[test]
    fn sheet_groups_and_drawings() {
        let d = solve(&Inputs::cantilever_example()).inputs;
        let r = analyze(&d);
        assert_eq!(r.groups()[2], Group::Stability);
        assert!(
            r.steps
                .iter()
                .any(|s| s.n == "3.1" && s.title == "Overturning about the toe")
        );
        assert_eq!(
            Group::Stability.title_for(WallType::Cantilever),
            "3. Stability: overturning, sliding and bearing"
        );
        for svg in [detail_svg(&d, &r), loads_svg(&d, &r)] {
            assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
            assert!(!svg.contains("NaN") && !svg.contains("\"inf") && !svg.contains("inf\""));
        }
        assert!(detail_svg(&d, &r).contains("VIRTUAL BACK"));
    }

    /// A basement slab against the stem: sliding is carried by the slab, and the
    /// slab reaction R = Pₐₕ + P_q at the top of footing takes R h_f off M_O.
    #[test]
    fn slab_holds_the_base() {
        let mut i = Inputs::cantilever_example();
        let free = stability(&i, &Model::new(&i));
        i.cant.slab = true;
        let m = Model::new(&i);
        let st = stability(&i, &m);
        assert!(close(st.m_o, free.m_o - (m.pah + m.pqh) * m.tf, 1e-9));
        assert!(st.fs_ot > free.fs_ot);
        assert!(close(st.free_fs_sl, st.f_r / m.pah, 1e-12));
        // Sliding no longer governs, even with no friction to speak of.
        i.cant.friction = Some(0.01);
        let st = stability(&i, &Model::new(&i));
        assert!(st.fs_sl < 1.0 && st.sliding_ok());
        let r = analyze(&i);
        assert!(
            r.steps
                .iter()
                .any(|s| s.title == "Sliding held by the floor slab")
        );
        assert!(!r.steps.iter().any(|s| s.title == "Sliding on the base"));
        // The designer gives a footing no wider than without the slab.
        let with = solve(&i);
        i.cant.slab = false;
        i.cant.friction = None;
        let without = solve(&i);
        assert!(
            with.ok && without.ok,
            "{} / {}",
            with.message,
            without.message
        );
        assert!(with.inputs.footing.width <= without.inputs.footing.width + 1e-9);
    }

    /// Wind at the top: 1.0W ℓ adds to the soil moment at the base, and the
    /// wind and seismic combinations of Table 5.3.1 are added both ways.
    #[test]
    fn horizontal_load_at_the_top() {
        let base = Inputs::cantilever_example();
        let mut i = base.clone();
        i.cant.wind_top = 300.0;
        i.cant.seismic_top = 200.0;
        let names: Vec<String> = cant_combos(&i).into_iter().map(|c| c.name).collect();
        for n in [
            "1.2D + 1.0W + 1.0L + 1.6H",
            "0.9D + 1.0W + 1.6H",
            "0.9D + 1.0W toward the backfill + 0.9H",
            "1.2D + 1.0E + 1.0L + 1.6H",
            "0.9D + 1.0E toward the backfill + 0.9H",
        ] {
            assert!(names.contains(&n.to_string()), "{n} missing from {names:?}");
        }
        let m = Model::new(&i);
        let st0 = stem(&base, &Model::new(&base));
        let st1 = stem(&i, &m);
        let c09 = st1
            .combos
            .iter()
            .position(|c| c.name == "0.9D + 1.0W + 1.6H")
            .unwrap();
        let c09_0 = st0
            .combos
            .iter()
            .position(|c| c.name == "0.9D + 1.6H")
            .unwrap();
        assert!(close(
            st1.res[c09].mua - st0.res[c09_0].mua,
            300.0 * 12.0 * 12.0,
            1e-9
        ));
        // Toward the backfill: 1.0 × 300 × 12 − 0.9 × 11,520 < 0, soil face still in tension.
        let rev = st1
            .combos
            .iter()
            .position(|c| c.name == "0.9D + 1.0W toward the backfill + 0.9H")
            .unwrap();
        assert!(!st1.res[rev].front);
        assert!(close(
            st1.res[rev].mua,
            (0.9 * 11520.0 - 3600.0) * 12.0,
            1e-9
        ));
        // Service overturning adds 0.6W (ℓ + h_f).
        let s1 = stability(&i, &m);
        let wc = s1.lat.iter().find(|c| c.name == "D + H + 0.6W").unwrap();
        assert!(close(wc.m_o - s1.m_o, 180.0 * (12.0 + m.tf), 1e-9));
        let ec = s1.lat.iter().find(|c| c.seismic).unwrap();
        assert!(close(ec.fs_ot_req(1.5), 1.1, 1e-12));
        assert!(
            s1.cases
                .iter()
                .any(|c| c.name == "D + H + 0.6W toward the backfill" && c.transient)
        );
        // A large load toward the backfill reverses the stem and the designer
        // sizes the exposed-face bars for it.
        let mut big = base.clone();
        big.cant.wind_top = 2500.0;
        big.cant.slab = true;
        let s = solve(&big);
        assert!(s.ok, "{}", s.message);
        let st = stem(&s.inputs, &Model::new(&s.inputs));
        assert!(st.gov_front.is_some() && st.flexure_ok());
        let r = analyze(&s.inputs);
        assert!(r.all_ok);
        assert!(
            r.steps.iter().any(
                |s| s.title.starts_with("Exposed-face flexure") && s.check.as_ref().unwrap().ok
            )
        );
        assert!(r.cant.unwrap().p_top > 0.0);
    }

    /// Designs saved before the wall type existed load as propped walls.
    #[test]
    fn old_designs_load_as_propped() {
        let mut v = serde_json::to_value(Inputs::default()).unwrap();
        let o = v.as_object_mut().unwrap();
        o.remove("kind");
        o.remove("cant");
        o["footing"].as_object_mut().unwrap().remove("top_bars");
        let back: Inputs = serde_json::from_value(v).unwrap();
        assert_eq!(back.kind, WallType::Propped);
        assert_eq!(back, Inputs::default());
    }

    /// Designs saved before seismic earth pressure existed stay static.
    #[test]
    fn old_soils_default_to_no_seismic() {
        let mut v = serde_json::to_value(Inputs::cantilever_example()).unwrap();
        v["soil"].as_object_mut().unwrap().remove("seismic");
        v["soil"].as_object_mut().unwrap().remove("kh");
        let back: Inputs = serde_json::from_value(v).unwrap();
        assert_eq!(back.soil.seismic, SeismicMethod::None);
        assert_eq!(back.soil.kh, 0.0);
    }

    /// k_h = 0 recovers Rankine K_a (level and sloping backfill).
    #[test]
    fn mononobe_okabe_kh_zero_is_rankine() {
        let phi = 30f64.to_radians();
        for &beta in &[0.0, 15f64.to_radians()] {
            let ka = rankine_ka(phi, beta);
            let kae = mononobe_okabe_kae(phi, beta, beta, 0.0).unwrap();
            assert!(
                close(kae, ka, 1e-9),
                "β = {}°: K_AE = {} vs K_a = {}",
                beta.to_degrees(),
                kae,
                ka
            );
        }
    }

    /// Textbook Mononobe–Okabe point: φ = 30°, β = δ = 0, k_h = 0.2 → K_AE ≈ 0.48
    /// (Das / Kramer charts; with k_h = 0 this is Rankine 1/3).
    #[test]
    fn mononobe_okabe_published_point() {
        let kae = mononobe_okabe_kae(30f64.to_radians(), 0.0, 0.0, 0.2).unwrap();
        assert!(close(kae, 0.480, 2e-2), "K_AE = {kae}");
    }

    #[test]
    fn seed_whitman_delta_formula() {
        let d = seed_whitman_delta(0.2, 120.0, 10.0);
        assert!(close(d, (3.0 / 8.0) * 0.2 * 120.0 * 100.0, 1e-12));
    }

    /// Gravity-only overturning is unchanged when seismic method is added; the
    /// seismic service case appears and seismic strength combinations are listed.
    #[test]
    fn seismic_increment_adds_cases_without_changing_gravity_ot() {
        let base = Inputs::cantilever_example();
        let m0 = Model::new(&base);
        let st0 = stability(&base, &m0);
        let fs0 = st0.fs_ot;

        let mut i = base.clone();
        i.soil.seismic = SeismicMethod::SeedWhitman;
        i.soil.kh = 0.2;
        let m = Model::new(&i);
        let st = stability(&i, &m);
        assert!(m.delta_pah > 0.0);
        assert!(close(
            m.delta_pah,
            seed_whitman_delta(0.2, 120.0, m.hh),
            1e-9
        ));
        assert!(close(st.fs_ot, fs0, 1e-9), "gravity FS_OT changed");
        assert!(
            st.lat.iter().any(|c| c.seismic && c.l.pe > 0.0),
            "missing D+H+0.7E with ΔP_AE"
        );
        let combos = cant_combos(&i);
        assert!(
            combos.iter().any(|c| c.fe > 0.0),
            "missing strength seismic combination"
        );
        let r = analyze(&i);
        assert!(r.steps.iter().any(|s| s.title.contains("Seed–Whitman")));
        assert!(r.cant.as_ref().unwrap().delta_pah > 0.0);
    }

    #[test]
    fn mononobe_okabe_increment_on_active_wall() {
        let mut i = Inputs::cantilever_example();
        i.soil.seismic = SeismicMethod::MononobeOkabe;
        i.soil.kh = 0.2;
        let m = Model::new(&i);
        let ka = rankine_ka(i.soil.phi.to_radians(), 0.0);
        let kae = mononobe_okabe_kae(i.soil.phi.to_radians(), 0.0, 0.0, 0.2).unwrap();
        let expected = 0.5 * (kae - ka) * i.soil.gamma * m.hh * m.hh;
        assert!(
            close(m.delta_pah, expected, 1e-6),
            "{} vs {}",
            m.delta_pah,
            expected
        );
        assert!(!m.seismic_unstable);
    }

    #[test]
    fn sdc_d_requires_seismic_method() {
        use ses_criteria::{DesignCriteria, SeismicSnapshot};

        let i = Inputs::cantilever_example();
        let mut crit = DesignCriteria::default();
        crit.seismic = Some(SeismicSnapshot {
            ss: 1.0,
            s1: 0.4,
            sds: 0.7,
            sd1: 0.3,
            sms: 1.0,
            sm1: 0.4,
            sdc: "D".into(),
            pgam: 0.35,
            tl: 8.0,
            ts: 0.4,
            t0: 0.08,
            request_url: String::new(),
            response_date: String::new(),
            typed: None,
        });
        let fail = crate::evaluate_retaining_wall(&i, &crit);
        assert!(!fail.sheet.all_ok, "SDC D with method None should fail");
        assert!(fail.sheet.steps.iter().any(|s| {
            s.check
                .as_ref()
                .is_some_and(|c| !c.ok && c.text.contains("SDC D"))
        }));

        let mut ok_inp = i.clone();
        ok_inp.soil.seismic = SeismicMethod::SeedWhitman;
        ok_inp.soil.kh = 0.35;
        let pass = crate::evaluate_retaining_wall(&ok_inp, &crit);
        assert!(
            pass.sheet.steps.iter().any(|s| {
                s.check
                    .as_ref()
                    .is_some_and(|c| c.ok && c.text.contains("SDC D"))
            }),
            "SDC D with Seed–Whitman should record a passing check"
        );
    }

    /// Textbook check: φ = 30°, δ = β = 0, vertical back, kₕ = 0.2 (ψ = 11.31°):
    /// K_AE = 0.4733 (Kramer 1996 Eq. 11.33).
    #[test]
    fn mononobe_okabe_textbook_value() {
        let phi = 30f64.to_radians();
        let psi = 0.2f64.atan();
        let kae = mononobe_okabe_kae(phi, 0.0, 0.0, 0.2).unwrap();
        let expect = (phi - psi).cos().powi(2)
            / (psi.cos()
                * psi.cos()
                * (1.0 + (phi.sin() * (phi - psi).sin() / psi.cos()).sqrt()).powi(2));
        assert!(close(kae, expect, 1e-12), "{kae} vs {expect}");
        assert!((kae - 0.4733).abs() < 5e-4, "{kae}");
        // kₕ = 0 gives back Rankine (= Coulomb with δ = 0) Kₐ = 1/3.
        let ka0 = mononobe_okabe_kae(phi, 0.0, 0.0, 0.0).unwrap();
        assert!(close(ka0, 1.0 / 3.0, 1e-9), "{ka0}");
        // No wedge once ψ ≥ φ − β.
        assert!(mononobe_okabe_kae(phi, 25f64.to_radians(), 0.0, 0.2).is_none());
    }

    /// A constant report pressure of 150 psf over 10 ft: 1500 lb/ft at H/2,
    /// and the same p over any other height.
    #[test]
    fn report_uniform_increment() {
        let g = 120.0;
        let (dk, _, _, frac, _) = seismic_coefs(SeismicMethod::ReportUniform, 0.0, g, 0.5, 0.0, 0.33, 150.0, 10.0);
        let (pah, arm) = (0.5 * g * 100.0 * dk, frac * 10.0);
        assert!(close(pah, 1500.0, 1e-9) && close(arm, 5.0, 1e-12) && close(frac, 0.5, 1e-12));
        let (dk, _, _, _, _) =
            seismic_coefs(SeismicMethod::ReportUniform, 0.0, g, 0.5, 0.0, 0.33, 150.0, 7.0);
        assert!(close(0.5 * g * 7.0 * 7.0 * dk, 150.0 * 7.0, 1e-9));
        // A wall designed with it carries more than the static wall.
        let mut i = Inputs::cantilever_example();
        i.soil.seismic = SeismicMethod::ReportUniform;
        i.soil.seismic_psf = 150.0;
        let r = analyze(&solve(&i).inputs);
        assert!(r.steps.iter().any(|s| s.formula.starts_with("p_E = constant")));
        let back: Inputs = serde_json::from_value(serde_json::to_value(&i).unwrap()).unwrap();
        assert_eq!(back.soil.seismic_psf, 150.0);
        assert_eq!(back.soil.seismic_input(), 150.0);
    }

    #[test]
    fn wood_and_report_pressure_increments() {
        let (g, h) = (120.0, 10.0);
        let (dk, _, _, frac, _) = seismic_coefs(SeismicMethod::Wood, 0.2, g, 0.5, 0.0, 0.33, 0.0, h);
        assert!(close(0.5 * g * h * h * dk, 0.2 * g * h * h, 1e-12));
        assert!(close(frac, 0.58, 1e-12));
        // Report pressure 16H psf: uniform 160 psf over 10 ft = 1600 lb/ft at H/2.
        let (dk, _, _, frac, _) = seismic_coefs(SeismicMethod::ReportPressure, 0.0, g, 0.5, 0.0, 0.33, 16.0, h);
        let (pah, arm) = (0.5 * g * h * h * dk, frac * h);
        assert!(close(pah, 1600.0, 1e-12));
        assert!(close(arm, 5.0, 1e-12));
        // Trapezoid keeps the total and puts the resultant at the right height.
        let (pt, pb) = trapezoid(1000.0, 10.0, 0.6);
        assert!(close(pt, 4.0 * pb, 1e-9));
        let (v, m) = trapezoid_vm(pt, pb, 10.0, 10.0);
        assert!(close(v, 1000.0, 1e-9));
        assert!(close(m / v, 6.0, 1e-9), "resultant 0.6H above the base");
    }

    #[test]
    fn kh_prefill_from_pgam() {
        assert!(close(SeismicMethod::Wood.kh_from_pgam(0.6), 0.4, 1e-12));
        assert!(close(
            SeismicMethod::MononobeOkabe.kh_from_pgam(0.6),
            0.2,
            1e-12
        ));
        assert!(close(
            SeismicMethod::SeedWhitman.kh_from_pgam(0.6),
            0.2,
            1e-12
        ));
    }

    #[test]
    fn inertia_runs_two_aashto_cases() {
        let mut i = Inputs::cantilever_example();
        i.soil.seismic = SeismicMethod::MononobeOkabe;
        i.soil.kh = 0.2;
        let m0 = Model::new(&i);
        assert_eq!(m0.pir, 0.0);
        i.soil.inertia = true;
        let m = Model::new(&i);
        assert!(m.pir > 0.0 && m.se_w > 0.0);
        let st = stability(&i, &m);
        let e: Vec<_> = st.lat.iter().filter(|c| c.seismic).collect();
        assert_eq!(e.len(), 2, "P_AE + 0.5P_IR and 0.5P_AE + P_IR");
        assert!(close(e[0].l.pi, 0.7 * 0.5 * m.pir, 1e-9));
        assert!(close(e[1].l.pi, 0.7 * m.pir, 1e-9));
        // Half of P_AE, not less than Pₐ.
        let half = 0.5 * (m.pah + m.delta_pah);
        let expect = 0.7 * (half - m.pah).max(0.0);
        assert!(
            close(e[1].l.pe, expect, 1e-9),
            "{} vs {}",
            e[1].l.pe,
            expect
        );
        // Inertia only adds load: the worst seismic sliding case cannot improve.
        let st0 = stability(&i, &m0);
        let worst = |s: &Stability| {
            s.lat
                .iter()
                .filter(|c| c.seismic)
                .map(|c| c.fs_sl)
                .fold(f64::INFINITY, f64::min)
        };
        assert!(worst(&st) < worst(&st0));
        // The report shows the inertia step.
        let r = analyze_cantilever(&i);
        assert!(
            r.steps
                .iter()
                .any(|s| s.title == "Inertia of the wall and the soil over the heel (E)")
        );
        let strength = cant_combos(&i);
        assert!(strength.iter().filter(|c| c.fe > 0.0 && c.ir > 0.0).count() >= 2);
    }

    #[test]
    fn old_saved_soil_loads_without_new_fields() {
        let mut v = serde_json::to_value(Inputs::cantilever_example()).unwrap();
        let soil = v.get_mut("soil").unwrap().as_object_mut().unwrap();
        soil.remove("seismic_coef");
        soil.remove("inertia");
        let back: Inputs = serde_json::from_value(v).unwrap();
        assert_eq!(back.soil.seismic_coef, 0.0);
        assert!(!back.soil.inertia);
    }

    /// 8 ft cantilever, f′c 2500: by default the designer uses one curtain at
    /// the soil face; it passes every check, with one horizontal layer and no
    /// V2 bars.
    #[test]
    fn designer_picks_a_single_curtain_for_a_short_wall() {
        let mut i = Inputs::cantilever_example();
        i.wall.height = 8.0;
        i.wall.backfill = 8.0;
        i.wall.fc = 2500.0;
        let d = design_wall(&i).unwrap();
        assert_eq!(d.wall.curtain, Curtain::SoilFace);
        assert_eq!(d.wall.thickness, 8.0);
        assert!(analyze(&d).all_ok);
        // ρ_t from one layer only.
        assert!(d.wall.horiz.as_per_ft() >= 0.0020 * 12.0 * 8.0 - 1e-9);
        let rows = crate::schedule::schedule(&d);
        assert!(rows.iter().all(|r| r.mark != "V2"));
        // Fixing two curtains keeps them.
        let mut two = i.clone();
        two.design.curtain = Some(Curtain::Double);
        let d2 = design_wall(&two).unwrap();
        assert_eq!(d2.wall.curtain, Curtain::Double);
        assert!(
            crate::schedule::schedule(&d2)
                .iter()
                .any(|r| r.mark == "V2")
        );
        // Asking for the cheapest layout still lands on one curtain here.
        let mut cheap = i.clone();
        cheap.design.curtain_cheapest = true;
        assert!(design_wall(&cheap).unwrap().wall.curtain.single());
    }

    /// With nothing fixed, two curtains appear only when no single curtain
    /// passes, and the stem text says so.
    #[test]
    fn default_falls_back_to_two_curtains() {
        let mut i = Inputs::basement_open_example();
        i.cant.wind_top = 1500.0;
        let s = solve(&i);
        if s.inputs.wall.curtain == Curtain::Double {
            assert!(s.message.contains("no single-curtain stem passes"), "{}", s.message);
        } else {
            assert!(s.inputs.wall.curtain.single());
        }
    }

    /// Effective depths: a soil-face single curtain keeps the double-curtain d;
    /// a centered curtain has d = d′ = h/2.
    #[test]
    fn single_curtain_depths() {
        let mut i = Inputs::cantilever_example();
        i.wall.thickness = 8.0;
        i.wall.vert_outside = crate::rebar::Layer {
            bar: Bar::N5,
            spacing: 12.0,
        };
        let m = Model::new(&i);
        let d_double = stem(&i, &m).d;
        i.wall.curtain = Curtain::SoilFace;
        let st = stem(&i, &m);
        assert!(close(st.d, d_double, 1e-12));
        assert!(close(st.d, 8.0 - 2.0 - 0.3125, 1e-12));
        assert!(close(st.d_front, 2.0 + 0.3125, 1e-12));
        assert!(close(st.as_front, st.as_t, 1e-12));
        i.wall.curtain = Curtain::Center;
        let st = stem(&i, &m);
        assert!(close(st.d, 4.0, 1e-12) && close(st.d_front, 4.0, 1e-12));
        let (a, b) = clear_covers(&i);
        assert!(close(a, 3.6875, 1e-12) && close(b, 3.6875, 1e-12));
    }

    /// A propped wall always has two layers, whatever is stored.
    #[test]
    fn propped_wall_ignores_the_curtain() {
        let mut i = Inputs::default();
        i.wall.curtain = Curtain::SoilFace;
        assert!(!single(&i), "one curtain at the soil face misses the span moment");
        assert_eq!(horiz_layers(&i), 2.0);
    }

    /// Walls saved before version 7 have no curtain fields and load as two curtains.
    #[test]
    fn saved_walls_load_with_two_curtains() {
        let v = serde_json::to_value(Inputs::cantilever_example()).unwrap();
        assert!(v.pointer("/wall/curtain").is_none());
        assert!(v.pointer("/design/curtain").is_none());
        let back: Inputs = serde_json::from_value(v).unwrap();
        assert_eq!(back.wall.curtain, Curtain::Double);
        assert_eq!(back.design.curtain, None);
    }
}
