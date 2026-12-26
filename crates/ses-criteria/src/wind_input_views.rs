//! The pictures beside the wind inputs: what each box measures, and the
//! free body the boxes make. Someone on one small screen, where the results
//! are behind a tab, sees what the entries do while typing them.
//!
//! An item that shows an input names its path ([`paths`]), so the page
//! lights it while its box is in hand and a click on it goes to the box.

use ses_calc::sketch::{Fill, Item, LoadKind, Sketch, Stroke, View};

use crate::WindExposure;
use crate::frame::Frame;
use crate::geometry::{Axis, Block, RoofForm, plan_view};
use crate::sheet::SheetPod;
use crate::site::DesignCriteria;
use crate::topo::Shape;
use crate::wind_building::{F, block_height, edge_width, fmt, least_dimension};
use crate::wind_figures::wall_zones;
use crate::wind_views::{faces, inside, openings, porch, profile, value};

/// The input paths the pictures and the boxes share.
pub mod paths {
    pub const V: &str = "/wind_site/wind_speed_mph";
    pub const EXPOSURE: &str = "/wind_site/wind_exposure";
    pub const KZT: &str = "/wind_site/kzt";
    pub const ELEVATION: &str = "/site/elevation_ft";
    pub const KE: &str = "/wind_building/entered/ke";
    pub const FROM: [&str; 4] = [
        "/wind_building/exposure_from/north",
        "/wind_building/exposure_from/south",
        "/wind_building/exposure_from/east",
        "/wind_building/exposure_from/west",
    ];
    pub const HILL_H: &str = "/wind_building/topography/height_ft";
    pub const HILL_LH: &str = "/wind_building/topography/half_length_ft";
    pub const HILL_X: &str = "/wind_building/topography/crest_ft";
    pub const ENCLOSURE: &str = "/wind_building/enclosure";
    pub const GCPI: &str = "/wind_building/entered/gcpi";
    pub const EDGE: &str = "/wind_building/entered/edge_a_ft";
    pub const LEAST: &str = "/wind_building/least_dimension_ft";
    /// The one-part building's mean roof height; the other sizes are
    /// `/building/blocks/0/..`, as the plan names them.
    pub const H: &str = "/wind_building/h_ft";
    pub const CLADDING: &str = "/wind_building/cc_area_ft2";
    pub const STUDS: &str = "/wind_building/stud_spacing_in";
    pub const WALL_AREA: &str = "/wind_building/wall_framing_ft2";
    pub const TRUSSES: &str = "/wind_building/roof_spacing_in";
    pub const ROOF_AREA: &str = "/wind_building/roof_framing_ft2";
}
use paths as p;

pub(crate) type P2 = [f64; 2];

/// The pictures of a wind page, by the group of inputs each stands with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InputPictures {
    pub site: Vec<View>,
    pub sides: Vec<View>,
    pub hill: Vec<View>,
    pub building: Vec<View>,
    /// The loaded building: pressures on every face and the shear that
    /// holds it, or the zones and their pressures for C&C.
    pub body: Vec<View>,
    pub inside: Vec<View>,
    pub edges: Vec<View>,
    pub areas: Vec<View>,
    pub components: Vec<View>,
    /// The part the free body is of, and the parts to choose from.
    pub part: String,
    pub parts: Vec<(String, String)>,
}

impl InputPictures {
    pub fn all(self) -> Vec<View> {
        [self.site, self.sides, self.hill, self.building, self.body, self.inside, self.edges, self.areas, self.components].concat()
    }
}

pub(crate) fn label(id: &str, at: P2, text: impl Into<String>, input: Option<&str>) -> Item {
    Item::Label { id: id.into(), at, text: text.into(), input: input.map(Into::into) }
}

pub(crate) fn dim(id: &str, a: P2, b: P2, offset: f64, text: impl Into<String>, input: Option<&str>) -> Item {
    Item::Dim { id: id.into(), a, b, offset, text: text.into(), input: input.map(Into::into) }
}

pub(crate) fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P2> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

pub(crate) fn view(id: &str, title: impl Into<String>, items: Vec<Item>) -> View {
    View { id: id.into(), title: title.into(), sketch: Sketch { items, ..Default::default() } }
}

