//! Nails, wood screws, lag screws and bolts by NDS 2024 Chapters 11 and 12.
//!
//! Lateral value: the yield limit equations of Table 12.3.1A with the
//! reduction terms of Table 12.3.1B, dowel bearing from specific gravity and
//! the angle to grain (Hankinson), and the bearing length less half the
//! tapered tip (12.3.5), as the AWC worked examples take it. Every factor of
//! Table 11.3.1 that a house joint meets is applied: CD, CM, Ct, Cg, CΔ,
//! Ceg, Ctn. The diaphragm factor Cdi is not (the safe side).

use serde::{Deserialize, Serialize};

use super::own::OwnValues;
use super::{ConnectionInput, Fastener, Layout, Main, Moisture, Side, Temperature};
use crate::shear_transfer::{fe_small, fyb};

/// A nail as NDS Appendix L, Table L4 ? lists it: diameter, length, head, in.
const NAILS: [(&str, f64, f64, f64); 15] = [
    ("6d common", 0.113, 2.0, 0.266),
    ("8d common", 0.131, 2.5, 0.281),
    ("10d common", 0.148, 3.0, 0.312),
    ("12d common", 0.148, 3.25, 0.312),
    ("16d common", 0.162, 3.5, 0.344),
    ("20d common", 0.192, 4.0, 0.406),
    ("8d box", 0.113, 2.5, 0.297),
    ("10d box", 0.128, 3.0, 0.312),
    ("16d box", 0.135, 3.5, 0.344),
    ("8d sinker", 0.113, 2.375, 0.266),
    ("10d sinker", 0.120, 2.875, 0.281),
    ("12d sinker", 0.135, 3.125, 0.312),
    ("16d sinker", 0.148, 3.25, 0.344),
    ("0.131 x 3 gun", 0.131, 3.0, 0.281),
    ("0.131 x 3 1/4 gun", 0.131, 3.25, 0.281),
];

/// Wood screws, Table L3 ?: number, diameter, root diameter, in.
const SCREWS: [(&str, f64, f64); 5] = [("#8", 0.164, 0.131), ("#9", 0.177, 0.142), ("#10", 0.190, 0.152), ("#12", 0.216, 0.171), ("#14", 0.242, 0.196)];

/// Lag screws, Table L2 ?: size, diameter, root diameter, tapered tip, Fyb.
const LAGS: [(&str, f64, f64, f64, f64); 6] = [
    ("1/4", 0.25, 0.173, 5.0 / 32.0, 70_000.0),
    ("5/16", 0.3125, 0.227, 3.0 / 16.0, 60_000.0),
    ("3/8", 0.375, 0.265, 7.0 / 32.0, 45_000.0),
    ("1/2", 0.5, 0.371, 5.0 / 16.0, 45_000.0),
    ("5/8", 0.625, 0.471, 13.0 / 32.0, 45_000.0),
    ("3/4", 0.75, 0.579, 0.5, 45_000.0),
];

const BOLTS: [(&str, f64); 5] = [("1/2", 0.5), ("5/8", 0.625), ("3/4", 0.75), ("7/8", 0.875), ("1", 1.0)];

pub fn sizes(kind: Fastener) -> Vec<&'static str> {
    match kind {
        Fastener::Nail => NAILS.iter().map(|n| n.0).collect(),
        Fastener::WoodScrew => SCREWS.iter().map(|n| n.0).collect(),
        Fastener::Lag => LAGS.iter().map(|n| n.0).collect(),
        Fastener::Bolt => BOLTS.iter().map(|n| n.0).collect(),
    }
}

/// The size on the sheet for the fastener picked.
pub fn size(i: &ConnectionInput) -> &str {
    match i.fastener {
        Fastener::Nail => &i.nail,
        Fastener::WoodScrew => &i.screw,
        Fastener::Lag => &i.lag,
        Fastener::Bolt => &i.bolt,
    }
}

