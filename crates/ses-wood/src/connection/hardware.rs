//! Makers' connectors on the connection sheet: which models fit the wood,
//! and what each holds at each load duration (`ses_hardware::connectors`).

use serde::{Deserialize, Serialize};
use ses_hardware::connectors::{self as table, Duration};

use super::{ConnectionInput, Direction, Kind, Layout, Species, own};

/// NDS Table 2.3.2 keys, shortest load last, in the order of
/// [`HardwareCalc::loads`].
pub const DURATIONS: [(&str, &str, Duration); 5] = [
    ("permanent", "Dead only", Duration::Permanent),
    ("ten_years", "Floor live", Duration::Floor),
    ("two_months", "Snow", Duration::Snow),
    ("seven_days", "Roof live", Duration::Roof),
    ("ten_minutes", "Wind or seismic", Duration::Wind),
];

/// One connector and what it holds, one of them, lb.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct HardwareCalc {
    pub model: String,
    pub fasteners: String,
    /// How many share the force.
    pub n: f64,
    /// For each of [`DURATIONS`], the load in each of [`Kind::slots`]; 0
    /// where the maker gives none.
    pub loads: [[f64; 3]; 5],
    /// Of the maker's load, kept on a single 2x carrying member.
    pub kept: f64,
    pub facts: Vec<(String, String)>,
    pub source: String,
    /// The sheet picked it.
    pub picked: bool,
    /// The maker prints no download: the beam bears on the post itself.
    pub bears: bool,
    pub at: String,
}

impl HardwareCalc {
    pub fn at(&self, duration: &str) -> [f64; 3] {
        DURATIONS.iter().position(|d| d.0 == duration).map_or([0.0; 3], |k| self.loads[k])
    }

    pub fn label(&self) -> String {
        if !self.at.is_empty() {
            format!("{} at {}", self.model, self.at)
        } else if self.n > 1.0 {
            format!("({}) {}", self.n, self.model)
        } else {
            self.model.clone()
        }
    }
}

fn dense(s: Species) -> bool {
    matches!(s, Species::DougFirLarch | Species::SouthernPine)
}

/// How a load made for wind and seismic shrinks with a longer load: by CD
/// over 1.6. Steel does not care, so this is the safe side.
fn by_cd(t: Duration) -> f64 {
    match t {
        Duration::Permanent => 0.9 / 1.6,
        Duration::Floor => 1.0 / 1.6,
        Duration::Snow => 1.15 / 1.6,
        Duration::Roof => 1.25 / 1.6,
        Duration::Wind => 1.0,
    }
}

fn each(f: impl Fn(Duration) -> [f64; 3]) -> [[f64; 3]; 5] {
    DURATIONS.map(|d| f(d.2))
}

fn fact(k: &str, v: String) -> (String, String) {
    (k.into(), v)
}

/// The maker prints post base and cap loads for dense wood alone.
const DENSE_ONLY: &str = "has loads for Douglas Fir-Larch and Southern Pine only: type the loads you have for this wood";

