//! From a gesture to a placed thing, and from a prototype's generators to
//! its members (ADR 0084).
//!
//! A drawing tool never sends a world position. A path drawn on a work
//! plane becomes straight runs, each placed on a face of the thing the
//! plane belongs to (a level) by an offset along that face and a quarter
//! turn; an outline becomes a prism placed the same way. Only square runs
//! are placed for now (the solver turns by quarter turns).
//!
//! Generators lay out members inside their host, in the host's own frame.
//! Members are worked out, not stored: they are drawn, checked or split
//! out (a split one becomes a thing of its own).

use std::collections::BTreeMap;

use ses_units::Length;

use crate::formula;
use crate::kind::KindRef;
use crate::proto::{Resolved, Rule, ValueOf, Worth};
use crate::thing::{Body, Place, ThingId};

/// One straight run of a path, ready to place: where it starts on the
/// plane, how long it is, and its quarter turn (0 runs +x, 1 +y, 2 -x,
/// 3 -y). A run's own y (its thickness) lies to the left of its way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub at: [Length; 2],
    pub length: Length,
    pub turn: u8,
}

/// The runs of a path through `points` on a plane. A segment must run
/// square to the plane's axes and be longer than zero.
pub fn runs(points: &[[Length; 2]]) -> Result<Vec<Run>, String> {
    if points.len() < 2 {
        return Err("a path needs two points".into());
    }
    let mut out = Vec::new();
    for (k, w) in points.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let dx = b[0].quanta() - a[0].quanta();
        let dy = b[1].quanta() - a[1].quanta();
        let (length, turn) = match (dx.signum(), dy.signum()) {
            (1, 0) => (dx, 0),
            (0, 1) => (dy, 1),
            (-1, 0) => (-dx, 2),
            (0, -1) => (-dy, 3),
            (0, 0) => return Err(format!("segment {} has no length", k + 1)),
            _ => {
                return Err(format!(
                    "segment {} is not square to the grid; only square runs are placed for now",
                    k + 1
                ));
            }
        };
        out.push(Run {
            at: a,
            length: Length::from_quanta(length),
            turn,
        });
    }
    Ok(out)
}

/// The place of a run on face `face` of `on` (a level's top, say).
pub fn place_run(on: &ThingId, face: &str, run: &Run) -> Place {
    Place {
        on: on.clone(),
        face: face.to_string(),
        at: run.at,
        gap: Length::ZERO,
        turn: run.turn,
        flip: false,
        locked: false,
    }
}

/// An outline drawn on a plane as a prism `depth` deep, and where its own
/// origin sits on the plane (the outline's lowest x and y).
pub fn prism(points: &[[Length; 2]], depth: Length) -> Result<([Length; 2], Body), String> {
    if points.len() < 3 {
        return Err("an outline needs three corners".into());
    }
    let x0 = points.iter().map(|p| p[0]).min().unwrap_or(Length::ZERO);
    let y0 = points.iter().map(|p| p[1]).min().unwrap_or(Length::ZERO);
    let outline = points
        .iter()
        .map(|[x, y]| {
            [
                Length::from_quanta(x.quanta() - x0.quanta()),
                Length::from_quanta(y.quanta() - y0.quanta()),
            ]
        })
        .collect();
    let body = Body::Prism { outline, depth }.checked()?;
    Ok(([x0, y0], body))
}

/// One member a generator makes, in its host's frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub maker: String,
    pub role: String,
    pub kind: KindRef,
    pub index: usize,
    /// Its own origin in the host's frame.
    pub at: [Length; 3],
    pub body: Body,
    /// The line it follows when it does not run square to its host
    /// (ADR 0188). Its body then says its section and its true length, and
    /// `at` only where that line is lowest; [`Made::bounds`] is its box.
    pub line: Option<Line>,
}

/// Which side of its line a sloped member lies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Side {
    /// The line is down its middle.
    #[default]
    On,
    /// The line is its underside.
    Above,
    /// The line is its top.
    Below,
}

