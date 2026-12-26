//! The pictures beside the snow inputs: the ground snow and the factors that
//! turn it into roof snow, each roof with its snow at its depth (balanced,
//! then unbalanced), and the drift and sliding snow at each roof step. As on
//! the wind pages (ADR 0197), they read the sheet's own lines, and an item
//! that shows an input names its path.

use ses_calc::sketch::{Fill, Item, LoadKind, Stroke, View};

use crate::geometry::{Axis, Block, RoofForm, steps};
use crate::roof_snow::{RoofMembers, SnowRoof, Thermal, roof_snow, roofs_of};
use crate::sheet::{SheetPod, flat_roof};
use crate::site::DesignCriteria;
use crate::wind_building::fmt;
use crate::wind_input_views::{P2, dim, label, rect, view};
use crate::wind_views::value;

/// The input paths the pictures and the boxes share.
pub mod paths {
    pub const PG: &str = "/snow/ground_snow_psf";
    pub const W2: &str = "/snow/winter_wind_w2";
    pub const CE: &str = "/snow/snow_ce";
    pub const CT: &str = "/snow/snow_ct";
    pub const IS: &str = "/snow/snow_is";
    pub const PF: &str = "/snow/flat_roof_snow_psf";

    /// A box of the typed roof in row `i`.
    pub fn roof(i: usize, field: &str) -> String {
        format!("/roofs/{i}/{field}")
    }
}
use paths as p;

/// The pictures of the snow page, by the group of inputs each stands with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SnowPictures {
    /// Ground snow to flat roof snow.
    pub factors: Vec<View>,
    /// One list per typed roof, in the order of `c.roofs`.
    pub roofs: Vec<Vec<View>>,
    /// The roof step shown: its drift, and snow sliding onto the lower roof.
    pub step: Vec<View>,
    /// The step shown, and the steps to choose from.
    pub shown: String,
    pub steps: Vec<(String, String)>,
    /// Why no drift is drawn where a roof steps down.
    pub missing: Option<String>,
}

impl SnowPictures {
    pub fn all(self) -> Vec<View> {
        [self.factors, self.roofs.concat(), self.step].concat()
    }
}

/// The pictures of the roof snow page. `step` is the roof step to show;
/// blank or gone, the one with the largest surcharge.
pub fn snow_pictures(c: &DesignCriteria, step: &str) -> SnowPictures {
    let frame = c.frame();
    let snow = roof_snow(c, &frame);
    let roofs = roofs_of(c);
    let choices: Vec<(String, String)> = snow.pods.iter().filter_map(|pod| Some((pod.id.strip_prefix("step-")?.to_string(), pod.title.clone()))).collect();
    let load = |id: &str| {
        let of = |k: &str| value(&snow.pods, &format!("step/{id}/{k}")).unwrap_or(0.0);
        of("pd").max(of("sliding_psf"))
    };
    let shown = choices
        .iter()
        .find(|(id, _)| id == step)
        .or_else(|| choices.iter().rev().max_by(|a, b| load(&a.0).total_cmp(&load(&b.0))))
        .map(|(id, _)| id.clone())
        .unwrap_or_default();
    let needs_w2 = frame.inputs_of("ASCE 7", "hd").iter().any(|v| v == "W2") && c.snow.winter_wind_w2.is_none();
    SnowPictures {
        factors: vec![factors(c)],
        roofs: c.roofs.iter().enumerate().map(|(i, r)| roofs.iter().find(|(x, _)| x.id == r.id).map(|(r, b)| roof(i, r, b, &snow.pods)).unwrap_or_default()).collect(),
        step: step_views(c, &snow.pods, &shown),
        missing: (needs_w2 && !choices.is_empty()).then(|| "No drift is drawn: ASCE 7-22 drift heights need the winter wind parameter W2, on Site criteria.".to_string()),
        shown,
        steps: choices,
    }
}

