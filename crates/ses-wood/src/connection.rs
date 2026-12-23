//! Wood connections (NDS 2024, ASD; method `wood.connection`): one joint,
//! with the forces the other sheets hand it, sized and checked.
//!
//! Two families share one path. **Fasteners** (nails, wood screws, lag
//! screws, bolts) are worked out: yield limit equations, withdrawal, head
//! pull-through, the two together, group action and geometry
//! ([`fasteners`]). **Connectors** (hangers, strap ties, framing angles,
//! post bases, post caps) are the maker's tested loads, for a model that
//! fits the wood ([`hardware`]).
//!
//! Every ASD combination of the project's ASCE 7 edition is checked with its
//! own load duration, and each check keeps its worst.
//!
//! Not checked, and said on the sheet: tear-out and net section of the wood
//! at large fastener groups (NDS Appendix E), and bolts in tension.

use serde::{Deserialize, Serialize};
use ses_calc::loads::TypedLoad;
use ses_check::{CaseLoads, LoadCase, Step};

pub use crate::lumber::Species;
pub use crate::own::Temperature;

pub mod fasteners;
pub mod hardware;
pub mod own;
mod steps;

pub use fasteners::FastenerCalc;
pub use hardware::HardwareCalc;
pub use own::OwnValues;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Fasteners,
    Hanger,
    Strap,
    Angle,
    PostBase,
    PostCap,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Fasteners => "Fasteners",
            Kind::Hanger => "Hanger",
            Kind::Strap => "Strap tie",
            Kind::Angle => "Framing angle",
            Kind::PostBase => "Post base",
            Kind::PostCap => "Post cap",
        }
    }

    /// What each of the up to three demands on this kind is called.
    pub fn slots(self) -> &'static [&'static str] {
        match self {
            Kind::Fasteners => &["Lateral load", "Withdrawal"],
            Kind::Hanger => &["Download", "Uplift"],
            Kind::Strap => &["Tension"],
            Kind::Angle => &["Shear"],
            Kind::PostBase | Kind::PostCap => &["Download", "Uplift", "Lateral force"],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fastener {
    #[default]
    Nail,
    WoodScrew,
    Lag,
    Bolt,
}

impl Fastener {
    pub const ALL: [Fastener; 4] = [Fastener::Nail, Fastener::WoodScrew, Fastener::Lag, Fastener::Bolt];

    pub fn label(self) -> &'static str {
        match self {
            Fastener::Nail => "Nails",
            Fastener::WoodScrew => "Wood screws",
            Fastener::Lag => "Lag screws",
            Fastener::Bolt => "Bolts",
        }
    }
}

/// The member the fastener passes through first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Wood,
    Osb,
    Plywood,
    Steel,
}

/// The member that holds the point (or, in double shear, the middle one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Main {
    #[default]
    Wood,
    Concrete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// A counted group.
    #[default]
    Group,
    /// At a spacing along a run, like plate or edge nailing.
    Line,
}

/// Moisture of the wood when built and in service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moisture {
    #[default]
    Dry,
    /// Installed green, then dries.
    Dried,
    Wet,
}

