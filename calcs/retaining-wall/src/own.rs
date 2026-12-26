//! The retaining wall's own-value list ([`ses_calc::own`], ADR 0138): every
//! coefficient, factor and minimum the two wall types take from the codes,
//! from Bowles or from practice, and what each uses where the engineer sets
//! none.

use ses_calc::own::{Assumed, Replaced};
use ses_calc::own_values;
use ses_codes::combos::SnowFactors;

use crate::calc::{ES, beta1};
use crate::cantilever::{self, slab_rho_min};
use crate::inputs::{BaseFixity, Inputs, LateralMode, LoadKind, WallType};
use crate::rebar::{Bar, Layer};

own_values! {
    // Soil
    k: Any, "K", "Lateral earth pressure coefficient", "";
    kq: Any, "Kq", "Lateral coefficient for the surcharge", "";
    kp: Any, "Kp", "Passive pressure coefficient", "";
    /// Horizontal, so that ΔP = ½ γ H² ΔK.
    dk: Any, "ΔK", "Seismic pressure coefficient", "";
    /// Of the backfill height, from its base.
    arm: Any, "y/H", "Height of the seismic push", "";
    /// The reduced part in each of the two inertia cases.
    half: Any, "share", "Reduced part in the inertia cases", "";
    // Stability
    fs_passive: Any, "FS,p", "Least sliding factor with passive resistance", "";
    fs_seismic: Any, "FS,E", "Safety factor with earthquake", "";
    /// The resultant stays within B over this.
    e_div: Any, "B/e", "Resultant limit, width over", "";
    e_div_t: Any, "B/e,t", "Resultant limit with wind or earthquake, width over", "";
    asd_w: Any, "0.6W", "Service factor on wind", "";
    asd_e: Any, "0.7E", "Service factor on earthquake", "";
    asd_s: Any, "0.7S", "Service factor on snow", "";
    asd_h: Any, "H,b", "Service factor on soil that pushes back", "";
    q_up: Any, "qa,t/qa", "Increase of bearing for wind or earthquake", "";
    // Load factors
    f_h: Any, "γH", "Factor on earth pressure that adds", "";
    f_h_rev: Any, "γH,min", "Factor on earth pressure that resists", "";
    f_d_only: Any, "γD,1", "Factor on dead load alone", "";
    f_d: Any, "γD", "Factor on dead load with other loads", "";
    f_d_min: Any, "γD,min", "Factor on dead load that resists", "";
    f_l: Any, "γL", "Factor on live load, leading", "";
    f_l_with: Any, "γL,2", "Factor on live load, with other loads", "";
    f_lr: Any, "γLr", "Factor on roof live load, leading", "";
    f_lr_with: Any, "γLr,2", "Factor on roof live load, with other loads", "";
    f_s: Any, "γS", "Factor on snow, leading", "";
    f_s_l: Any, "γS,L", "Factor on snow, with live load", "";
    f_s_w: Any, "γS,W", "Factor on snow, with wind", "";
    f_s_e: Any, "γS,E", "Factor on snow, with earthquake", "";
    f_w: Any, "γW", "Factor on wind", "";
    f_w_with: Any, "γW,2", "Factor on wind, with roof load leading", "";
    f_e: Any, "γE", "Factor on earthquake", "";
    // Concrete
    phi_t: Any, "φ", "Strength reduction, bending", "";
    phi_c: Any, "φc", "Strength reduction, compression-controlled", "";
    phi_v: Any, "φv", "Strength reduction, shear", "";
    phi_p: Any, "φp", "Strength reduction, plain concrete", "";
    beta1: Any, "β1", "Stress block factor", "";
    block: Any, "α1", "Stress block intensity", "";
    ecu: Any, "εcu", "Concrete strain at crushing", "";
    lambda: Any, "λ", "Lightweight concrete factor", "";
    lambda_s: Any, "λs", "Size effect factor of the wall", "";
    es: Any, "Es", "Modulus of elasticity of the bars", "psi";
    ec: Any, "Ec", "Modulus of elasticity of the concrete", "psi";
    fr: Any, "fr", "Modulus of rupture", "psi";
    k_stem: Any, "k", "Effective length factor of the stem", "";
    bdns: Any, "βds", "Share of the load that is sustained", "";
    phi_k: Any, "φK", "Stiffness reduction in the magnifier", "";
    p_lim: Any, "Pu/f′cAg", "Axial limit of the slender-wall method", "";
    deflection: Any, "ℓ/Δ", "Deflection limit, height over", "";
    // Minimums and detailing
    rho_v: Any, "ρv,min", "Least vertical steel ratio", "";
    rho_h: Any, "ρh,min", "Least horizontal steel ratio", "";
    rho_f: Any, "ρf,min", "Least footing steel ratio, across", "";
    rho_long: Any, "ρl,min", "Least footing steel ratio, along", "";
    s_wall: Any, "s,max", "Largest bar spacing in the wall", "in";
    s_ftg: Any, "sf,max", "Largest bar spacing in the footing", "in";
    fs_share: Any, "fs/fy", "Bar stress for crack control", "";
    h_min: Any, "h,min", "Least wall thickness", "in";
    b_min: Any, "B,min", "Least footing width", "in";
    proj_min: Any, "a,min", "Least footing projection", "in";
    hf_min: Any, "hf,min", "Least footing thickness", "in";
    d_min: Any, "df,min", "Least effective depth of the footing", "in";
    cover_ground: Any, "cc,g", "Least cover cast against earth", "in";
    cover_face: Any, "cc,min", "Least cover on formed faces", "in";
    ldh: Any, "ℓdh", "Hook development length", "in";
    ld: Any, "ℓd", "Straight development length", "in";
    lap: Any, "lap/ℓd", "Lap length over development length", "";
}