/// The pictures for `method`'s page. `part` is the block to show loaded;
/// blank or gone, the one with the most wind on it.
pub fn input_pictures(c: &DesignCriteria, method: &str, part: &str) -> InputPictures {
    let frame = c.frame();
    let cc = method == crate::WIND_CC_ID;
    let (sheet, pods, shears) = if cc {
        ("wind_cc", crate::wind_cc(c, &frame).pods, Vec::new())
    } else {
        let s = crate::wind_building(c, &frame);
        let shears = s.blocks.iter().map(|b| (b.id.clone(), b.shear_ns.max(b.shear_ew))).collect();
        ("wind_building", s.pods, shears)
    };
    let blocks = &c.building.blocks;
    let largest = || {
        let size = |b: &Block| shears.iter().find(|(id, _)| *id == b.id).map_or(b.length * b.width, |(_, v)| *v);
        blocks.iter().filter(|b| !b.porch).max_by(|a, b| size(a).total_cmp(&size(b))).or(blocks.first())
    };
    let shown = blocks.iter().find(|b| b.id == part).or_else(largest);
    InputPictures {
        site: site(c, &frame, &pods, sheet),
        sides: vec![sides(c, shown)],
        hill: vec![hill(c)],
        building: building(c),
        body: shown.map(|b| if cc { cc_body(c, b, &pods, &frame) } else { body(b, &pods) }).unwrap_or_default(),
        inside: inside(c, &pods, sheet).into_iter().collect(),
        edges: shown.filter(|b| !b.porch).map(|b| edges(c, b, &frame)).into_iter().collect(),
        areas: if cc { vec![areas(c, shown, &pods)] } else { vec![] },
        components: if cc { openings(c, &pods) } else { vec![] },
        part: shown.map(|b| b.id.clone()).unwrap_or_default(),
        parts: blocks.iter().map(|b| (b.id.clone(), b.name.clone())).collect(),
    }
}

/// The ground upwind, the wind over it and the pressure it makes by height.
fn site(c: &DesignCriteria, frame: &Frame, pods: &[SheetPod], sheet: &str) -> Vec<View> {
    let Some(mut v) = profile(c, frame) else { return vec![] };
    let top = v.sketch.items.iter().find_map(|i| match i {
        Item::Region { points, .. } => Some(points.iter().map(|q| q[1]).fold(0.0, f64::max)),
        _ => None,
    });
    let t = top.unwrap_or(30.0);
    let items = &mut v.sketch.items;
    for i in items.iter_mut() {
        if let Item::Dim { text, .. } = i {
            *text = "15 ft".into();
        }
    }
    let left = -t * 1.35;
    items.push(Item::Line { a: [left, 0.0], b: [-t * 0.15, 0.0], stroke: Stroke::Ground });
    // What stands upwind: houses and trees, a few shrubs, or nothing.
    let (stand, word): (&[(f64, f64, f64)], &str) = match c.wind_site.wind_exposure {
        WindExposure::B => (&[(0.02, 0.17, 0.4), (0.24, 0.1, 0.55), (0.4, 0.18, 0.36), (0.64, 0.09, 0.5), (0.8, 0.17, 0.42)], "towns, woods"),
        WindExposure::C => (&[(0.2, 0.06, 0.13), (0.68, 0.06, 0.13)], "open country"),
        WindExposure::D => (&[], "flat, open water"),
    };
    let run = t * 1.1;
    for (i, (at, w, h)) in stand.iter().enumerate() {
        let (x, w, h) = (left + at * run, w * run, h * t);
        // Wide ones are houses, narrow ones trees and shrubs.
        let (points, fill) = if w > run * 0.12 { (vec![[x, 0.0], [x + w, 0.0], [x + w, h * 0.6], [x + w / 2.0, h], [x, h * 0.6]], Fill::Structure) } else { (vec![[x, 0.0], [x + w, 0.0], [x + w / 2.0, h]], Fill::Soil) };
        items.push(Item::Region { id: format!("upwind-{i}"), points, fill });
    }
    let speed = t * 0.86;
    items.push(Item::Arrow { id: "wind-v".into(), at: [-t * 0.12, speed], dir: [t * 0.5, 0.0], text: format!("V = {} mph", fmt(c.wind_site.wind_speed_mph)), input: Some(p::V.into()) });
    items.push(label("exposure", [left + run * 0.5, -t * 0.1], format!("exposure {}: {word}", c.wind_site.wind_exposure.id()), Some(p::EXPOSURE)));
    let of = |k: &str| value(pods, &format!("{sheet}/{k}"));
    let ground = c.site.elevation_ft.map_or("at sea level".to_string(), |z| format!("ground {} ft", fmt(z)));
    items.push(label("ground", [t * 0.5, -t * 0.1], ground, Some(p::ELEVATION)));
    if let (Some(ke), Some(kzt)) = (of("ke"), of("kzt")) {
        items.push(label("ke", [t * 0.2, -t * 0.24], format!("Ke {}", fmt(ke)), Some(p::KE)));
        items.push(label("kzt", [t * 0.8, -t * 0.24], format!("Kzt {}", fmt(kzt)), Some(p::KZT)));
    }
    v.sketch.loads.insert("wind-v".into(), LoadKind::Wind);
    v.id = "in-site".into();
    v.title = "Wind over the ground upwind, and the pressure it makes by height".into();
    vec![v]
}

