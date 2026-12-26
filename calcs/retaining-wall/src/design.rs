//! Designs the wall from its height, the soil, the loads and the base restraint.
//!
//! The search only proposes sizes. `analyze` and the shared footing checks in
//! `calc` decide whether a size passes, so a design is never accepted on a
//! rule the calculation sheet does not show.

use crate::calc::{
    FootingStrength, Group, MIN_WALL_THICKNESS,
    Results, analyze, commas, footing_capacity, footing_passes, footing_service, footing_strength,
};
use crate::own::Vals;
use crate::cantilever::{self, Eval, Model};
use crate::inputs::{
    BarOverrides, BaseFixity, Curtain, Footing, Inputs, LateralMode, LayerOverride, LoadKind,
    LoadPlace, SeismicMethod, WallType,
};
use crate::rebar::{Bar, Layer, trim};

/// Wall thicknesses tried when none is entered, thinnest first, in.
const WALL_THICKNESSES: [f64; 9] = [8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0];
const VERTICAL_BARS: [Bar; 6] = [Bar::N4, Bar::N5, Bar::N6, Bar::N7, Bar::N8, Bar::N9];
const HORIZONTAL_BARS: [Bar; 2] = [Bar::N4, Bar::N5];
const FOOTING_BARS: [Bar; 5] = [Bar::N4, Bar::N5, Bar::N6, Bar::N7, Bar::N8];
/// Bar spacings, in. 4 in. is tried only after every wider spacing.
const SPACINGS: [f64; 4] = [18.0, 12.0, 8.0, 6.0];
const CLOSE_SPACING: [f64; 1] = [4.0];
/// Footing search limits and steps.
const MAX_FOOTING_WIDTH: f64 = 24.0; // ft
const MAX_FOOTING_THICKNESS: f64 = 36.0; // in.
const WIDTH_STEP: f64 = 6.0; // in.
const PROJECTION_STEP: f64 = 6.0; // in.
const LONG_BAR: Bar = Bar::N5;
const MIN_LONG_BARS: u32 = 3;

/// A footing the engineer sized: the search keeps it and only picks bars.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    /// Width, in.
    width: f64,
    /// Thickness, in.
    t: f64,
    /// Projection past the soil face, in.
    heel: f64,
}

impl Held {
    fn of(inp: &Inputs) -> Held {
        Held {
            width: inp.footing.width * 12.0,
            t: inp.footing.thickness,
            heel: inp.footing.heel,
        }
    }

    fn put(&self, d: &mut Inputs) {
        d.footing.width = self.width / 12.0;
        d.footing.thickness = self.t;
        d.footing.heel = self.heel;
        long_bars(d, self.width, self.t);
    }
}

/// (width, thickness) pairs to try, in., least concrete first; just the
/// engineer's when the footing is held.
fn footing_sizes(d: &Inputs, held: Option<Held>) -> Vec<(f64, f64)> {
    if let Some(k) = held {
        return vec![(k.width, k.t)];
    }
    let vl = Vals::of(d);
    let t_min = vl.hf_min.max((vl.d_min + d.footing.cover + FOOTING_BARS[0].dia() / 2.0).ceil()).max(1.0);
    let w_min = (vl.min_width(d.wall.thickness) / WIDTH_STEP).ceil() * WIDTH_STEP;
    let mut sizes: Vec<(f64, f64)> = vec![];
    let mut width = w_min;
    while width <= MAX_FOOTING_WIDTH * 12.0 + 1e-9 {
        let mut t = t_min;
        while t <= MAX_FOOTING_THICKNESS + 1e-9 {
            sizes.push((width, t));
            t += 1.0;
        }
        width += WIDTH_STEP;
    }
    sizes.sort_by(|a, b| {
        (a.0 * a.1)
            .total_cmp(&(b.0 * b.1))
            .then(a.0.total_cmp(&b.0))
    });
    sizes
}

/// A held footing that does not pass: keep its size and give it the bottom
/// (and top) bars with the fewest failing footing checks, lightest first, so
/// the sheet shows what the size itself lacks.
fn held_bars(d: &mut Inputs, held: Held, max_bar: Bar) {
    held.put(d);
    let ov = d.design.overrides.clone();
    let s_most = d.own.s_ftg.unwrap_or(18.0);
    let bots = with_override(&ov.footing_bottom, &FOOTING_BARS, &SPACINGS, s_most, max_bar);
    let tops = if d.kind == WallType::Cantilever {
        with_override(&ov.footing_top, &FOOTING_BARS, &SPACINGS, s_most, max_bar)
    } else {
        vec![d.footing.top_bars]
    };
    let groups = [Group::Footing, Group::Stability];
    let mut best: Option<(usize, Layer, Layer)> = None;
    for bot in &bots {
        for top in &tops {
            d.footing.bars = *bot;
            d.footing.top_bars = *top;
            let n = failing(&analyze(d), &groups).len();
            if best.as_ref().is_none_or(|(b, _, _)| n < *b) {
                best = Some((n, *bot, *top));
            }
            if n == 0 {
                return;
            }
        }
    }
    if let Some((_, bot, top)) = best {
        d.footing.bars = bot;
        d.footing.top_bars = top;
    }
}

/// Design thickness, reinforcement and footing for a basement wall braced at the top.
///
/// Kept from `inp`: wall and soil heights, soil and lateral pressure model,
/// allowable bearing, materials, covers, surcharge, loads on top of the wall,
/// base restraint, bearing basis, slab, and the designer options in
/// `inp.design`. Returns the complete inputs for the lightest passing design.
pub fn design_wall(inp: &Inputs) -> Result<Inputs, String> {
    let (d, verdict) = search(inp);
    verdict.map(|_| d)
}

/// Result of redesigning the wall from its criteria.
#[derive(Debug, Clone, PartialEq)]
pub struct Solved {
    /// The designed wall, or, when no design passes, the sizes last tried so the
    /// calculation sheet shows why. Equal to the criteria when they are invalid.
    pub inputs: Inputs,
    pub ok: bool,
    /// One-line design summary, or the reason no design was found.
    pub message: String,
}

/// Redesigns the wall for the current criteria. Used on every input change.
///
/// Reinforcement the engineer fixed in `inp.design.overrides` is held: the
/// designer sizes everything else around it. When nothing passes with it, the
/// result is a what-if: the wall the designer would choose, with the fixed
/// bars put in, so that the sheet shows which checks fail and by how much.
pub fn solve(inp: &Inputs) -> Solved {
    let (d, verdict) = search(inp);
    let ov = &inp.design.overrides;
    match verdict {
        Ok(()) if ov.is_empty() => Solved {
            message: design_summary(&d),
            inputs: d,
            ok: true,
        },
        Ok(()) => Solved {
            message: format!(
                "What-if with your reinforcement ({}): every check passes. {}",
                ov.describe(inp.kind),
                design_summary(&d)
            ),
            inputs: d,
            ok: true,
        },
        Err(message) if ov.is_empty() => Solved {
            inputs: d,
            ok: false,
            message,
        },
        Err(why) => what_if(inp, d, why),
    }
}

/// The designer's own wall: every size and bar chosen by the search, within
/// the designer limits (largest bar, curtains, a held stem thickness). The
/// engineer's sizes and bars are ignored, so this is the reference the
/// engineer's design is compared with.
pub fn optimize(inp: &Inputs) -> Solved {
    let mut free = inp.clone();
    free.design.overrides = BarOverrides::default();
    let (d, verdict) = search(&free);
    match verdict {
        Ok(()) => Solved {
            message: design_summary(&d),
            inputs: d,
            ok: true,
        },
        Err(message) => Solved {
            inputs: d,
            ok: false,
            message,
        },
    }
}

/// The engineer's wall: the stem thickness and the footing (width,
/// thickness, projection past the soil face) exactly as entered, the bars the
/// engineer fixed, and the designer's bars for everything left on Designer.
/// No size is changed. When it does not pass, the sheet shows why.
pub fn check_yours(inp: &Inputs) -> Solved {
    let mut y = inp.clone();
    y.design.thickness = Some(inp.wall.thickness);
    let (mut d, verdict) = search_in(&y, Some(Held::of(inp)));
    d.design.thickness = inp.design.thickness;
    match verdict {
        Ok(()) => Solved {
            message: format!(
                "Your design passes every check: {}",
                design_summary(&d).replacen("Designed a ", "", 1)
            ),
            inputs: d,
            ok: true,
        },
        Err(why) => {
            let r = analyze(&d);
            let mut fails: Vec<String> = vec![];
            for f in failing(&r, r.groups()) {
                if !fails.contains(&f) {
                    fails.push(f);
                }
            }
            let message = if fails.is_empty() || r.steps.is_empty() {
                why
            } else {
                // The search's own first sentence restates the failing
                // footing checks; keep only its advice after it.
                let advice = match why.strip_prefix("Your ") {
                    Some(rest) => rest
                        .split_once("does not pass")
                        .and_then(|(_, r)| r.split_once(". "))
                        .map(|(_, a)| a)
                        .unwrap_or(""),
                    None => why.as_str(),
                };
                format!("Your design does not pass. Failing: {}. {advice}", fails.join(", "))
                    .trim_end()
                    .to_string()
            };
            Solved {
                inputs: d,
                ok: false,
                message,
            }
        }
    }
}

/// No design passes with the fixed bars: put them into the design the
/// designer would choose without them, and say what fails.
fn what_if(inp: &Inputs, tried: Inputs, why: String) -> Solved {
    let ov = &inp.design.overrides;
    let mut free = inp.clone();
    free.design.overrides = BarOverrides::default();
    let (mut d, verdict) = search(&free);
    if verdict.is_err() {
        // Nothing passes even without the overrides: keep the sizes tried with them.
        return Solved {
            inputs: tried,
            ok: false,
            message: why,
        };
    }
    let designer = bar_list(&d);
    apply_overrides(&mut d, ov);
    let r = analyze(&d);
    if r.all_ok {
        return Solved {
            message: format!(
                "What-if with your reinforcement ({}): every check passes. {}",
                ov.describe(inp.kind),
                design_summary(&d)
            ),
            inputs: d,
            ok: true,
        };
    }
    let mut fails: Vec<String> = vec![];
    for f in failing(&r, r.groups()) {
        if !fails.contains(&f) {
            fails.push(f);
        }
    }
    Solved {
        message: format!(
            "What-if: no wall passes with your reinforcement ({}). Shown is the wall the designer would choose, with your bars in place. Failing: {}. Without the overrides the designer uses {}.",
            ov.describe(inp.kind),
            fails.join(", "),
            designer.trim_end_matches('.')
        ),
        inputs: d,
        ok: false,
    }
}