/// Which way a framing angle is pushed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Not said: the lower of the two.
    #[default]
    Least,
    /// F1 or G in the maker's figure.
    First,
    /// F2 or H.
    Second,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectionInput {
    pub kind: Kind,
    /// The reaction handed down the force flow, by case (axial, down).
    pub loads: CaseLoads,
    /// The main force by case, lb: shear on fasteners and angles, download
    /// on hangers, bases and caps, tension on straps.
    pub forces: Vec<TypedLoad>,
    /// Pull along the fasteners, or uplift on a connector, by case, lb.
    pub pull: Vec<TypedLoad>,
    /// Sideways force on a post base or cap, strength level, lb.
    pub lateral_w_lb: f64,
    pub lateral_e_lb: f64,

    pub fastener: Fastener,
    pub nail: String,
    pub screw: String,
    pub lag: String,
    pub bolt: String,
    /// Length of a wood or lag screw, in. Nails carry their own.
    pub length_in: f64,
    pub layout: Layout,
    pub rows: f64,
    pub per_row: f64,
    pub spacing_in: f64,
    pub row_spacing_in: f64,
    pub end_in: f64,
    pub edge_in: f64,
    /// The force pushes the fastener toward the end of a member.
    pub toward_end: bool,
    /// The force pushes toward an edge.
    pub toward_edge: bool,
    pub run_ft: f64,
    pub double_shear: bool,

    pub main: Main,
    pub species: Species,
    pub main_t_in: f64,
    pub main_w_in: f64,
    /// Angle between the force and the grain, degrees.
    pub main_angle: f64,
    pub side: Side,
    pub side_species: Species,
    pub side_t_in: f64,
    pub side_w_in: f64,
    pub side_angle: f64,
    pub toe_nail: bool,
    pub end_grain: bool,
    pub moisture: Moisture,
    pub temperature: Temperature,

    /// The connector's model; blank picks the one with the least to spare.
    pub model: String,
    pub count: f64,
    /// The member held: joist or beam width, or the strapped lumber's
    /// thickness, in.
    pub member_b_in: f64,
    pub member_d_in: f64,
    pub i_joist: bool,
    /// Thickness of the member a hanger is nailed to, in.
    pub carrier_t_in: f64,
    pub direction: Direction,
    /// Post size: across the beam, then along it, in.
    pub post_b_in: f64,
    pub post_d_in: f64,
    pub beam_ends: bool,
    /// Bolts, not nails, through a base that takes either.
    pub base_bolts: bool,

    #[serde(skip_serializing_if = "OwnValues::is_blank")]
    pub own: OwnValues,
    /// ASCE 7 edition of the load combinations: the project's.
    pub asce7: String,
}

/// A row of forces typed in, by case.
pub fn typed(label: &str, cases: &[(&str, f64)]) -> TypedLoad {
    let mut t = TypedLoad::entered(label);
    for (c, v) in cases {
        t.set_amount(c, *v, "lb");
    }
    t
}

impl Default for ConnectionInput {
    /// A 2x ledger on a rim with three 10d common nails at each stud.
    fn default() -> Self {
        Self {
            kind: Kind::Fasteners,
            loads: CaseLoads::default(),
            forces: vec![typed("Force on the joint", &[("dead", 90.0), ("live", 240.0)])],
            pull: Vec::new(),
            lateral_w_lb: 0.0,
            lateral_e_lb: 0.0,
            fastener: Fastener::Nail,
            nail: "10d common".into(),
            screw: "#10".into(),
            lag: "3/8".into(),
            bolt: "5/8".into(),
            length_in: 4.0,
            layout: Layout::Group,
            rows: 1.0,
            per_row: 3.0,
            spacing_in: 3.0,
            row_spacing_in: 2.5,
            end_in: 5.0,
            edge_in: 2.5,
            toward_end: true,
            toward_edge: false,
            run_ft: 10.0,
            double_shear: false,
            main: Main::Wood,
            species: Species::DougFirLarch,
            main_t_in: 3.5,
            main_w_in: 5.5,
            main_angle: 0.0,
            side: Side::Wood,
            side_species: Species::DougFirLarch,
            side_t_in: 1.5,
            side_w_in: 9.25,
            side_angle: 90.0,
            toe_nail: false,
            end_grain: false,
            moisture: Moisture::Dry,
            temperature: Temperature::To100,
            model: String::new(),
            count: 1.0,
            member_b_in: 1.5,
            member_d_in: 9.25,
            i_joist: false,
            carrier_t_in: 3.5,
            direction: Direction::Least,
            post_b_in: 5.5,
            post_d_in: 5.5,
            beam_ends: false,
            base_bolts: false,
            own: OwnValues::default(),
            asce7: crate::combos::DEFAULT_ASCE7.into(),
        }
    }
}

/// The cases a force is typed in, in the order of a combination's factors.
pub const CASES: [&str; 6] = ["D", "L", "S", "Lr", "W", "E"];
const IDS: [&str; 6] = ["dead", "live", "snow", "roof_live", "wind", "seismic"];
const LOAD_CASES: [LoadCase; 6] = [LoadCase::Dead, LoadCase::Live, LoadCase::Snow, LoadCase::RoofLive, LoadCase::Wind, LoadCase::Seismic];

fn sum(rows: &[TypedLoad]) -> [f64; 6] {
    let mut out = [0.0; 6];
    for t in rows {
        for (k, id) in IDS.iter().enumerate() {
            out[k] += t.in_unit(id, "lb", t.height_ft.unwrap_or(0.0));
        }
    }
    out
}