pub(crate) fn is_blank(o: &OwnValues) -> bool {
    o.is_blank()
}

/// Values that may be zero.
const FROM_ZERO: &[&str] = &[
    "k", "kq", "kp", "dk", "half", "asd_h", "asd_w", "asd_e", "asd_s", "f_h", "f_h_rev", "f_d_only", "f_d", "f_d_min", "f_l", "f_l_with", "f_lr",
    "f_lr_with", "f_s", "f_s_l", "f_s_w", "f_s_e", "f_w", "f_w_with", "f_e", "bdns", "rho_v", "rho_h", "rho_f", "rho_long",
    "h_min", "b_min", "proj_min", "hf_min", "d_min", "cover_ground", "cover_face",
];

/// A value no check can work with.
pub(crate) fn refuse(o: &OwnValues) -> Result<(), String> {
    for (name, _, symbol, label, _) in OwnValues::FIELDS {
        let Some(v) = o.get(name) else { continue };
        let zero = FROM_ZERO.contains(name);
        if !v.is_finite() || v < 0.0 || (v == 0.0 && !zero) {
            return Err(format!("{label} ({symbol}) must be {}.", if zero { "zero or more" } else { "greater than zero" }));
        }
    }
    if o.half.is_some_and(|v| v > 1.0) {
        return Err("The reduced part in the inertia cases is 1 at most.".into());
    }
    if o.arm.is_some_and(|v| !(0.334..=0.666).contains(&v)) {
        return Err("The height of the seismic push (y/H) must be between 0.334 and 0.666: outside that no straight-line pressure has its resultant there.".into());
    }
    if [o.e_div, o.e_div_t].into_iter().flatten().any(|v| v <= 2.0) {
        return Err("The resultant limit must be more than 2: at B/2 the resultant is on the edge of the footing.".into());
    }
    if o.phi_c.unwrap_or(0.65) > o.phi_t.unwrap_or(0.9) {
        return Err("The compression-controlled φc must not be larger than φ for bending.".into());
    }
    Ok(())
}

/// The numbers a check works with: the engineer's, else the calculator's.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Vals {
    pub half: f64,
    pub fs_passive: f64,
    pub fs_seismic: f64,
    pub e_div: f64,
    pub e_div_t: f64,
    pub asd_h: f64,
    pub asd_w: f64,
    pub asd_e: f64,
    pub q_up: f64,
    pub h: f64,
    pub h_rev: f64,
    pub d_only: f64,
    pub d: f64,
    pub d_min_f: f64,
    pub l: f64,
    pub l_with: f64,
    pub lr: f64,
    pub lr_with: f64,
    pub w: f64,
    pub w_with: f64,
    pub e: f64,
    pub phi_t: f64,
    pub phi_c: f64,
    pub phi_v: f64,
    pub phi_p: f64,
    pub beta1: f64,
    pub block: f64,
    pub ecu: f64,
    pub lambda: f64,
    pub es: f64,
    pub ec: f64,
    pub fr: f64,
    /// λ√f′c, psi.
    pub root: f64,
    pub k_stem: f64,
    pub bdns: f64,
    pub phi_k: f64,
    pub p_lim: f64,
    pub deflection: f64,
    pub rho_long: f64,
    pub fs_share: f64,
    pub h_min: f64,
    pub b_min: f64,
    pub proj_min: f64,
    pub hf_min: f64,
    pub d_min: f64,
    pub cover_ground: f64,
    pub lap: f64,
}