/// The sheet with another fastener on it. A size of the same kind keeps the
/// screw's length; another kind of screw takes 4 in lags or 3 in screws.
pub fn with_size(i: &ConnectionInput, kind: Fastener, size: &str) -> ConnectionInput {
    let mut o = ConnectionInput { fastener: kind, ..i.clone() };
    match kind {
        Fastener::Nail => o.nail = size.into(),
        Fastener::WoodScrew => o.screw = size.into(),
        Fastener::Lag => o.lag = size.into(),
        Fastener::Bolt => o.bolt = size.into(),
    }
    if kind != i.fastener {
        match kind {
            Fastener::WoodScrew => o.length_in = 3.0,
            Fastener::Lag => o.length_in = 4.0,
            _ => {}
        }
        // Only what the kind can take.
        o.toe_nail = i.toe_nail && kind == Fastener::Nail;
        o.double_shear = i.double_shear && kind == Fastener::Bolt;
    }
    o
}

struct Dowel {
    d: f64,
    /// Root diameter of a threaded one; `d` otherwise.
    dr: f64,
    len: f64,
    tip: f64,
    head: f64,
    fyb: f64,
}

fn dowel(i: &ConnectionInput) -> Result<Dowel, String> {
    let name = size(i).trim();
    let missing = || format!("\"{name}\" is not a size of {} on this sheet", i.fastener.label().to_lowercase());
    Ok(match i.fastener {
        Fastener::Nail => {
            let n = NAILS.iter().find(|n| n.0 == name).ok_or_else(missing)?;
            Dowel { d: n.1, dr: n.1, len: n.2, tip: 2.0 * n.1, head: n.3, fyb: fyb(n.1) }
        }
        Fastener::WoodScrew => {
            let n = SCREWS.iter().find(|n| n.0 == name).ok_or_else(missing)?;
            Dowel { d: n.1, dr: n.2, len: i.length_in, tip: 2.0 * n.1, head: 0.0, fyb: fyb(n.1) }
        }
        Fastener::Lag => {
            let n = LAGS.iter().find(|n| n.0 == name).ok_or_else(missing)?;
            Dowel { d: n.1, dr: n.2, len: i.length_in, tip: n.3, head: 0.0, fyb: n.4 }
        }
        Fastener::Bolt => {
            let n = BOLTS.iter().find(|n| n.0 == name).ok_or_else(missing)?;
            Dowel { d: n.1, dr: n.1, len: 0.0, tip: 0.0, head: 0.0, fyb: 45_000.0 }
        }
    })
}

/// `10d common (0.148 x 3) nails`, `3/8 x 4 lag screws`, `5/8 bolts`.
pub fn size_label(i: &ConnectionInput) -> String {
    let s = size(i);
    match i.fastener {
        Fastener::Nail => match NAILS.iter().find(|n| n.0 == s) {
            Some(n) if !s.contains('x') => format!("{s} ({} x {}) nails", n.1, n.2),
            _ => format!("{s} nails"),
        },
        Fastener::WoodScrew => format!("{s} x {} wood screws", i.length_in),
        Fastener::Lag => format!("{s} x {} lag screws", i.length_in),
        Fastener::Bolt => format!("{s} in bolts"),
    }
}

/// A spacing or distance against the least and the full value of NDS
/// 12.5.1; `factor` is its CΔ.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Distance {
    pub name: String,
    pub have: f64,
    pub least: f64,
    pub full: f64,
    pub factor: f64,
    pub table: String,
}