/// Ground snow, and what wind, heat and importance leave of it on a flat roof.
pub fn factors(c: &DesignCriteria) -> View {
    let frame = c.frame();
    let f = flat_roof(c, &frame);
    let s = &c.snow;
    let pg = s.ground_snow_psf;
    // One scale for both, the deeper at 3 ft.
    let depth = |q: f64| 3.0 * q / pg.max(f.governing).max(1e-9);
    let (dg, dr) = (depth(pg), depth(f.governing));
    let mut items = vec![
        Item::Line { a: [-16.0, 0.0], b: [24.0, 0.0], stroke: Stroke::Ground },
        Item::Region { id: "house".into(), points: rect(0.0, 0.0, 20.0, 10.0), fill: Fill::Structure },
    ];
    if pg > 0.0 {
        items.push(Item::Region { id: "ground".into(), points: rect(-15.0, 0.0, -2.0, dg), fill: Fill::Snow });
        items.push(Item::Region { id: "roof".into(), points: rect(0.0, 10.0, 20.0, 10.0 + dr), fill: Fill::Snow });
    }
    items.push(label("pg", [-8.5, dg + 1.6], format!("pg {} psf", fmt(pg)), Some(p::PG)));
    items.push(label("pf", [10.0, 10.0 + dr + 1.6], format!("pf {} psf{}", fmt(f.governing), if f.entered { ", typed" } else { "" }), Some(p::PF)));
    items.push(Item::Arrow { id: "wind".into(), at: [-3.0, 13.5], dir: [6.0, 0.0], text: format!("wind: Ce {}", fmt(s.snow_ce)), input: Some(p::CE.into()) });
    items.push(Item::Arrow { id: "heat".into(), at: [10.0, 9.4], dir: [0.0, 4.0], text: format!("heat: Ct {}", fmt(s.snow_ct)), input: Some(p::CT.into()) });
    if frame.defines("ASCE 7", "snow.is") {
        items.push(label("is", [10.0, 2.0], format!("Is {}", fmt(s.snow_is)), Some(p::IS)));
    } else {
        let w2 = s.winter_wind_w2.map_or("W2 needed for drifts".to_string(), |w| format!("winter wind W2 {}", fmt(w)));
        items.push(label("w2", [-8.5, -1.6], w2, Some(p::W2)));
    }
    let mut v = view("in-factors", "Snow on the ground, and what wind and heat leave on a flat roof", items);
    v.sketch.loads.insert("wind".into(), LoadKind::Wind);
    v
}

/// A roof cut across its ridge: the walls stop a little under the eave, so
/// the roof and its snow fill the picture.
struct Section<'a> {
    b: &'a Block,
    span: f64,
    over: [f64; 2],
}

impl<'a> Section<'a> {
    fn new(b: &'a Block) -> Self {
        let span = match (b.roof, b.ridge) {
            (RoofForm::Flat, _) => b.length.max(b.width),
            (_, Axis::X) => b.width,
            (_, Axis::Y) => b.length,
        };
        let over = match (b.roof, b.ridge) {
            (RoofForm::Flat, _) => [0.0, 0.0],
            (_, Axis::X) => [b.overhang.south, b.overhang.north],
            (_, Axis::Y) => [b.overhang.west, b.overhang.east],
        };
        Section { b, span: span.max(1.0), over }
    }

    fn two_slopes(&self) -> bool {
        matches!(self.b.roof, RoofForm::Gable | RoofForm::Hip)
    }

    /// Height of the roof over the eave at `x` from the left wall.
    fn at(&self, x: f64) -> f64 {
        let rise = self.b.ridge_ft() - self.b.eave_ft;
        let u = x / self.span;
        match self.b.roof {
            RoofForm::Flat => 0.0,
            RoofForm::Mono if self.b.reversed => rise * (1.0 - u),
            RoofForm::Mono => rise * u,
            _ => rise * (1.0 - (2.0 * u - 1.0).abs()),
        }
    }

    /// The roof line from `x0` to `x1`, with the ridge where it is between.
    fn line(&self, x0: f64, x1: f64) -> Vec<P2> {
        let mid = self.span / 2.0;
        let mut xs = vec![x0];
        if self.two_slopes() && x0 < mid - 1e-9 && x1 > mid + 1e-9 {
            xs.push(mid);
        }
        xs.push(x1);
        xs.into_iter().map(|x| [x, self.at(x)]).collect()
    }

    /// Snow `d` ft deep on the roof from `x0` to `x1`.
    fn snow(&self, id: &str, x0: f64, x1: f64, d: f64) -> Item {
        let under = self.line(x0, x1);
        let over = under.iter().rev().map(|q| [q[0], q[1] + d]);
        Item::Region { id: id.into(), points: under.iter().copied().chain(over).collect(), fill: Fill::Snow }
    }

    fn low(&self) -> f64 {
        -(self.span * 0.16).max(3.0)
    }

    fn house(&self) -> Vec<Item> {
        let mut points = vec![[0.0, self.low()], [self.span, self.low()], [self.span, 0.0]];
        points.extend(self.line(0.0, self.span).into_iter().rev());
        points.push([0.0, 0.0]);
        points.dedup();
        let mut items = vec![Item::Region { id: "house".into(), points, fill: Fill::Structure }];
        for (from, to) in [(0.0, -self.over[0]), (self.span, self.span + self.over[1])] {
            if from != to {
                items.push(Item::Line { a: [from, self.at(from)], b: [to, self.at(to)], stroke: Stroke::Outline });
            }
        }
        items
    }