/// The line a sloped member follows, end to end, in its host's frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub from: [Length; 3],
    pub to: [Length; 3],
    pub side: Side,
    /// Its ends are cut upright, not square to it.
    pub plumb: bool,
    /// The way its depth lies when it stands upright: a unit vector on plan.
    pub faces: [i8; 2],
}

/// A sloped member as an upright outline pulled sideways, in quanta: from
/// `origin`, `way` on plan and up, `outline` in those two, half of `w` each
/// side.
#[derive(Clone, Debug, PartialEq)]
pub struct Upright {
    pub origin: [f64; 3],
    pub way: [f64; 2],
    pub outline: [[f64; 2]; 4],
    pub w: f64,
}

impl Upright {
    /// Its eight corners in the thing's frame: the outline on one side, then
    /// on the other.
    pub fn corners(&self) -> [[f64; 3]; 8] {
        std::array::from_fn(|i| {
            let ([s, z], half) = (self.outline[i % 4], if i < 4 { -self.w / 2.0 } else { self.w / 2.0 });
            [
                self.origin[0] + self.way[0] * s + self.way[1] * half,
                self.origin[1] + self.way[1] * s - self.way[0] * half,
                self.origin[2] + z,
            ]
        })
    }

    /// Where it lies on plan: four corners in order, at its foot.
    pub fn footprint(&self) -> [[f64; 3]; 4] {
        let ends = [0, 1].map(|end| {
            let s = self.outline.map(|p| p[0]);
            if end == 0 { s.into_iter().fold(f64::INFINITY, f64::min) } else { s.into_iter().fold(f64::NEG_INFINITY, f64::max) }
        });
        let at = |s: f64, half: f64| [self.origin[0] + self.way[0] * s + self.way[1] * half, self.origin[1] + self.way[1] * s - self.way[0] * half, self.origin[2]];
        let h = self.w / 2.0;
        [at(ends[0], -h), at(ends[1], -h), at(ends[1], h), at(ends[0], h)]
    }
}

impl Made {
    /// Its shape when it follows a line of its own; `None` for one square to
    /// its host.
    pub fn upright(&self) -> Option<Upright> {
        let line = self.line.as_ref()?;
        let Body::Section { w, d, .. } = &self.body else {
            return None;
        };
        let q = |p: &[Length; 3]| p.map(|v| v.quanta() as f64);
        let (a, b, w, d) = (q(&line.from), q(&line.to), w.quanta() as f64, d.quanta() as f64);
        let run = (b[0] - a[0]).hypot(b[1] - a[1]);
        let rise = b[2] - a[2];
        let stands = run < 1.0;
        let way = if stands {
            line.faces.map(f64::from)
        } else {
            [(b[0] - a[0]) / run, (b[1] - a[1]) / run]
        };
        let long = run.hypot(rise).max(1.0);
        // From the line across the member's depth: straight up when its ends
        // are plumb, else square to it.
        let deep = if line.plumb && !stands {
            [0.0, d * long / run]
        } else {
            [-d * rise / long, d * run.max(0.0) / long]
        };
        let (lo, hi) = match line.side {
            Side::On => (-0.5, 0.5),
            Side::Above => (0.0, 1.0),
            Side::Below => (-1.0, 0.0),
        };
        let run = if stands { 0.0 } else { run };
        let p = |s: f64, z: f64, k: f64| [s + deep[0] * k, z + deep[1] * k];
        Some(Upright {
            origin: a,
            way,
            outline: [p(0.0, 0.0, lo), p(run, rise, lo), p(run, rise, hi), p(0.0, 0.0, hi)],
            w,
        })
    }