/// One fastener worked out, and the group's factors.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FastenerCalc {
    pub label: String,
    /// Fasteners sharing the force.
    pub n: f64,
    pub per_row: f64,
    pub rows: f64,
    pub d: f64,
    pub dr: f64,
    pub len: f64,
    pub fyb: f64,
    pub g_main: f64,
    pub g_side: f64,
    pub fem: f64,
    pub fes: f64,
    /// Largest angle to grain in either member, degrees, and Kθ.
    pub theta: f64,
    pub k_theta: f64,
    /// Penetration into the main member, the least allowed (0 for a bolt),
    /// the tapered tip, and the bearing lengths, in.
    pub p: f64,
    pub p_min: f64,
    pub tip: f64,
    pub ls: f64,
    pub lm: f64,
    pub double: bool,
    /// Reduction terms: modes I, II, and III with IV.
    pub rd: [f64; 3],
    pub re: f64,
    pub rt: f64,
    pub k1: f64,
    pub k2: f64,
    pub k3: f64,
    pub modes: Vec<(String, f64)>,
    pub z: f64,
    pub governs: String,
    pub cm: f64,
    pub ct: f64,
    pub cg: f64,
    pub c_delta: f64,
    pub ceg: f64,
    pub ctn: f64,
    pub other: f64,
    /// Group action: γ, EA of each member, u and m. Zero where Cg is 1.
    pub gamma: f64,
    pub ea_main: f64,
    pub ea_side: f64,
    pub u: f64,
    pub m: f64,
    pub distances: Vec<Distance>,
    /// Z with every factor but CD, lb.
    pub z_all: f64,
    /// Withdrawal, lb/in, the length it acts on, its factors, and W·p with
    /// every factor but CD. Zero where it may not be loaded that way.
    pub w: f64,
    pub pt: f64,
    pub cm_w: f64,
    pub ceg_w: f64,
    pub ctn_w: f64,
    pub w_all: f64,
    pub no_pull: String,
    /// Head pull-through of a round nail head, lb, and with every factor
    /// but CD; zero where it does not apply.
    pub head_d: f64,
    pub head: f64,
    pub head_all: f64,
    /// A lag screw takes both loads by NDS 12.4.1, the rest by 12.4.2.
    pub lag: bool,
}

impl FastenerCalc {
    /// The least of withdrawal and head pull-through, one fastener, no CD.
    pub fn pull_all(&self) -> f64 {
        if self.head_all > 0.0 { self.w_all.min(self.head_all) } else { self.w_all }
    }

    /// Lateral `v` and pull `t` on the whole joint together: demand over
    /// capacity (NDS 12.4).
    pub fn together(&self, v: f64, t: f64, cd: f64) -> f64 {
        let (z, w) = (self.n * cd * self.z_all, self.n * cd * self.w_all);
        if z <= 0.0 || w <= 0.0 {
            return 99.0;
        }
        if self.lag {
            let r = v.hypot(t);
            let (cos, sin) = (v / r, t / r);
            r / (w * z / (w * cos * cos + z * sin * sin))
        } else {
            t / w + v / z
        }
    }
}

fn hankinson(par: f64, perp: f64, deg: f64) -> f64 {
    let (s, c) = deg.to_radians().sin_cos();
    par * perp / (par * s * s + perp * c * c)
}

/// Dowel bearing strength of wood, psi (Table 12.3.3), at `deg` to the grain.
pub fn fe_wood(g: f64, d: f64, deg: f64) -> f64 {
    if d < 0.25 { fe_small(g) } else { hankinson(11_200.0 * g, 6_100.0 * g.powf(1.45) / d.sqrt(), deg) }
}

/// Steel sheet's, psi: ASTM A653 Grade 33 (12.3.3 notes ?).
pub const FE_STEEL: f64 = 61_850.0;
/// Concrete's, psi, f'c of 2,500 psi or more (Table 12E notes ?).
pub const FE_CONCRETE: f64 = 7_500.0;

/// What the yield limit equations read.
#[derive(Debug, Clone, Copy)]
pub struct Yield {
    pub d: f64,
    pub ls: f64,
    pub lm: f64,
    pub fes: f64,
    pub fem: f64,
    pub fyb: f64,
    pub rd: [f64; 3],
    pub double: bool,
}