/// The fixed parts of each layer written into a design.
pub fn apply_overrides(d: &mut Inputs, ov: &BarOverrides) {
    fn put(l: &mut Layer, o: &LayerOverride) {
        if let Some(b) = o.bar {
            l.bar = b;
        }
        if let Some(s) = o.spacing {
            l.spacing = s;
        }
    }
    put(&mut d.wall.vert_outside, &ov.stem_soil);
    put(&mut d.wall.vert_inside, &ov.stem_front);
    if cantilever::single(d) {
        d.wall.vert_inside = d.wall.vert_outside;
    }
    put(&mut d.wall.horiz, &ov.horiz);
    put(&mut d.footing.bars, &ov.footing_bottom);
    put(&mut d.footing.top_bars, &ov.footing_top);
    if let Some(b) = ov.long_bar {
        d.footing.long_bar = b;
    }
    if let Some(n) = ov.long_count {
        d.footing.long_count = n;
    }
}

/// The bars of a design in a few words, for the what-if message.
fn bar_list(d: &Inputs) -> String {
    let (w, f) = (&d.wall, &d.footing);
    let front = match d.kind {
        WallType::Propped => "interior face",
        WallType::Cantilever => "exposed face",
    };
    let mut s = format!(
        "soil face {}, {front} {}, horizontal {}, footing bottom {}",
        w.vert_outside.label(),
        w.vert_inside.label(),
        w.horiz.label(),
        f.bars.label()
    );
    if d.kind == WallType::Cantilever {
        s.push_str(&format!(", footing top {}", f.top_bars.label()));
    }
    s
}

fn validate(inp: &Inputs) -> Result<Vec<f64>, String> {
    let (lc, hs) = (inp.wall.height, inp.wall.backfill);
    if !(lc.is_finite() && lc > 0.0) {
        return Err("Enter a wall height greater than zero.".into());
    }
    if !(hs.is_finite() && hs >= 0.0) || hs > lc {
        return Err("Enter a soil height between zero and the wall height.".into());
    }
    check_criteria(inp)?;
    if let Some(l) = inp
        .loads
        .lines
        .iter()
        .find(|l| !(l.value.is_finite() && l.value >= 0.0))
    {
        let name = if l.title.trim().is_empty() {
            "each load"
        } else {
            l.title.trim()
        };
        return Err(format!("Enter {name} as zero or more."));
    }
    if inp.design.max_bar.number() < 4 {
        return Err("Set the largest bar size to #4 or larger.".into());
    }
    match inp.design.thickness {
        Some(t) if !(t.is_finite() && t >= inp.own.h_min.unwrap_or(MIN_WALL_THICKNESS)) => Err(format!(
            "Enter a wall thickness of at least {} in. (ACI 318-19 11.3.1.1), or leave it blank.",
            trim(inp.own.h_min.unwrap_or(MIN_WALL_THICKNESS))
        )),
        Some(t) => Ok(vec![t]),
        None => Ok(WALL_THICKNESSES.to_vec()),
    }
}

/// The lightest passing design, or the sizes last tried and why they fail.
fn search(inp: &Inputs) -> (Inputs, Result<(), String>) {
    search_in(inp, None)
}

/// [`search`], with the footing held at the engineer's size when `held` is set.
fn search_in(inp: &Inputs, held: Option<Held>) -> (Inputs, Result<(), String>) {
    if inp.kind == WallType::Cantilever {
        return search_cantilever(inp, held);
    }
    let thicknesses = match validate(inp) {
        Ok(t) => t,
        Err(e) => return (inp.clone(), Err(e)),
    };
    let max_bar = inp.design.max_bar;
    let mut d = with_assumptions(inp);
    let mut wall_fail = String::new();
    // The first wall that passed its own checks. When no footing works, the
    // sheet shows this wall, not the thickest one tried: a thicker wall was
    // only tried to help the footing.
    let mut first_wall: Option<Inputs> = None;
    for &t in &thicknesses {
        d.wall.thickness = t;
        if let Err(why) = size_wall(&mut d, max_bar) {
            wall_fail = why;
            continue;
        }
        if first_wall.is_none() {
            first_wall = Some(d.clone());
        }
        if d.wall.base_bars.is_some() {
            // Fixed base: the base bars' hook sets the footing thickness, so
            // try the lightest passing base layer of each bar size and keep
            // the cheapest wall and footing together.
            if let Some(best) = best_base_bars(&d, max_bar, held) {
                return (best, Ok(()));
            }
        }
        if size_footing(&mut d, max_bar, held) && analyze(&d).all_ok {
            return (d, Ok(()));
        }
    }
    let wall_found = first_wall.is_some();
    if let Some(w) = first_wall {
        d = w;
    }
    // Nothing passed. Show the engineer's footing (or the wall's first
    // footing) rather than the last and largest size the search tried.
    held_bars(&mut d, held.unwrap_or(Held::of(inp)), max_bar);

    let bars = format!("{} bars or lighter", max_bar.label());
    let why = if wall_found && held.is_some() {
        let mut fails: Vec<String> = vec![];
        for f in failing(&analyze(&d), &[Group::Footing]) {
            if !fails.contains(&f) {
                fails.push(f);
            }
        }
        format!(
            "Your {} ft × {} in. footing does not pass: {}.",
            trim(d.footing.width),
            trim(d.footing.thickness),
            if fails.is_empty() {
                "the footing checks".to_string()
            } else {
                fails.join(", ")
            }
        )
    } else if wall_found {
        let mut msg = format!(
            "No footing up to {} ft wide and {} in. thick keeps service bearing within q_a = {} psf with the resultant inside the middle third and passes the footing checks. Shown: the footing as entered.",
            trim(MAX_FOOTING_WIDTH),
            trim(MAX_FOOTING_THICKNESS),
            commas(d.soil.q_allow, 0)
        );
        if d.wall.base == BaseFixity::Fixed && !d.footing.gross_bearing {
            msg.push_str(" With a fixed base on a net basis the soil over the projection does not help resist the base moment; try a gross bearing basis or a pinned base.");
        }
        msg
    } else if let Some(t) = inp.design.thickness {
        format!(
            "The {} in. wall cannot be reinforced to pass with {bars}. Failing: {wall_fail}. Enter a thicker wall, allow larger bars, or leave the thickness blank.",
            trim(t)
        )
    } else {
        format!(
            "No wall thickness up to {} in. passes with {bars}. At {} in. failing: {wall_fail}.",
            trim(WALL_THICKNESSES[WALL_THICKNESSES.len() - 1]),
            trim(WALL_THICKNESSES[WALL_THICKNESSES.len() - 1])
        )
    };
    let why = match gross_note(inp, wall_found) {
        Some(note) => format!("{why} {note}"),
        None => why,
    };
    (d, Err(why))
}

/// Why a basement wall on a gross bearing basis finds no footing, and what
/// the same wall needs on a net basis.
///
/// On a gross basis the soil and surcharge over the soil-side projection are
/// footing load. A pinned wall sits centred, so that projection is about half
/// the width: the overburden grows with the footing and all of it sits on one
/// side. As the footing widens, q_max tends to (p/2 + w_f)(1 + 6e/B) with
/// e/B → p/8 / (p/2 + w_f), independent of the wall load: no width helps
/// once p is a large share of q_a. A report's q_a is normally net of that
/// overburden, which is the net basis.
fn gross_note(inp: &Inputs, wall_found: bool) -> Option<String> {
    if inp.kind != WallType::Propped || !inp.footing.gross_bearing || !wall_found {
        return None;
    }
    let p = inp.soil.gamma * inp.wall.backfill.clamp(0.0, inp.wall.height)
        + inp.service(LoadPlace::Backfill);
    let mut net = inp.clone();
    net.footing.gross_bearing = false;
    net.design.overrides = BarOverrides::default();
    let (n, ok) = search_in(&net, None);
    let tail = if ok.is_ok() {
        format!(
            " On a net basis the designer's footing is {} ft × {} in.",
            trim(n.footing.width),
            trim(n.footing.thickness)
        )
    } else {
        String::new()
    };
    Some(format!(
        "Gross bearing basis: the soil and surcharge over the soil-side projection press γHₛ + q = {} psf on that side alone (qₐ = {} psf). The projection grows with the footing, so widening only adds one-sided load and never brings the resultant into the middle third. qₐ from a geotechnical report is normally net of this overburden: use the net basis unless the report gives a gross value.{tail}",
        commas(p, 0),
        commas(inp.soil.q_allow, 0)
    ))
}

/// One-line description of a designed wall, for the status line.
pub fn design_summary(d: &Inputs) -> String {
    if d.kind == WallType::Cantilever {
        return cantilever_summary(d);
    }
    let (w, f, ld) = (&d.wall, &d.footing, &d.loads);
    let top = LoadKind::ALL
        .iter()
        .filter(|&&k| ld.total(LoadPlace::WallTop, k) != 0.0)
        .map(|&k| {
            format!(
                "{} = {}",
                k.symbol(),
                commas(ld.total(LoadPlace::WallTop, k), 0)
            )
        })
        .collect::<Vec<_>>();
    let top = if top.is_empty() {
        "none".to_string()
    } else {
        format!("{} plf", top.join(", "))
    };
    format!(
        "Designed a {} in. wall, {} base: {}. Footing {} ft wide × {} in. thick, {} in. past the soil face, bottom bars {} {} longitudinal {}. Criteria: qₐ = {} psf, f′c = {} psi, f_y = {} psi; surcharge {} psf; on top of wall {}; {} bars or lighter; {} bearing{}.",
        trim(w.thickness),
        if w.base == BaseFixity::Fixed {
            "fixed"
        } else {
            "pinned"
        },
        if cantilever::single(d) {
            format!("one centered curtain {}, horizontal {}", w.vert_outside.label(), w.horiz.label())
        } else {
            format!("interior face {}, soil face {}, horizontal {} each face", w.vert_inside.label(), w.vert_outside.label(), w.horiz.label())
        },
        trim(f.width),
        trim(f.thickness),
        trim(f.heel),
        f.bars.label(),
        f.long_count,
        f.long_bar.label(),
        commas(d.soil.q_allow, 0),
        commas(w.fc, 0),
        commas(w.fy, 0),
        commas(d.service(LoadPlace::Backfill), 0),
        top,
        d.design.max_bar.label(),
        if f.gross_bearing { "gross" } else { "net" },
        seismic_summary_clause(d),
    )
}

