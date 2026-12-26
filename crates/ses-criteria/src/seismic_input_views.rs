//! The pictures beside the seismic inputs (ADR 0210): what each box
//! measures, and the free body the boxes make, for someone on one small
//! screen where the results are behind a tab. The wind pages work the same
//! way ([`crate::wind_input_views`]).
//!
//! An item that shows an input names its path ([`paths`]), so the page
//! lights it while its box is in hand and a click on it goes to the box.

use ses_calc::sketch::{Fill, Item, LoadKind, Sketch, Stroke, View};

use crate::seismic_building::{SeismicBuildingSheet, WeightFrom, WeightPiece, line, same_elev};
use crate::site::{DesignCriteria, SiteClass};
use crate::wind_building::fmt;

/// The input paths the pictures and the boxes share.
pub mod paths {
    pub const SITE_CLASS: &str = "/site/site_class";
    pub const SS: &str = "/seismic/typed/ss";
    pub const S1: &str = "/seismic/typed/s1";
    pub const SMS: &str = "/seismic/typed/sms";
    pub const SM1: &str = "/seismic/typed/sm1";
    pub const SDS: &str = "/seismic/typed/sds";
    pub const SD1: &str = "/seismic/typed/sd1";
    pub const TL: &str = "/seismic/typed/tl";
    pub const PERIOD: &str = "/seismic_building/period_structure";
    pub const RHO: &str = "/seismic_building/rho";
    pub const PROCEDURE: &str = "/seismic_building/use_simplified";
    pub const WEIGHT_FROM: &str = "/seismic_building/weight_from";
    pub const PARTITIONS: &str = "/seismic_building/partitions_psf";
    pub const FLOOR: &str = "/seismic_building/floor_surface";
    pub const WALL: &str = "/seismic_building/wall_surface";

    /// A level of the story table; its cells are under it.
    pub fn level(i: usize) -> String {
        format!("/seismic_building/levels/{i}")
    }

    pub fn height(i: usize) -> String {
        format!("{}/elevation_ft", level(i))
    }

    /// A component row of the story table; its cells are under it.
    pub fn item(i: usize) -> String {
        format!("/seismic_building/items/{i}")
    }
}
use paths as p;

type P2 = [f64; 2];

/// The pictures of the seismic page, by the group of inputs each stands with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InputPictures {
    /// The period on the design spectrum, and the walls that take the shear.
    pub system: Vec<View>,
    /// The forces on the levels and the base shear that holds them.
    pub body: Vec<View>,
    pub weight: Vec<View>,
    /// What weighs on each level of the story table: the level's id and its
    /// picture. A level with nothing on it has none.
    pub levels: Vec<(String, View)>,
}

impl InputPictures {
    pub fn all(self) -> Vec<View> {
        let mut out = [self.system, self.body, self.weight].concat();
        out.extend(self.levels.into_iter().map(|(_, v)| v));
        out
    }
}