impl Vals {
    pub(crate) fn of(i: &Inputs) -> Vals {
        let o = &i.own;
        let lambda = o.lambda.unwrap_or(1.0);
        let root = lambda * i.wall.fc.sqrt();
        Vals {
            half: o.half.unwrap_or(0.5),
            fs_passive: o.fs_passive.unwrap_or(2.0),
            fs_seismic: o.fs_seismic.unwrap_or(1.1),
            e_div: o.e_div.unwrap_or(6.0),
            e_div_t: o.e_div_t.unwrap_or(4.0),
            asd_h: o.asd_h.unwrap_or(1.0),
            asd_w: o.asd_w.unwrap_or(0.6),
            asd_e: o.asd_e.unwrap_or(0.7),
            q_up: o.q_up.unwrap_or(1.0),
            h: o.f_h.unwrap_or(1.6),
            h_rev: o.f_h_rev.unwrap_or(0.9),
            d_only: o.f_d_only.unwrap_or(1.4),
            d: o.f_d.unwrap_or(1.2),
            d_min_f: o.f_d_min.unwrap_or(0.9),
            l: o.f_l.unwrap_or(1.6),
            l_with: o.f_l_with.unwrap_or(1.0),
            lr: o.f_lr.unwrap_or(1.6),
            lr_with: o.f_lr_with.unwrap_or(0.5),
            w: o.f_w.unwrap_or(1.0),
            w_with: o.f_w_with.unwrap_or(0.5),
            e: o.f_e.unwrap_or(1.0),
            phi_t: o.phi_t.unwrap_or(0.9),
            phi_c: o.phi_c.unwrap_or(0.65),
            phi_v: o.phi_v.unwrap_or(0.75),
            phi_p: o.phi_p.unwrap_or(0.60),
            beta1: o.beta1.unwrap_or_else(|| beta1(i.wall.fc)),
            block: o.block.unwrap_or(0.85),
            ecu: o.ecu.unwrap_or(0.003),
            lambda,
            es: o.es.unwrap_or(ES),
            ec: o.ec.unwrap_or_else(|| 57000.0 * i.wall.fc.sqrt()),
            fr: o.fr.unwrap_or(7.5 * root),
            root,
            k_stem: o.k_stem.unwrap_or(cantilever::K_CANTILEVER),
            bdns: o.bdns.unwrap_or(1.0),
            phi_k: o.phi_k.unwrap_or(0.75),
            p_lim: o.p_lim.unwrap_or(0.06),
            deflection: o.deflection.unwrap_or(150.0),
            rho_long: o.rho_long.unwrap_or(0.0018),
            fs_share: o.fs_share.unwrap_or(2.0 / 3.0),
            h_min: o.h_min.unwrap_or(match i.kind {
                WallType::Propped => crate::calc::MIN_WALL_THICKNESS,
                WallType::Cantilever => cantilever::MIN_STEM_THICKNESS,
            }),
            b_min: o.b_min.unwrap_or(crate::calc::MIN_FOOTING_WIDTH),
            proj_min: o.proj_min.unwrap_or(crate::calc::MIN_FOOTING_PROJECTION),
            hf_min: o.hf_min.unwrap_or(crate::calc::MIN_FOOTING_THICKNESS),
            d_min: o.d_min.unwrap_or(6.0),
            cover_ground: o.cover_ground.unwrap_or(3.0),
            lap: o.lap.unwrap_or(1.3),
        }
    }

    /// φ for bending from the net tensile strain, Table 21.2.2.
    pub(crate) fn phi(&self, et: f64, ety: f64) -> f64 {
        if et >= ety + 0.003 {
            self.phi_t
        } else {
            (self.phi_c + (self.phi_t - self.phi_c) * (et - ety) / 0.003).clamp(self.phi_c, self.phi_t)
        }
    }

    /// Practical minimum footing width for a wall of thickness h, in.
    pub(crate) fn min_width(&self, h: f64) -> f64 {
        (h + 2.0 * self.proj_min).max(self.b_min)
    }

    /// " × 0.85" where the concrete is lightweight, else nothing.
    pub(crate) fn lam(&self) -> String {
        if self.lambda == 1.0 { String::new() } else { format!(" × {}", num(self.lambda)) }
    }
}

/// The snow factors of the wall's ASCE 7 edition, from the code library,
/// with the engineer's own in their place.
pub(crate) fn snow(i: &Inputs) -> SnowFactors {
    let s = ses_codes::combos::snow_factors(&i.asce7).expect("ASCE 7 strength rows in the code library");
    let o = &i.own;
    SnowFactors {
        with_live: o.f_s_l.unwrap_or(s.with_live),
        primary: o.f_s.unwrap_or(s.primary),
        with_wind: o.f_s_w.unwrap_or(s.with_wind),
        seismic: o.f_s_e.unwrap_or(s.seismic),
        edition: s.edition,
    }
}