/// Short clause for the design banner when seismic earth pressure is active.
fn seismic_summary_clause(d: &Inputs) -> String {
    use crate::inputs::SeismicMethod;
    match d.soil.seismic {
        SeismicMethod::None => String::new(),
        SeismicMethod::IncludedInReport => {
            "; seismic earth pressure included in the reported lateral pressure".into()
        }
        method if d.soil.shakes() => {
            let delta = match d.kind {
                WallType::Cantilever => Eval::new(d).model.delta_pah,
                WallType::Propped => cantilever::increment(d, d.wall.backfill.clamp(0.0, d.wall.height)).1,
            };
            if delta > 0.0 {
                format!(
                    "; seismic earth pressure {} with k_h = {}, ΔP_AE = {} lb/ft in seismic combinations",
                    method.name(),
                    trim(d.soil.kh),
                    commas(delta, 0)
                )
            } else {
                format!(
                    "; seismic earth pressure {} with k_h = {}",
                    method.name(),
                    trim(d.soil.kh)
                )
            }
        }
        method => format!("; seismic earth pressure {}", method.name()),
    }
}

/// Rejects criteria the search cannot design from, naming the field.
fn check_criteria(inp: &Inputs) -> Result<(), String> {
    let (w, s, ft) = (&inp.wall, &inp.soil, &inp.footing);
    crate::own::refuse(&inp.own)?;
    let least_cover = Vals::of(inp).cover_ground;
    let positive = [
        (w.fc, "f′c"),
        (w.fy, "f_y"),
        (w.gamma_c, "concrete unit weight"),
        (s.gamma, "soil unit weight γ"),
        (s.q_allow, "allowable bearing qₐ"),
    ];
    if let Some((_, name)) = positive.iter().find(|(v, _)| !(v.is_finite() && *v > 0.0)) {
        return Err(format!("Enter a {name} greater than zero."));
    }
    if !(s.phi.is_finite() && s.phi >= 0.0) {
        return Err("Enter a soil friction angle φ of zero or more.".into());
    }
    if s.lateral == LateralMode::EquivalentFluid && !(s.efp.is_finite() && s.efp > 0.0) {
        return Err("Enter an equivalent fluid pressure greater than zero.".into());
    }
    if !(s.kh.is_finite() && s.kh >= 0.0 && s.seismic_input().is_finite()) {
        return Err("Enter a seismic coefficient of zero or more.".into());
    }
    if s.seismic.computes() && !s.shakes() {
        return Err(if matches!(s.seismic, SeismicMethod::ReportPressure | SeismicMethod::ReportUniform) {
            "Enter the seismic pressure from the report, greater than zero.".into()
        } else {
            "Enter a horizontal seismic coefficient k_h greater than zero for the selected seismic earth-pressure method.".into()
        });
    }
    for (v, name) in [
        (w.cover_inside, "interior-face"),
        (w.cover_outside, "soil-face"),
    ] {
        if !(v.is_finite() && v >= 0.0) {
            return Err(format!("Enter a {name} clear cover of zero or more."));
        }
    }
    if !(ft.cover.is_finite() && ft.cover >= least_cover) {
        return Err(crate::own::say("Enter a footing bottom cover of at least 3 in. (concrete cast against earth, ACI 318-19 Table 20.5.1.3.1).", &[("3", least_cover)]));
    }
    if !(ft.slab.is_finite() && ft.slab >= 0.0) {
        return Err("Enter a slab-on-grade thickness of zero or more.".into());
    }
    Ok(())
}

/// Keeps every criterion; resets only the footing sizes and bars the search chooses.
fn with_assumptions(inp: &Inputs) -> Inputs {
    let mut d = inp.clone();
    d.wall.base_bars = None;
    // A propped wall has two curtains unless the engineer asks for one in the
    // middle; the cantilever search sets its own.
    d.wall.curtain = match (inp.kind, inp.design.curtain) {
        (WallType::Propped, Some(Curtain::Center)) => Curtain::Center,
        _ => Curtain::Double,
    };
    d.footing = Footing {
        width: 3.0,
        thickness: 12.0,
        heel: 12.0,
        bars: Layer {
            bar: Bar::N5,
            spacing: 12.0,
        },
        cover: inp.footing.cover,
        long_count: MIN_LONG_BARS,
        long_bar: LONG_BAR,
        gross_bearing: inp.footing.gross_bearing,
        slab: inp.footing.slab,
        top_bars: Layer {
            bar: Bar::N5,
            spacing: 12.0,
        },
        top_cover: inp.footing.top_cover,
    };
    d
}

fn allowed(bars: &[Bar], max_bar: Bar) -> Vec<Bar> {
    bars.iter()
        .copied()
        .filter(|b| b.number() <= max_bar.number())
        .collect()
}

/// Layers in the order they are tried: least area, then wider spacing, then smaller bar.
fn layers(bars: &[Bar], spacings: &[f64], s_max: f64) -> Vec<Layer> {
    let mut v: Vec<Layer> = bars
        .iter()
        .flat_map(|&bar| {
            spacings
                .iter()
                .filter(|&&s| s <= s_max + 1e-9)
                .map(move |&spacing| Layer { bar, spacing })
        })
        .collect();
    v.sort_by(|a, b| {
        a.as_per_ft()
            .total_cmp(&b.as_per_ft())
            .then(b.spacing.total_cmp(&a.spacing))
            .then(a.bar.number().cmp(&b.bar.number()))
    });
    v
}

/// Candidate layers with the fixed parts of `ov` applied. A fixed size is
/// used even above the largest bar allowed and a fixed spacing even past the
/// spacing limits: the checks, not the search, say whether it works.
fn with_override(
    ov: &LayerOverride,
    bars: &[Bar],
    spacings: &[f64],
    s_max: f64,
    max_bar: Bar,
) -> Vec<Layer> {
    let bars = match ov.bar {
        Some(b) => vec![b],
        None => allowed(bars, max_bar),
    };
    match ov.spacing {
        Some(s) => layers(&bars, &[s], f64::INFINITY),
        None => layers(&bars, spacings, s_max),
    }
}

/// Wider spacings first; 4 in. only once every wider layer has been tried.
fn vertical_layers(s_max: f64, max_bar: Bar, ov: &LayerOverride) -> Vec<Layer> {
    let mut v = with_override(ov, &VERTICAL_BARS, &SPACINGS, s_max, max_bar);
    if ov.spacing.is_none() {
        v.extend(with_override(
            ov,
            &VERTICAL_BARS,
            &CLOSE_SPACING,
            s_max,
            max_bar,
        ));
    }
    v
}

/// Longitudinal footing bars: 0.0018 of the gross section (ACI 318-19
/// 7.6.1.1), at least three, unless the engineer fixed the size or count.
fn long_bars(d: &mut Inputs, width_in: f64, t: f64) {
    let ov = &d.design.overrides;
    let bar = ov.long_bar.unwrap_or(LONG_BAR);
    let count = ov
        .long_count
        .unwrap_or_else(|| ((Vals::of(d).rho_long * width_in * t / bar.area()).ceil() as u32).max(MIN_LONG_BARS));
    d.footing.long_bar = bar;
    d.footing.long_count = count;
}

fn passes(r: &Results, groups: &[Group]) -> bool {
    !r.steps.is_empty() && failing(r, groups).is_empty()
}

fn failing(r: &Results, groups: &[Group]) -> Vec<String> {
    r.steps
        .iter()
        .filter(|s| groups.contains(&s.group) && s.check.as_ref().is_some_and(|c| !c.ok))
        .map(|s| s.title.to_lowercase())
        .collect()
}

/// Lightest horizontal layer meeting ACI 318-19 Table 11.6.1, bars each face.
/// A layer the engineer fixed is kept even when it falls short; the sheet says so.
fn horizontal(d: &Inputs, max_bar: Bar) -> Option<Layer> {
    let ov = &d.design.overrides.horiz;
    let h = d.wall.thickness;
    let s_max = crate::own::s_wall(d);
    let rho_min = |bar: Bar| crate::own::rho_h(d, bar);
    let mut spacings = SPACINGS.to_vec();
    spacings.extend(CLOSE_SPACING);
    let cands = with_override(ov, &HORIZONTAL_BARS, &spacings, s_max, max_bar);
    let fit = cands
        .iter()
        .copied()
        .find(|l| cantilever::horiz_layers(d) * l.as_per_ft() >= rho_min(l.bar) * 12.0 * h);
    if ov.is_empty() {
        fit
    } else {
        fit.or_else(|| cands.last().copied())
    }
}

/// Bars for the wall at its current thickness. Footing checks are ignored here.
/// On failure, returns the checks that still fail with the heaviest bars tried.
fn size_wall(d: &mut Inputs, max_bar: Bar) -> Result<(), String> {
    let s_max = crate::own::s_wall(d);
    d.wall.horiz =
        horizontal(d, max_bar).ok_or_else(|| "minimum horizontal reinforcement".to_string())?;
    let ov = d.design.overrides.clone();
    let groups = [Group::WallFlexure, Group::WallShear, Group::WallDetailing];
    if cantilever::single(d) {
        let mut why = Vec::new();
        d.wall.base_bars = None;
        for l in vertical_layers(s_max, max_bar, &ov.stem_soil) {
            d.wall.vert_outside = l;
            d.wall.vert_inside = l;
            let r = analyze(d);
            if passes(&r, &groups) {
                return Ok(());
            }
            why = failing(&r, &groups);
        }
        return Err(why.join(", "));
    }
    let cands = vertical_layers(s_max, max_bar, &ov.stem_front);
    let soil = vertical_layers(s_max, max_bar, &ov.stem_soil);
    // The heaviest allowed soil-face layer, so that span and shear failures can
    // only come from the interior bars or the thickness.
    let heaviest = *soil
        .iter()
        .max_by(|a, b| a.as_per_ft().total_cmp(&b.as_per_ft()))
        .ok_or_else(|| "no bars allowed".to_string())?;
    let mut why = Vec::new();
    let fixed = d.wall.base == BaseFixity::Fixed;
    // Extra soil-face bars at a fixed base, lightest first (no override applies to them).
    let base_cands = if fixed {
        vertical_layers(s_max, max_bar, &LayerOverride::default())
    } else {
        vec![]
    };
    for inside in &cands {
        d.wall.vert_inside = *inside;
        d.wall.vert_outside = heaviest;
        d.wall.base_bars = None;
        let r = analyze(d);
        if !passes(&r, &[Group::WallFlexure, Group::WallShear]) {
            why = failing(
                &r,
                &[Group::WallFlexure, Group::WallShear, Group::WallDetailing],
            );
            continue;
        }
        // Soil face, lightest full-height layer first. At a fixed base the
        // base moment is then taken by extra base bars that are cut off up
        // the wall, so the full-height layer stays the minimum one.
        for outside in &soil {
            d.wall.vert_outside = *outside;
            d.wall.base_bars = None;
            let r = analyze(d);
            if passes(&r, &groups) {
                return Ok(());
            }
            why = failing(&r, &groups);
            for bb in &base_cands {
                d.wall.base_bars = Some(*bb);
                let r = analyze(d);
                if passes(&r, &groups) {
                    return Ok(());
                }
            }
            d.wall.base_bars = None;
        }
    }
    Err(why.join(", "))
}