/// The main force by case, lb.
pub fn main_cases(i: &ConnectionInput) -> [f64; 6] {
    let mut out = sum(&i.forces);
    for (k, c) in LOAD_CASES.iter().enumerate() {
        out[k] += i.loads.axial(*c);
    }
    out
}

/// The pull or uplift by case, lb. A strap and an angle take none.
pub fn pull_cases(i: &ConnectionInput) -> [f64; 6] {
    if matches!(i.kind, Kind::Strap | Kind::Angle) { [0.0; 6] } else { sum(&i.pull) }
}

/// The joint under one ASD combination.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ConnCombo {
    pub name: String,
    pub cite: String,
    pub cd: f64,
    /// Demands and capacities of [`Kind::slots`], lb; 0 where there is none.
    pub demand: [f64; 3],
    pub capacity: [f64; 3],
    pub ratio: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnItem {
    pub name: String,
    pub combo: String,
    pub demand: f64,
    pub capacity: f64,
    pub unit: String,
    pub ratio: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectionResult {
    /// `(3) 10d common (0.148 x 3) nails`, `LUS28`.
    pub label: String,
    pub main: [f64; 6],
    pub pull: [f64; 6],
    pub combos: Vec<ConnCombo>,
    pub items: Vec<ConnItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fastener: Option<FastenerCalc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware: Option<HardwareCalc>,
    pub ratio: f64,
    pub passes: bool,
    pub notes: Vec<String>,
    pub steps: Vec<Step>,
}

/// Every check a connection can have, in the order printed.
pub const CHECKS: &[&str] = &[
    "Lateral load",
    "Withdrawal",
    "Head pull-through",
    "Lateral and withdrawal together",
    "Penetration",
    "Spacing and distances",
    "Download",
    "Uplift",
    "Tension",
    "Shear",
    "Lateral force",
];

/// Demand over capacity; a demand on nothing is far over, not infinite, so
/// the result stays a number.
fn over(demand: f64, capacity: f64) -> f64 {
    if demand <= 0.0 {
        0.0
    } else if capacity > 0.0 {
        demand / capacity
    } else {
        99.0
    }
}

/// The demands of one combination with factors `k` on D, L, S, Lr, W, E.
pub fn demand(i: &ConnectionInput, main: &[f64; 6], pull: &[f64; 6], k: &[f64; 6]) -> [f64; 3] {
    let dot = |v: &[f64; 6], r: std::ops::Range<usize>| r.map(|j| k[j] * v[j]).sum::<f64>();
    let (gravity, lateral) = (dot(main, 0..4), dot(main, 4..6).abs());
    match i.kind {
        // Wind and seismic push both ways.
        Kind::Fasteners => [gravity.abs() + lateral, dot(pull, 0..6).max(0.0), 0.0],
        Kind::Angle => [gravity.abs() + lateral, 0.0, 0.0],
        Kind::Strap => [(gravity + lateral).max(0.0), 0.0, 0.0],
        Kind::Hanger | Kind::PostBase | Kind::PostCap => {
            let p = dot(main, 0..6) - dot(pull, 0..6);
            let side = if i.kind == Kind::Hanger { 0.0 } else { (k[4] * i.lateral_w_lb).abs().max((k[5] * i.lateral_e_lb).abs()) };
            [p.max(0.0), (-p).max(0.0), side]
        }
    }
}

/// CD of a combination: the engineer's, or NDS Table 2.3.2.
pub(crate) fn cd_of(own: &OwnValues, duration: &str) -> Result<f64, String> {
    let set = match duration {
        "permanent" => own.cd_dead,
        "ten_years" => own.cd_live,
        "two_months" => own.cd_snow,
        "seven_days" => own.cd_roof_live,
        _ => own.cd_wind,
    };
    match set {
        Some(cd) if cd > 0.0 => Ok(cd),
        Some(_) => Err("A load duration factor must be greater than zero".into()),
        None => crate::combos::cd(duration),
    }
}

enum Built {
    Fasteners(Box<FastenerCalc>),
    Hardware(Box<HardwareCalc>),
}

impl Built {
    fn capacity(&self, duration: &str, cd: f64) -> [f64; 3] {
        match self {
            Built::Fasteners(f) => [f.n * cd * f.z_all, f.n * cd * f.pull_all(), 0.0],
            Built::Hardware(h) => h.at(duration).map(|v| v * h.n),
        }
    }
}

/// Every combination and check of `built` under the input's forces.
fn run(i: &ConnectionInput, built: &Built) -> Result<(Vec<ConnCombo>, Vec<ConnItem>), String> {
    let (main, pull) = (main_cases(i), pull_cases(i));
    let slots = i.kind.slots();
    let mut combos = Vec::new();
    let mut items: Vec<ConnItem> = Vec::new();
    let mut keep = |name: &str, combo: &str, demand: f64, capacity: f64, unit: &str, ratio: f64| {
        let new = ConnItem { name: name.into(), combo: combo.into(), demand, capacity, unit: unit.into(), ratio };
        match items.iter_mut().find(|x| x.name == name) {
            Some(x) if x.ratio >= ratio => {}
            Some(x) => *x = new,
            None => items.push(new),
        }
    };
    let pulled = pull.iter().any(|v| *v != 0.0);
    for c in crate::combos::asd(&i.asce7, true)? {
        let cd = cd_of(&i.own_now(), c.duration)?;
        let d = demand(i, &main, &pull, &c.k);
        let cap = built.capacity(c.duration, cd);
        let mut worst: f64 = 0.0;
        for (k, name) in slots.iter().enumerate() {
            // The first check always shows; the others when they are loaded.
            if k > 0 && d[k] <= 0.0 {
                continue;
            }
            // A cap with no printed download lets the beam bear on the post.
            if let Built::Hardware(h) = built && k == 0 && h.bears {
                continue;
            }
            if let (Built::Fasteners(f), 1) = (built, k) {
                let w = f.n * cd * f.w_all;
                keep("Withdrawal", &c.name, d[1], w, "lb", over(d[1], w));
                if f.head_all > 0.0 {
                    let h = f.n * cd * f.head_all;
                    keep("Head pull-through", &c.name, d[1], h, "lb", over(d[1], h));
                }
                if d[0] > 0.0 {
                    let both = f.together(d[0], d[1], cd);
                    keep("Lateral and withdrawal together", &c.name, both, 1.0, "", both);
                    worst = worst.max(both);
                }
            } else {
                keep(name, &c.name, d[k], cap[k], "lb", over(d[k], cap[k]));
            }
            worst = worst.max(over(d[k], cap[k]));
        }
        combos.push(ConnCombo { name: c.name, cite: c.cite, cd, demand: d, capacity: cap, ratio: worst });
    }
    if let Built::Fasteners(f) = built {
        if f.p_min > 0.0 {
            keep("Penetration", "every", f.p_min, f.p, "in", over(f.p_min, f.p));
        }
        if let Some(d) = f.distances.iter().max_by(|a, b| over(a.least, a.have).total_cmp(&over(b.least, b.have))) {
            keep("Spacing and distances", &d.name, d.least, d.have, "in", over(d.least, d.have));
        }
        if pulled && f.w_all <= 0.0 {
            return Err(f.no_pull.clone());
        }
    }
    items.sort_by_key(|x| CHECKS.iter().position(|n| *n == x.name));
    Ok((combos, items))
}

fn ratio_of(items: &[ConnItem]) -> f64 {
    items.iter().map(|x| x.ratio).fold(0.0, f64::max)
}

/// Check the connection on the sheet, picking the connector's model when it
/// is blank.
pub fn check(i: &ConnectionInput) -> Result<ConnectionResult, String> {
    let (built, combos, items) = if i.kind == Kind::Fasteners {
        let b = Built::Fasteners(Box::new(fasteners::fastener(i)?));
        let (c, t) = run(i, &b)?;
        (b, c, t)
    } else {
        best(i)?
    };
    let ratio = ratio_of(&items);
    let (mut fastener, mut hardware) = (None, None);
    match built {
        Built::Fasteners(f) => fastener = Some(*f),
        Built::Hardware(h) => hardware = Some(*h),
    }
    let mut r = ConnectionResult {
        label: fastener.as_ref().map(|f| f.label.clone()).or(hardware.as_ref().map(|h| h.label())).unwrap_or_default(),
        main: main_cases(i),
        pull: pull_cases(i),
        combos,
        items,
        fastener,
        hardware,
        ratio,
        passes: ratio <= 1.0,
        notes: Vec::new(),
        steps: Vec::new(),
    };
    r.notes = steps::notes(i, &r);
    r.steps = steps::steps(i, &r);
    Ok(r)
}

type Tried = (Built, Vec<ConnCombo>, Vec<ConnItem>);

/// The model named, or of those that fit the one with the least to spare;
/// when none holds the forces, the strongest.
fn best(i: &ConnectionInput) -> Result<Tried, String> {
    let mut best: Option<(bool, f64, Tried)> = None;
    for h in hardware::fitting(i)? {
        let b = Built::Hardware(Box::new(h));
        let (c, t) = run(i, &b)?;
        let ratio = ratio_of(&t);
        let ok = ratio <= 1.0;
        let better = match &best {
            None => true,
            Some((was_ok, was, _)) => match (ok, was_ok) {
                (true, true) => ratio > *was + 1e-9,
                (false, false) => ratio < *was - 1e-9,
                (now, _) => now,
            },
        };
        if better {
            best = Some((ok, ratio, (b, c, t)));
        }
    }
    best.map(|b| b.2).ok_or_else(|| "no connector to check".to_string())
}

/// One size that could go on the sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnOption {
    pub family: String,
    pub label: String,
    pub detail: String,
    /// The sheet with this size on it.
    pub input: ConnectionInput,
    pub ratio: f64,
    pub governs: String,
    pub passes: bool,
}