/// (k1, k2, k3) and each mode's value, lb (Table 12.3.1A).
pub fn yield_modes(y: &Yield) -> ([f64; 3], Vec<(String, f64)>) {
    let Yield { d, ls, lm, fes, fem, fyb, rd, double } = *y;
    let (re, rt) = (fem / fes, lm / ls);
    let k1 = ((re + 2.0 * re * re * (1.0 + rt + rt * rt) + rt * rt * re.powi(3)).sqrt() - re * (1.0 + rt)) / (1.0 + re);
    let k2 = -1.0 + (2.0 * (1.0 + re) + 2.0 * fyb * (1.0 + 2.0 * re) * d * d / (3.0 * fem * lm * lm)).sqrt();
    let k3 = -1.0 + (2.0 * (1.0 + re) / re + 2.0 * fyb * (2.0 + re) * d * d / (3.0 * fem * ls * ls)).sqrt();
    let two = if double { 2.0 } else { 1.0 };
    let mut out = vec![("Im".to_string(), d * lm * fem / rd[0]), ("Is".to_string(), two * d * ls * fes / rd[0])];
    if !double {
        out.push(("II".to_string(), k1 * d * ls * fes / rd[1]));
        out.push(("IIIm".to_string(), k2 * d * lm * fem / ((1.0 + 2.0 * re) * rd[2])));
    }
    out.push(("IIIs".to_string(), two * k3 * d * ls * fem / ((2.0 + re) * rd[2])));
    out.push(("IV".to_string(), two * d * d / rd[2] * (2.0 * fem * fyb / (3.0 * (1.0 + re))).sqrt()));
    ([k1, k2, k3], out)
}

/// Table 12.3.1B: (Kθ, Rd for modes I, II, III and IV).
pub fn reduction(d: f64, dr: f64, theta: f64) -> (f64, [f64; 3]) {
    let kd = if dr <= 0.17 { 2.2 } else { 10.0 * dr + 0.5 };
    let kt = 1.0 + 0.25 * theta / 90.0;
    if d < 0.25 {
        (kt, [kd; 3])
    } else if dr < 0.25 {
        (kt, [kd * kt; 3])
    } else {
        (kt, [4.0 * kt, 3.6 * kt, 3.2 * kt])
    }
}

/// Group action (Eq. 11.3-1): Cg of `n` in a row at `s`, with u and m.
pub fn group_action(n: f64, s: f64, gamma: f64, ea_m: f64, ea_s: f64) -> (f64, f64, f64) {
    let r = (ea_m / ea_s).min(ea_s / ea_m);
    let u = 1.0 + gamma * s / 2.0 * (1.0 / ea_m + 1.0 / ea_s);
    let m = u - (u * u - 1.0).sqrt();
    let cg = m * (1.0 - m.powf(2.0 * n)) / (n * ((1.0 + r * m.powf(n)) * (1.0 + m) - 1.0 + m.powf(2.0 * n))) * (1.0 + r) / (1.0 - m);
    (cg, u, m)
}

fn moisture(i: &ConnectionInput, d: f64) -> (f64, f64) {
    let one_row = i.rows <= 1.0 && (i.per_row <= 1.0 || (i.main_angle < 45.0 && i.side_angle < 45.0));
    let lateral = match i.moisture {
        Moisture::Dry => 1.0,
        Moisture::Wet => 0.7,
        Moisture::Dried if d < 0.25 => 0.7,
        Moisture::Dried if one_row => 1.0,
        Moisture::Dried => 0.4,
    };
    let withdrawal = match (i.moisture, i.fastener) {
        (Moisture::Dry, _) => 1.0,
        // A nail loosens as the wood around it wets and dries.
        (_, Fastener::Nail) => 0.25,
        (Moisture::Dried, _) => 1.0,
        (Moisture::Wet, _) => 0.7,
    };
    (lateral, withdrawal)
}

fn temperature(i: &ConnectionInput) -> f64 {
    let wet = i.moisture == Moisture::Wet;
    match i.temperature {
        Temperature::To100 => 1.0,
        Temperature::To125 => if wet { 0.7 } else { 0.8 },
        Temperature::To150 => if wet { 0.5 } else { 0.7 },
    }
}