/// Relative cost of one foot of propped wall: concrete ft³ plus weighted steel ft³.
fn propped_cost(d: &Inputs) -> f64 {
    let (w, f) = (&d.wall, &d.footing);
    let conc = w.thickness / 12.0 * w.height + f.width * f.thickness / 12.0;
    // Steel weight lb/ft over 490 pcf gives ft³ per ft of wall.
    conc + STEEL_COST_RATIO * crate::schedule::steel_weight(d) / 490.0
}

/// For a fixed base: one candidate base-bar layer per bar size (the lightest
/// that passes the wall checks with the chosen full-height bars), each with
/// its own footing; the cheapest passing design.
fn best_base_bars(d: &Inputs, max_bar: Bar, held: Option<Held>) -> Option<Inputs> {
    let s_max = crate::own::s_wall(d);
    let groups = [Group::WallFlexure, Group::WallShear, Group::WallDetailing];
    let mut best: Option<(f64, Inputs)> = None;
    let mut seen: Vec<Bar> = vec![];
    for l in vertical_layers(s_max, max_bar, &LayerOverride::default()) {
        if seen.contains(&l.bar) {
            continue;
        }
        let mut t = d.clone();
        t.wall.base_bars = Some(l);
        if !passes(&analyze(&t), &groups) {
            continue;
        }
        seen.push(l.bar);
        if size_footing(&mut t, max_bar, held) && analyze(&t).all_ok {
            let c = propped_cost(&t);
            if best.as_ref().is_none_or(|(bc, _)| c < *bc - 1e-9) {
                best = Some((c, t));
            }
        }
    }
    best.map(|(_, t)| t)
}