    fn ends(&self) -> [f64; 2] {
        [-self.over[0], self.span + self.over[1]]
    }
}

/// One typed roof: its sizes with the balanced snow on it, then the
/// unbalanced case where the code asks for one.
fn roof(i: usize, r: &SnowRoof, b: &Block, pods: &[SheetPod]) -> Vec<View> {
    let of = |k: &str| value(pods, &format!("roof/{}/{k}", r.id));
    let Some(gamma) = value(pods, "snow/gamma").filter(|g| *g > 0.0) else { return vec![] };
    let (Some(ps), Some(cs), Some(ce), Some(ct)) = (of("ps"), of("cs"), of("ce"), of("ct")) else { return vec![] };
    let at = |f: &str| p::roof(i, f);
    let s = Section::new(b);
    let (span, low, [x0, x1]) = (s.span, s.low(), s.ends());
    let step = (span * 0.08).max(2.0);
    let arrow = (span * 0.12).max(3.0);

    let mut items = s.house();
    let deep = ps / gamma;
    items.push(s.snow("snow", x0, x1, deep));
    let peak = if b.roof == RoofForm::Mono && !b.reversed { span * 0.7 } else { span * 0.3 };
    let word = of("pm").filter(|pm| *pm > ps).map_or(String::new(), |pm| format!(", or pm {} alone", fmt(pm)));
    items.push(Item::Arrow { id: "ps".into(), at: [peak, s.at(peak) + deep], dir: [0.0, -arrow], text: format!("ps {} psf{word}", fmt(ps)), input: None });
    let run = b.run_ft();
    if b.roof == RoofForm::Flat {
        items.push(label("flat", [span / 2.0, low / 2.0], "flat", Some(&at("shape"))));
    } else {
        let to = if s.two_slopes() { span / 2.0 } else { span };
        items.push(dim("run", [0.0, low], [to, low], -step, format!("W {} ft", fmt(run)), Some(&at("eave_to_ridge_ft"))));
        items.push(label("pitch", [span / 2.0, low * 0.35], format!("{}:12", fmt(b.pitch)), Some(&at("pitch"))));
    }
    let over = b.eave_overhang();
    if over > 0.0 && b.roof != RoofForm::Flat {
        let ice = of("ice").map_or(String::new(), |q| format!(", ice {} psf", fmt(q)));
        items.push(dim("overhang", [span, low], [span + s.over[1].max(over), low], -step, format!("overhang {} ft{ice}", fmt(over)), Some(&at("overhang_ft"))));
    }
    // A parapet holds a drift against it.
    if let (Some(pd), Some(w)) = (of("parapet_pd"), of("parapet_w")) {
        let w = w.min(span / 2.0);
        for (k, (x, inward)) in [(0.0, 1.0), (span, -1.0)].into_iter().enumerate() {
            items.push(Item::Line { a: [x, 0.0], b: [x, b.parapet_ft], stroke: Stroke::Outline });
            items.push(Item::Region { id: format!("parapet-{k}"), points: vec![[x, deep], [x, deep + pd / gamma], [x + inward * w, deep]], fill: Fill::Snow });
        }
        items.push(dim("parapet-w", [span - w, low], [span, low], -step, format!("drift {} psf over {} ft", fmt(pd), fmt(w)), None));
    }
    // What the choices come to: each word is its box's. They keep clear of
    // the right end, where the screen puts its Open button.
    let under = low - step * 2.6;
    for (k, x, text, input) in [
        ("ce", 0.05, format!("Ce {}", fmt(ce)), if r.ce.is_some() { "ce" } else { "exposure" }),
        ("ct", 0.38, format!("Ct {}", fmt(ct)), if r.ct.is_some() { "ct" } else { "thermal" }),
        ("cs", 0.7, format!("Cs {}", fmt(cs)), "surface"),
    ] {
        items.push(label(k, [span * x, under], text, Some(&at(input))));
    }
    if let Some(rv) = r.r_value.filter(|_| r.thermal != Thermal::Unheated) {
        items.push(label("r", [span / 2.0, low * 0.8], format!("R-{}", fmt(rv)), Some(&at("r_value"))));
    }
    let mut out = vec![view(&format!("in-roof-{}", r.id), format!("{}: balanced snow at its depth", r.name), items)];
    out[0].sketch.loads.insert("ps".into(), LoadKind::Snow);
    out.extend(unbalanced(&s, r, &of, gamma, &at("members")));
    out
}