/// End, edge, in-row and row-to-row distances of a dowel 1/4 in or more
/// (12.5.1). The larger demand of the wood members is taken.
fn distances(i: &ConnectionInput, d: f64, ld: f64) -> Vec<Distance> {
    let mut angles = Vec::new();
    if i.main == Main::Wood {
        angles.push(i.main_angle);
    }
    if i.side != Side::Steel {
        angles.push(i.side_angle);
    }
    let along = angles.iter().any(|a| *a < 45.0);
    let across = angles.iter().any(|a| *a >= 45.0);
    let mut out = Vec::new();
    let mut add = |name: &str, have: f64, least: f64, full: f64, table: &str| {
        let factor = if have >= full - 1e-9 { 1.0 } else { have / full };
        out.push(Distance { name: name.into(), have, least, full, factor, table: table.into() });
    };
    let (least, full) = if along && i.toward_end { (3.5, 7.0) } else { (2.0, 4.0) };
    add("End distance", i.end_in, least * d, full * d, "Table 12.5.1A");
    if i.layout == Layout::Line || i.per_row > 1.0 {
        add("Spacing in a row", i.spacing_in, 3.0 * d, 4.0 * d, "Table 12.5.1B");
    }
    // Only a least value: closer is not allowed, further earns nothing.
    let mut edge: f64 = 1.5;
    if ld > 6.0 && i.rows > 1.0 && along {
        edge = edge.max(i.row_spacing_in / 2.0 / d);
    }
    if across && i.toward_edge {
        edge = 4.0;
    }
    add("Edge distance", i.edge_in, edge * d, edge * d, "Table 12.5.1C");
    if i.rows > 1.0 {
        let mut row = 1.5 * d;
        if across {
            row = row.max(if ld <= 2.0 {
                2.5 * d
            } else if ld < 6.0 {
                (5.0 * ld * d + 10.0 * d) / 8.0
            } else {
                5.0 * d
            });
        }
        add("Spacing between rows", i.row_spacing_in, row, row, "Table 12.5.1D");
    }
    out
}

/// E·A of a wood member for group action: across the grain its width is the
/// fastener group's (11.3.6).
fn ea(e: f64, t: f64, w: f64, angle: f64, i: &ConnectionInput, d: f64) -> f64 {
    let across = if i.rows > 1.0 { (i.rows - 1.0) * i.row_spacing_in } else { 4.0 * d };
    e * t * if angle >= 45.0 { across.min(w) } else { w }
}

fn positive(v: f64, what: &str) -> Result<f64, String> {
    if v > 0.0 && v.is_finite() { Ok(v) } else { Err(format!("{what} must be more than zero")) }
}