/// The building from above with the exposure on each side.
fn sides(c: &DesignCriteria, b: Option<&Block>) -> View {
    let (w, d) = b.map_or((36.0, 24.0), |b| if b.length >= b.width { (36.0, (36.0 * b.width / b.length).max(16.0)) } else { ((36.0 * b.length / b.width).max(16.0), 36.0) });
    let from = c.wind_building.exposure_from;
    let mut items = vec![Item::Region { id: "house".into(), points: rect(0.0, 0.0, w, d), fill: Fill::Structure }, label("house-n", [w / 2.0, d / 2.0], "north is up", None)];
    let mut loads = std::collections::BTreeMap::new();
    let (gap, len) = (2.0, 11.0);
    let all = [
        ("north", from.north, [w / 2.0, d + gap], [0.0, -len]),
        ("south", from.south, [w / 2.0, -gap], [0.0, len]),
        ("east", from.east, [w + gap, d / 2.0], [-len, 0.0]),
        ("west", from.west, [-gap, d / 2.0], [len, 0.0]),
    ];
    for ((name, own, at, dir), path) in all.into_iter().zip(p::FROM) {
        let text = own.map_or(format!("{name}: {} (site's)", c.wind_site.wind_exposure.id()), |x| format!("{name}: {}", x.id()));
        items.push(Item::Arrow { id: format!("from-{name}"), at, dir, text, input: Some(path.into()) });
        loads.insert(format!("from-{name}"), LoadKind::Wind);
    }
    View { id: "in-sides".into(), title: "Exposure the wind comes over, by side".into(), sketch: Sketch { items, loads, ..Default::default() } }
}