/// Wind carries snow over the ridge onto the lee slope (7.6.1).
fn unbalanced(s: &Section, r: &SnowRoof, of: &dyn Fn(&str) -> Option<f64>, gamma: f64, members: &str) -> Option<View> {
    let (wind, lee) = (of("pu_wind")?, of("pu_lee")?);
    let more = of("pu_sur").filter(|q| *q > 0.0).zip(of("pu_w"));
    let (span, [x0, x1]) = (s.span, s.ends());
    let mid = span / 2.0;
    let arrow = (span * 0.12).max(3.0);
    let mut items = s.house();
    let load = |id: &str, x: f64, d: f64, text: String| Item::Arrow { id: id.into(), at: [x, s.at(x) + d], dir: [0.0, -arrow], text, input: None };
    if wind > 0.0 {
        items.push(s.snow("snow-wind", x0, mid, wind / gamma));
    }
    items.push(load("pu-wind", span * 0.14, wind / gamma, format!("{} psf", fmt(wind))));
    items.push(s.snow("snow-lee", mid, x1, lee / gamma));
    items.push(load("pu-lee", span * 0.86, lee / gamma, format!("{} psf", fmt(lee))));
    if let Some((q, w)) = more {
        let (w, base) = (w.min(mid), lee / gamma);
        let top = |x: f64| s.at(x) + base;
        items.push(Item::Region { id: "snow-more".into(), points: vec![[mid, top(mid)], [mid + w, top(mid + w)], [mid + w, top(mid + w) + q / gamma], [mid, top(mid) + q / gamma]], fill: Fill::Snow });
        items.push(dim("more", [mid, top(mid) + q / gamma], [mid + w, top(mid) + q / gamma], (span * 0.05).max(1.5), format!("+{} psf over {} ft", fmt(q), fmt(w)), None));
    }
    let words = match r.members {
        RoofMembers::NotSaid => "rafters or trusses? not said",
        RoofMembers::Trusses => "trusses",
        RoofMembers::Rafters => "simple rafters",
    };
    items.push(label("members", [mid, s.low() / 2.0], words, Some(members)));
    let low = s.low() * 1.5;
    items.push(Item::Arrow { id: "blows".into(), at: [mid, low], dir: [span * 0.3, 0.0], text: "wind".into(), input: None });
    let mut v = view(&format!("in-unbalanced-{}", r.id), format!("{}: unbalanced, the wind has moved snow over the ridge", r.name), items);
    v.sketch.loads.extend([("pu-wind".to_string(), LoadKind::Snow), ("pu-lee".to_string(), LoadKind::Snow), ("blows".to_string(), LoadKind::Wind)]);
    Some(v)
}