/// Service factor on snow: the project edition's allowable stress row (0.7 in
/// ASCE 7-22, 1.0 in 7-16), or the engineer's.
pub(crate) fn service_snow(i: &Inputs) -> f64 {
    use ses_codes::combos::{DEFAULT_ASCE7, Set, combos};
    i.own.asd_s.unwrap_or_else(|| {
        // Asked for at every size the designer tries, so each edition is read once.
        thread_local!(static SEEN: std::cell::RefCell<std::collections::HashMap<String, f64>> = Default::default());
        let key = if i.asce7.trim().is_empty() { DEFAULT_ASCE7 } else { &i.asce7 };
        SEEN.with_borrow_mut(|seen| {
            if let Some(s) = seen.get(key) {
                return *s;
            }
            let s = combos(key, Set::Asd)
                .ok()
                .and_then(|rows| rows.into_iter().find(|c| c.cite.ends_with("2.4.1 (3 S)")))
                .map_or(1.0, |c| c.s);
            seen.insert(key.to_string(), s);
            s
        })
    })
}

/// Least vertical steel of the wall over its gross area, for these bars.
pub(crate) fn rho_v(i: &Inputs) -> f64 {
    let w = &i.wall;
    i.own.rho_v.unwrap_or_else(|| match i.kind {
        // Equal soil on both sides: it retains nothing, so it is a wall.
        WallType::Cantilever if !cantilever::balanced(i) => slab_rho_min(w.fy),
        _ if w.vert_inside.bar.number() <= 5 && w.vert_outside.bar.number() <= 5 && w.fy >= 60000.0 => 0.0012,
        _ => 0.0015,
    })
}

/// Least horizontal steel of the wall over its gross area.
pub(crate) fn rho_h(i: &Inputs, bar: Bar) -> f64 {
    i.own.rho_h.unwrap_or(if bar.number() <= 5 && i.wall.fy >= 60000.0 { 0.0020 } else { 0.0025 })
}

/// Least steel across the footing over its gross area.
pub(crate) fn rho_f(i: &Inputs) -> f64 {
    i.own.rho_f.unwrap_or_else(|| match i.kind {
        WallType::Cantilever => slab_rho_min(i.wall.fy),
        WallType::Propped => 0.0018,
    })
}

/// Largest bar spacing in the wall before crack control, in.
pub(crate) fn s_wall(i: &Inputs) -> f64 {
    i.own.s_wall.unwrap_or((3.0 * i.wall.thickness).min(18.0))
}

/// Largest bar spacing in the footing, in.
pub(crate) fn s_ftg(i: &Inputs) -> f64 {
    i.own.s_ftg.unwrap_or((3.0 * i.footing.thickness).min(18.0))
}

/// Cover required on a formed face exposed to earth or weather.
pub(crate) fn face_cover(i: &Inputs, bar: Bar) -> f64 {
    i.own.cover_face.unwrap_or_else(|| cantilever::exposed_cover(bar))
}

/// Size effect factor of the wall at depth `d`.
pub(crate) fn lambda_s(i: &Inputs, d: f64) -> f64 {
    i.own.lambda_s.unwrap_or((2.0 / (1.0 + d / 10.0)).sqrt().min(1.0))
}

/// Straight development length of a layer whose centre is `c` from the
/// nearest face, with K_tr = 0: (ℓd, (c_b + K_tr)/d_b, ψs).
pub(crate) fn straight(i: &Inputs, l: Layer, c: f64) -> (f64, f64, f64) {
    let v = Vals::of(i);
    let db = l.bar.dia();
    let psi_s = if l.bar.number() <= 6 { 0.8 } else { 1.0 };
    let conf = (c.min(l.spacing / 2.0) / db).min(2.5);
    let ld = i.own.ld.unwrap_or_else(|| (3.0 / 40.0 * i.wall.fy / v.root * psi_s / conf * db).max(12.0));
    (ld, conf, psi_s)
}

/// "0.0018", "1.6": a factor as it is written.
pub(crate) fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A step's words with the engineer's numbers in place of the code's: each
/// token (`"0.85"`, `"1.6"`) is swapped where the value is not what it says.
pub(crate) fn say(text: &str, now: &[(&str, f64)]) -> String {
    let mut out = text.to_string();
    for (token, v) in now {
        let plain: f64 = token.replace(',', "").parse().unwrap_or(f64::NAN);
        if (plain - v).abs() < 1e-9 {
            continue;
        }
        let edge = |c: Option<char>| !c.is_some_and(|c| c.is_ascii_digit() || c == '.' || c == ',');
        let (mut done, mut rest) = (String::new(), out.as_str());
        while let Some(at) = rest.find(token) {
            let after = &rest[at + token.len()..];
            let alone = edge(rest[..at].chars().next_back()) && !after.chars().next().is_some_and(|c| c.is_ascii_digit())
                && !(after.starts_with(['.', ',']) && after[1..].starts_with(|c: char| c.is_ascii_digit()));
            done.push_str(&rest[..at]);
            done.push_str(&if alone { num(*v) } else { token.to_string() });
            rest = after;
        }
        done.push_str(rest);
        out = done;
    }
    out
}

