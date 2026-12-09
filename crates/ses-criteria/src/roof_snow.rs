//! Roof snow on the building (ASCE 7 Ch. 7 beyond the flat-roof value):
//! sloped roof snow per block, unbalanced snow on gable and hip roofs,
//! drifts and sliding snow at each roof step, and windward drifts at
//! parapets. Every number comes from a formula of the adopted edition in
//! the code library ([`Frame::eval`]); this module only decides which
//! case applies and draws the snow at its depth on a section.
//!
//! Drawings show snow as depth (load / γ) on the building section, so the
//! picture is the snow profile the loads describe. The roofs are the
//! building's roof systems, read through the block projection. This sheet
//! does not declare a roof of its own.

use serde::{Deserialize, Serialize};
use ses_calc::sketch::{Fill, Item, Sketch, Stroke, View};

use crate::frame::{Cite, Cited, Frame};
use crate::geometry::{Axis, Block, RoofForm, Side, Step, steps};
use crate::sheet::{SheetLine, SheetPod};
use crate::site::DesignCriteria;

const F: &str = "ASCE 7";

/// Slope limits of unbalanced snow on hip and gable roofs: 1/2 on 12 to
/// 7 on 12 (7.6.1), deg.
const UNBALANCED_MIN_DEG: f64 = 2.38;
const UNBALANCED_MAX_DEG: f64 = 30.2;
/// Narrow-roof case of 7.6.1: eave to ridge at most 20 ft.
const NARROW_W_FT: f64 = 20.0;
/// The low-slope minimum pm applies below 15 deg (7.3.3).
const LOW_SLOPE_DEG: f64 = 15.0;
/// Sliding snow: upper roof steeper than 2 on 12 (non-slippery), deg.
const SLIDING_MIN_DEG: f64 = 9.46;
/// Sliding snow is spread over 15 ft from the upper eave (7.9).
const SLIDING_WIDTH_FT: f64 = 15.0;
/// Drifts need not be considered where hc/hb < 0.2 (7.7.1).
const HC_HB_MIN: f64 = 0.2;

/// One drift (leeward, windward or at a parapet).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drift {
    pub lu: f64,
    /// Drift height before the clear-height limit, ft.
    pub hd: f64,
    /// Drift height used (at most hc), ft.
    pub height: f64,
    pub width: f64,
    /// Peak surcharge γ hd, psf.
    pub pd: f64,
}

/// Snow at one roof step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepSnow {
    pub step: Step,
    pub hb: f64,
    pub hc: f64,
    /// None where hc/hb < 0.2 or W2 is missing.
    pub leeward: Option<Drift>,
    pub windward: Option<Drift>,
    /// Sliding load on the lower roof, plf and psf over `sliding_width`.
    pub sliding_plf: Option<f64>,
    pub sliding_psf: Option<f64>,
    pub sliding_width: f64,
}

impl StepSnow {
    /// The larger drift (by surcharge, then width).
    pub fn governing(&self) -> Option<(&'static str, &Drift)> {
        match (&self.leeward, &self.windward) {
            (Some(l), Some(w)) if w.pd > l.pd + 1e-9 || (w.pd >= l.pd - 1e-9 && w.width > l.width) => Some(("windward", w)),
            (Some(l), _) => Some(("leeward", l)),
            (None, Some(w)) => Some(("windward", w)),
            _ => None,
        }
    }
}

/// Roof snow of one block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockSnow {
    pub id: String,
    pub cs: f64,
    /// Balanced (sloped) roof snow ps, psf.
    pub ps: f64,
    /// Low-slope minimum when it applies (a separate uniform case), psf.
    pub pm: Option<f64>,
    pub unbalanced: Option<Unbalanced>,
    pub parapet: Option<Drift>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Unbalanced {
    /// Narrow roof (W at most 20 ft): leeward uniform `leeward`, windward 0.
    pub narrow: bool,
    pub windward: f64,
    pub leeward: f64,
    /// Rectangular leeward surcharge next to the ridge, psf, and its width.
    pub surcharge: f64,
    pub surcharge_width: f64,
    pub run: f64,
}

/// What the roof snow sheet adds to the flat-roof lines.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RoofSnow {
    pub pods: Vec<SheetPod>,
    pub views: Vec<View>,
    pub notes: Vec<String>,
}