/// Every model of the kind on the sheet, with what stops it from fitting.
fn all(i: &ConnectionInput) -> Vec<(HardwareCalc, Option<String>)> {
    let wood = dense(i.species);
    let source = |page: &str| format!("{} p. {page}", table::SOURCE);
    let base = HardwareCalc { kept: 1.0, ..Default::default() };
    let post = [i.post_b_in, i.post_d_in];
    match i.kind {
        Kind::Fasteners => Vec::new(),
        Kind::Hanger => table::hangers()
            .iter()
            .map(|h| {
                let kept = if i.carrier_t_in < 3.0 { h.thin_carrier().unwrap_or(1.0) } else { 1.0 };
                let c = HardwareCalc {
                    model: h.label(),
                    fasteners: format!("({}) {} face, ({}) {} joist", h.face_n, h.face, h.joist_n, h.joist),
                    loads: each(|t| [kept * h.down(wood, t), kept * h.uplift(wood) * by_cd(t), 0.0]),
                    kept,
                    facts: vec![
                        fact("Inside width × height", format!("{} × {} in", h.w, h.h)),
                        fact("Seat", format!("{} in", h.seat)),
                        fact("Steel", format!("{} ga", h.gauge)),
                    ],
                    source: source(&h.page),
                    ..base.clone()
                };
                (c, h.misfit(i.member_b_in, i.member_d_in, i.i_joist, i.carrier_t_in))
            })
            .collect(),
        Kind::Strap => table::strap_ties()
            .iter()
            .map(|s| {
                let c = HardwareCalc {
                    model: s.model.clone(),
                    fasteners: format!("({}) {}", s.nails, s.nail),
                    loads: each(|t| [s.tension(wood) * by_cd(t), 0.0, 0.0]),
                    facts: vec![fact("Width × length", format!("{} × {} in", s.w, s.length)), fact("Steel", format!("{} ga", s.gauge)), fact("Nails", format!("half at each end: {}", s.nails / 2))],
                    source: source(&s.page),
                    ..base.clone()
                };
                let thin = i.member_b_in + 1.0 / 64.0 < s.post;
                (c, thin.then(|| format!("can split lumber under {} in thick; the maker reduces its load there", s.post)))
            })
            .collect(),
        Kind::Angle => {
            let mut out: Vec<(HardwareCalc, Option<String>)> = Vec::new();
            let mut names: Vec<&str> = table::angles().iter().map(|a| a.model.as_str()).collect();
            names.dedup();
            for name in names {
                let rows: Vec<_> = table::angles().iter().filter(|a| a.model == name).collect();
                let used: Vec<_> = match i.direction {
                    Direction::Least => rows.clone(),
                    Direction::First => rows.iter().take(1).copied().collect(),
                    Direction::Second => rows.iter().skip(1).copied().collect(),
                };
                let Some(a) = used.first() else { continue };
                let said: Vec<&str> = used.iter().map(|a| a.direction.as_str()).collect();
                let c = HardwareCalc {
                    model: name.into(),
                    fasteners: format!("({}) {}", a.nails, a.nail),
                    loads: each(|t| [used.iter().map(|a| a.load(wood, t)).fold(f64::INFINITY, f64::min), 0.0, 0.0]),
                    facts: vec![fact("Direction", if said.len() > 1 { format!("lower of {}", said.join(" and ")) } else { said.concat() }), fact("Steel", format!("{} ga", a.gauge))],
                    source: source(&a.page),
                    ..base.clone()
                };
                out.push((c, None));
            }
            out
        }
        Kind::PostBase => table::post_bases()
            .iter()
            .map(|b| {
                let bolted = i.base_bolts && b.uplift_bolts.is_some();
                let up = if bolted { b.uplift_bolts.unwrap_or(0.0) } else { b.uplift_nails };
                let c = HardwareCalc {
                    model: b.model.clone(),
                    fasteners: if bolted { format!("({}) {} in bolts, ", b.bolts, b.bolt) } else { format!("({}) {}, ", b.nails, b.nail) } + &format!("({}) {} in anchor", b.anchors, b.anchor),
                    loads: each(|t| [b.down, up * by_cd(t), 0.0]),
                    facts: vec![fact("Post", format!("{} × {} in{}", b.post[0], b.post[1], if b.rough { ", rough" } else { "" }))],
                    source: source(&b.page),
                    ..base.clone()
                };
                let why = (!wood).then(|| DENSE_ONLY.into()).or_else(|| b.misfit(post)).or_else(|| (i.base_bolts && b.uplift_bolts.is_none()).then(|| "has no bolted load".into()));
                (c, why)
            })
            .collect(),
        Kind::PostCap => table::post_caps()
            .iter()
            .map(|p| {
                let c = HardwareCalc {
                    model: p.model.clone(),
                    fasteners: p.fasteners.clone(),
                    loads: each(|t| [p.down.unwrap_or(0.0), p.uplift * by_cd(t), p.lateral.unwrap_or(0.0) * by_cd(t)]),
                    facts: vec![fact("Beam width inside", format!("{} in", p.beam)), fact("Beam", if p.end { "ends on the post".into() } else { "runs over the post".into() })],
                    source: source(&p.page),
                    bears: p.down.is_none(),
                    ..base.clone()
                };
                (c, (!wood).then(|| DENSE_ONLY.into()).or_else(|| p.misfit(i.member_b_in, post, i.beam_ends)))
            })
            .collect(),
    }
}