/// "K = 0.300 (set by the engineer)" after a worked value that was replaced.
pub(crate) fn instead(symbol: &str, own: Option<f64>) -> String {
    own.map_or(String::new(), |v| format!(" ;  {symbol} = {} is used (set by the engineer)", num(v)))
}

/// What the calculator uses for each value, whether or not the engineer
/// replaced it: worked with the engineer's other values, for the bars and
/// sizes of `i`. A value with no part in this wall is left out.
pub fn assumed(i: &Inputs) -> Vec<Assumed> {
    let mut out: Vec<Assumed> = Vec::new();
    let mut add = |name: &'static str, value: f64, why: &str| {
        if value.is_finite() {
            out.push(Assumed { name, value, why: why.into() });
        }
    };
    let (w, s, ld) = (&i.wall, &i.soil, &i.loads);
    if !(w.fc > 0.0 && w.fy > 0.0 && w.thickness > 0.0 && w.height > 0.0 && s.gamma > 0.0 && i.footing.thickness > 0.0) {
        return out;
    }
    let cant = i.kind == WallType::Cantilever;
    let fixed = !cant && w.base == BaseFixity::Fixed;
    let bare = Inputs { own: OwnValues::default(), ..i.clone() };
    let b = Vals::of(&bare);
    let one = |clear: fn(&mut OwnValues)| {
        let mut t = i.clone();
        clear(&mut t.own);
        t
    };

    // Soil.
    let k = cantilever::static_k(&bare);
    add("k", k, match s.lateral {
        LateralMode::Active => "Rankine active, from φ and the slope (Bowles §11-5)",
        LateralMode::AtRest => "Jaky at rest, 1 − sin φ (Bowles §2-8)",
        LateralMode::EquivalentFluid => "the report's equivalent fluid pressure over γ",
        LateralMode::IbcTable => "IBC Table 1610.1 for your soil class, over γ",
    });
    add("kq", i.own.k.unwrap_or(k), "the same K as the soil");
    if cant {
        add("kp", cantilever::passive_k(&bare), "Rankine passive, tan²(45° + φ/2) (Bowles §11-5)");
    }
    let seismic = s.shakes();
    let inertia = s.inertia && seismic && s.kh > 0.0;
    if seismic {
        let (dk, _, _, arm, unstable) = cantilever::seismic_of(&bare, cantilever::back_height(i));
        if !unstable {
            add("dk", dk, &format!("{} with your k_h or report pressure", s.seismic.name()));
        }
        add("arm", arm, "the height the seismic method gives");
    }
    if cant && inertia {
        add("half", b.half, "AASHTO LRFD 11.6.5.1: half of one with all of the other");
    }

    // Stability.
    add("e_div", b.e_div, "Bowles §12-6: resultant in the middle third");
    let (wind, quake) = (cant && i.cant.wind_top > 0.0, cant && (i.cant.seismic_top > 0.0 || seismic));
    if cant && i.cant.passive && !i.cant.slab {
        add("fs_passive", b.fs_passive, "practice: passive resistance needs more movement than friction");
    }
    let back = cantilever::pushes_back(i);
    if back {
        add("asd_h", b.asd_h, "IBC 1807.2.3: retaining walls use 1.0 times the nominal loads (ASCE 7 2.4.1 has 0.6)");
    }
    if quake {
        add("fs_seismic", b.fs_seismic, "IBC 1807.2.3 with earthquake loads");
        add("asd_e", b.asd_e, "ASCE 7 2.4.5");
    }
    if wind {
        add("asd_w", b.asd_w, "ASCE 7 2.4.1");
    }
    if wind || quake {
        add("e_div_t", b.e_div_t, "practice: the middle half for a short load");
        add("q_up", b.q_up, "no increase unless the report allows one");
    }

    // Load factors.
    let roof = |kind| ld.has(kind);
    let (lr, snow_on) = (roof(LoadKind::RoofLive), roof(LoadKind::Snow));
    let live = ld.has(LoadKind::Live);
    add("f_h", b.h, "ACI 318-19 5.3.8(a)");
    if back || wind || (cant && i.cant.seismic_top > 0.0) {
        add("f_h_rev", b.h_rev, "ACI 318-19 5.3.8(b)");
    }
    add("f_d_only", b.d_only, "ACI 318-19 Eq. (5.3.1a)");
    add("f_d", b.d, "ACI 318-19 Eq. (5.3.1b) to (e)");
    add("f_d_min", b.d_min_f, "ACI 318-19 Eq. (5.3.1f) and (g)");
    let shakes = quake || (!cant && (seismic || inertia));
    if live {
        add("f_l", b.l, "ACI 318-19 Eq. (5.3.1b)");
        if lr || snow_on || wind || shakes {
            add("f_l_with", b.l_with, "ACI 318-19 Eq. (5.3.1c) to (e)");
        }
    }
    if lr {
        add("f_lr", b.lr, "ACI 318-19 Eq. (5.3.1c)");
        add("f_lr_with", b.lr_with, "ACI 318-19 Eq. (5.3.1b) and (d)");
    }
    if snow_on {
        add("asd_s", service_snow(&bare), &format!("{} 2.4.1, snow leading", snow(&bare).edition));
        let n = snow(&bare);
        let from = format!("{} 2.3", n.edition);
        add("f_s", n.primary, &from);
        add("f_s_l", n.with_live, &from);
        if wind {
            add("f_s_w", n.with_wind, &from);
        }
        if shakes {
            add("f_s_e", n.seismic, &from);
        }
    }
    if wind {
        add("f_w", b.w, "ACI 318-19 Eq. (5.3.1d) and (f)");
        if lr || snow_on {
            add("f_w_with", b.w_with, "ACI 318-19 Eq. (5.3.1c)");
        }
    }
    if shakes {
        add("f_e", b.e, "ACI 318-19 Eq. (5.3.1e) and (g)");
    }

    // Concrete.
    add("phi_t", b.phi_t, "ACI 318-19 Table 21.2.2, tension-controlled");
    add("phi_c", b.phi_c, "ACI 318-19 Table 21.2.2, compression-controlled");
    add("phi_v", b.phi_v, "ACI 318-19 Table 21.2.1");
    if !cant {
        add("phi_p", b.phi_p, "ACI 318-19 Table 21.2.1: the footing's soil side has no top bars");
    }
    add("beta1", b.beta1, "ACI 318-19 Table 22.2.2.4.3, from f′c");
    add("block", b.block, "ACI 318-19 22.2.2.4.1");
    add("ecu", b.ecu, "ACI 318-19 22.2.2.1");
    add("lambda", b.lambda, "ACI 318-19 19.2.4: normalweight concrete");
    let d = if cant || cantilever::single(i) { w.thickness - cantilever::soil_layer_pos(i) } else { w.thickness - w.cover_inside - w.vert_inside.bar.dia() / 2.0 };
    add("lambda_s", lambda_s(&bare, d), "ACI 318-19 22.5.5.1.3, from d");
    add("es", b.es, "ACI 318-19 20.2.2.2");
    add("ec", b.ec, "ACI 318-19 19.2.2.1(b), 57,000√f′c");
    add("fr", Vals::of(&one(|o| o.fr = None)).fr, "ACI 318-19 19.2.3.1, 7.5λ√f′c");
    add("phi_k", b.phi_k, if cant { "ACI 318-19 6.6.4.6.2" } else { "ACI 318-19 11.8.3.1(d)" });
    if cant {
        add("k_stem", b.k_stem, "practice: fixed at the footing, free at the top (2.0 in theory)");
        add("bdns", b.bdns, "ACI 318-19 6.6.4.4.4: earth pressure is sustained");
    } else {
        add("bdns", b.bdns, "ACI 318-19 6.6.4.4.4: earth pressure is sustained");
        add("p_lim", b.p_lim, "ACI 318-19 11.8.1.1(d)");
        add("deflection", b.deflection, "ACI 318-19 11.8.1.1(e)");
    }

    // Minimums and detailing.
    add("rho_v", rho_v(&bare), if cant && !cantilever::balanced(i) { "ACI 318-19 7.6.1.1" } else { "ACI 318-19 Table 11.6.1" });
    add("rho_h", rho_h(&bare, w.horiz.bar), "ACI 318-19 Table 11.6.1");
    add("rho_f", rho_f(&bare), "ACI 318-19 7.6.1.1");
    add("rho_long", b.rho_long, "ACI 318-19 24.4.3.2");
    add("s_wall", s_wall(&bare), "ACI 318-19 7.7.2.3 and 11.7.2.1: 3h or 18 in.");
    if cant {
        add("s_ftg", s_ftg(&bare), "ACI 318-19 7.7.2.3: 3h or 18 in.");
        add("fs_share", cantilever::soil_crack_stress(&bare) / w.fy, "ACI 318-19 24.3.2.1: from the service moment, not above ⅔ of fy");
    }
    add("h_min", b.h_min, if cant { "practice: room for the dowels" } else { "ACI 318-19 11.3.1.1" });
    add("b_min", b.b_min, "practice");
    add("proj_min", b.proj_min, "practice");
    add("hf_min", b.hf_min, "practice");
    add("d_min", b.d_min, "ACI 318-19 13.3.1.2");
    add("cover_ground", b.cover_ground, "ACI 318-19 Table 20.5.1.3.1, cast against earth");
    add("cover_face", cantilever::exposed_cover(w.vert_outside.bar), "ACI 318-19 Table 20.5.1.3.1, formed, from the bar size");
    let hooked = if cant { w.vert_outside } else { w.base_bars.unwrap_or(w.vert_outside) };
    if cant || fixed {
        add("ldh", cantilever::hook_for(&one(|o| o.ldh = None), hooked).ldh, "ACI 318-19 25.4.3.1");
    }
    if cant || (fixed && w.base_bars.is_some()) {
        let c = if cant {
            let p = cantilever::soil_layer_pos(i);
            p.min(w.thickness - p)
        } else {
            w.cover_outside + hooked.bar.dia() / 2.0
        };
        add("ld", straight(&one(|o| o.ld = None), hooked, c).0, "ACI 318-19 25.4.2.4");
    }
    if cant {
        add("lap", b.lap, "ACI 318-19 25.5.2.1, Class B");
    }
    out
}