struct Ctx<'a> {
    frame: &'a Frame<'a>,
    pg: f64,
    ct: f64,
    is: f64,
    w2: Option<f64>,
    gamma: Cited,
    pf: f64,
    pm: Option<f64>,
}

impl Ctx<'_> {
    fn eval(&self, out: &str, vars: &[(&str, f64)]) -> Option<Cited> {
        self.frame.eval(F, out, vars).ok()
    }

    fn cite(&self, loc: &str) -> Option<Cite> {
        self.frame.cite(F, loc)
    }

    /// Drift height for fetch `lu`, or None when the edition needs W2 and
    /// it was not entered.
    fn hd(&self, lu: f64) -> Option<Cited> {
        let needs_w2 = self.frame.inputs_of(F, "hd").iter().any(|v| v == "W2");
        if needs_w2 && self.w2.is_none() {
            return None;
        }
        let w2 = self.w2.unwrap_or(0.0);
        self.eval("hd", &[("lu", lu), ("pg", self.pg), ("W2", w2), ("gamma", self.gamma.value)])
            .map(|c| Cited { value: c.value.max(0.0), ..c })
    }

    /// A drift of fetch `lu` against clear height `hc`; `windward` takes
    /// 0.75 hd and the windward width rule.
    fn drift(&self, lu: f64, hc: f64, windward: bool) -> Option<(Drift, Cite)> {
        let hd0 = self.hd(lu)?;
        let (hd, w) = if windward {
            let hdw = self.eval("hdw", &[("hd", hd0.value)])?.value;
            (hdw, self.eval("wdw", &[("hdw", hdw), ("hc", hc)])?.value)
        } else {
            (hd0.value, self.eval("wd", &[("hd", hd0.value), ("hc", hc)])?.value)
        };
        let height = self.eval("hdc", &[("hd", hd), ("hc", hc)])?.value;
        let pd = self.eval("pd", &[("gamma", self.gamma.value), ("hdc", height)])?.value;
        Some((Drift { lu, hd, height, width: w, pd }, hd0.cite))
    }

    fn block(&self, b: &Block) -> (BlockSnow, Option<Cite>, Option<Cite>) {
        let theta = b.slope_deg();
        let cs = self.eval("Cs", &[("theta", theta), ("Ct", self.ct)]);
        let cs_v = cs.as_ref().map_or(1.0, |c| c.value);
        let ps = self.eval("ps", &[("Cs", cs_v), ("pf", self.pf)]).map_or(cs_v * self.pf, |c| c.value);
        let pm = if theta < LOW_SLOPE_DEG { self.pm } else { None };
        let mut hd_cite = None;
        let unbalanced = (matches!(b.roof, RoofForm::Gable | RoofForm::Hip)
            && (UNBALANCED_MIN_DEG..=UNBALANCED_MAX_DEG).contains(&theta))
        .then(|| {
            let run = b.run_ft();
            if run <= NARROW_W_FT {
                let lee = self.eval("pun", &[("Is", self.is), ("pg", self.pg)]).map_or(self.pg, |c| c.value);
                return Some(Unbalanced { narrow: true, windward: 0.0, leeward: lee, surcharge: 0.0, surcharge_width: 0.0, run });
            }
            let hd = self.hd(run)?;
            hd_cite = Some(hd.cite.clone());
            let sr = 12.0 / b.pitch.max(0.01);
            let vars = [("hd", hd.value), ("gamma", self.gamma.value), ("Sr", sr), ("ps", ps)];
            Some(Unbalanced {
                narrow: false,
                windward: self.eval("pwu", &vars)?.value,
                leeward: ps,
                surcharge: self.eval("pus", &vars)?.value,
                surcharge_width: self.eval("wus", &vars)?.value.min(run),
                run,
            })
        })
        .flatten();
        let parapet = (b.parapet_ft > 0.0 && theta < LOW_SLOPE_DEG)
            .then(|| {
                let hb = self.eval("hb", &[("ps", ps), ("gamma", self.gamma.value)])?.value;
                let hc = b.parapet_ft - hb;
                if hb > 0.0 && hc / hb < HC_HB_MIN {
                    return None;
                }
                self.drift(b.length.max(b.width), hc.max(0.0), true).map(|(d, c)| {
                    hd_cite.get_or_insert(c);
                    d
                })
            })
            .flatten();
        (BlockSnow { id: b.id.clone(), cs: cs_v, ps, pm, unbalanced, parapet }, cs.map(|c| c.cite), hd_cite)
    }

    fn step(&self, s: &Step, upper: &Block, lower: &BlockSnow) -> StepSnow {
        let hb = self.eval("hb", &[("ps", lower.ps), ("gamma", self.gamma.value)]).map_or(0.0, |c| c.value);
        let hc = (s.height - hb).max(0.0);
        let needed = hb <= 0.0 || hc / hb >= HC_HB_MIN;
        let leeward = needed.then(|| self.drift(s.lu_upper, hc, false).map(|d| d.0)).flatten();
        let windward = needed.then(|| self.drift(s.lu_lower, hc, true).map(|d| d.0)).flatten();
        let slides = slides_onto(upper, s.side) && upper.slope_deg() > SLIDING_MIN_DEG;
        let width = SLIDING_WIDTH_FT.min(s.lu_lower);
        let sliding_plf = slides
            .then(|| self.eval("psl", &[("pf", self.pf), ("Wr", upper.run_ft())]).map(|c| c.value))
            .flatten();
        StepSnow {
            step: s.clone(),
            hb,
            hc,
            leeward,
            windward,
            sliding_plf,
            sliding_psf: sliding_plf.map(|p| if width > 0.0 { p / width } else { 0.0 }),
            sliding_width: width,
        }
    }
}

