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

/// The most members one generator makes before it stops and flags.
pub const MAX_MEMBERS: usize = 2000;

/// The names a generator's formulas may use for the host's own sizes, in
/// inches, besides the thing's values (ADR 0098): its x, y and z.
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
    let sizes = host.sizes();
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
        };
        match &g.rule {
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
                let total = sizes[ax];
                let thick = if ax == 0 { w } else { d.min(w) };
                // A row that starts outside the host (a negative `at`, a
                // wider piece centred under a narrower one) ends as far
                // outside its far end (ADR 0098).
                let over = start[ax].quanta().min(0);
                let last = Length::from_quanta((total.quanta() - thick.quanta() - over).max(over));
                let mut k = 0;
                let mut pos = start[ax];
                while pos.quanta() < last.quanta() {
                    if k >= MAX_MEMBERS {
                        flags.push(format!("{}: more than {MAX_MEMBERS}; stopped", g.name));
                        break;
                    }
                    let mut at = start;
                    at[ax] = pos;
                    out.push(member(k, at, sizes[runs]));
                    k += 1;
                    pos = Length::from_quanta(pos.quanta() + step.quanta());
                }
                let mut at = start;
                at[ax] = last;
                out.push(member(k, at, sizes[runs]));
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
    (out, flags)
}