/// The hill of Fig. 26.8-1 with the sizes it is typed by. The shape is a
/// diagram; the words carry the true sizes.
fn hill(c: &DesignCriteria) -> View {
    let t = c.wind_building.topography;
    let shape = t.map_or(Shape::Ridge2d, |t| t.shape);
    let (tall, half) = (14.0, 26.0);
    let ground = |x: f64| if shape == Shape::Escarpment2d && x > 0.0 { tall } else { tall / (1.0 + (x / half).powi(2)) };
    let (x0, x1) = (-72.0, 48.0);
    let mut points: Vec<P2> = (0..=60).map(|i| x0 + (x1 - x0) * f64::from(i) / 60.0).map(|x| [x, ground(x)]).collect();
    points.extend([[x1, -3.0], [x0, -3.0]]);
    let sized = |v: f64, name: &str| if v > 0.0 { format!("{name} = {} ft", fmt(v)) } else { name.to_string() };
    let (h, lh, x) = t.map_or((0.0, 0.0, 0.0), |t| (t.height_ft, t.half_length_ft, t.crest_ft.abs()));
    let mut items = vec![
        Item::Region { id: "hill".into(), points, fill: Fill::Soil },
        Item::Line { a: [x0, 0.0], b: [0.0, 0.0], stroke: Stroke::Hidden },
        dim("hill-h", [0.0, 0.0], [0.0, tall], -3.0, sized(h, "H"), Some(p::HILL_H)),
        dim("hill-lh", [-half, tall / 2.0], [0.0, tall / 2.0], 2.0, sized(lh, "Lh"), Some(p::HILL_LH)),
        Item::Arrow { id: "hill-wind".into(), at: [-46.0, tall], dir: [14.0, 0.0], text: "wind".into(), input: None },
    ];
    // The house, on its side of the crest.
    let away = if x > 0.0 && lh > 0.0 { (x / lh * half).clamp(9.0, 40.0) } else { 0.0 };
    let at = if t.is_some_and(|t| t.downwind) { away } else { -away };
    let y = ground(at);
    items.push(Item::Region { id: "hill-house".into(), points: vec![[at - 3.0, y], [at + 3.0, y], [at + 3.0, y + 4.0], [at, y + 6.0], [at - 3.0, y + 4.0]], fill: Fill::Structure });
    if away > 0.0 {
        items.push(Item::Line { a: [0.0, tall], b: [0.0, tall + 9.0], stroke: Stroke::Hidden });
        items.push(dim("hill-x", [at.min(0.0), tall + 8.0], [at.max(0.0), tall + 8.0], 1.0, sized(x, "x"), Some(p::HILL_X)));
    }
    let name = shape.label().to_lowercase();
    let mut v = view("in-hill", if t.is_some() { format!("The {name} (not to scale)") } else { format!("How a {name} is measured; none is used now") }, items);
    v.sketch.loads.insert("hill-wind".into(), LoadKind::Wind);
    v
}

/// The building's plan, and for a simple house a section across the ridge.
/// The sizes of a house with several parts are in its table, one row a part;
/// its plan says which part is which.
fn building(c: &DesignCriteria) -> Vec<View> {
    if c.building.blocks.len() > 1 {
        return vec![parts_plan(&c.building.blocks)];
    }
    let blank = c.building.blocks.is_empty();
    let mut g = c.building.clone();
    if blank {
        g.blocks = vec![Block { length: 48.0, width: 32.0, eave_ft: 10.0, ..Block::new("b1", "Your building") }];
    }
    let mut plan = plan_view(&g);
    plan.id = "in-plan".into();
    plan.title = "Plan, north up".into();
    let mut second = section(&g.blocks[0], c);
    if blank {
        // No sizes yet: say what to type, not a number nobody entered.
        for i in plan.sketch.items.iter_mut().chain(&mut second.sketch.items) {
            let (Item::Dim { text, input: Some(i), .. } | Item::Label { text, input: Some(i), .. }) = i else { continue };
            *text = match i.rsplit('/').next().unwrap_or_default() {
                "name" => "your building",
                "length" => "length",
                "width" => "width",
                "eave_ft" => "eave height",
                "h_ft" => "h",
                _ => continue,
            }
            .into();
        }
    }
    vec![plan, second]
}

pub(crate) fn parts_plan(blocks: &[Block]) -> View {
    let mut items: Vec<Item> = blocks
        .iter()
        .map(|b| Item::Region { id: format!("part-{}", b.id), points: rect(b.x, b.y, b.x1(), b.y1()), fill: if b.porch { Fill::Opening } else { Fill::Structure } })
        .collect();
    for (i, b) in blocks.iter().enumerate() {
        let at = [b.x + b.length / 2.0, b.y + b.width / 2.0];
        items.push(label(&format!("part-{}-n", b.id), at, b.name.clone(), Some(&format!("/building/blocks/{i}"))));
    }
    view("in-plan", "Plan, north up: a click on a part goes to its row", items)
}