/// Does `b`'s roof shed snow over its `side` edge (an eave, not a gable
/// end or the high side of a mono)?
fn slides_onto(b: &Block, side: Side) -> bool {
    match b.roof {
        RoofForm::Flat => false,
        RoofForm::Hip => true,
        // `side.axis()` is the side's normal; eaves face across the ridge.
        RoofForm::Gable => side.axis() != b.ridge,
        // The low edge is opposite the high one.
        RoofForm::Mono => side != b.mono_high_side() && side.axis() != b.ridge,
    }
}

fn fmt(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 { format!("{v:.0}") } else { format!("{v:.1}") }
}

/// Roof snow of the building in `frame`.
pub fn roof_snow(c: &DesignCriteria, frame: &Frame) -> RoofSnow {
    let g = &c.building;
    let mut notes = Vec::new();
    if g.blocks.is_empty() {
        notes.push("Enter the building on Building geometry to get sloped, unbalanced, drift and sliding snow.".into());
        return RoofSnow { notes, ..Default::default() };
    }
    let f = crate::sheet::flat_roof(c, frame);
    let pg = c.snow.ground_snow_psf;
    let gamma = frame.eval(F, "gamma", &[("pg", pg)]).unwrap_or_else(|_| Cited {
        value: (0.13 * pg + 14.0).min(30.0),
        cite: Cite { edition: frame.edition_id(F), key: String::new(), loc: "7.7-1".into(), verify: true },
    });
    let cx = Ctx {
        frame,
        pg,
        ct: if c.snow.snow_ct > 0.0 { c.snow.snow_ct } else { 1.0 },
        is: f.is.unwrap_or(1.0),
        w2: c.snow.winter_wind_w2,
        gamma: gamma.clone(),
        // Balanced snow starts from pf (or the engineer's override), never
        // from the minimum pm, which is its own uniform case.
        pf: if f.entered { f.governing } else { f.pf.value },
        pm: f.pm.as_ref().map(|m| m.value),
    };
    if frame.inputs_of(F, "hd").iter().any(|v| v == "W2") && cx.w2.is_none() {
        notes.push(format!("{}: enter the winter wind parameter W2 on Site criteria to get drift heights.", frame.edition_id(F)));
    }
    let mut pods = Vec::new();
    let mut views = Vec::new();
    let mut by_id = std::collections::HashMap::new();
    let mut gamma_line = Some(
        SheetLine::num("snow/gamma", "γ", "Snow density", gamma.value, "pcf", format!("from pg {} psf", fmt(pg)))
            .cite(Some(gamma.cite.clone()))
            .value_of("snow.density"),
    );
    for b in &g.blocks {
        let (bs, cs_cite, hd_cite) = cx.block(b);
        let k = |f: &str| format!("roof/{}/{f}", b.id);
        let mut lines: Vec<SheetLine> = gamma_line.take().into_iter().collect();
        lines.push(SheetLine::num(&k("theta"), "θ", "Roof slope", b.slope_deg(), "deg", "Building geometry"));
        lines.push(SheetLine::num(&k("cs"), "Cs", "Slope factor", bs.cs, "", format!("θ, Ct {}", fmt(cx.ct))).cite(cs_cite));
        lines.push(
            SheetLine::num(&k("ps"), "ps", "Balanced roof snow", bs.ps, "psf", "Cs pf")
                .cite(cx.cite("Eq. 7.4-1").or(cx.cite("7.4")))
                .value_of("snow.sloped_roof"),
        );
        if let Some(pm) = bs.pm {
            lines.push(
                SheetLine::num(&k("pm"), "pm", "Minimum snow (separate uniform case)", pm, "psf", "slope under 15°")
                    .cite(cx.cite("7.3.3").or(cx.cite("7.3.4"))),
            );
        }
        let mut pod_notes = Vec::new();
        let oh = b.eave_overhang();
        if oh > 0.0 {
            let ice = frame.eval(F, "pice", &[("pf", cx.pf)]).unwrap_or_else(|_| Cited {
                value: 2.0 * cx.pf,
                cite: Cite { edition: frame.edition_id(F), key: String::new(), loc: "7.4.5".into(), verify: true },
            });
            lines.push(
                SheetLine::num(&k("ice"), "p", "Ice dam load on the eave overhangs", ice.value, "psf", format!("2 pf, overhang {} ft", fmt(oh)))
                    .cite(Some(ice.cite))
                    .value_of("snow.ice_dam"),
            );
            pod_notes.push("Ice dam load applies to warm roofs that drain over the eave (unventilated below R-30, ventilated below R-20), with dead load only.".into());
        }
        match &bs.unbalanced {
            Some(u) if u.narrow => {
                lines.push(SheetLine::num(&k("pu_lee"), "pu", "Unbalanced, leeward (uniform)", u.leeward, "psf", format!("W = {} ft, narrow roof", fmt(u.run))).cite(cx.cite("7.6.1")));
                lines.push(SheetLine::num(&k("pu_wind"), "pu", "Unbalanced, windward", 0.0, "psf", "narrow roof").cite(cx.cite("7.6.1")));
            }
            Some(u) => {
                lines.push(SheetLine::num(&k("pu_wind"), "pu", "Unbalanced, windward", u.windward, "psf", "0.3 ps").cite(cx.cite("7.6.1")));
                lines.push(SheetLine::num(&k("pu_lee"), "pu", "Unbalanced, leeward base", u.leeward, "psf", "ps").cite(cx.cite("7.6.1")));
                lines.push(SheetLine::num(&k("pu_sur"), "pu", "Unbalanced leeward surcharge at the ridge", u.surcharge, "psf", format!("hd γ / √S, lu = W = {} ft", fmt(u.run))).cite(hd_cite.clone()).value_of("snow.unbalanced_surcharge"));
                lines.push(SheetLine::num(&k("pu_w"), "", "Surcharge width from the ridge", u.surcharge_width, "ft", "8 √S hd / 3").cite(cx.cite("7.6.1")));
            }
            None if matches!(b.roof, RoofForm::Gable | RoofForm::Hip) => {
                pod_notes.push(format!("No unbalanced case: slope {}° is outside 1/2 to 7 on 12 (or W2 is missing).", fmt(b.slope_deg())));
            }
            None => {}
        }
        if let Some(d) = &bs.parapet {
            lines.push(SheetLine::num(&k("parapet_pd"), "pd", "Parapet drift surcharge (windward)", d.pd, "psf", format!("hd {} ft, lu {} ft", fmt(d.height), fmt(d.lu))).cite(cx.cite("7.8")).value_of("snow.drift_load"));
            lines.push(SheetLine::num(&k("parapet_w"), "w", "Parapet drift width", d.width, "ft", "windward rule").cite(cx.cite("7.7.1")));
        }
        if let Some(v) = section_view(b, &bs, cx.gamma.value) {
            views.push(v);
        }
        pods.push(SheetPod { id: format!("roof-{}", b.id), title: format!("{} roof", b.name), lines, notes: pod_notes });
        by_id.insert(b.id.clone(), bs);
    }
    let blocks = |id: &str| g.blocks.iter().find(|b| b.id == id);
    for s in steps(g) {
        let (Some(u), Some(l), Some(lower)) = (blocks(&s.upper), blocks(&s.lower), by_id.get(&s.lower)) else { continue };
        let ss = cx.step(&s, u, lower);
        let k = |f: &str| format!("step/{}/{f}", s.id);
        let mut lines = vec![
            SheetLine::num(&k("hb"), "hb", "Balanced snow depth on the lower roof", ss.hb, "ft", "ps / γ").cite(cx.cite("7.7.1")),
            SheetLine::num(&k("hc"), "hc", "Clear height above the balanced snow", ss.hc, "ft", format!("step {} ft − hb", fmt(s.height))).cite(cx.cite("7.7.1")),
        ];
        let mut notes = Vec::new();
        for (name, d) in [("leeward", &ss.leeward), ("windward", &ss.windward)] {
            if let Some(d) = d {
                let src = format!("lu {} ft ({} roof)", fmt(d.lu), if name == "leeward" { "upper" } else { "lower" });
                lines.push(SheetLine::num(&k(&format!("{name}_hd")), "hd", &format!("Drift height, {name}"), d.height, "ft", if d.height < d.hd { format!("{src}; limited to hc") } else { src }).cite(cx.cite("7.7.1")));
                lines.push(SheetLine::num(&k(&format!("{name}_w")), "w", &format!("Drift width, {name}"), d.width, "ft", "").cite(cx.cite("7.7.1")));
            }
        }
        if let Some((which, d)) = ss.governing() {
            lines.push(SheetLine::num(&k("pd"), "pd", &format!("Drift surcharge at the step ({which} governs)"), d.pd, "psf", "γ hd, triangular").cite(cx.cite("7.7.1")).value_of("snow.drift_load"));
            lines.push(SheetLine::num(&k("w"), "w", "Drift width", d.width, "ft", "").cite(cx.cite("7.7.1")).value_of("snow.drift_width"));
            if d.width > s.lu_lower {
                notes.push(format!("The drift is wider than the lower roof ({} ft): truncate it at the far edge.", fmt(s.lu_lower)));
            }
        } else if ss.hb > 0.0 && ss.hc / ss.hb < HC_HB_MIN {
            notes.push("hc/hb is under 0.2: no drift needs to be considered.".into());
        }
        if let (Some(plf), Some(psf)) = (ss.sliding_plf, ss.sliding_psf) {
            lines.push(SheetLine::num(&k("sliding"), "", "Sliding snow onto the lower roof", plf, "plf", format!("0.4 pf W, W = {} ft", fmt(u.run_ft()))).cite(cx.cite("7.9")).value_of("snow.sliding"));
            lines.push(SheetLine::num(&k("sliding_psf"), "", "Sliding snow, spread", psf, "psf", format!("over {} ft from the step", fmt(ss.sliding_width))).cite(cx.cite("7.9")));
        }
        if let Some(v) = drift_view(&s, u, l, &ss, cx.gamma.value) {
            views.push(v);
        }
        pods.push(SheetPod { id: format!("step-{}", s.id), title: format!("{} over {}", u.name, l.name), lines, notes });
    }
    notes.push("Drawings show snow at its depth (load ÷ γ) on a section of the building.".into());
    RoofSnow { pods, views, notes }
}