/// Spacings a line of fasteners or clips is tried at, in.
const SPACINGS: [f64; 10] = [24.0, 16.0, 12.0, 10.0, 8.0, 6.0, 5.0, 4.0, 3.0, 2.0];
/// The most in a row a group is tried with.
const MOST: usize = 12;

fn tried(i: &ConnectionInput, family: &str) -> Option<ConnOption> {
    let (built, _, items) = if i.kind == Kind::Fasteners {
        let b = Built::Fasteners(Box::new(fasteners::fastener(i).ok()?));
        let (c, t) = run(i, &b).ok()?;
        (b, c, t)
    } else {
        best(i).ok()?
    };
    let worst = items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio))?;
    let (label, detail) = match &built {
        Built::Fasteners(f) => (f.label.clone(), format!("{:.0} lb each", f.z_all)),
        Built::Hardware(h) => (h.label(), h.fasteners.clone()),
    };
    Some(ConnOption { family: family.into(), label, detail, ratio: worst.ratio, governs: worst.name.clone(), passes: worst.ratio <= 1.0, input: i.clone() })
}

/// Every size of every fastener with the fewest that hold the forces (or
/// the widest spacing), or every model that fits. A size that never passes
/// shows at its most.
pub fn size_options(i: &ConnectionInput) -> Vec<ConnOption> {
    if i.kind != Kind::Fasteners {
        let Ok(models) = hardware::fitting(&ConnectionInput { model: String::new(), ..i.clone() }) else { return Vec::new() };
        let mut out: Vec<ConnOption> = models.iter().filter_map(|h| tried(&ConnectionInput { model: h.model.clone(), ..i.clone() }, i.kind.label())).collect();
        out.sort_by(|a, b| b.passes.cmp(&a.passes).then(if a.passes { b.ratio.total_cmp(&a.ratio) } else { a.ratio.total_cmp(&b.ratio) }));
        return out;
    }
    let mut out = Vec::new();
    for kind in Fastener::ALL {
        for size in fasteners::sizes(kind) {
            let base = fasteners::with_size(i, kind, size);
            let tries: Vec<ConnectionInput> = match i.layout {
                Layout::Group => (1..=MOST).map(|n| ConnectionInput { per_row: n as f64, ..base.clone() }).collect(),
                Layout::Line => SPACINGS.iter().map(|s| ConnectionInput { spacing_in: *s, ..base.clone() }).collect(),
            };
            let mut last = None;
            for t in tries {
                let Some(o) = tried(&t, kind.label()) else { break };
                let ok = o.passes;
                last = Some(o);
                if ok {
                    break;
                }
            }
            out.extend(last);
        }
    }
    out
}

#[cfg(test)]
mod tests;