/// Across the ridge, with every size of the one-part building on it.
fn section(b: &Block, c: &DesignCriteria) -> View {
    let field = |f: &str| format!("/building/blocks/0/{f}");
    let (span, across) = if b.ridge == Axis::X { (b.width, "width") } else { (b.length, "length") };
    let (e, r) = (b.eave_ft, b.ridge_ft());
    let peak = match b.roof {
        RoofForm::Flat => vec![[span, e], [0.0, e]],
        RoofForm::Mono => vec![[span, r], [0.0, e]],
        RoofForm::Gable | RoofForm::Hip => vec![[span, e], [span / 2.0, r], [0.0, e]],
    };
    let mut points = vec![[0.0, 0.0], [span, 0.0]];
    points.extend(peak);
    let step = (span * 0.09).max(2.0);
    let mut items = vec![
        Item::Line { a: [-step * 2.0, 0.0], b: [span + step * 2.0, 0.0], stroke: Stroke::Ground },
        Item::Region { id: "section".into(), points, fill: Fill::Structure },
        dim("eave", [0.0, 0.0], [0.0, e], step, format!("eave {} ft", fmt(e)), Some(&field("eave_ft"))),
        dim("span", [0.0, 0.0], [span, 0.0], -step, format!("{} ft", fmt(span)), Some(&field(across))),
    ];
    let h = block_height(c, b);
    items.push(Item::Line { a: [span * 0.6, h], b: [span + step * 1.6, h], stroke: Stroke::Hidden });
    items.push(dim("mean-h", [span, 0.0], [span, h], -step, format!("h = {} ft", fmt(h)), Some(p::H)));
    for k in 1..b.stories.max(1) {
        let y = e * f64::from(k) / f64::from(b.stories);
        items.push(Item::Line { a: [0.0, y], b: [span, y], stroke: Stroke::Hidden });
    }
    items.push(label("stories", [span / 2.0, e / f64::from(b.stories.max(1)) / 2.0], if b.stories == 1 { "1 story".into() } else { format!("{} stories", b.stories) }, Some(&field("stories"))));
    if b.roof != RoofForm::Flat {
        items.push(label("pitch", [span / 2.0, e + (r - e) * 0.3], format!("{}:12", fmt(b.pitch)), Some(&field("pitch"))));
    }
    let oh = b.eave_overhang();
    if oh > 0.0 {
        let fall = if b.roof == RoofForm::Flat { 0.0 } else { oh * b.pitch / 12.0 };
        items.push(Item::Line { a: [0.0, e], b: [-oh, e - fall], stroke: Stroke::Outline });
        let right = if b.roof == RoofForm::Mono { [r, r + fall] } else { [e, e - fall] };
        items.push(Item::Line { a: [span, right[0]], b: [span + oh, right[1]], stroke: Stroke::Outline });
        items.push(dim("overhang", [-oh, r], [0.0, r], step * 0.5, format!("overhang {} ft", fmt(oh)), Some(&field("overhang"))));
    }
    if b.parapet_ft > 0.0 {
        for x in [0.0, span] {
            items.push(Item::Line { a: [x, e], b: [x, e + b.parapet_ft], stroke: Stroke::Outline });
        }
        items.push(dim("parapet", [span * 0.12, e], [span * 0.12, e + b.parapet_ft], -step * 0.4, format!("parapet {} ft", fmt(b.parapet_ft)), Some(&field("parapet_ft"))));
    }
    view("in-section", if b.roof == RoofForm::Flat { "Section" } else { "Section across the ridge" }, items)
}

/// The free body of one part in both winds: the pressure on every face and
/// the shear at the ground that holds it.
fn body(b: &Block, pods: &[SheetPod]) -> Vec<View> {
    let of = |k: &str| value(pods, &format!("wind_building/{}/{k}", b.id));
    if b.porch {
        return vec![porch(b, of("up"))];
    }
    [("ns", "north-south"), ("ew", "east-west")]
        .into_iter()
        .filter_map(|(dir, name)| {
            let mut v = faces(b, pods, dir)?;
            let along = if dir == "ns" { b.width } else { b.length };
            let shear = of(&format!("v_{dir}"))?;
            let low = -(b.ridge_ft() * 0.16).max(2.5);
            v.sketch.items.push(Item::Arrow { id: format!("shear-{dir}"), at: [along * 0.08, low], dir: [-along * 0.24, 0.0], text: format!("V = {} kips", fmt(shear)), input: None });
            v.sketch.loads.insert(format!("shear-{dir}"), LoadKind::Reaction);
            if let Some(pi) = of("pi") {
                v.sketch.items.push(label(&format!("pi-{dir}"), [along * 0.5, b.eave_ft * 0.2], format!("inside ±{} psf", fmt(pi)), Some(p::GCPI)));
            }
            v.id = format!("in-body-{dir}");
            v.title = format!("{}: wind {name}, from the left; V at the ground holds it", b.name);
            Some(v)
        })
        .collect()
}