/// The roof step shown: the drift the wind builds against it, and apart from
/// it (7.9) the snow that slides off the upper roof. The roofs are drawn flat
/// at their edges, as the sheet reads the step.
fn step_views(c: &DesignCriteria, pods: &[SheetPod], shown: &str) -> Vec<View> {
    let g = &c.building;
    let Some(s) = steps(g).into_iter().find(|s| s.id == shown) else { return vec![] };
    let of = |k: &str| value(pods, &format!("step/{shown}/{k}"));
    let name = |id: &str| g.blocks.iter().find(|b| b.id == id).map_or(String::new(), |b| b.name.clone());
    let (Some(gamma), Some(hb)) = (value(pods, "snow/gamma").filter(|g| *g > 0.0), of("hb")) else { return vec![] };
    let (lu, ll, high) = (s.lu_upper, s.lu_lower, s.height);
    // No wider than three lower roofs: the rest of a long upper roof is cut.
    let left = lu.min(ll.max(20.0) * 1.5);
    let whole = left + ll;
    let (low, off) = (-(whole * 0.12).max(4.0), (whole * 0.05).max(1.5));
    let base = || {
        vec![
            Item::Region { id: "upper".into(), points: rect(-left, low, 0.0, high), fill: Fill::Structure },
            Item::Region { id: "lower".into(), points: rect(0.0, low, ll, 0.0), fill: Fill::Structure },
            Item::Region { id: "even".into(), points: rect(0.0, 0.0, ll, hb), fill: Fill::Snow },
            dim("lu", [-left, low], [0.0, low], -off, format!("upper {} ft", fmt(lu)), None),
            dim("ll", [0.0, low], [ll, low], -off, format!("lower {} ft", fmt(ll)), None),
            dim("step", [-left, 0.0], [-left, high], off, format!("step {} ft", fmt(high)), None),
        ]
    };
    let title = format!("{} over {}", name(&s.upper), name(&s.lower));
    let mut out = Vec::new();
    match (of("pd"), of("w")) {
        (Some(pd), Some(w)) => {
            let (tall, shown_w) = (pd / gamma, w.min(ll));
            let end = tall * (1.0 - shown_w / w.max(1e-9));
            let mut items = base();
            items.push(Item::Region { id: "drift".into(), points: vec![[0.0, hb], [shown_w, hb], [shown_w, hb + end], [0.0, hb + tall]], fill: Fill::Snow });
            let cut = if w > ll { ", cut at the edge" } else { "" };
            items.push(dim("drift-w", [0.0, high.max(hb + tall)], [shown_w, high.max(hb + tall)], off, format!("pd {} psf over {} ft{cut}", fmt(pd), fmt(w)), None));
            items.push(Item::Line { a: [shown_w, hb + end], b: [shown_w, high.max(hb + tall)], stroke: Stroke::Hidden });
            let mut v = view("in-drift", format!("{title}: drift on top of the even snow, deepest at the step"), items);
            v.sketch.loads.insert("drift".into(), LoadKind::Snow);
            out.push(v);
        }
        _ => out.push(view("in-drift", format!("{title}: no drift on this step"), base())),
    }
    if let (Some(psf), Some(plf)) = (of("sliding_psf"), of("sliding")) {
        let (w, top) = (plf / psf.max(1e-9), hb + psf / gamma);
        let mut items = base();
        items.push(Item::Region { id: "slid".into(), points: rect(0.0, hb, w, top), fill: Fill::Snow });
        items.push(dim("slid-w", [0.0, high.max(top)], [w, high.max(top)], off, format!("{} psf over {} ft", fmt(psf), fmt(w)), None));
        items.push(Item::Line { a: [w, top], b: [w, high.max(top)], stroke: Stroke::Hidden });
        let mut v = view("in-sliding", format!("{title}: snow sliding off the upper roof, added to the even snow but not to the drift"), items);
        v.sketch.loads.insert("slid".into(), LoadKind::Snow);
        out.push(v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(views: &[View]) -> Vec<String> {
        views
            .iter()
            .flat_map(|v| &v.sketch.items)
            .filter_map(|i| match i {
                Item::Dim { text, .. } | Item::Arrow { text, .. } | Item::Label { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_roof_shows_the_loads_the_sheet_gives_it() {
        let c = crate::examples::bailey();
        let v = snow_pictures(&c, "");
        assert_eq!(v.roofs.len(), c.roofs.len());
        let great = words(&v.roofs[0]);
        for want in ["ps 38.6 psf", "11.6 psf", "+22.4 psf over 5.97 ft"] {
            assert!(great.iter().any(|t| t == want), "{want}: {great:?}");
        }
        // An unheated porch on one slope: no unbalanced case.
        assert_eq!(v.roofs.last().unwrap().len(), 1);
    }

    #[test]
    fn a_typed_number_is_on_the_picture_at_its_box() {
        let mut c = DesignCriteria::default();
        c.roofs = vec![SnowRoof { pitch: Some(5.0), ..SnowRoof::new("r1", "Roof 1") }];
        let v = snow_pictures(&c, "");
        assert!(v.roofs[0][0].sketch.items.iter().any(|i| matches!(i, Item::Label { text, input: Some(p), .. } if text == "5:12" && p == "/roofs/0/pitch")));
    }

    #[test]
    fn the_step_with_the_most_snow_shows_until_another_is_picked() {
        let c = crate::examples::bailey();
        let v = snow_pictures(&c, "");
        assert_eq!(v.shown, "great-east", "{:?}", v.steps);
        assert!(words(&v.step).iter().any(|t| t == "pd 39.1 psf over 7.83 ft"), "{:?}", words(&v.step));
        let porch = snow_pictures(&c, "great-porch");
        assert_eq!(porch.shown, "great-porch");
        assert!(words(&porch.step).iter().any(|t| t == "19.4 psf over 7.40 ft"), "{:?}", words(&porch.step));
    }

    #[test]
    fn a_blank_project_draws_no_roof_and_says_when_w2_is_missing() {
        let v = snow_pictures(&DesignCriteria::default(), "");
        assert!(v.roofs.is_empty() && v.step.is_empty() && v.missing.is_none());
        let mut c = crate::examples::bailey();
        c.snow.winter_wind_w2 = None;
        assert!(snow_pictures(&c, "").missing.is_some());
    }
}