/// Whether the model typed is one of the table's.
pub fn listed(i: &ConnectionInput) -> bool {
    let name = i.model.trim();
    all(i).iter().any(|(h, _)| h.model.eq_ignore_ascii_case(name))
}

/// The models to check: the one named, or every one that fits. A sideways
/// force needs a model with a printed sideways load.
pub fn fitting(i: &ConnectionInput) -> Result<Vec<HardwareCalc>, String> {
    let n = match i.layout {
        Layout::Line if i.kind == Kind::Angle => i.run_ft * 12.0 / i.spacing_in,
        _ => i.count.round(),
    };
    if !(n > 0.0 && n.is_finite()) {
        return Err("The number of connectors must be more than zero".into());
    }
    let at = if i.kind == Kind::Angle && i.layout == Layout::Line { format!("{} in", i.spacing_in) } else { String::new() };
    let o = i.own_now();
    let name = i.model.trim();
    let finish = |mut h: HardwareCalc, picked: bool| {
        // Straps and angles have one load; the rest have three.
        let sides = matches!(i.kind, Kind::Strap | Kind::Angle);
        let set = if sides { [o.hw_side, None, None] } else { [o.hw_down, o.hw_up, o.hw_side] };
        for row in &mut h.loads {
            for (v, own) in row.iter_mut().zip(set) {
                *v = own.unwrap_or(*v);
            }
        }
        h.bears = h.bears && o.hw_down.is_none();
        HardwareCalc { n, picked, at: at.clone(), ..h }
    };
    if own::own_connector(i) {
        let h = HardwareCalc { model: name.into(), fasteners: "as its maker says".into(), kept: 1.0, source: "The engineer's loads".into(), ..Default::default() };
        return Ok(vec![finish(h, false)]);
    }
    let every = all(i);
    let sideways = i.kind == Kind::PostCap && (i.lateral_w_lb != 0.0 || i.lateral_e_lb != 0.0) && o.hw_side.is_none();
    if !name.is_empty() {
        let same: Vec<_> = every.into_iter().filter(|(h, _)| h.model.eq_ignore_ascii_case(name)).collect();
        if same.is_empty() {
            return Err(format!("\"{name}\" is not a {} in the table. Type its loads under Your own connector loads to use it", i.kind.label().to_lowercase()));
        }
        let why = same.iter().find_map(|(_, w)| w.clone());
        let fits: Vec<_> = same.into_iter().filter(|(_, w)| w.is_none()).map(|(h, _)| finish(h, false)).collect();
        return if fits.is_empty() { Err(format!("{name} {}", why.unwrap_or_default())) } else { Ok(fits) };
    }
    let fits: Vec<_> = every.into_iter().filter(|(h, w)| w.is_none() && (!sideways || h.loads[4][2] > 0.0)).map(|(h, _)| finish(h, true)).collect();
    if fits.is_empty() && matches!(i.kind, Kind::PostBase | Kind::PostCap) && !dense(i.species) {
        return Err(format!("Every {} in the table {DENSE_ONLY}", i.kind.label().to_lowercase()));
    }
    if fits.is_empty() {
        return Err(format!(
            "No {} in the table fits {}. Type a model and its loads to use another maker's",
            i.kind.label().to_lowercase(),
            match i.kind {
                Kind::Hanger => format!("a {} x {} in member on a {} in carrying member", i.member_b_in, i.member_d_in, i.carrier_t_in),
                Kind::PostCap => format!("a {} in beam on a {} x {} in post{}", i.member_b_in, i.post_b_in, i.post_d_in, if sideways { " with a printed sideways load" } else { "" }),
                Kind::PostBase => format!("a {} x {} in post", i.post_b_in, i.post_d_in),
                _ => "this wood".into(),
            }
        ));
    }
    Ok(fits)
}