fn label(id: &str, at: P2, text: impl Into<String>, input: Option<&str>) -> Item {
    Item::Label { id: id.into(), at, text: text.into(), input: input.map(Into::into) }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P2> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn region(id: impl Into<String>, points: Vec<P2>, fill: Fill) -> Item {
    Item::Region { id: id.into(), points, fill }
}

fn view(id: &str, title: impl Into<String>, items: Vec<Item>) -> View {
    View { id: id.into(), title: title.into(), sketch: Sketch { items, ..Default::default() } }
}

/// The pictures of the Seismic (building) page.
pub fn input_pictures(c: &DesignCriteria) -> InputPictures {
    let s = crate::seismic_building(c, &c.frame());
    let stories = c.seismic_building.weight_from == WeightFrom::Stories;
    InputPictures {
        system: vec![period(c, &s), walls(c, &s)],
        body: body(c, &s, stories).into_iter().collect(),
        weight: vec![if stories { by_level(c, &s) } else { by_kind(&s) }.unwrap_or_else(measured)],
        levels: if stories { levels(c, &s) } else { vec![] },
    }
}

/// The pictures of the Seismic group on Site criteria: the ground motion on
/// its way up to the building, and the spectrum it makes.
pub fn ground_pictures(c: &DesignCriteria) -> Vec<View> {
    let m = c.motion();
    let v = m.values.as_ref();
    let typed = c.seismic.as_ref().and_then(|s| s.typed).unwrap_or_default();
    // A value not known shows its name: what to type, never a number.
    let named = |name: &str, x: Option<f64>| x.filter(|x| *x > 0.0).map_or(name.to_string(), |x| format!("{name} {} g", fmt(x)));
    let at = |x: f64, y: f64| [x, y];
    let mut items = vec![
        region("rock", rect(0.0, 0.0, 40.0, 5.0), Fill::Concrete),
        region("soil", rect(0.0, 5.0, 40.0, 14.0), Fill::Soil),
        region("house", vec![at(12.0, 14.0), at(28.0, 14.0), at(28.0, 22.0), at(20.0, 27.0), at(12.0, 22.0)], Fill::Structure),
        Item::Line { a: at(0.0, 14.0), b: at(40.0, 14.0), stroke: Stroke::Ground },
    ];
    let row = |items: &mut Vec<Item>, y: f64, a: (&str, String, &str), b: (&str, String, &str)| {
        items.push(label(a.0, at(10.0, y), a.1, Some(a.2)));
        items.push(label(b.0, at(30.0, y), b.1, Some(b.2)));
    };
    row(&mut items, 2.5, ("ss", named("SS", v.map(|v| v.ss).or(typed.ss)), p::SS), ("s1", named("S1", v.map(|v| v.s1).or(typed.s1)), p::S1));
    row(&mut items, 12.0, ("sms", named("SMS", v.map(|v| v.sms).or(typed.sms)), p::SMS), ("sm1", named("SM1", v.map(|v| v.sm1).or(typed.sm1)), p::SM1));
    let class = match c.site.site_class {
        SiteClass::Default => "soil not known (default class)".to_string(),
        k => format!("soil: Site Class {}", k.id()),
    };
    let by = match (m.fa, m.fv) {
        (Some(fa), Some(fv)) => format!("{class}, × Fa {} and Fv {}", fmt(fa), fmt(fv)),
        _ => class,
    };
    items.push(label("class", at(20.0, 7.5), by, Some(p::SITE_CLASS)));
    items.push(label("sds", at(20.0, 20.5), named("SDS", v.map(|v| v.sds).or(typed.sds)), Some(p::SDS)));
    items.push(label("sd1", at(20.0, 16.8), named("SD1", v.map(|v| v.sd1).or(typed.sd1)), Some(p::SD1)));
    let up = view("in-ground", "From rock, through the soil, to the building: design values are 2/3 of those at the ground", items);
    vec![up, spectrum(c, None)]
}

/// The design spectrum (11.4.6), its corners named by the values typed for
/// them. `ta` adds the building's period. A blank site shows the shape only.
fn spectrum(c: &DesignCriteria, ta: Option<f64>) -> View {
    let m = c.motion().values;
    let known = m.is_some();
    let (sds, sd1) = m.as_ref().map_or((1.0, 0.6), |m| (m.sds, m.sd1));
    let ts = sd1 / sds;
    let end = (3.0 * ts).max(1.4).max(ta.unwrap_or(0.0) * 1.3);
    // 24 across; SDS is 9 up.
    let (kx, ky) = (24.0 / end, 9.0);
    let sa = |t: f64| ky * if t < 0.2 * ts { 0.4 + 3.0 * t / ts } else if t <= ts { 1.0 } else { ts / t };
    let mut at = vec![0.0, 0.2 * ts, ts];
    at.extend((1..=24).map(|i| ts + (end - ts) * f64::from(i) / 24.0));
    let mut items = vec![
        Item::Line { a: [0.0, 0.0], b: [25.0, 0.0], stroke: Stroke::Outline },
        Item::Line { a: [0.0, 0.0], b: [0.0, 11.0], stroke: Stroke::Outline },
    ];
    items.extend(at.windows(2).map(|w| Item::Line { a: [w[0] * kx, sa(w[0])], b: [w[1] * kx, sa(w[1])], stroke: Stroke::Tie }));
    let g = |name: &str, v: f64| if known { format!("{name} {} g", fmt(v)) } else { name.to_string() };
    let s = |name: &str, v: f64| if known { format!("{name} {} s", fmt(v)) } else { name.to_string() };
    items.push(label("sds", [ts * kx * 0.6, ky + 1.4], g("SDS", sds), Some(p::SDS)));
    if (1.0 - ts) * kx > 1.0 {
        items.push(Item::Line { a: [kx, 0.0], b: [kx, sa(1.0)], stroke: Stroke::Hidden });
        items.push(label("sd1", [kx + 3.4, sa(1.0) + 1.5], format!("{} at 1 s", g("SD1", sd1)), Some(p::SD1)));
    }
    items.push(Item::Line { a: [ts * kx, 0.0], b: [ts * kx, ky], stroke: Stroke::Hidden });
    match ta.filter(|t| *t > 0.0) {
        Some(t) => {
            items.push(Item::Line { a: [t * kx, 0.0], b: [t * kx, sa(t)], stroke: Stroke::Strut });
            items.push(label("ta", [t * kx, -3.0], format!("Ta {} s", fmt(t)), Some(p::PERIOD)));
            items.push(label("ts", [ts * kx + 1.0, -1.2], s("Ts", ts), None));
        }
        None => {
            items.push(label("ts", [ts * kx, -1.2], s("Ts", ts), None));
            let tl = m.as_ref().map_or("TL, far right".to_string(), |m| format!("TL {} s, off to the right", fmt(m.tl)));
            items.push(label("tl", [12.0, -3.0], tl, Some(p::TL)));
        }
    }
    items.push(label("axis", [22.0, 1.2], "period T", None));
    let title = if known { "Design spectrum: how hard a building of each period is shaken" } else { "Design spectrum, shape only until SDS and SD1 are known" };
    view("in-spectrum", title, items)
}

fn of(s: &SeismicBuildingSheet, key: &str) -> Option<f64> {
    line(s, &format!("seismic_building/{key}")).and_then(|l| l.value)
}

/// Where the building's period falls on the spectrum.
fn period(c: &DesignCriteria, s: &SeismicBuildingSheet) -> View {
    let ta = of(s, "t");
    let mut v = spectrum(c, ta);
    v.id = "in-period".into();
    if let (Some(m), Some(t)) = (c.motion().values, ta) {
        v.title = if t <= m.sd1 / m.sds { "The building's period Ta is on the flat top: it takes the full SDS" } else { "The building's period Ta is past the flat top: it takes less than SDS" }.into();
    }
    // The ground motion boxes are on Site criteria, not on this page.
    for i in &mut v.sketch.items {
        if let Item::Label { input, .. } = i
            && input.as_deref() != Some(p::PERIOD)
        {
            *input = None;
        }
    }
    v
}

/// The wall line that takes the shear: how R, the procedure and ρ make it.
fn walls(c: &DesignCriteria, s: &SeismicBuildingSheet) -> View {
    let sb = &c.seismic_building;
    let simple = s.procedure.starts_with("Simplified");
    let kips = |k: &str| of(s, k).map(|v| format!(" = {} k", fmt(v)));
    let mut items = vec![
        Item::Line { a: [-6.0, 0.0], b: [26.0, 0.0], stroke: Stroke::Ground },
        region("wall", rect(0.0, 0.0, 20.0, 14.0), Fill::Structure),
        Item::Arrow {
            id: "v".into(),
            at: [0.0, 14.0],
            dir: [1.0, 0.0],
            text: format!("V{}", kips("v").unwrap_or_default()),
            input: Some(p::PROCEDURE.into()),
        },
        label("procedure", [10.0, 11.5], if simple { "simplified, 12.14" } else { "ELF, 12.8" }, Some(p::PROCEDURE)),
    ];
    if let Some(r) = of(s, "r") {
        items.push(label("r", [10.0, 8.0], format!("R {}", fmt(r)), None));
    }
    let rho = if simple { Some(1.0) } else { of(s, "rho") };
    if let Some(rho) = rho {
        let why = if simple {
            " in 12.14"
        } else if sb.rho.is_some() {
            " typed"
        } else {
            " by SDC"
        };
        items.push(label("rho", [10.0, 4.5], format!("ρ {}{why}", fmt(rho)), Some(p::RHO)));
    }
    if let Some(eh) = kips("eh") {
        items.push(label("eh", [10.0, -2.2], format!("Eh = ρV{eh}"), Some(p::RHO)));
    }
    let mut v = view("in-walls", "The shear walls: R divides the shaking, ρ raises the design force", items);
    v.sketch.loads.insert("v".into(), LoadKind::Seismic);
    v
}

/// The building with the force on each level and the shear that holds it.
fn body(c: &DesignCriteria, s: &SeismicBuildingSheet, stories: bool) -> Option<View> {
    let mut v = s.views.first()?.clone();
    if s.levels.is_empty() {
        return None;
    }
    let items = &mut v.sketch.items;
    // The building's own sizes are typed elsewhere.
    items.retain(|i| !matches!(i, Item::Dim { .. }));
    for i in items.iter_mut() {
        if let Item::Label { input, .. } | Item::Arrow { input, .. } = i {
            *input = None;
        }
    }
    for i in 0..s.levels.len() {
        v.sketch.loads.insert(format!("fx-{}", i + 1), LoadKind::Seismic);
    }
    v.sketch.loads.insert("v".into(), LoadKind::Reaction);
    if stories {
        // hx of each height, up the right side; roofs at one height share it.
        let mut n = 0.0;
        for l in &s.levels {
            let Some(i) = c.seismic_building.levels.iter().position(|x| x.elevation_ft.is_some_and(|e| same_elev(e, l.elevation_ft))) else { continue };
            n += 1.0;
            v.sketch.items.push(Item::Dim {
                id: format!("hx-{i}"),
                a: [30.0, 0.0],
                b: [30.0, l.elevation_ft],
                offset: -3.5 * n,
                text: format!("hx {} ft", fmt(l.elevation_ft)),
                input: Some(p::height(i)),
            });
            // Its words, which the dimension now says, without the height.
            let id = format!("lvl-{}", n as usize);
            if let Some(Item::Label { text, input, .. }) = v.sketch.items.iter_mut().find(|x| x.id() == Some(id.as_str())) {
                let name = if l.name.is_empty() { format!("Level {n}") } else { l.name.clone() };
                *text = format!("{name}: {} k", fmt(l.weight_kips));
                *input = Some(p::level(i));
            }
        }
    }
    v.id = "in-body".into();
    v.title = "The force each level's weight makes; V at the base holds them".into();
    Some(v)
}

/// One bar of a weight picture.
struct Bar {
    name: String,
    kips: f64,
    /// Of `kips`, what 12.7.2 adds to the dead load.
    added: f64,
    input: Option<String>,
}

/// Bars to one scale, first at the top, each with its words over it.
fn bars(id: &str, title: String, list: Vec<Bar>) -> Option<View> {
    let most = list.iter().map(|b| b.kips).fold(0.0, f64::max);
    if most <= 0.0 {
        return None;
    }
    let (wide, step) = (60.0, 5.2);
    let mut items = Vec::new();
    for (i, b) in list.into_iter().enumerate() {
        let y = -step * i as f64;
        let (dead, all) = (wide * (b.kips - b.added) / most, wide * b.kips / most);
        items.push(region(format!("bar-{i}"), rect(0.0, y, dead.max(0.2), y + 1.8), Fill::Structure));
        if b.added > 0.0 {
            items.push(region(format!("more-{i}"), rect(dead, y, all, y + 1.8), Fill::Snow));
        }
        items.push(Item::Label { id: format!("n-{i}"), at: [(all / 2.0).max(13.0), y + 3.3], text: format!("{}: {} k", b.name, fmt(b.kips)), input: b.input });
    }
    Some(view(id, title, items))
}

const ADDED: &str = "the light end is snow, partitions and storage";

/// Nothing weighs yet: what a level's weight and height are.
fn measured() -> View {
    let mut items = vec![
        Item::Line { a: [-4.0, 0.0], b: [34.0, 0.0], stroke: Stroke::Ground },
        Item::Line { a: [0.0, 0.0], b: [0.0, 18.0], stroke: Stroke::Outline },
        Item::Line { a: [30.0, 0.0], b: [30.0, 18.0], stroke: Stroke::Outline },
    ];
    for (id, y, name) in [("floor", 9.0, "floor, half the walls above and below"), ("roof", 18.0, "roof, top half of the walls")] {
        items.push(region(format!("{id}-line"), rect(0.0, y - 0.4, 30.0, y + 0.4), Fill::Structure));
        items.push(label(id, [15.0, y + 1.8], format!("wx: {name}"), None));
    }
    items.push(Item::Dim { id: "hx".into(), a: [30.0, 0.0], b: [30.0, 18.0], offset: -3.0, text: "hx".into(), input: None });
    view("in-weight", "What weighs on a level, and its height above the base", items)
}

/// The levels of the story table by weight.
fn by_level(c: &DesignCriteria, s: &SeismicBuildingSheet) -> Option<View> {
    let list: Vec<Bar> = c
        .seismic_building
        .levels
        .iter()
        .enumerate()
        .rev()
        .map(|(i, l)| {
            let on = || s.items.iter().filter(|r| r.in_w && r.level == l.id);
            Bar {
                name: if l.name.is_empty() { format!("Level {}", i + 1) } else { l.name.clone() },
                kips: on().map(|r| r.weight_kips()).sum(),
                added: on().map(|r| (r.psf() - r.dead_psf) * r.area_ft2 / 1000.0).sum(),
                input: Some(p::level(i)),
            }
        })
        .collect();
    let any = list.iter().any(|b| b.added > 0.0);
    let w = of(s, "w").unwrap_or(0.0);
    let title = format!("W = {} k, by level{}", fmt(w), if any { format!("; {ADDED}") } else { String::new() });
    bars("in-weight", title, list)
}

/// The drawn building's weight by what weighs.
fn by_kind(s: &SeismicBuildingSheet) -> Option<View> {
    let sum = |f: &dyn Fn(&WeightPiece) -> bool| s.pieces.iter().filter(|x| x.in_w && f(x)).map(WeightPiece::weight_kips).sum::<f64>();
    let known = ["roof", "wall", "floor", "snow"];
    let mut list: Vec<Bar> = [("Roofs", "roof", None), ("Roof snow", "snow", None), ("Walls", "wall", Some(p::WALL)), ("Floors", "floor", Some(p::FLOOR))]
        .into_iter()
        .map(|(name, kind, input)| {
            let kips = sum(&|x| x.kind == kind);
            Bar { name: name.into(), kips, added: if kind == "snow" { kips } else { 0.0 }, input: input.map(String::from) }
        })
        .collect();
    list.push(Bar { name: "Other".into(), kips: sum(&|x| !known.contains(&x.kind.as_str())), added: 0.0, input: None });
    list.retain(|b| b.kips > 0.0);
    bars("in-weight", format!("W = {} k, by what weighs", fmt(of(s, "w").unwrap_or(0.0))), list)
}

/// What weighs on each level, one bar a component.
fn levels(c: &DesignCriteria, s: &SeismicBuildingSheet) -> Vec<(String, View)> {
    let sb = &c.seismic_building;
    sb.levels
        .iter()
        .enumerate()
        .filter_map(|(k, l)| {
            let rows: Vec<_> = sb.items.iter().enumerate().filter(|(_, i)| i.level == l.id).filter_map(|(i, it)| Some((i, it, s.items.iter().find(|r| r.id == it.id && r.in_w)?))).collect();
            let list: Vec<Bar> = rows
                .into_iter()
                .map(|(i, it, r)| Bar {
                    name: if it.name.is_empty() { r.component.clone() } else { it.name.clone() },
                    kips: r.weight_kips(),
                    added: (r.psf() - r.dead_psf) * r.area_ft2 / 1000.0,
                    input: Some(p::item(i)),
                })
                .collect();
            let wx: f64 = list.iter().map(|b| b.kips).sum();
            let fx = s.diaphragms.iter().find(|d| d.id == l.id).map(|d| format!(", so Fx = {} k", fmt(d.fx_kips))).unwrap_or_default();
            Some((l.id.clone(), bars(&format!("in-level-{}", k + 1), format!("wx = {} k{fx}", fmt(wx)), list)?))
        })
        .collect()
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
    fn a_blank_project_shows_names_and_no_numbers() {
        let c = DesignCriteria::default();
        let w = words(&ground_pictures(&c));
        for name in ["SS", "S1", "SMS", "SM1", "SDS", "SD1"] {
            assert!(w.iter().any(|t| t == name), "{name}: {w:?}");
        }
        assert!(!w.iter().any(|t| t.contains(" g")), "{w:?}");
        let pics = input_pictures(&c);
        assert!(pics.body.is_empty() && pics.levels.is_empty());
        assert!(!words(&pics.weight).iter().any(|t| t.contains(char::is_numeric)), "{:?}", words(&pics.weight));
        assert!(!words(&pics.system).iter().any(|t| t.contains(" k")), "{:?}", words(&pics.system));
    }

    #[test]
    fn bailey_shows_the_sheets_own_numbers() {
        let c = crate::examples::bailey();
        let s = crate::evaluate_seismic_building(&c).unwrap();
        let pics = input_pictures(&c);
        let v = s.base_shear_kips.unwrap();
        assert!(words(&pics.body).contains(&format!("V = {v:.1} k")), "{:?}", words(&pics.body));
        assert_eq!(pics.levels.len(), c.seismic_building.levels.len());
        // Every bar of a level goes to its own row, and they add to its wx.
        let rows = c.seismic_building.items.len();
        let bars: usize = pics.levels.iter().map(|(_, v)| v.sketch.items.iter().filter(|i| matches!(i, Item::Label { input: Some(_), .. })).count()).sum();
        assert_eq!(bars, rows);
        assert!(words(&ground_pictures(&c)).contains(&"SDS 0.52 g".into()));
    }

    #[test]
    fn a_typed_redundancy_factor_is_on_the_picture() {
        let mut c = crate::examples::bailey();
        assert!(words(&input_pictures(&c).system).contains(&"ρ 1.30 by SDC".into()));
        c.seismic_building.rho = Some(1.0);
        assert!(words(&input_pictures(&c).system).contains(&"ρ 1 typed".into()));
    }
}