/// The zones of one part with what the framing in each must take.
fn cc_body(c: &DesignCriteria, b: &Block, pods: &[SheetPod], frame: &Frame) -> Vec<View> {
    let of = |k: &str| value(pods, &format!("wind_cc/{}/{k}", b.id));
    if b.porch {
        return vec![porch(b, of("roof_framing/1"))];
    }
    let mut out = Vec::new();
    if let Some(mut v) = crate::wind_cc(c, frame).views.into_iter().find(|v| v.id == format!("cc-zones-{}", b.id)) {
        // The words on the plan are for the zones; the pressures go under it.
        let zones: Vec<String> = ["1", "2", "3"].iter().filter_map(|z| of(&format!("roof_framing/{z}")).map(|q| format!("{z}: {}", fmt(q)))).collect();
        if !zones.is_empty() {
            let (len, wid) = if b.ridge == Axis::X { (b.length, b.width) } else { (b.width, b.length) };
            v.sketch.items.push(label("roof-psf", [len / 2.0, -(wid * 0.12).max(6.0)], format!("rafters, psf  {}", zones.join(",  ")), Some(p::ROOF_AREA)));
        }
        v.id = "in-zones-roof".into();
        out.push(v);
    }
    let a = of("a").unwrap_or(3.0);
    let mut v = wall_zones(b, a, &frame.edition_id(F));
    if let (Some(inward), Some(four), Some(five)) = (of("wall_framing/4p").or_else(|| of("wall_framing/p")), of("wall_framing/4n"), of("wall_framing/5n")) {
        v.sketch.items.push(label("wall-psf", [b.length.max(b.width) / 2.0, -b.eave_ft * 0.22], format!("studs, psf  in {},  4: {},  5: {}", fmt(inward), fmt(four), fmt(five)), Some(p::WALL_AREA)));
    }
    v.id = "in-zones-wall".into();
    out.push(v);
    out
}

/// The edge strip and the least side that sets it, on the building's plan.
fn edges(c: &DesignCriteria, b: &Block, frame: &Frame) -> View {
    let (least, _) = least_dimension(c, b);
    let a = edge_width(c, frame, least, block_height(c, b));
    let mut items = Vec::new();
    let closed: Vec<&Block> = c.building.blocks.iter().filter(|x| !x.porch).collect();
    for x in &closed {
        items.push(Item::Region { id: format!("edge-{}", x.id), points: rect(x.x, x.y, x.x1(), x.y1()), fill: Fill::Structure });
    }
    let w = a.min(b.length / 2.0);
    for (i, x) in [b.x, b.x1() - w].into_iter().enumerate() {
        items.push(Item::Region { id: format!("strip-{i}"), points: rect(x, b.y, x + w, b.y1()), fill: Fill::Diagram });
    }
    let lo = |f: fn(&Block) -> f64| closed.iter().map(|x| f(x)).fold(f64::MAX, f64::min);
    let hi = |f: fn(&Block) -> f64| closed.iter().map(|x| f(x)).fold(f64::MIN, f64::max);
    let (x0, x1, y0, y1) = (lo(|x| x.x), hi(Block::x1), lo(|x| x.y), hi(Block::y1));
    let step = ((x1 - x0).max(y1 - y0) * 0.06).max(2.0);
    let words = format!("least side {} ft", fmt(least));
    let across = (x1 - x0) < (y1 - y0);
    let (from, to) = if across { ([x0, y0], [x1, y0]) } else { ([x1, y0], [x1, y1]) };
    items.push(dim("least", from, to, -step, words, Some(p::LEAST)));
    items.push(dim("edge-a", [b.x, b.y1()], [b.x + w, b.y1()], step * 0.6, format!("a = {} ft", fmt(a)), Some(p::EDGE)));
    view("in-edges", "Strips at the ends, where the wind pulls hardest", items)
}