/// A section across a block's ridge (gable or hip) with balanced snow and,
/// when it applies, the unbalanced profile; flat and mono roofs show the
/// balanced layer only.
fn section_view(b: &Block, bs: &BlockSnow, gamma: f64) -> Option<View> {
    if gamma <= 0.0 {
        return None;
    }
    let span = match (b.roof, b.ridge) {
        (RoofForm::Flat, _) => b.length.max(b.width),
        (_, Axis::X) => b.width,
        (_, Axis::Y) => b.length,
    };
    let e = b.eave_ft;
    let r = b.ridge_ft();
    let roof_at = |x: f64| -> f64 {
        match b.roof {
            RoofForm::Flat => e,
            RoofForm::Mono if b.reversed => r - (r - e) * x / span,
            RoofForm::Mono => e + (r - e) * x / span,
            _ => e + (r - e) * (1.0 - (2.0 * x / span - 1.0).abs()),
        }
    };
    // Eave overhangs run on at the roof's slope past the walls at x = 0
    // (south or west) and x = span (north or east).
    let (o0, o1) = match (b.roof, b.ridge) {
        (RoofForm::Flat, _) => (0.0, 0.0),
        (_, Axis::X) => (b.overhang.south, b.overhang.north),
        (_, Axis::Y) => (b.overhang.west, b.overhang.east),
    };
    let mut items = vec![Item::Line { a: [-4.0 - o0, 0.0], b: [span + 4.0 + o1, 0.0], stroke: Stroke::Ground }];
    let mut wall = vec![[0.0, 0.0], [span, 0.0], [span, roof_at(span)]];
    let n = 24;
    let mut xs: Vec<f64> = (0..=n).map(|i| span * i as f64 / n as f64).collect();
    if o0 > 0.0 {
        xs.insert(0, -o0);
    }
    if o1 > 0.0 {
        xs.push(span + o1);
    }
    for x in xs.iter().rev() {
        wall.push([*x, roof_at(*x)]);
    }
    wall.push([0.0, roof_at(0.0)]);
    wall.dedup();
    items.push(Item::Region { id: format!("sec-{}", b.id), points: wall, fill: Fill::Structure });
    // Balanced snow, or windward / leeward when unbalanced.
    let depth = |x: f64| -> f64 {
        match &bs.unbalanced {
            Some(u) => {
                let mid = span / 2.0;
                if x < mid - 1e-9 {
                    u.windward / gamma
                } else if x - mid <= u.surcharge_width {
                    (u.leeward + u.surcharge) / gamma
                } else {
                    u.leeward / gamma
                }
            }
            None => bs.ps / gamma,
        }
    };
    let mut snow: Vec<[f64; 2]> = xs.iter().map(|x| [*x, roof_at(*x)]).collect();
    let mut top: Vec<[f64; 2]> = Vec::new();
    for x in xs.iter() {
        top.push([*x, roof_at(*x) + depth(*x)]);
    }
    if let Some(u) = &bs.unbalanced {
        let mid = span / 2.0;
        // Sharp steps at the ridge and the surcharge edge.
        top.retain(|p| (p[0] - mid).abs() > 1e-9);
        top.push([mid, r + u.windward / gamma]);
        top.push([mid, r + (u.leeward + u.surcharge) / gamma]);
        top.sort_by(|a, b| a[0].total_cmp(&b[0]));
    }
    top.reverse();
    snow.extend(top);
    items.push(Item::Region { id: format!("snow-{}", b.id), points: snow, fill: Fill::Snow });
    let (title, label) = match &bs.unbalanced {
        Some(u) if u.narrow => ("unbalanced (narrow roof)", format!("leeward {} psf, windward 0", fmt(u.leeward))),
        Some(u) => (
            "unbalanced",
            format!("windward {} psf · leeward {} + {} psf over {} ft", fmt(u.windward), fmt(u.leeward), fmt(u.surcharge), fmt(u.surcharge_width)),
        ),
        None => ("balanced", format!("ps {} psf", fmt(bs.ps))),
    };
    items.push(Item::Label { id: format!("snowlabel-{}", b.id), at: [span / 2.0, r + depth(span * 0.75) + 2.0], text: label, input: None });
    Some(View {
        id: format!("snow-{}", b.id),
        title: format!("{}: {title} snow, section across the ridge", b.name),
        sketch: Sketch { items, warnings: vec![] },
    })
}