    /// The box round it in its host's frame: lowest and highest corners.
    pub fn bounds(&self) -> ([Length; 3], [Length; 3]) {
        let Some(u) = self.upright() else {
            let s = self.body.sizes();
            return (self.at, [0, 1, 2].map(|k| self.at[k] + s[k]));
        };
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for [s, z] in u.outline {
            for half in [-u.w / 2.0, u.w / 2.0] {
                let p = [
                    u.origin[0] + u.way[0] * s + u.way[1] * half,
                    u.origin[1] + u.way[1] * s - u.way[0] * half,
                    u.origin[2] + z,
                ];
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        let l = |v: [f64; 3]| v.map(|x| Length::from_quanta(x.round() as i64));
        (l(lo), l(hi))
    }
}

/// The value that says which way of its host a thing's `along` lies: the
/// `longer` side, the `shorter` one, and either `turned` end for end.
pub const ALONG: &str = "along";

/// How a thing's own frame lies in its host's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Lay {
    /// Its x is the host's y.
    swap: bool,
    /// Half a turn round.
    turned: bool,
}

impl Lay {
    /// As the text of the [`ALONG`] value says, for a host of these sizes.
    pub(crate) fn read(text: Option<&str>, host: [Length; 3]) -> Self {
        let text = text.unwrap_or_default();
        let has = |w: &str| text.split_whitespace().any(|t| t == w);
        let longer_is_y = host[1] > host[0];
        Self {
            swap: has("longer") && longer_is_y || has("shorter") && !longer_is_y,
            turned: has("turned"),
        }
    }

    pub(crate) fn sizes(self, [x, y, z]: [Length; 3]) -> [Length; 3] {
        if self.swap { [y, x, z] } else { [x, y, z] }
    }

    fn point(self, [x, y, z]: [Length; 3], own: [Length; 3]) -> [Length; 3] {
        let [x, y] = if self.turned { [own[0] - x, own[1] - y] } else { [x, y] };
        if self.swap { [y, x, z] } else { [x, y, z] }
    }