/// What one stud and one truss collect, and a piece of cladding.
fn areas(c: &DesignCriteria, b: Option<&Block>, pods: &[SheetPod]) -> View {
    let wb = &c.wind_building;
    let of = |k: &str| b.and_then(|b| value(pods, &format!("wind_cc/{}/{k}/ae", b.id)));
    let mut items = Vec::new();
    let (tall, wide) = (18.0, 24.0);
    for (x, who, name, spacing, usual, area, spacing_path, area_path) in [
        (0.0, "stud", "studs", wb.stud_spacing_in, 16.0, of("wall_framing"), p::STUDS, p::WALL_AREA),
        (38.0, "truss", "trusses", wb.roof_spacing_in, 24.0, of("roof_framing"), p::TRUSSES, p::ROOF_AREA),
    ] {
        items.push(Item::Region { id: format!("face-{who}"), points: rect(x, 0.0, x + wide, tall), fill: Fill::Structure });
        items.push(Item::Region { id: format!("collects-{who}"), points: rect(x + 5.0, 0.0, x + 11.0, tall), fill: Fill::Diagram });
        for k in 0..=6 {
            let at = x + 4.0 * f64::from(k);
            items.push(Item::Line { a: [at, 0.0], b: [at, tall], stroke: Stroke::Outline });
        }
        items.push(dim(&format!("spacing-{who}"), [x + 16.0, 0.0], [x + 20.0, 0.0], -2.5, format!("{name} at {} in", fmt(spacing.unwrap_or(usual))), Some(spacing_path)));
        let words = area.map_or("span × span/3".to_string(), |v| format!("one {who}: {} ft²", fmt(v)));
        items.push(label(&format!("area-{who}"), [x + 8.0, tall + 2.5], words, Some(area_path)));
    }
    items.push(Item::Region { id: "clad".into(), points: rect(17.0, 9.0, 21.0, 13.0), fill: Fill::Opening });
    items.push(label("clad-area", [19.0, 6.5], format!("cladding {} ft²", fmt(wb.cc_area_ft2)), Some(p::CLADDING)));
    view("in-areas", "Wall and roof areas a member collects wind from (not to scale)", items)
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
    fn a_blank_building_shows_what_to_type_and_no_size() {
        let c = DesignCriteria::default();
        let v = input_pictures(&c, crate::WIND_BUILDING_ID, "");
        let w = words(&v.building);
        assert!(w.contains(&"length".into()) && w.contains(&"eave height".into()), "{w:?}");
        assert!(!w.iter().any(|t| t.contains("48") || t.contains("32")), "{w:?}");
        assert!(v.body.is_empty() && v.edges.is_empty());
    }

    #[test]
    fn the_free_body_shows_the_shear_of_the_part_chosen() {
        let c = crate::examples::bailey();
        let one = input_pictures(&c, crate::WIND_BUILDING_ID, "garage");
        assert_eq!(one.part, "garage");
        assert!(words(&one.body).iter().any(|t| t.starts_with("V = 8.2") && t.contains("kips")), "{:?}", words(&one.body));
        // Gone or blank: the part with the most wind on it.
        assert_eq!(input_pictures(&c, crate::WIND_BUILDING_ID, "none").part, "great");
    }

    #[test]
    fn a_typed_size_is_on_the_picture() {
        let mut c = DesignCriteria::default();
        c.building.blocks = vec![Block { length: 50.0, width: 30.0, eave_ft: 11.0, stories: 1, ..Block::new("b1", "House") }];
        c.wind_building.entered.set("edge_a_ft", Some(4.5));
        for m in [crate::WIND_BUILDING_ID, crate::WIND_CC_ID] {
            let v = input_pictures(&c, m, "");
            assert!(words(&v.building).contains(&"eave 11 ft".into()));
            assert!(words(&v.edges).contains(&"a = 4.50 ft".into()), "{:?}", words(&v.edges));
            assert!(!v.body.is_empty());
        }
    }
}