/// Section through a step with the balanced snow, the governing drift and
/// any sliding snow on the lower roof.
fn drift_view(s: &Step, u: &Block, l: &Block, ss: &StepSnow, gamma: f64) -> Option<View> {
    let base = crate::geometry::step_view(&crate::geometry::BuildingGeometry { blocks: vec![u.clone(), l.clone()], ..Default::default() }, s)?;
    let mut items = base.sketch.items;
    let hl = items
        .iter()
        .find_map(|i| match i {
            Item::Region { id, points, .. } if id.starts_with("lo-") => Some(points[2][1]),
            _ => None,
        })
        .unwrap_or(0.0);
    let ll = s.lu_lower;
    let hb = ss.hb;
    items.push(Item::Region { id: format!("bal-{}", s.id), points: vec![[0.0, hl], [ll, hl], [ll, hl + hb], [0.0, hl + hb]], fill: Fill::Snow });
    if let Some((which, d)) = ss.governing() {
        let w = d.width.min(ll);
        let h_end = d.height * (1.0 - w / d.width.max(1e-9));
        items.push(Item::Region {
            id: format!("drift-{}", s.id),
            points: vec![[0.0, hl + hb], [0.0, hl + hb + d.height], [w, hl + hb + h_end], [w, hl + hb]],
            fill: Fill::Snow,
        });
        items.push(Item::Dim { id: format!("dw-{}", s.id), a: [0.0, hl + hb + d.height], b: [w, hl + hb + h_end], offset: 1.5, text: format!("w {} ft", fmt(d.width)), input: None });
        items.push(Item::Label { id: format!("dl-{}", s.id), at: [w / 2.0 + 2.0, hl + hb + d.height + 2.5], text: format!("{which} drift pd {} psf", fmt(d.pd)), input: None });
    }
    if let Some(psf) = ss.sliding_psf {
        let w = ss.sliding_width;
        let top = hl + hb + psf / gamma.max(1e-9);
        items.push(Item::Region { id: format!("slide-{}", s.id), points: vec![[0.0, hl + hb], [w, hl + hb], [w, top], [0.0, top]], fill: Fill::Snow });
        items.push(Item::Arrow { id: format!("sa-{}", s.id), at: [w / 2.0, top], dir: [0.0, -1.0], text: format!("sliding {} psf", fmt(psf)), input: None });
    }
    Some(View {
        id: format!("drift-{}", s.id),
        title: format!("Drift at {} over {}", u.name, l.name),
        sketch: Sketch { items, warnings: vec!["Snow drawn at its depth; lower roof shown flat at its edge height.".into()] },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Adoption;
    use crate::geometry::BuildingGeometry;

    fn flat(id: &str, x: f64, len: f64, eave: f64) -> Block {
        Block { x, length: len, width: 30.0, eave_ft: eave, roof: RoofForm::Flat, pitch: 0.0, ..Block::new(id, id) }
    }

    fn criteria(adoption: Adoption, blocks: Vec<Block>) -> DesignCriteria {
        let mut c = DesignCriteria::default();
        c.adoption = adoption;
        c.snow.ground_snow_psf = 30.0;
        c.snow.snow_ce = 1.0;
        c.snow.snow_ct = 1.0;
        c.snow.snow_is = 1.0;
        c.snow.winter_wind_w2 = Some(0.5);
        c.building = BuildingGeometry { blocks, ..Default::default() };
        c
    }

    fn step_pod<'a>(r: &'a RoofSnow, key: &str) -> &'a SheetLine {
        r.pods.iter().flat_map(|p| p.lines.iter()).find(|l| l.key == key).unwrap_or_else(|| panic!("no {key}"))
    }

    #[test]
    fn a_ten_foot_step_gets_a_leeward_drift_in_7_16() {
        let c = criteria(Adoption::Ibc2021, vec![flat("b1", 0.0, 100.0, 20.0), flat("b2", 100.0, 50.0, 10.0)]);
        let frame = c.frame();
        let r = roof_snow(&c, &frame);
        // pg 30: γ = 17.9 pcf; pf = 21 psf; hb = 1.173 ft; hc = 8.83 ft.
        let hb = step_pod(&r, "step/b1-b2/hb").value.unwrap();
        assert!((hb - 21.0 / 17.9).abs() < 1e-6);
        // Leeward hd = 0.43 100^(1/3) 40^(1/4) - 1.5 = 3.6086 ft < hc.
        let hd = step_pod(&r, "step/b1-b2/leeward_hd").value.unwrap();
        let want = 0.43 * 100f64.powf(1.0 / 3.0) * 40f64.powf(0.25) - 1.5;
        assert!((hd - want).abs() < 1e-6);
        assert!((step_pod(&r, "step/b1-b2/pd").value.unwrap() - 17.9 * want).abs() < 1e-6);
        assert!((step_pod(&r, "step/b1-b2/w").value.unwrap() - 4.0 * want).abs() < 1e-6);
        assert!(r.views.iter().any(|v| v.id == "drift-b1-b2"));
    }

    #[test]
    fn under_7_22_the_drift_needs_w2_and_the_windward_width_is_eight_times() {
        let mut c = criteria(Adoption::Ibc2024, vec![flat("b1", 0.0, 20.0, 20.0), flat("b2", 20.0, 200.0, 10.0)]);
        let frame = c.frame();
        let r = roof_snow(&c, &frame);
        let g = 0.13 * 30.0 + 14.0;
        let hd = |lu: f64| 1.5 * (30f64.powf(0.74) * lu.powf(0.70) * 0.5f64.powf(1.7) / g).sqrt();
        let lee = step_pod(&r, "step/b1-b2/leeward_hd").value.unwrap();
        assert!((lee - hd(20.0)).abs() < 1e-6);
        let ww = step_pod(&r, "step/b1-b2/windward_hd").value.unwrap();
        assert!((ww - 0.75 * hd(200.0)).abs() < 1e-6);
        assert!((step_pod(&r, "step/b1-b2/windward_w").value.unwrap() - 8.0 * ww).abs() < 1e-6);
        c.snow.winter_wind_w2 = None;
        let r = roof_snow(&c, &c.frame());
        assert!(r.notes.iter().any(|n| n.contains("W2")));
        assert!(r.pods.iter().flat_map(|p| &p.lines).all(|l| !l.key.ends_with("_hd")));
    }

    #[test]
    fn a_gable_gets_unbalanced_snow_and_slides_onto_a_lower_roof() {
        let mut up = Block { length: 40.0, width: 50.0, eave_ft: 20.0, pitch: 4.0, ridge: Axis::Y, ..Block::new("b1", "Main") };
        up.roof = RoofForm::Gable;
        let c = criteria(Adoption::Ibc2021, vec![up, flat("b2", 40.0, 30.0, 10.0)]);
        let frame = c.frame();
        let r = roof_snow(&c, &frame);
        // Ridge along y: the east side is an eave, W = 20 ft: narrow roof.
        assert_eq!(step_pod(&r, "roof/b1/pu_lee").value, Some(30.0));
        // Sliding: 0.4 pf W = 0.4 x 21 x 20 = 168 plf over 15 ft.
        assert!((step_pod(&r, "step/b1-b2/sliding").value.unwrap() - 168.0).abs() < 1e-9);
        assert!((step_pod(&r, "step/b1-b2/sliding_psf").value.unwrap() - 11.2).abs() < 1e-9);
    }

    #[test]
    fn a_wide_gable_has_a_leeward_surcharge() {
        let b = Block { length: 80.0, width: 60.0, eave_ft: 12.0, pitch: 3.0, ridge: Axis::X, roof: RoofForm::Gable, ..Block::new("b1", "Main") };
        let c = criteria(Adoption::Ibc2021, vec![b]);
        let r = roof_snow(&c, &c.frame());
        // W = 30 ft, S = 4: hd = 0.43 30^(1/3) 40^(1/4) - 1.5.
        let hd = 0.43 * 30f64.powf(1.0 / 3.0) * 40f64.powf(0.25) - 1.5;
        let sur = step_pod(&r, "roof/b1/pu_sur").value.unwrap();
        assert!((sur - hd * 17.9 / 2.0).abs() < 1e-6);
        assert!((step_pod(&r, "roof/b1/pu_w").value.unwrap() - 8.0 * 2.0 * hd / 3.0).abs() < 1e-6);
        assert!(r.views.iter().any(|v| v.id == "snow-b1" && v.title.contains("unbalanced")));
    }

    #[test]
    fn eave_overhangs_carry_an_ice_dam_load_of_twice_pf() {
        let mut c = DesignCriteria::default();
        c.snow.ground_snow_psf = 40.0;
        c.snow.winter_wind_w2 = Some(0.5);
        let mut b = Block { length: 40.0, width: 30.0, eave_ft: 10.0, pitch: 6.0, ridge: Axis::X, roof: RoofForm::Gable, ..Block::new("b1", "Main") };
        b.overhang = crate::parts::Overhangs::eave_rake(Axis::X, 2.0, 0.0);
        c.building = BuildingGeometry { blocks: vec![b.clone()], ..Default::default() };
        let r = roof_snow(&c, &c.frame());
        let pf = crate::sheet::flat_roof(&c, &c.frame()).pf.value;
        let ice = r.pods.iter().flat_map(|p| p.lines.iter()).find(|l| l.key == "roof/b1/ice").unwrap();
        assert!((ice.value.unwrap() - 2.0 * pf).abs() < 1e-9);
        // Rake (gable-end) overhangs alone carry no ice dam.
        b.overhang = crate::parts::Overhangs::eave_rake(Axis::X, 0.0, 2.0);
        c.building = BuildingGeometry { blocks: vec![b], ..Default::default() };
        let r = roof_snow(&c, &c.frame());
        assert!(r.pods.iter().flat_map(|p| p.lines.iter()).all(|l| l.key != "roof/b1/ice"));
    }
}