/// The engineer's values this wall uses, beside the calculator's.
pub(crate) fn replaced(i: &Inputs) -> Vec<Replaced> {
    if i.own.is_blank() {
        return Vec::new();
    }
    i.own.replaced(&assumed(i)).into_iter().filter(|r| r.was.is_some()).collect()
}

/// Values typed that have no part in this wall, by label.
pub(crate) fn unused(i: &Inputs) -> Vec<&'static str> {
    if i.own.is_blank() {
        return Vec::new();
    }
    let used = assumed(i);
    OwnValues::FIELDS.iter().filter(|(n, ..)| i.own.get(n).is_some() && !used.iter().any(|a| a.name == *n)).map(|f| f.3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{Results, analyze};
    use crate::design::check_yours;
    use crate::inputs::{LoadLine, LoadPlace, SeismicMethod};

    fn set(i: &Inputs, name: &str, v: f64) -> Inputs {
        let mut t = i.clone();
        *t.own.slot(name).expect("a field") = Some(v);
        t
    }

    /// A cantilever wall with every kind of load, its passive resistance
    /// counted, and the inertia of an earthquake.
    fn yard(slab: bool) -> Inputs {
        let mut i = Inputs::cantilever_example();
        i.cant.passive = true;
        i.cant.slab = slab;
        i.cant.toe_soil = 1.0;
        i.cant.slope = 10.0;
        i.cant.wind_top = 400.0;
        i.cant.seismic_top = 300.0;
        i.soil.seismic = SeismicMethod::MononobeOkabe;
        i.soil.kh = 0.15;
        i.soil.inertia = true;
        for (title, kind) in [("Dead", LoadKind::Dead), ("Live", LoadKind::Live), ("Roof", LoadKind::RoofLive), ("Snow", LoadKind::Snow)] {
            i.loads.lines.push(LoadLine::new(title, kind, LoadPlace::WallTop, 700.0));
        }
        i.cant.top_ecc = 2.0;
        check_yours(&i.with_optimized_sizes()).inputs
    }

    fn basement(base: BaseFixity) -> Inputs {
        let mut i = Inputs::default();
        i.wall.base = base;
        i.footing.gross_bearing = true;
        i.soil.seismic = SeismicMethod::Wood;
        i.soil.kh = 0.1;
        i.soil.inertia = true;
        for (title, kind) in [("Dead", LoadKind::Dead), ("Live", LoadKind::Live), ("Roof", LoadKind::RoofLive), ("Snow", LoadKind::Snow)] {
            i.loads.lines.push(LoadLine::new(title, kind, LoadPlace::WallTop, 700.0));
        }
        check_yours(&i.with_optimized_sizes()).inputs
    }

    fn walls() -> Vec<Inputs> {
        let plain = check_yours(&Inputs::cantilever_example().with_optimized_sizes()).inputs;
        let mut both = Inputs::both_sides_example();
        both.cant.toe_soil = 1.5;
        let both = both.with_optimized_sizes();
        vec![yard(false), yard(true), basement(BaseFixity::Pinned), basement(BaseFixity::Fixed), plain, both]
    }

    /// The checks of a sheet, its own-values step aside: title, ratio, pass,
    /// and the numbers it prints.
    fn checks(r: &Results) -> Vec<(String, f64, bool, String)> {
        assert!(!r.steps.is_empty(), "{:?}", r.warnings);
        r.steps
            .iter()
            .filter(|s| s.title != ses_calc::own::OWN_STEP)
            .map(|s| {
                let c = s.check.as_ref();
                (s.title.clone(), c.and_then(|c| c.ratio).unwrap_or(0.0), c.is_none_or(|c| c.ok), s.result.split(" is used").next().unwrap_or("").to_string())
            })
            .collect()
    }

    #[test]
    fn typing_the_calculators_own_value_changes_nothing() {
        for i in walls() {
            let base = checks(&analyze(&i));
            for a in assumed(&i) {
                // One size factor for two depths, and one cover for two bar sizes.
                if i.wall.base == BaseFixity::Fixed && a.name == "lambda_s" {
                    continue;
                }
                let r = checks(&analyze(&set(&i, a.name, a.value)));
                assert_eq!(r.len(), base.len(), "{}", a.name);
                for (x, y) in r.iter().zip(&base) {
                    assert!((x.1 - y.1).abs() < 1e-9 || x.1 == y.1, "{}: {} {} against {}", a.name, x.0, x.1, y.1);
                    assert_eq!(x.2, y.2, "{}: {}", a.name, x.0);
                }
            }
        }
    }

    #[test]
    fn every_value_reaches_a_check() {
        let mut seen: Vec<&str> = Vec::new();
        for i in walls() {
            let base = checks(&analyze(&i));
            for a in assumed(&i) {
                for f in [0.02, 0.4, 0.8, 1.25, 3.0] {
                    let t = set(&i, a.name, a.value * f);
                    if refuse(&t.own).is_err() {
                        continue;
                    }
                    let r = checks(&analyze(&t));
                    // A check moves, or a printed result: the lap has no
                    // check, and a load factor may only move a combination
                    // that does not govern, listed in the notes.
                    let listed = |t: &Inputs| analyze(t).steps.into_iter().filter(|s| s.title.starts_with("Factored")).map(|s| s.note + &s.subst).collect::<String>();
                    if a.name.starts_with("f_") && listed(&t) != listed(&i) {
                        seen.push(a.name);
                        break;
                    }
                    if r.iter().zip(&base).any(|(x, y)| (x.1 - y.1).abs() > 1e-9 || x.2 != y.2 || (matches!(a.name, "lap" | "ld" | "fr") && x.3 != y.3)) {
                        seen.push(a.name);
                        break;
                    }
                }
            }
        }
        let still: Vec<&str> = OwnValues::FIELDS.iter().map(|f| f.0).filter(|n| !seen.contains(n)).collect();
        assert!(still.is_empty(), "these move nothing: {still:?}");
    }

    #[test]
    fn a_value_set_is_on_the_record_and_a_bad_one_is_refused() {
        let mut i = set(&yard(false), "phi_v", 0.6);
        i.own.why = "office rule for tall walls".into();
        let r = analyze(&i);
        assert!(r.steps.iter().any(|s| s.title == ses_calc::own::OWN_STEP && s.result.contains("0.6") && s.result.contains("office rule")));
        assert!(r.warnings.iter().any(|w| w.contains("office rule for tall walls")));
        for (name, v) in [("phi_v", 0.0), ("fs_passive", -1.0), ("arm", 0.8), ("e_div", 2.0), ("phi_c", 0.95), ("half", 1.5), ("k", f64::NAN)] {
            let bad = set(&i, name, v);
            assert!(refuse(&bad.own).is_err(), "{name} = {v}");
            assert!(analyze(&bad).steps.is_empty() && !check_yours(&bad).ok, "{name} = {v}");
        }
        // The deflection limit is the basement wall's.
        let r = analyze(&set(&i, "deflection", 360.0));
        assert!(r.warnings.iter().any(|w| w.starts_with("Not used in this wall") && w.contains("Deflection limit")), "{:?}", r.warnings);
    }

    /// The designer holds to the engineer's minimums too.
    #[test]
    fn the_designer_follows_the_engineers_values() {
        let i = Inputs::cantilever_example();
        let free = crate::design::optimize(&i);
        let held = crate::design::optimize(&set(&i, "hf_min", 20.0));
        assert!(free.ok && held.ok, "{} / {}", free.message, held.message);
        assert!(free.inputs.footing.thickness < 20.0 && held.inputs.footing.thickness >= 20.0);
        assert!(!crate::analyze(&set(&free.inputs, "hf_min", 20.0)).all_ok);
    }

    /// The report's seismic pressure needs no k_h beside it.
    #[test]
    fn a_report_pressure_stands_on_its_own() {
        let mut i = Inputs::cantilever_example();
        i.soil.seismic = SeismicMethod::ReportUniform;
        i.soil.seismic_psf = 100.0;
        i.soil.kh = 0.0;
        let s = crate::design::optimize(&i);
        assert!(s.ok, "{}", s.message);
        assert!(analyze(&s.inputs).steps.iter().any(|s| s.note.contains("1.0E")), "the strength combinations carry it");
    }

    #[test]
    fn words_follow_the_numbers() {
        assert_eq!(say("P_c with k = 2.1, 0.75 P_c", &[("2.1", 2.0), ("0.75", 0.75)]), "P_c with k = 2, 0.75 P_c");
        assert_eq!(say("d ≥ 6 in. ; 16 and 6.5 stay", &[("6", 5.0)]), "d ≥ 5 in. ; 16 and 6.5 stay");
        assert_eq!(say("0.9H, 0.9 M", &[("0.9", 0.0)]), "0H, 0 M");
    }
}