/// Least concrete (width × thickness) from the practical minimums up, narrower
/// first on a tie, then the projection nearest a centred resultant, then the
/// least bottom steel. Taking the narrowest width first instead would thicken a
/// fixed-base footing just to add centred weight.
fn size_footing(d: &mut Inputs, max_bar: Bar, held: Option<Held>) -> bool {
    let r = analyze(d);
    let (fixed, m_base) = (r.fixed, r.m_base);
    let h = d.wall.thickness;
    let proj_min = Vals::of(d).proj_min;
    let bars = with_override(
        &d.design.overrides.footing_bottom,
        &FOOTING_BARS,
        &SPACINGS,
        d.own.s_ftg.unwrap_or(18.0),
        max_bar,
    );
    let sizes = footing_sizes(d, held);

    let hooked = d.wall.base_bars.unwrap_or(d.wall.vert_outside);
    for (width, t) in sizes {
        d.footing.width = width / 12.0;
        d.footing.thickness = t;
        long_bars(d, width, t);
        // A fixed base needs room for the hooked soil-face bars.
        if held.is_none()
            && fixed
            && cantilever::hook_for(d, hooked).ldh
                > t - d.footing.cover - FOOTING_BARS[0].dia() + 1e-9
        {
            continue;
        }
        let max_heel = width - h - proj_min;
        let centred = (width - h) / 2.0;
        let mut heel_cands: Vec<f64> = vec![];
        if let Some(k) = held {
            heel_cands.push(k.heel);
        } else if !fixed {
            // A pinned wall sits centred on its footing: the base passes no
            // moment, so an off-centre wall would only rotate the footing.
            if centred >= proj_min - 1e-9 {
                heel_cands.push(centred);
            }
        } else {
            // 6 in. steps, plus the projection that centres the wall and the largest one.
            let mut heel = proj_min;
            while heel <= max_heel + 1e-9 {
                heel_cands.push(heel);
                heel += PROJECTION_STEP;
            }
            heel_cands.push(centred.round().clamp(proj_min, max_heel));
            heel_cands.push(max_heel);
        }
        let mut heels: Vec<(f64, f64)> = vec![];
        for &heel in &heel_cands {
            d.footing.heel = heel;
            let fs = footing_service(d, m_base);
            if held.is_some() || fs.bearing_ok(d.soil.q_allow) {
                heels.push((fs.e.abs(), heel));
            }
        }
        heels.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        heels.dedup_by(|a, b| a.1 == b.1);
        for (_, heel) in heels {
            d.footing.heel = heel;
            let fs = footing_service(d, m_base);
            // Factored demands depend on the bars only through d (the shear section).
            let mut by_size: Vec<Option<FootingStrength>> = (0..=11).map(|_| None).collect();
            for layer in &bars {
                d.footing.bars = *layer;
                let n = layer.bar.number() as usize;
                let fst = by_size[n].get_or_insert_with(|| footing_strength(d, &fs, fixed));
                if footing_passes(d, &fs, fst, &footing_capacity(d)) {
                    return true;
                }
            }
        }
    }
    if let Some(k) = held {
        held_bars(d, k, max_bar);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::footing_service;
    use crate::inputs::{LoadLine, Loads};
    use crate::soil::presets;

    fn brief(height: f64, soil_height: f64, soil: &str) -> Inputs {
        let mut i = Inputs::default();
        i.wall.height = height;
        i.wall.backfill = soil_height;
        let p = presets().into_iter().find(|p| p.id == soil).unwrap();
        i.soil.preset = p.id;
        i.soil.gamma = p.gamma;
        i.soil.phi = p.phi;
        i.soil.cohesion = p.cohesion;
        i.soil.q_allow = p.q_allow;
        i
    }

    fn failing_titles(d: &Inputs) -> Vec<String> {
        analyze(d)
            .steps
            .iter()
            .filter(|s| s.check.as_ref().is_some_and(|c| !c.ok))
            .map(|s| s.title.clone())
            .collect()
    }

    fn assert_footing_minimums(d: &Inputs) {
        let f = &d.footing;
        let h = d.wall.thickness;
        assert!(
            f.width * 12.0 >= (h + 12.0).max(24.0) - 1e-9,
            "width {}",
            f.width
        );
        assert!(f.heel >= 6.0 - 1e-9, "soil-side projection {}", f.heel);
        assert!(
            f.width * 12.0 - f.heel - h >= 6.0 - 1e-9,
            "interior projection"
        );
        assert!(f.thickness >= 10.0);
        assert!(
            f.long_count as f64 * f.long_bar.area() >= 0.0018 * f.width * 12.0 * f.thickness - 1e-9
        );
        assert!(footing_service(d, analyze(d).m_base).brg.full_contact());
    }

    #[test]
    fn designs_from_height_soil_height_and_soil_type() {
        let d = design_wall(&brief(18.0, 18.0, "silty-sand")).unwrap();
        assert!(analyze(&d).all_ok, "{:?}", failing_titles(&d));
        assert_eq!(d.wall.base, BaseFixity::Pinned);
        assert_footing_minimums(&d);
        // No thinner wall in the list can be reinforced to pass.
        for &t in WALL_THICKNESSES.iter().filter(|&&t| t < d.wall.thickness) {
            let mut thin = d.clone();
            thin.wall.thickness = t;
            assert!(
                size_wall(&mut thin, Bar::N9).is_err(),
                "{t} in. wall should not pass"
            );
        }
        // No lighter interior layer passes the span at the chosen thickness.
        let chosen = d.wall.vert_inside.as_per_ft();
        for l in vertical_layers(
            (3.0 * d.wall.thickness).min(18.0),
            Bar::N9,
            &LayerOverride::default(),
        )
        .into_iter()
        .filter(|l| l.as_per_ft() < chosen - 1e-9)
        {
            let mut light = d.clone();
            light.wall.vert_inside = l;
            assert!(
                !passes(&analyze(&light), &[Group::WallFlexure, Group::WallShear]),
                "{} should not pass",
                l.label()
            );
        }
    }

    #[test]
    fn previous_sizes_do_not_matter() {
        let base = design_wall(&brief(18.0, 18.0, "silty-sand")).unwrap();
        let mut other = brief(18.0, 18.0, "silty-sand");
        other.wall.thickness = 6.0;
        other.wall.vert_inside = Layer {
            bar: Bar::N11,
            spacing: 4.0,
        };
        other.footing.width = 1.0;
        other.footing.thickness = 40.0;
        other.footing.long_count = 0;
        assert_eq!(design_wall(&other).unwrap(), base);
    }

    #[test]
    fn criteria_are_kept() {
        for lateral in [
            LateralMode::AtRest,
            LateralMode::Active,
            LateralMode::EquivalentFluid,
        ] {
            let mut i = brief(14.0, 12.0, "silty-sand");
            i.soil.preset = "custom".into();
            i.soil.q_allow = 2500.0;
            i.soil.lateral = lateral;
            i.soil.efp = 55.0;
            i.wall.fc = 5000.0;
            i.wall.fy = 75000.0;
            i.wall.gamma_c = 145.0;
            i.wall.cover_inside = 1.0;
            i.wall.cover_outside = 2.5;
            i.footing.cover = 3.5;
            i.footing.slab = 5.0;
            let d = design_wall(&i).unwrap();
            assert_eq!(d.soil, i.soil);
            let (w, iw) = (&d.wall, &i.wall);
            assert_eq!(
                (w.fc, w.fy, w.gamma_c, w.cover_inside, w.cover_outside),
                (iw.fc, iw.fy, iw.gamma_c, iw.cover_inside, iw.cover_outside)
            );
            assert_eq!((d.footing.cover, d.footing.slab), (3.5, 5.0));
            assert!(analyze(&d).all_ok, "{lateral:?}: {:?}", failing_titles(&d));
        }
    }

    #[test]
    fn lower_bearing_widens_the_footing() {
        let mut i = brief(18.0, 18.0, "silty-sand");
        i.design.thickness = Some(14.0);
        i.soil.q_allow = 3000.0;
        let high = design_wall(&i).unwrap();
        i.soil.q_allow = 1500.0;
        let low = design_wall(&i).unwrap();
        assert_eq!(low.soil.q_allow, 1500.0);
        assert!(
            low.footing.width > high.footing.width,
            "{} vs {}",
            low.footing.width,
            high.footing.width
        );
        assert!(footing_service(&low, analyze(&low).m_base).brg.q_max() <= 1500.0 + 1e-6);
    }

    #[test]
    fn entered_thickness_is_kept_or_rejected() {
        let mut i = brief(18.0, 18.0, "silty-sand");
        i.design.thickness = Some(14.0);
        let d = design_wall(&i).unwrap();
        assert_eq!(d.wall.thickness, 14.0);
        assert!(analyze(&d).all_ok, "{:?}", failing_titles(&d));
        assert_eq!(d.design.thickness, Some(14.0));

        i.design.thickness = Some(6.0);
        assert!(design_wall(&i).unwrap_err().contains("7.5 in."));

        i.design.thickness = Some(8.0);
        let err = design_wall(&i).unwrap_err();
        assert!(err.contains("The 8 in. wall cannot be reinforced"), "{err}");
    }

    #[test]
    fn user_loads_are_kept() {
        let mut i = brief(14.0, 12.0, "silty-sand");
        i.loads = Loads::legacy(1200.0, 800.0, 250.0);
        let d = design_wall(&i).unwrap();
        assert_eq!(d.loads, i.loads);
        assert!(analyze(&d).all_ok, "{:?}", failing_titles(&d));
        assert_footing_minimums(&d);

        // More surcharge never gives a lighter wall.
        let mut light = i.clone();
        light.loads.lines.retain(|l| l.place != LoadPlace::Backfill);
        let l = design_wall(&light).unwrap();
        assert!(
            l.wall.thickness < d.wall.thickness
                || (l.wall.thickness == d.wall.thickness
                    && l.wall.vert_inside.as_per_ft() <= d.wall.vert_inside.as_per_ft())
        );
    }

    #[test]
    fn largest_bar_is_respected() {
        let mut i = brief(18.0, 18.0, "silty-sand");
        i.design.max_bar = Bar::N6;
        let d = design_wall(&i).unwrap();
        for b in [
            d.wall.vert_inside.bar,
            d.wall.vert_outside.bar,
            d.wall.horiz.bar,
            d.footing.bars.bar,
        ] {
            assert!(b.number() <= 6, "{} exceeds #6", b.label());
        }
        assert!(analyze(&d).all_ok, "{:?}", failing_titles(&d));
    }

    #[test]
    fn fixed_base_on_gross_basis() {
        let mut i = brief(10.0, 8.0, "silty-sand");
        i.wall.base = BaseFixity::Fixed;
        i.footing.gross_bearing = true;
        let d = design_wall(&i).unwrap();
        assert_eq!(d.wall.base, BaseFixity::Fixed);
        assert!(d.footing.gross_bearing);
        let r = analyze(&d);
        assert!(r.all_ok, "{:?}", failing_titles(&d));
        assert!(
            r.steps
                .iter()
                .any(|s| s.title == "Design flexural strength at the base")
        );
        assert_footing_minimums(&d);
    }

    #[test]
    fn shorter_wall_or_better_soil_is_not_thicker() {
        let tall = design_wall(&brief(18.0, 18.0, "silty-sand")).unwrap();
        let short = design_wall(&brief(10.0, 8.0, "silty-sand")).unwrap();
        let sand = design_wall(&brief(18.0, 18.0, "sand-dense")).unwrap();
        assert!(short.wall.thickness <= tall.wall.thickness);
        assert!(sand.wall.thickness <= tall.wall.thickness);
        for d in [&tall, &short, &sand] {
            assert!(analyze(d).all_ok, "{:?}", failing_titles(d));
            assert_footing_minimums(d);
        }
    }

    #[test]
    fn impossible_bearing_is_reported() {
        let mut i = brief(18.0, 18.0, "silty-sand");
        i.soil.q_allow = 50.0;
        let err = design_wall(&i).unwrap_err();
        assert!(err.contains("No footing"), "{err}");
    }

    #[test]
    fn rejects_an_incomplete_brief() {
        let mut i = brief(18.0, 20.0, "silty-sand");
        assert!(design_wall(&i).is_err());
        i.wall.backfill = 18.0;
        i.soil.preset = "custom".into();
        assert!(design_wall(&i).is_ok());

        let mut q = i.clone();
        q.soil.q_allow = 0.0;
        assert!(design_wall(&q).unwrap_err().contains("qₐ"));
        let mut fc = i.clone();
        fc.wall.fc = -1.0;
        assert!(design_wall(&fc).unwrap_err().contains("f′c"));
        let mut efp = i.clone();
        efp.soil.lateral = LateralMode::EquivalentFluid;
        efp.soil.efp = 0.0;
        assert!(design_wall(&efp).unwrap_err().contains("equivalent fluid"));
        let mut cover = i.clone();
        cover.footing.cover = 2.0;
        assert!(design_wall(&cover).unwrap_err().contains("3 in."));

        let mut neg = brief(18.0, 18.0, "silty-sand");
        neg.loads.lines[0].value = -10.0;
        assert!(
            design_wall(&neg)
                .unwrap_err()
                .contains("Dead load on top of wall")
        );
    }

    #[test]
    fn snow_is_kept_and_carried() {
        let mut i = brief(14.0, 12.0, "silty-sand");
        i.design.thickness = Some(12.0);
        i.soil.q_allow = 1500.0;
        let plain = design_wall(&i).unwrap();
        i.loads.lines.push(LoadLine::new(
            "Roof snow",
            LoadKind::Snow,
            LoadPlace::WallTop,
            3000.0,
        ));
        let snow = design_wall(&i).unwrap();
        assert_eq!(snow.loads, i.loads);
        assert!(analyze(&snow).all_ok, "{:?}", failing_titles(&snow));
        assert!(
            snow.footing.width > plain.footing.width,
            "{} vs {}",
            snow.footing.width,
            plain.footing.width
        );
        let fs = footing_service(&snow, analyze(&snow).m_base);
        assert_eq!(fs.service_name, "D + L + 0.7S");
        assert!(fs.brg.q_max() <= 1500.0 + 1e-6);
    }

    #[test]
    fn roof_live_and_snow_are_not_added() {
        let mut i = brief(14.0, 12.0, "silty-sand");
        i.loads.lines.push(LoadLine::new(
            "Roof live",
            LoadKind::RoofLive,
            LoadPlace::WallTop,
            600.0,
        ));
        i.loads.lines.push(LoadLine::new(
            "Snow",
            LoadKind::Snow,
            LoadPlace::WallTop,
            900.0,
        ));
        let d = design_wall(&i).unwrap();
        let fs = footing_service(&d, analyze(&d).m_base);
        let (v_lr, _) = fs.sum(
            &crate::inputs::Factors {
                d: 1.0,
                l: 1.0,
                lr: 1.0,
                s: 0.0,
            },
            1.0,
        );
        let (v_s, _) = fs.sum(
            &crate::inputs::Factors {
                d: 1.0,
                l: 1.0,
                lr: 0.0,
                s: 0.7,
            },
            1.0,
        );
        assert!((v_s - v_lr - 30.0).abs() < 1e-9);
        // The service resultant carries the snow but not the roof live load as well.
        assert!((fs.vs - v_s).abs() < 1e-9, "{} vs {}", fs.vs, v_s);
        let names = |key: &str| -> Vec<String> {
            let sn = ses_codes::combos::snow_factors(key).unwrap();
            crate::calc::strength_combos(&d.loads, &sn, true, &Vals::of(&d)).into_iter().map(|c| c.name).collect()
        };
        // ASCE 7-22 snow is strength level: 1.0S primary, 0.3S with 1.6L.
        let n22 = names("asce-7-22");
        assert!(
            n22.contains(&"1.2D + 1.0S + 1.0L + 1.6H".to_string())
                && n22.contains(&"1.2D + 1.6L + 0.3S + 1.6H".to_string())
                && n22.contains(&"1.2D + 1.6L + 0.5Lr + 1.6H".to_string()),
            "{n22:?}"
        );
        let n16 = names("asce-7-16");
        assert!(n16.contains(&"1.2D + 1.6S + 1.0L + 1.6H".to_string()), "{n16:?}");
    }

    #[test]
    fn lower_bearing_widens_the_footing_with_a_load_list() {
        let mut i = brief(16.0, 14.0, "silty-sand");
        i.design.thickness = Some(12.0);
        i.loads.lines = vec![
            LoadLine::new("Roof dead", LoadKind::Dead, LoadPlace::WallTop, 400.0),
            LoadLine::new("Roof snow", LoadKind::Snow, LoadPlace::WallTop, 500.0),
            LoadLine::new("Floor dead", LoadKind::Dead, LoadPlace::WallTop, 300.0),
            LoadLine::new("Floor live", LoadKind::Live, LoadPlace::WallTop, 600.0),
            LoadLine::new("Driveway", LoadKind::Live, LoadPlace::Backfill, 100.0),
        ];
        i.soil.q_allow = 3000.0;
        let high = solve(&i);
        i.soil.q_allow = 1200.0;
        let low = solve(&i);
        assert!(high.ok && low.ok, "{} / {}", high.message, low.message);
        assert!(low.inputs.footing.width > high.inputs.footing.width);
        assert!(
            analyze(&low.inputs).all_ok,
            "{:?}",
            failing_titles(&low.inputs)
        );
    }

    #[test]
    fn unsolvable_criteria_still_resize_the_footing() {
        let mut i = brief(18.0, 18.0, "silty-sand");
        i.soil.q_allow = 50.0;
        let s = solve(&i);
        assert!(!s.ok && s.message.contains("No footing"), "{}", s.message);
        // The footing shown is the one entered, not the largest size tried
        // (that showed as a 24 ft footing and read like a design).
        assert_eq!(s.inputs.footing.width, i.footing.width);
        assert_eq!(s.inputs.footing.thickness, i.footing.thickness);
        assert_eq!(s.inputs.soil.q_allow, 50.0);

        let mut bad = i.clone();
        bad.wall.height = 0.0;
        let s = solve(&bad);
        assert!(!s.ok && s.inputs == bad);
    }

    #[test]
    fn old_saved_loads_become_lines() {
        let mut v = serde_json::to_value(Inputs::default()).unwrap();
        v["loads"] = serde_json::json!({ "dead": 516.0, "live": 480.0, "surcharge": 40.0 });
        let i: Inputs = serde_json::from_value(v).unwrap();
        assert_eq!(i, Inputs::default());
        let back: Inputs = serde_json::from_value(serde_json::to_value(&i).unwrap()).unwrap();
        assert_eq!(back, i);
    }

    #[test]
    fn a_fixed_bar_size_is_kept_and_the_spacing_designed() {
        let mut i = Inputs::cantilever_example();
        i.design.overrides.stem_soil.bar = Some(Bar::N6);
        let s = solve(&i);
        assert!(s.ok, "{}", s.message);
        assert_eq!(s.inputs.wall.vert_outside.bar, Bar::N6);
        assert!(s.message.starts_with("What-if"), "{}", s.message);
        assert!(analyze(&s.inputs).all_ok);
    }

    #[test]
    fn a_fixed_layer_above_the_largest_bar_is_still_used() {
        let mut i = Inputs::cantilever_example();
        i.design.max_bar = Bar::N5;
        i.design.overrides.footing_top = LayerOverride {
            bar: Some(Bar::N7),
            spacing: Some(12.0),
        };
        let s = solve(&i);
        assert_eq!(
            s.inputs.footing.top_bars,
            Layer {
                bar: Bar::N7,
                spacing: 12.0
            }
        );
    }

    #[test]
    fn a_failing_override_shows_the_designed_wall_with_those_bars() {
        let mut i = Inputs::cantilever_example();
        let free = solve(&i).inputs;
        let light = Layer {
            bar: Bar::N4,
            spacing: 18.0,
        };
        i.design.overrides.stem_soil = LayerOverride {
            bar: Some(light.bar),
            spacing: Some(light.spacing),
        };
        let s = solve(&i);
        assert!(!s.ok);
        assert_eq!(s.inputs.wall.vert_outside, light);
        // Everything else is the free design.
        assert_eq!(s.inputs.wall.thickness, free.wall.thickness);
        assert_eq!(s.inputs.footing.width, free.footing.width);
        assert!(!analyze(&s.inputs).all_ok);
        assert!(s.message.contains("Failing:"), "{}", s.message);
        assert!(
            s.message.contains("design flexural strength"),
            "{}",
            s.message
        );
    }

    #[test]
    fn propped_wall_keeps_fixed_footing_and_horizontal_bars() {
        let mut i = Inputs::default();
        i.design.overrides.footing_bottom = LayerOverride {
            bar: Some(Bar::N6),
            spacing: Some(12.0),
        };
        i.design.overrides.horiz.bar = Some(Bar::N5);
        i.design.overrides.long_count = Some(4);
        let s = solve(&i);
        assert!(s.ok, "{}", s.message);
        assert_eq!(s.inputs.footing.bars.bar, Bar::N6);
        assert_eq!(s.inputs.footing.bars.spacing, 12.0);
        assert_eq!(s.inputs.wall.horiz.bar, Bar::N5);
        assert_eq!(s.inputs.footing.long_count, 4);
    }

    #[test]
    fn fixed_base_cuts_off_the_soil_face_base_bars() {
        let mut i = Inputs::default();
        i.wall.base = BaseFixity::Fixed;
        let s = solve(&i);
        assert!(s.ok, "{}", s.message);
        let d = s.inputs;
        let r = analyze(&d);
        let bb = d.wall.base_bars.expect("base bars at a fixed base");
        // The full-height soil-face layer is the lightest that meets the limits.
        assert_eq!(d.wall.vert_outside.bar, Bar::N4);
        assert!(
            r.base_bar_top > 0.0 && r.base_bar_top < d.wall.height,
            "{}",
            r.base_bar_top
        );
        // Running the base bars full height would weigh more.
        let mut full = d.clone();
        full.wall.vert_outside = Layer {
            bar: bb.bar,
            spacing: bb.spacing,
        };
        full.wall.base_bars = None;
        assert!(crate::schedule::steel_weight(&d) < crate::schedule::steel_weight(&full));
        let hk = cantilever::hook_for(&d, bb);
        assert!(hk.ldh <= hk.avail + 1e-9);
        assert!(
            crate::schedule::schedule(&d)
                .iter()
                .any(|row| row.mark == "V3")
        );
    }

    #[test]
    fn a_pinned_wall_sits_centred_on_its_footing() {
        for (h, dl, gross) in [
            (10.0, 516.0, false),
            (14.0, 2000.0, true),
            (12.0, 2000.0, true),
            (18.0, 516.0, false),
        ] {
            let mut i = Inputs::default();
            i.wall.height = h;
            i.wall.backfill = h;
            i.footing.gross_bearing = gross;
            i.loads = Loads::legacy(dl, 480.0, 40.0);
            let s = solve(&i);
            let d = &s.inputs;
            if !s.ok {
                // Gross basis, 14 ft of soil: no footing passes (this used to
                // come back as a "centred" 24 ft × 36 in. footing). Shown is
                // the footing entered, and the message says why.
                assert!(gross, "H={h}: {}", s.message);
                assert!(s.message.contains("Gross bearing basis"), "{}", s.message);
                assert_eq!(d.footing.width, i.footing.width);
                continue;
            }
            let interior = d.footing.width * 12.0 - d.footing.heel - d.wall.thickness;
            assert!(
                (interior - d.footing.heel).abs() < 1e-9,
                "H={h}: {} vs {}",
                interior,
                d.footing.heel
            );
        }
    }

    #[test]
    fn pinned_base_has_no_base_bars() {
        let d = solve(&Inputs::default()).inputs;
        assert!(d.wall.base_bars.is_none());
        assert_eq!(analyze(&d).base_bar_top, 0.0);
    }

    #[test]
    fn p_delta_grows_with_the_load_on_top() {
        let mut lo = Inputs::default();
        lo.design.thickness = Some(12.0);
        let d_lo = solve(&lo).inputs;
        let mut hi = d_lo.clone();
        hi.loads = Loads::legacy(8000.0, 480.0, 40.0);
        let (r_lo, r_hi) = (analyze(&d_lo), analyze(&hi));
        assert!(r_lo.magnifier > 1.0);
        assert!(r_hi.magnifier > r_lo.magnifier);
        assert!(r_hi.mu_span > r_lo.mu_span);
        // First-order service moment is unchanged: the load is concentric.
        assert_eq!(r_hi.m_max, r_lo.m_max);
    }

    #[test]
    fn switching_wall_type_switches_the_bearing_basis() {
        let mut i = Inputs::cantilever_example();
        assert!(i.footing.gross_bearing);
        i.set_kind(WallType::Propped);
        assert!(!i.footing.gross_bearing);
        assert_eq!(i.soil.lateral, LateralMode::AtRest);
        i.set_kind(WallType::Cantilever);
        assert!(i.footing.gross_bearing);
    }

    #[test]
    fn gross_basis_with_overburden_above_qa_is_flagged() {
        let mut i = Inputs::default();
        i.footing.gross_bearing = true; // 120 pcf × 18 ft = 2,160 psf > 2,000
        let r = analyze(&solve(&i).inputs);
        assert!(r.warnings.iter().any(|w| w.contains("Gross bearing basis")));
        i.footing.gross_bearing = false;
        let r = analyze(&solve(&i).inputs);
        assert!(!r.warnings.iter().any(|w| w.contains("Gross bearing basis")));
    }

    #[test]
    fn overrides_are_left_out_of_saved_designs_until_set() {
        let v = serde_json::to_value(Inputs::default()).unwrap();
        assert!(v.pointer("/design/overrides").is_none());
    }

    #[test]
    fn saved_designs_without_options_load() {
        let mut v = serde_json::to_value(Inputs::default()).unwrap();
        v.as_object_mut().unwrap().remove("design").unwrap();
        let i: Inputs = serde_json::from_value(v).unwrap();
        assert_eq!(i.design.thickness, None);
        assert_eq!(i.design.max_bar, Bar::N9);
    }
}

// ------------------------------------------------------------------ cantilever wall

/// Cantilever criteria the search cannot design from.
pub(crate) fn validate_cantilever(inp: &Inputs) -> Result<Vec<f64>, String> {
    let c = &inp.cant;
    let s = &inp.soil;
    if !(c.slope.is_finite() && c.slope >= 0.0) {
        return Err("Enter a backfill slope of zero degrees or more.".into());
    }
    if !matches!(s.lateral, LateralMode::EquivalentFluid | LateralMode::IbcTable) && c.slope > 0.0 && c.slope >= s.phi {
        return Err(format!(
            "The backfill slope ({}°) must be flatter than the friction angle φ = {}°.",
            trim(c.slope),
            trim(s.phi)
        ));
    }
    if !(c.toe_soil.is_finite() && c.toe_soil >= 0.0) {
        return Err("Enter the soil height on the other side as zero or more.".into());
    }
    if cantilever::pushes_back(inp) {
        if c.toe_soil > inp.wall.backfill.min(inp.wall.height) + 1e-9 {
            return Err("The soil on the other side is higher than the backfill. Enter the higher side as the backfill.".into());
        }
        if c.passive {
            return Err("With both sides filled, the soil on the other side already pushes back. Turn off passive resistance: it is the same soil.".into());
        }
    }
    if let Some(mu) = c.friction
        && !(mu.is_finite() && mu > 0.0 && mu <= 1.0)
    {
        return Err(
            "Enter a base friction coefficient between 0 and 1, or leave it blank for tan(⅔φ)."
                .into(),
        );
    }
    if !(c.fs_overturning.is_finite() && c.fs_overturning >= 1.0)
        || !(c.fs_sliding.is_finite() && c.fs_sliding >= 1.0)
    {
        return Err("Enter safety factors of at least 1.0.".into());
    }
    if !(c.wind_top.is_finite()
        && c.wind_top >= 0.0
        && c.seismic_top.is_finite()
        && c.seismic_top >= 0.0)
    {
        return Err(
            "Enter the wind and seismic loads at the top of the wall as zero or more (plf).".into(),
        );
    }
    if !c.top_ecc.is_finite() {
        return Err("Enter a number for the eccentricity of the load on top of the wall.".into());
    }
    if !(inp.footing.top_cover.is_finite() && inp.footing.top_cover >= 0.0) {
        return Err("Enter a footing top cover of zero or more.".into());
    }
    let t = validate(inp)?;
    Ok(t.into_iter()
        .filter(|&t| t >= Vals::of(inp).h_min - 1e-9 || inp.design.thickness.is_some())
        .collect())
}

/// Stem bars at the current thickness: horizontal per Table 11.6.1, the lightest
/// exposed-face layer, and for each bar size the lightest soil-face layer that
/// passes. Smaller bars need a shorter hook and so a thinner footing, so the
/// footing search decides between them.
fn size_stem(d: &mut Inputs, max_bar: Bar) -> Result<Vec<Layer>, String> {
    let s_max = crate::own::s_wall(d);
    d.wall.horiz =
        horizontal(d, max_bar).ok_or_else(|| "minimum horizontal reinforcement".to_string())?;
    // Exposed face: lightest layer allowed, with cover for that bar, that
    // carries any moment from the load at the top pushing toward the backfill.
    let ov = d.design.overrides.clone();
    let mut cover_ok = false;
    // One curtain: no exposed-face layer; the curtain is checked both ways below.
    let front_cands = if cantilever::single(d) {
        vec![d.wall.vert_outside]
    } else {
        vertical_layers(s_max, max_bar, &ov.stem_front)
    };
    let front = if cantilever::single(d) {
        cover_ok = true;
        Some(d.wall.vert_outside)
    } else {
        front_cands
            .iter()
            .copied()
            .find(|l| {
                if d.wall.cover_inside < crate::own::face_cover(d, l.bar) - 1e-9 {
                    return false;
                }
                cover_ok = true;
                d.wall.vert_inside = *l;
                cantilever::front_passes(d)
            })
            // Fixed by the engineer: keep it and let the sheet show what fails.
            .or_else(|| {
                (!ov.stem_front.is_empty())
                    .then(|| front_cands.first().copied())
                    .flatten()
            })
    };
    d.wall.vert_inside = front.ok_or_else(|| {
        if cover_ok {
            "exposed-face flexure from the load at the top".to_string()
        } else {
            "exposed-face cover is too small for any bar".to_string()
        }
    })?;
    let mut why = String::new();
    let mut found: Vec<Layer> = vec![];
    // 4 in. spacing only when no wider spacing works with any bar.
    let mut tiers = vec![with_override(
        &ov.stem_soil,
        &VERTICAL_BARS,
        &SPACINGS,
        s_max,
        max_bar,
    )];
    if ov.stem_soil.spacing.is_none() {
        tiers.push(with_override(
            &ov.stem_soil,
            &VERTICAL_BARS,
            &CLOSE_SPACING,
            s_max,
            max_bar,
        ));
    }
    for tier in tiers {
        for l in tier {
            if found.iter().any(|f| f.bar == l.bar) {
                continue;
            }
            d.wall.vert_outside = l;
            if cantilever::stem_passes(d) {
                found.push(l);
            } else if found.is_empty() {
                why = failing(
                    &analyze(d),
                    &[Group::WallFlexure, Group::WallShear, Group::WallDetailing],
                )
                .join(", ");
            }
        }
        if !found.is_empty() {
            break;
        }
    }
    if found.is_empty() {
        Err(if why.is_empty() {
            "stem checks".into()
        } else {
            why
        })
    } else {
        Ok(found)
    }
}

/// In-place cost of a unit volume of reinforcing steel relative to concrete
/// (formed, placed and finished). A rough ratio, used only to rank designs.
const STEEL_COST_RATIO: f64 = 30.0;

/// Relative cost of one foot of cantilever wall: concrete ft³ plus weighted steel ft³.
fn cantilever_cost(d: &Inputs) -> f64 {
    let (w, f) = (&d.wall, &d.footing);
    let conc = w.thickness / 12.0 * w.height + f.width * f.thickness / 12.0;
    let inside = if cantilever::single(d) {
        0.0
    } else {
        w.vert_inside.as_per_ft()
    };
    let steel_in2_ft = (w.vert_outside.as_per_ft() + inside) * (w.height + f.thickness / 12.0)
        + cantilever::horiz_layers(d) * w.horiz.as_per_ft() * w.height
        + (f.bars.as_per_ft() + f.top_bars.as_per_ft()) * f.width
        + f.long_count as f64 * f.long_bar.area();
    conc + STEEL_COST_RATIO * steel_in2_ft / 144.0
}

/// Toe lengths to try for a footing width, in., nearest a third of the width first.
fn toe_candidates(width: f64, h: f64, proj_min: f64) -> Vec<f64> {
    let max_toe = width - h - proj_min;
    let mut v = vec![];
    let mut toe = proj_min;
    while toe <= max_toe + 1e-9 {
        v.push(toe);
        toe += PROJECTION_STEP;
    }
    v.sort_by(|a, b| (a - width / 3.0).abs().total_cmp(&(b - width / 3.0).abs()));
    v
}

/// Footing for the stem: the least concrete (width × thickness) that is
/// stable and passes every footing check, then the lightest bars.
fn size_cantilever_footing(d: &mut Inputs, max_bar: Bar, held: Option<Held>) -> bool {
    let h = d.wall.thickness;
    let ov = d.design.overrides.clone();
    let s_most = d.own.s_ftg.unwrap_or(18.0);
    let bars = with_override(&ov.footing_bottom, &FOOTING_BARS, &SPACINGS, s_most, max_bar);
    let tops: Vec<Layer> = with_override(&ov.footing_top, &FOOTING_BARS, &SPACINGS, s_most, max_bar)
        .into_iter()
        .filter(|l| {
            !ov.footing_top.is_empty() || d.footing.top_cover >= crate::own::face_cover(d, l.bar) - 1e-9
        })
        .collect();
    let sizes = footing_sizes(d, held);
    let fs_ot = d.cant.fs_overturning;
    let q_allow = d.soil.q_allow;
    for (width, t) in sizes {
        d.footing.width = width / 12.0;
        d.footing.thickness = t;
        long_bars(d, width, t);
        // The hook needs room: skip thicknesses that cannot develop the stem bars.
        if held.is_none()
            && cantilever::hook(d).ldh > t - d.footing.cover - FOOTING_BARS[0].dia() + 1e-9 {
            continue;
        }
        let toes = match held {
            Some(k) => vec![width - h - k.heel],
            None => toe_candidates(width, h, Vals::of(d).proj_min),
        };
        for toe in toes {
            d.footing.heel = width - h - toe;
            let m = Model::new(d);
            let st = cantilever::stability(d, &m);
            if !(st.overturning_ok(fs_ot) && st.sliding_ok() && st.bearing_ok(q_allow)) {
                continue;
            }
            // Lightest bottom bars, then lightest top bars, that pass.
            let mut found = false;
            for bot in &bars {
                d.footing.bars = *bot;
                for top in &tops {
                    d.footing.top_bars = *top;
                    let f = cantilever::footing(d, &m);
                    if cantilever::footing_ok(d, &m, &f) {
                        found = true;
                        break;
                    }
                }
                if found {
                    break;
                }
            }
            if found {
                return true;
            }
        }
    }
    if let Some(k) = held {
        held_bars(d, k, max_bar);
    }
    false
}

fn search_cantilever(inp: &Inputs, held: Option<Held>) -> (Inputs, Result<(), String>) {
    let thicknesses = match validate_cantilever(inp) {
        Ok(t) => t,
        Err(e) => return (inp.clone(), Err(e)),
    };
    let max_bar = inp.design.max_bar;
    let mut d = with_assumptions(inp);
    d.wall.base = BaseFixity::Fixed;
    d.footing.gross_bearing = true;
    let mut stem_fail = String::new();
    let mut stem_found = false;
    let mut best: Option<(f64, Inputs)> = None;
    // One curtain at the soil face unless the engineer picks a layout or
    // asks for the cheapest (11.7.2.3 lets a cantilever retaining wall have
    // one curtain at any thickness); two curtains only when no single-curtain
    // stem passes.
    let tiers: Vec<Vec<Curtain>> = if inp.design.curtain_cheapest {
        vec![Curtain::ALL.to_vec()]
    } else {
        match inp.design.curtain {
            Some(c) => vec![vec![c]],
            None => vec![vec![Curtain::SoilFace], vec![Curtain::Double]],
        }
    };
    for curtains in &tiers {
        if best.is_some() {
            break;
        }
        for &t in &thicknesses {
            for &curtain in curtains {
                d.wall.thickness = t;
                d.wall.curtain = curtain;
                let cands = match size_stem(&mut d, max_bar) {
                    Ok(c) => c,
                    Err(why) => {
                        stem_fail = why;
                        continue;
                    }
                };
                stem_found = true;
                for l in cands {
                    d.wall.vert_outside = l;
                    if curtain.single() {
                        d.wall.vert_inside = l;
                    }
                    // Even the stem concrete alone costs more than the best design so far.
                    if best
                        .as_ref()
                        .is_some_and(|(c, _)| t / 12.0 * d.wall.height >= *c)
                    {
                        continue;
                    }
                    if size_cantilever_footing(&mut d, max_bar, held) && analyze(&d).all_ok {
                        let cost = cantilever_cost(&d);
                        if best.as_ref().is_none_or(|(c, _)| cost < *c - 1e-9) {
                            best = Some((cost, d.clone()));
                        }
                    }
                }
            }
        }
    }
    if let Some((_, b)) = best {
        return (b, Ok(()));
    }
    // Nothing passed: show the layout the engineer asked for, else one curtain.
    let shown = inp.design.curtain.unwrap_or(Curtain::SoilFace);
    if d.wall.curtain != shown {
        d.wall.curtain = shown;
        let _ = size_stem(&mut d, max_bar);
    }
    if shown.single() {
        d.wall.vert_inside = d.wall.vert_outside;
    }
    // Nothing passed: leave the engineer's footing, or one of a reasonable
    // size, so the sheet shows why.
    if let Some(k) = held {
        // The lightest stem layer that passes the stem checks, not the
        // heaviest tried while looking for a footing.
        if stem_found && let Ok(c) = size_stem(&mut d, max_bar) {
            d.wall.vert_outside = c[0];
            if d.wall.curtain.single() {
                d.wall.vert_inside = c[0];
            }
        }
        held_bars(&mut d, k, max_bar);
    } else if !stem_found || !analyze(&d).all_ok {
        let hh = d.wall.height + d.footing.thickness / 12.0;
        d.footing.width = ((0.6 * hh * 2.0).ceil() / 2.0).min(MAX_FOOTING_WIDTH);
        d.footing.heel = (d.footing.width * 12.0 * 2.0 / 3.0 - d.wall.thickness)
            .max(Vals::of(&d).proj_min)
            .round();
    }
    let bars = format!("{} bars or lighter", max_bar.label());
    let why = if stem_found {
        let ev = Eval::new(&d);
        let mut parts = vec![];
        if !ev.stab.overturning_ok(d.cant.fs_overturning) {
            parts.push("overturning");
        }
        if !ev.stab.sliding_ok() {
            parts.push("sliding");
        }
        if !ev.stab.bearing_ok(d.soil.q_allow) {
            parts.push("bearing");
        }
        let gov = if parts.is_empty() {
            "the footing strength checks".to_string()
        } else {
            parts.join(", ")
        };
        let mut msg = if held.is_some() {
            format!(
                "Your {} ft × {} in. footing does not pass: {} governs.",
                trim(d.footing.width),
                trim(d.footing.thickness),
                gov
            )
        } else {
            format!(
                "No footing up to {} ft wide and {} in. thick passes; at the size shown, {} governs.",
                trim(MAX_FOOTING_WIDTH),
                trim(MAX_FOOTING_THICKNESS),
                gov
            )
        };
        if parts.contains(&"sliding") && !d.cant.passive {
            msg.push_str(" Sliding often governs tall walls: count passive resistance if the toe soil is permanent, use a report value for base friction, or add a shear key.");
        }
        msg
    } else if let Some(t) = inp.design.thickness {
        format!(
            "The {} in. stem cannot be reinforced to pass with {bars}. Failing: {stem_fail}. Enter a thicker stem, allow larger bars, or leave the thickness blank.",
            trim(t)
        )
    } else {
        format!(
            "No stem thickness up to {} in. passes with {bars}. Failing: {stem_fail}.",
            trim(WALL_THICKNESSES[WALL_THICKNESSES.len() - 1])
        )
    };
    (d, Err(why))
}

/// The stem bars in words, for the design summary.
fn stem_bars_text(d: &Inputs) -> String {
    let w = &d.wall;
    match w.curtain {
        Curtain::Double => format!(
            "soil face {}, exposed face {}, horizontal {} each face{}",
            w.vert_outside.label(),
            w.vert_inside.label(),
            w.horiz.label(),
            if d.design.curtain.is_none() && !d.design.curtain_cheapest {
                " (two curtains: no single-curtain stem passes)"
            } else {
                ""
            }
        ),
        Curtain::SoilFace => format!(
            "single curtain at the soil face, vertical {}, horizontal {} in one layer",
            w.vert_outside.label(),
            w.horiz.label()
        ),
        Curtain::Center => format!(
            "single curtain at mid-thickness, vertical {}, horizontal {} in one layer",
            w.vert_outside.label(),
            w.horiz.label()
        ),
    }
}

fn cantilever_summary(d: &Inputs) -> String {
    let (w, f, c) = (&d.wall, &d.footing, &d.cant);
    let toe = f.width * 12.0 - f.heel - w.thickness;
    let ev = Eval::new(d);
    format!(
        "Designed a {} in. cantilever stem: {}. Footing {} ft wide × {} in. thick, toe {} in., heel {} in.; bottom {}, top {}, {} {} longitudinal. Overturning FS {}, sliding {}, service q_max {} psf (qₐ = {} psf). Backfill slope {}°, {} on top of wall at e = {} in.{}; {} bars or lighter.",
        trim(w.thickness),
        stem_bars_text(d),
        trim(f.width),
        trim(f.thickness),
        trim(toe),
        trim(f.heel),
        f.bars.label(),
        f.top_bars.label(),
        f.long_count,
        f.long_bar.label(),
        commas(ev.stab.worst_ot(d.cant.fs_overturning).0, 2),
        if ev.stab.slab {
            "held by the floor slab".to_string()
        } else {
            format!("FS {}", commas(ev.stab.worst_sl().0, 2))
        },
        commas(
            ev.stab
                .cases
                .iter()
                .map(|k| k.brg.q_max())
                .fold(0.0, f64::max),
            0
        ),
        commas(d.soil.q_allow, 0),
        trim(c.slope),
        if d.service(LoadPlace::WallTop) > 0.0 {
            format!(
                "{} plf service",
                commas(d.service(LoadPlace::WallTop), 0)
            )
        } else {
            "no load".into()
        },
        trim(c.top_ecc),
        {
            let mut t = String::new();
            if c.wind_top > 0.0 {
                t.push_str(&format!(", W = {} plf", commas(c.wind_top, 0)));
            }
            if c.seismic_top > 0.0 {
                t.push_str(&format!(", E = {} plf", commas(c.seismic_top, 0)));
            }
            if !t.is_empty() {
                t.push_str(" horizontal at the top, both ways");
            }
            t.push_str(&seismic_summary_clause(d));
            t
        },
        d.design.max_bar.label(),
    )
}

/// aj's basement wall (2026-12-09): 10 ft wall, 9.5 ft of soil, pinned base,
/// supported at the top, qₐ = 1,500 psf, EFP 40 pcf. A 3 ft footing should
/// do; the sheet showed a 24 ft one.
#[cfg(test)]
mod basement_wall_regression {
    use super::*;
    use crate::calc::footing_service;
    use crate::inputs::{LoadLine, Loads};

    fn aj_wall(gross: bool) -> Inputs {
        let mut i = Inputs::default();
        i.wall.height = 10.0;
        i.wall.backfill = 9.5;
        i.wall.thickness = 8.0;
        i.wall.base = BaseFixity::Pinned;
        i.wall.fc = 2500.0;
        i.soil.gamma = 110.0;
        i.soil.phi = 35.0;
        i.soil.q_allow = 1500.0;
        i.soil.lateral = LateralMode::EquivalentFluid;
        i.soil.efp = 40.0;
        i.loads = Loads {
            lines: vec![
                LoadLine::new("Surcharge", LoadKind::Live, LoadPlace::Backfill, 40.0),
                LoadLine::new("Roof, snow, floor", LoadKind::Dead, LoadPlace::WallTop, 594.0),
                LoadLine::new("Floor", LoadKind::Live, LoadPlace::WallTop, 480.0),
            ],
        };
        i.design.max_bar = Bar::N6;
        // aj's footing: 3 ft × 12 in., wall centred (14 in. each side).
        i.footing.width = 3.0;
        i.footing.thickness = 12.0;
        i.footing.heel = 14.0;
        i.footing.gross_bearing = gross;
        i
    }

    /// Net basis, by hand: V = 594 + 480 (top) + 150 × 8/12 × 10 = 1,000
    /// (wall) + 150 × 3 × 1 = 450 (footing) = 2,524 lb/ft, centred, so
    /// q = 2,524 / 3 = 841 psf ≤ 1,500. The 3 ft footing passes as entered.
    #[test]
    fn three_foot_footing_passes_on_a_net_basis_and_is_kept() {
        let i = aj_wall(false);
        let y = check_yours(&i);
        assert!(y.ok, "{}", y.message);
        assert_eq!(y.inputs.footing.width, 3.0);
        assert_eq!(y.inputs.footing.thickness, 12.0);
        assert_eq!(y.inputs.wall.thickness, 8.0);
        let fs = footing_service(&y.inputs, 0.0);
        assert!((fs.vs - 2524.0).abs() < 0.5, "V = {}", fs.vs);
        assert!(fs.e.abs() < 1e-9);
        assert!((fs.brg.q_max() - 2524.0 / 3.0).abs() < 0.5);
        // The designer's own wall is narrower still, and never 24 ft.
        let o = optimize(&i);
        assert!(o.ok, "{}", o.message);
        assert!(o.inputs.footing.width <= 3.0);
    }

    /// Gross basis, by hand: the soil over the 14 in. projection,
    /// 110 × 9.5 × 14/12 = 1,219 lb/ft, and the surcharge 40 × 14/12 = 47
    /// lb/ft sit on the soil side only. V = 3,790, e = 0.306 ft, so
    /// q_max = 3,790/3 × (1 + 6 × 0.306/3) = 2,037 psf > 1,500.
    /// No width helps (the projection grows with it), which is why the old
    /// search ran to its 24 ft × 36 in. limit and showed that.
    #[test]
    fn gross_basis_fails_and_says_why_without_a_24_ft_footing() {
        let i = aj_wall(true);
        let y = check_yours(&i);
        assert!(!y.ok);
        assert_eq!(y.inputs.footing.width, 3.0);
        let fs = footing_service(&y.inputs, 0.0);
        assert!((fs.vs - 3790.0).abs() < 1.0, "V = {}", fs.vs);
        assert!((fs.brg.q_max() - 2037.0).abs() < 2.0, "q = {}", fs.brg.q_max());
        assert!(y.message.contains("soil bearing pressure"), "{}", y.message);
        assert!(y.message.contains("Gross bearing basis"), "{}", y.message);
        assert!(y.message.contains("On a net basis"), "{}", y.message);

        let o = optimize(&i);
        assert!(!o.ok);
        assert!(o.inputs.footing.width < MAX_FOOTING_WIDTH, "{}", o.inputs.footing.width);
        assert!(o.inputs.footing.thickness < MAX_FOOTING_THICKNESS);
        // The wall that passed first, not the thickest tried for the footing's sake.
        assert_eq!(o.inputs.wall.thickness, 8.0);
    }

    /// Your design keeps every size you entered, even ones that fail.
    #[test]
    fn your_sizes_are_never_changed() {
        for gross in [false, true] {
            let mut i = aj_wall(gross);
            i.footing.width = 1.5;
            i.footing.heel = 5.0;
            i.wall.thickness = 7.5;
            let y = check_yours(&i);
            assert_eq!(
                (y.inputs.wall.thickness, y.inputs.footing.width, y.inputs.footing.heel),
                (7.5, 1.5, 5.0)
            );
        }
        let mut c = Inputs::cantilever_example();
        c.footing.width = 4.0;
        let y = check_yours(&c);
        assert!(!y.ok);
        assert_eq!(y.inputs.footing.width, 4.0);
        assert_eq!(y.inputs.footing.heel, c.footing.heel);
    }

    /// Bars you fix are used in your design; the optimized one ignores them.
    #[test]
    fn fixed_bars_go_into_your_design_only() {
        let mut i = aj_wall(false);
        i.design.overrides.stem_front.bar = Some(Bar::N6);
        i.design.overrides.stem_front.spacing = Some(12.0);
        let y = check_yours(&i);
        assert_eq!(y.inputs.wall.vert_inside, Layer { bar: Bar::N6, spacing: 12.0 });
        let o = optimize(&i);
        assert_ne!(o.inputs.wall.vert_inside, Layer { bar: Bar::N6, spacing: 12.0 });
    }
}