/// Everything about the fastener on the sheet but the forces.
pub fn fastener(i: &ConnectionInput) -> Result<FastenerCalc, String> {
    let own: OwnValues = i.own_now();
    let w = dowel(i)?;
    let (d, dr) = (w.d, w.dr);
    let small = d < 0.25;
    let screw = matches!(i.fastener, Fastener::WoodScrew | Fastener::Lag);
    if screw {
        positive(i.length_in, "The screw's length")?;
    }
    if i.toe_nail && i.fastener != Fastener::Nail {
        return Err("Only nails are toe-nailed on this sheet".into());
    }
    if i.toe_nail && i.side != Side::Wood {
        return Err("A toe-nail needs a wood side member".into());
    }
    if i.main == Main::Concrete && i.fastener != Fastener::Bolt {
        return Err("Into concrete, pick a bolt (the anchor through a sill plate)".into());
    }
    if !small && matches!(i.side, Side::Osb | Side::Plywood) {
        return Err("This sheet takes panels with nails and wood screws only".into());
    }
    if i.double_shear && i.fastener != Fastener::Bolt {
        return Err("Double shear is for bolts on this sheet".into());
    }
    let n = match i.layout {
        Layout::Group => positive(i.rows, "The number of rows")?.round().max(1.0) * positive(i.per_row, "The number in a row")?.round().max(1.0),
        Layout::Line => positive(i.rows, "The number of rows")?.round().max(1.0) * positive(i.run_ft, "The length of the run")? * 12.0 / positive(i.spacing_in, "The spacing")?,
    };
    let main_t = positive(i.main_t_in, "The main member's thickness")?;
    let g_main = crate::lumber::values(i.species, crate::Grade::No2).g;
    let g_side = match i.side {
        Side::Wood | Side::Steel => crate::lumber::values(i.side_species, crate::Grade::No2).g,
        // Table 12.3.3B ?: OSB 0.50; other rated plywood 0.42.
        Side::Osb => 0.50,
        Side::Plywood => 0.42,
    };

    // Bearing lengths (12.3.5).
    let (ls, p) = if i.toe_nail {
        // Driven at 30° to the member's face, a third of its length up.
        (w.len / 3.0, w.len * 30f64.to_radians().cos() - w.len / 3.0)
    } else {
        let ls = positive(i.side_t_in, "The side member's thickness")?;
        (ls, if i.fastener == Fastener::Bolt { main_t } else { w.len - ls })
    };
    let through = p > main_t + 1e-9;
    let lm = if i.fastener == Fastener::Bolt || through {
        main_t
    } else {
        p - w.tip / 2.0
    };
    if lm <= 0.0 {
        return Err(format!("{} do not reach the main member through {ls} in", size_label(i)));
    }
    let p_min = match i.fastener {
        Fastener::Nail | Fastener::WoodScrew => 6.0 * d,
        Fastener::Lag => 4.0 * d,
        Fastener::Bolt => 0.0,
    };
    // A lag's tip does not count toward its 4D.
    let p_have = if i.fastener == Fastener::Lag && !through { p - w.tip } else { p.min(main_t) };

    // Dowel bearing and yield.
    let main_angle = if i.main == Main::Concrete {
        0.0
    } else if i.end_grain && !small {
        // The point runs along the grain, so it always bears across it.
        90.0
    } else {
        i.main_angle.clamp(0.0, 90.0)
    };
    let side_angle = if i.side == Side::Steel { 0.0 } else { i.side_angle.clamp(0.0, 90.0) };
    let theta = if small { 0.0 } else { main_angle.max(side_angle) };
    let fem = own.fem.unwrap_or(if i.main == Main::Concrete {
        FE_CONCRETE
    } else {
        fe_wood(g_main, d, main_angle)
    });
    let fes = own.fes.unwrap_or(if i.side == Side::Steel { FE_STEEL } else { fe_wood(g_side, d, side_angle) });
    let fyb = own.fyb.unwrap_or(w.fyb);
    for (v, what) in [(fem, "Fem"), (fes, "Fes"), (fyb, "Fyb")] {
        positive(v, what)?;
    }
    let (k_theta, rd) = reduction(d, dr, theta);
    let ([k1, k2, k3], modes) = yield_modes(&Yield { d: dr, ls, lm, fes, fem, fyb, rd, double: i.double_shear });
    let (governs, z) = modes.iter().min_by(|a, b| a.1.total_cmp(&b.1)).cloned().unwrap_or_default();

    // Factors (Table 11.3.1).
    let (cm, cm_w) = moisture(i, d);
    let ct = own.ct.unwrap_or(temperature(i));
    let (cm, cm_w) = (own.cm.unwrap_or(cm), own.cm_w.unwrap_or(cm_w));
    let ceg = if i.end_grain { 0.67 } else { 1.0 };
    let ctn = if i.toe_nail { 0.83 } else { 1.0 };
    let other = own.other.unwrap_or(1.0);
    let mut c = FastenerCalc::default();
    let mut cg = 1.0;
    if !small && i.layout == Layout::Group && i.per_row.round() > 1.0 {
        let (em, es) = (crate::lumber::values(i.species, crate::Grade::No2).e, crate::lumber::values(i.side_species, crate::Grade::No2).e);
        c.ea_main = if i.main == Main::Concrete { 3_000_000.0 * main_t * positive(i.main_w_in, "The main member's width")? } else { ea(em, main_t, positive(i.main_w_in, "The main member's width")?, main_angle, i, d) };
        let sides = if i.double_shear { 2.0 } else { 1.0 };
        c.ea_side = sides
            * match i.side {
                Side::Steel => 29_000_000.0 * ls * positive(i.side_w_in, "The side member's width")?,
                _ => ea(es, ls, positive(i.side_w_in, "The side member's width")?, side_angle, i, d),
            };
        c.gamma = if i.side == Side::Steel { 270_000.0 } else { 180_000.0 } * d.powf(1.5);
        (cg, c.u, c.m) = group_action(i.per_row.round(), positive(i.spacing_in, "The spacing in a row")?, c.gamma, c.ea_main, c.ea_side);
    }
    let cg = own.cg.unwrap_or(cg);
    c.distances = if small { Vec::new() } else { distances(i, d, (lm / d).min(ls / d)) };
    let c_delta = own.c_delta.unwrap_or(c.distances.iter().map(|x| x.factor).fold(1.0, f64::min));

    // Withdrawal (12.2), toe-nails and end grain (12.5).
    let (reference, pt) = match i.fastener {
        Fastener::Nail => (1380.0 * g_main.powf(2.5) * d, if i.toe_nail { w.len - ls / 30f64.to_radians().cos() } else { p.min(main_t) }),
        Fastener::WoodScrew => (2850.0 * g_main * g_main * d, (2.0 / 3.0 * w.len).min(p).min(main_t)),
        // Thread length, tip left out.
        Fastener::Lag => (1800.0 * g_main.powf(1.5) * d.powf(0.75), (w.len / 2.0 + 0.5).min(6.0).min(p).min(main_t + w.tip) - w.tip),
        Fastener::Bolt => (0.0, 0.0),
    };
    c.no_pull = match i.fastener {
        Fastener::Bolt => "A bolt in tension is not checked on this sheet: size its washer on Fc⊥, and take the pull out here".into(),
        _ if i.end_grain && i.fastener != Fastener::Lag => "Nails and wood screws may not be loaded in withdrawal from end grain (NDS 12.5.2)".into(),
        _ => String::new(),
    };
    c.w = if c.no_pull.is_empty() { own.w.unwrap_or(reference) } else { 0.0 };
    c.pt = pt.max(0.0);
    c.ceg_w = if i.end_grain { 0.75 } else { 1.0 };
    c.ctn_w = if i.toe_nail { 0.67 } else { 1.0 };
    c.w_all = c.w * c.pt * cm_w * ct * c.ceg_w * c.ctn_w;
    if i.fastener == Fastener::Nail && !i.toe_nail && i.side != Side::Steel {
        // 12.2.5 ?: a thick side member stops at 2.5 head diameters.
        let (dh, t) = (w.head, ls);
        let pi = std::f64::consts::PI;
        c.head_d = dh;
        c.head = own.wh.unwrap_or(690.0 * pi * dh * g_side * g_side * t.min(2.5 * dh));
        c.head_all = c.head * cm * ct;
    }

    Ok(FastenerCalc {
        label: match i.layout {
            Layout::Group => format!("({}) {}", n, size_label(i)),
            Layout::Line => format!("{}{} at {} in", if i.rows > 1.0 { format!("({}) rows of ", i.rows) } else { String::new() }, size_label(i), i.spacing_in),
        },
        n,
        per_row: i.per_row.round().max(1.0),
        rows: i.rows.round().max(1.0),
        d,
        dr,
        len: w.len,
        fyb,
        g_main,
        g_side,
        fem,
        fes,
        theta,
        k_theta,
        p: p_have,
        p_min,
        tip: w.tip,
        ls,
        lm,
        double: i.double_shear,
        rd,
        re: fem / fes,
        rt: lm / ls,
        k1,
        k2,
        k3,
        modes,
        z,
        governs,
        cm,
        ct,
        cg,
        c_delta,
        ceg,
        ctn,
        other,
        z_all: z * cm * ct * cg * c_delta * ceg * ctn * other,
        cm_w,
        lag: i.fastener == Fastener::Lag,
        ..c
    })
}