    /// `m`, laid out in a thing `own` big, in the host's frame.
    fn place(self, mut m: Made, own: [Length; 3]) -> Made {
        let s = m.body.sizes();
        if let Some(l) = &mut m.line {
            l.from = self.point(l.from, own);
            l.to = self.point(l.to, own);
            if self.swap {
                l.faces.swap(0, 1);
            }
        }
        m.at = if self.turned {
            // The corner that is lowest once it is turned.
            self.point([m.at[0] + s[0], m.at[1] + s[1], m.at[2]], own)
        } else {
            self.point(m.at, own)
        };
        // A sloped one turns with its line.
        if self.swap
            && (m.line.is_none() || !matches!(m.body, Body::Section { along: 2, .. }))
            && let Body::Section { w, d, along, .. } = &mut m.body
        {
            match *along {
                0 => *along = 1,
                1 => *along = 0,
                _ => std::mem::swap(w, d),
            }
        }
        m
    }
}

/// Which host axis a word names: `path`, `line`, `outline`, `along` are
/// the host's x; `span`, `across`, `width` its y; `up`, `height` its z.
pub fn axis_of(word: &str) -> Option<usize> {
    match word {
        "path" | "line" | "outline" | "along" | "length" => Some(0),
        "span" | "across" | "width" => Some(1),
        "up" | "height" => Some(2),
        _ => None,
    }
}

/// Whether a thing's `along` lies its host's y, by its [`ALONG`] value.
pub fn along_is_y(values: &[ValueOf], host: [Length; 3]) -> bool {
    Lay::read(values.iter().find(|v| v.name == ALONG).map(|v| v.text.as_str()), host).swap
}

/// The most members one generator makes before it stops and flags.
pub const MAX_MEMBERS: usize = 2000;

/// The names a generator's formulas may use for the host's own sizes, in
/// inches, besides the thing's values (ADR 0098): its x, y and z. `here` is
/// how far along its row a repeated member is, to its middle (ADR 0188).
pub const HOST_SIZES: [&str; 3] = ["host_length", "host_width", "host_height"];

fn number_of(text: &str, values: &[ValueOf], host: [Length; 3]) -> Result<f64, String> {
    if let Some(v) = values.iter().find(|v| v.name == text.trim()) {
        return v.number().ok_or_else(|| format!("{text} is not a number"));
    }
    match crate::proto::read_text(text) {
        Worth::Number(n) => return Ok(n),
        Worth::Length(l) => return Ok(l.to_in_f64()),
        _ => {}
    }
    let mut env: formula::Env = values
        .iter()
        .filter_map(|v| v.number().map(|n| (v.name.clone(), n)))
        .collect();
    for (name, size) in HOST_SIZES.iter().zip(host) {
        env.entry((*name).to_string()).or_insert(size.to_in_f64());
    }
    formula::eval(text.trim_start_matches('='), &env)
}

const HERE: &str = "here";

/// One end of a sloped member: a formula for each axis that `at` names.
pub(crate) fn end_of(at: &str) -> Result<[Option<formula::Expr>; 3], String> {
    let mut out = [None, None, None];
    for one in at.split(';').map(str::trim).filter(|a| !a.is_empty()) {
        let (axis, how) = one.split_once(' ').unwrap_or((one, ""));
        let ax = axis_of(axis).ok_or_else(|| format!("{axis} is not an axis"))?;
        out[ax] = Some(formula::Expr::parse(how.trim().trim_start_matches('='))?);
    }
    Ok(out)
}

/// The line member at each of `stations` (its middle along axis `row`), from
/// the generator's two ends. One with no length left is not made. Besides the
/// values, a formula reads `<value>_d`, how deep the size that value names is.
#[allow(clippy::too_many_arguments)]
fn lines(
    g: &crate::proto::Generator,
    stations: &[Option<Length>],
    row: usize,
    runs: usize,
    values: &[ValueOf],
    host: [Length; 3],
    (w, d): (Length, Length),
    shape: &str,
    size_of: &dyn Fn(&str) -> Option<(Length, Length)>,
) -> Result<Vec<Made>, String> {
    let (from, to) = (end_of(&g.starts)?, end_of(&g.ends)?);
    let mut env: formula::Env = values
        .iter()
        .filter_map(|v| v.number().map(|n| (v.name.clone(), n)))
        .collect();
    for (name, size) in HOST_SIZES.iter().zip(host) {
        env.entry((*name).to_string()).or_insert(size.to_in_f64());
    }
    // How deep a value that names a size is: `chord_d` for `chord`.
    for v in values {
        if let (None, Some((_, d))) = (v.number(), size_of(&v.text)) {
            env.entry(format!("{}_d", v.name)).or_insert(d.to_in_f64());
        }
    }
    let mut out = Vec::new();
    for (index, at) in stations.iter().enumerate() {
        if let Some(at) = at {
            env.insert(HERE.into(), at.to_in_f64());
        }
        let end = |e: &[Option<formula::Expr>; 3]| -> Result<[Length; 3], String> {
            let mut p = [Length::ZERO; 3];
            for k in 0..3 {
                p[k] = match &e[k] {
                    Some(x) => {
                        let n = x.eval(&env)?;
                        if !n.is_finite() {
                            return Err("an end is not a finite number".into());
                        }
                        Length::from_in_f64(n)
                    }
                    None if k == row => at.unwrap_or(Length::ZERO),
                    None => Length::ZERO,
                };
            }
            Ok(p)
        };
        let (a, b) = (end(&from)?, end(&to)?);
        let long = (0..3).map(|k| (b[k] - a[k]).to_in_f64().powi(2)).sum::<f64>().sqrt();
        // Formulas turn a member round when there is no room for it.
        let back = g.one_way && b[runs] <= a[runs];
        if long < 1.0 || back {
            continue;
        }
        out.push(Made {
            maker: g.name.clone(),
            role: g.role.clone(),
            kind: g.kind.clone(),
            index,
            at: [0, 1, 2].map(|k| a[k].min(b[k])),
            body: Body::Section {
                shape: shape.to_string(),
                w,
                d,
                length: Length::from_in_f64(long),
                along: runs as u8,
            },
            line: Some(Line {
                from: a,
                to: b,
                side: g.side,
                plumb: g.plumb,
                faces: if runs == 0 { [1, 0] } else { [0, 1] },
            }),
        });
    }
    Ok(out)
}

/// Where the members of a row start: every `step` from `start` along `total`,
/// and one flush at its end. True when there were too many.
fn row_of(total: Length, thick: Length, start: Length, step: Length) -> (Vec<Length>, bool) {
    // A row that starts outside the host (a negative `at`, a wider piece
    // centred under a narrower one) ends as far outside its far end
    // (ADR 0098).
    let over = start.quanta().min(0);
    let last = Length::from_quanta((total.quanta() - thick.quanta() - over).max(over));
    let mut out = Vec::new();
    let mut pos = start;
    while pos.quanta() < last.quanta() {
        if out.len() >= MAX_MEMBERS {
            out.push(last);
            return (out, true);
        }
        out.push(pos);
        pos = Length::from_quanta(pos.quanta() + step.quanta());
    }
    out.push(last);
    (out, false)
}

/// What a member is made of: a value's text when `size` names a value,
/// else `size` itself.
fn size_text(size: &str, values: &[ValueOf]) -> String {
    values
        .iter()
        .find(|v| v.name == size.trim())
        .map(|v| v.text.clone())
        .unwrap_or_else(|| size.trim().to_string())
}

/// Lay out the members of `r` inside a host of body `host`, with the
/// thing's `values`. `features` gives, for a feature word (`opening`),
/// where each one starts and ends along the host's x. `size_of` turns a
/// size as typed (`2x6`) into its width and depth; one it does not know
/// is drawn as a 1 1/2" square and flagged. Answers the members and the
/// flags.
pub fn generate(
    r: &Resolved,
    values: &[ValueOf],
    host: &Body,
    features: &BTreeMap<String, Vec<(Length, Length)>>,
    size_of: &dyn Fn(&str) -> Option<(Length, Length)>,
) -> (Vec<Made>, Vec<String>) {
    let along = values.iter().find(|v| v.name == ALONG).map(|v| v.text.as_str());
    let lay = Lay::read(along, host.sizes());
    let sizes = lay.sizes(host.sizes());
    let mut out = Vec::new();
    let mut flags = Vec::new();
    for g in &r.gens {
        let g = &g.item;
        let runs = axis_of(&g.runs).unwrap_or(match g.rule {
            Rule::Repeat { .. } | Rule::AtEach { .. } => 2,
            Rule::Run { .. } | Rule::Once => 0,
        });
        let text = size_text(&g.size, values);
        let own_section = if g.section.is_empty() {
            None
        } else {
            let (a, b) = g
                .section
                .split_once(" by ")
                .unwrap_or((g.section.as_str(), ""));
            match (number_of(a, values, sizes), number_of(b, values, sizes)) {
                (Ok(a), Ok(b)) if a > 0.0 && b > 0.0 => {
                    Some((Length::from_in_f64(a), Length::from_in_f64(b)))
                }
                (Err(e), _) | (_, Err(e)) => {
                    flags.push(format!("{}: section {e}", g.name));
                    None
                }
                _ => {
                    flags.push(format!(
                        "{}: section must be more than zero each way",
                        g.name
                    ));
                    None
                }
            }
        };
        let (w, d) = match own_section.or_else(|| size_of(&text)) {
            Some(s) => s,
            None => {
                if !g.size.is_empty() {
                    flags.push(format!(
                        "{}: size \"{text}\" is not in the catalog; drawn 1 1/2\" square",
                        g.name
                    ));
                }
                (Length::inch_fraction(3, 2), Length::inch_fraction(3, 2))
            }
        };
        let (w, d) = if g.flat { (d, w) } else { (w, d) };
        // Where the first member starts, off the host's origin.
        let mut start = [Length::ZERO; 3];
        for one in g.at.split(';').map(str::trim).filter(|a| !a.is_empty()) {
            let (axis, how) = one.split_once(' ').unwrap_or((one, ""));
            match (axis_of(axis), number_of(how, values, sizes)) {
                (Some(ax), Ok(n)) => start[ax] = Length::from_in_f64(n),
                (None, _) => flags.push(format!("{}: at names no axis", g.name)),
                (_, Err(e)) => flags.push(format!("{}: at {e}", g.name)),
            }
        }
        let own_length = if g.length.is_empty() {
            None
        } else {
            match number_of(&g.length, values, sizes) {
                Ok(n) if n > 0.0 => Some(Length::from_in_f64(n)),
                Ok(_) => {
                    flags.push(format!("{}: length must be more than zero", g.name));
                    None
                }
                Err(e) => {
                    flags.push(format!("{}: length {e}", g.name));
                    None
                }
            }
        };
        let body = |length: Length| Body::Section {
            shape: text.clone(),
            w,
            d,
            length: own_length.unwrap_or(length),
            along: runs as u8,
        };
        let member = |index: usize, at: [Length; 3], length: Length| Made {
            maker: g.name.clone(),
            role: g.role.clone(),
            kind: g.kind.clone(),
            index,
            at,
            body: body(length),
            line: None,
        };
        let sloped = !g.starts.is_empty() || !g.ends.is_empty();
        match &g.rule {
            Rule::Once | Rule::Run { .. } if sloped => {
                match lines(g, &[None], 3, runs, values, sizes, (w, d), &text, size_of) {
                    Ok(m) => out.extend(m),
                    Err(e) => flags.push(format!("{}: {e}", g.name)),
                }
            }
            Rule::Once => out.push(member(0, start, sizes[runs])),
            Rule::Run { along } => {
                let ax = axis_of(along).unwrap_or(0);
                if ax != runs {
                    flags.push(format!(
                        "{}: runs one way and is laid along another; laid along it",
                        g.name
                    ));
                }
                out.push(member(0, start, sizes[ax]));
            }
            Rule::Repeat { along, every } => {
                let ax = axis_of(along).unwrap_or(0);
                let step = match number_of(every, values, sizes) {
                    Ok(n) if n > 0.0 => Length::from_in_f64(n),
                    Ok(_) => {
                        flags.push(format!("{}: spacing must be more than zero", g.name));
                        continue;
                    }
                    Err(e) => {
                        flags.push(format!("{}: {e}", g.name));
                        continue;
                    }
                };
                let thick = if ax == 0 || sloped { w } else { d.min(w) };
                let (row, stopped) = row_of(sizes[ax], thick, start[ax], step);
                if stopped {
                    flags.push(format!("{}: more than {MAX_MEMBERS}; stopped", g.name));
                }
                if sloped {
                    let half = Length::from_quanta(thick.quanta() / 2);
                    let at: Vec<Option<Length>> = row.iter().map(|p| Some(*p + half)).collect();
                    match lines(g, &at, ax, runs, values, sizes, (w, d), &text, size_of) {
                        Ok(m) => out.extend(m),
                        Err(e) => flags.push(format!("{}: {e}", g.name)),
                    }
                    continue;
                }
                for (k, pos) in row.into_iter().enumerate() {
                    let mut at = start;
                    at[ax] = pos;
                    out.push(member(k, at, sizes[runs]));
                }
            }
            Rule::AtEach { feature } => {
                for (k, (a, b)) in features.get(feature).into_iter().flatten().enumerate() {
                    let mut at = start;
                    at[0] = *a;
                    let length = if runs == 0 {
                        Length::from_quanta(b.quanta() - a.quanta())
                    } else {
                        sizes[runs]
                    };
                    out.push(member(k, at, length));
                }
            }
        }
    }
    if lay != Lay::default() {
        out = out.into_iter().map(|m| lay.place(m, sizes)).collect();
    }
    (out, flags)
}
