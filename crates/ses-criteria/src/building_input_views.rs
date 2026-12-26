//! The pictures beside the building criteria: what each decision means for
//! the building. The words on them are the picks; the shapes follow the
//! picks, not the drawing's true sizes, except the plan.

use ses_calc::sketch::{Fill, Item, LoadKind, Stroke, View};

use crate::building_criteria::{BuildingCriteriaSheet, building_criteria, ids};
use crate::definitions::library;
use crate::geometry::plan_view;
use crate::site::DesignCriteria;
use crate::wind_building::fmt;
use crate::wind_input_views::{P2, dim, label, parts_plan, rect, view};

/// The input paths the pictures and the boxes share.
pub mod paths {
    pub const RISK: &str = "/site/risk_category";
    pub const FC: &str = "/materials/concrete_fc_psi";
    pub const FY: &str = "/materials/rebar_fy_psi";

    /// A field of the project's wood (`species`).
    pub fn wood(field: &str) -> String {
        format!("/materials/wood/{field}")
    }

    pub fn pick(criterion: &str) -> String {
        format!("/building_criteria/picks/{criterion}")
    }

    pub fn number(criterion: &str) -> String {
        format!("/building_criteria/numbers/{criterion}")
    }
}
use paths as p;

/// The pictures that stand with the inputs of `group`: a group of the
/// criteria library, `materials` or `geometry`.
pub fn building_pictures(c: &DesignCriteria, group: &str) -> Vec<View> {
    match group {
        "building" => vec![building(c)],
        "diaphragms" => diaphragms(c),
        "lateral" => vec![lateral(c, &building_criteria(c, &c.frame()))],
        "framing" => vec![framing(c)],
        "materials" => vec![wood(c), materials(c)],
        "geometry" if !c.building.blocks.is_empty() => vec![plan(c)],
        _ => vec![],
    }
}

/// The plan as it is drawn. Its sizes have no boxes on this page.
fn plan(c: &DesignCriteria) -> View {
    let blocks = &c.building.blocks;
    let mut v = if blocks.len() > 1 { parts_plan(blocks) } else { plan_view(&c.building) };
    for i in &mut v.sketch.items {
        if let Item::Dim { input, .. } | Item::Arrow { input, .. } | Item::Label { input, .. } = i {
            *input = None;
        }
    }
    v.id = "in-plan".into();
    v.title = "Plan, north up, as on Building sizes".into();
    v
}

/// Every picture of the page, in its order.
pub fn all(c: &DesignCriteria) -> Vec<View> {
    ["building", "diaphragms", "lateral", "framing", "materials", "geometry"].iter().flat_map(|g| building_pictures(c, g)).collect()
}

fn picked(c: &DesignCriteria, id: &str) -> String {
    c.building_criteria.pick(library(), id).unwrap_or_default().to_string()
}

/// The pick as its list words it, without what follows in brackets.
fn words(c: &DesignCriteria, id: &str) -> String {
    let label = library().criterion(id).map(|d| d.label_of(&picked(c, id)).to_string()).unwrap_or_default();
    label.split(" (").next().unwrap_or_default().to_string()
}

fn line(a: P2, b: P2, stroke: Stroke) -> Item {
    Item::Line { a, b, stroke }
}

/// The building by its stories, with what it is used for and built as.
fn building(c: &DesignCriteria) -> View {
    let n = c.stories().clamp(1, 12);
    let (wide, tall) = (30.0, 8.0);
    let top = tall * f64::from(n);
    let mut items = vec![
        line([-6.0, 0.0], [wide + 6.0, 0.0], Stroke::Ground),
        Item::Region { id: "walls".into(), points: rect(0.0, 0.0, wide, top), fill: Fill::Structure },
        Item::Region { id: "roof".into(), points: vec![[-2.0, top], [wide + 2.0, top], [wide / 2.0, top + 9.0]], fill: Fill::Structure },
    ];
    for k in 1..n {
        items.push(line([0.0, tall * f64::from(k)], [wide, tall * f64::from(k)], Stroke::Outline));
    }
    let from = if c.building_criteria.number(ids::STORIES).is_some() { "" } else if c.stories_drawn().is_some() { ", drawn" } else { ", assumed" };
    let count = format!("{} {}{from}", c.stories(), if c.stories() == 1 { "story" } else { "stories" });
    items.push(dim("stories", [wide, 0.0], [wide, top], -3.0, count, Some(&p::number(ids::STORIES))));
    items.push(label("occupancy", [wide / 2.0, tall / 2.0], format!("group {}", picked(c, "occupancy")), Some(&p::pick("occupancy"))));
    items.push(label("risk", [wide / 2.0, top + 3.0], format!("Risk {}", c.site.risk_category.id()), Some(p::RISK)));
    items.push(label("type", [wide / 2.0, -2.6], format!("fire: Type {}", picked(c, "construction_type")), Some(&p::pick("construction_type"))));
    view("in-building", "What it is, and how it is classed", items)
}

/// Shear going to three wall lines from above: what a flexible, a rigid and
/// a semi-rigid deck do with the same push.
fn diaphragms(c: &DesignCriteria) -> Vec<View> {
    let mut out = vec![deck(c, ids::ROOF_DIAPHRAGM, "Roof")];
    if c.stories() > 1 {
        out.push(deck(c, ids::FLOOR_DIAPHRAGM, "Floors"));
    }
    out
}

fn deck(c: &DesignCriteria, id: &str, name: &str) -> View {
    let kind = picked(c, id);
    let (wide, deep, mid) = (48.0, 18.0, 24.0);
    // How far each point along the building moves; the left wall is stiff.
    let flexible = |x: f64| {
        let u = (x % mid) / mid;
        2.0 + 3.0 * (u * (1.0 - u) * 4.0)
    };
    let rigid = |x: f64| 1.0 + 4.0 * x / wide;
    let moved = |x: f64| match kind.as_str() {
        "flexible" => flexible(x),
        "rigid" => rigid(x),
        _ => (flexible(x) + rigid(x)) / 2.0,
    };
    let n = 24;
    let xs: Vec<f64> = (0..=n).map(|i| wide * f64::from(i) / f64::from(n)).collect();
    let mut points: Vec<P2> = xs.iter().map(|x| [*x, -moved(*x)]).collect();
    points.extend(xs.iter().rev().map(|x| [*x, deep - moved(*x)]));
    let mut items = vec![Item::Region { id: "deck".into(), points, fill: Fill::Structure }];
    // Where it stood.
    for (a, b) in [([0.0, 0.0], [wide, 0.0]), ([0.0, deep], [wide, deep])] {
        items.push(line(a, b, Stroke::Hidden));
    }
    let shares: [&str; 3] = if kind == "flexible" { ["¼", "½", "¼"] } else { ["most", "some", "least"] };
    let mut loads = std::collections::BTreeMap::new();
    for (k, x) in [0.0, mid, wide].into_iter().enumerate() {
        // A stiff wall is drawn longer.
        let long = if kind == "flexible" { deep } else { [deep, deep * 0.6, deep * 0.35][k] };
        items.push(line([x, deep / 2.0 - long / 2.0], [x, deep / 2.0 + long / 2.0], Stroke::Rebar));
        items.push(Item::Arrow { id: format!("wall-{k}"), at: [x, -6.5], dir: [0.0, 5.0], text: shares[k].into(), input: None });
        loads.insert(format!("wall-{k}"), LoadKind::Reaction);
    }
    for (k, x) in [mid * 0.5, mid * 1.5].into_iter().enumerate() {
        items.push(Item::Arrow { id: format!("push-{k}"), at: [x, deep + 1.0], dir: [0.0, -5.0], text: if k == 0 { "load".into() } else { String::new() }, input: None });
        loads.insert(format!("push-{k}"), LoadKind::Seismic);
    }
    items.push(label("share", [mid, -10.0], "what each wall takes", None));
    let title = match kind.as_str() {
        "flexible" => "sags between walls, so each wall takes the load beside it",
        "rigid" => "moves and turns as one piece, so the stiffest wall takes the most",
        _ => "between the two: model its stiffness, or design for both",
    };
    items.push(label("kind", [mid, deep / 2.0 - moved(mid)], words(c, id).to_lowercase(), Some(&p::pick(id))));
    let mut v = view(&format!("in-{id}"), format!("{name}, from above: {title}"), items);
    v.sketch.loads = loads;
    v
}

/// The seismic system: how it stands against the push, and what the table
/// gives it.
fn lateral(c: &DesignCriteria, sheet: &BuildingCriteriaSheet) -> View {
    let of = |k: &str| sheet.pods.iter().flat_map(|q| &q.lines).find(|l| l.key == k).and_then(|l| l.value);
    let path = p::pick(ids::SEISMIC_SYSTEM);
    let id = c.seismic_system();
    let (wide, tall, lean) = (30.0, 20.0, 3.0);
    let mut items = vec![
        line([-10.0, 0.0], [wide + 10.0, 0.0], Stroke::Ground),
        Item::Region { id: "racked".into(), points: vec![[0.0, 0.0], [wide, 0.0], [wide + lean, tall], [lean, tall]], fill: Fill::Structure },
        line([0.0, 0.0], [0.0, tall], Stroke::Hidden),
        line([0.0, tall], [lean, tall], Stroke::Hidden),
    ];
    // Studs in light frame walls; a panel or a frame is left plain.
    if id.contains("light_frame") {
        for k in 1..6 {
            let x = wide * f64::from(k) / 6.0;
            items.push(line([x, 0.0], [x + lean, tall], Stroke::Outline));
        }
    }
    items.push(Item::Arrow { id: "push".into(), at: [lean - 0.5, tall], dir: [8.0, 0.0], text: "earthquake".into(), input: None });
    items.push(Item::Arrow { id: "base".into(), at: [wide * 0.35, -2.5], dir: [-8.0, 0.0], text: "V".into(), input: None });
    let mut row = Vec::new();
    for (key, name) in [("seismic_building/r", "R"), ("seismic_building/omega0", "Ω0"), ("seismic_building/cd", "Cd")] {
        if let Some(v) = of(key) {
            row.push(format!("{name} {}", fmt(v)));
        }
    }
    let text = if row.is_empty() { "no factors in this edition".to_string() } else { row.join(",  ") };
    items.push(label("factors", [wide / 2.0 + lean, tall + 3.0], text, Some(&path)));
    let mut v = view("in-lateral", "The walls rack and yield: a larger R means a smaller design force", items);
    v.sketch.loads.extend([("push".to_string(), LoadKind::Seismic), ("base".to_string(), LoadKind::Reaction)]);
    v
}

/// A cut through the house: the roof, floor and foundation picked.
fn framing(c: &DesignCriteria) -> View {
    let (wide, floor, eave) = (36.0, 2.0, 12.0);
    let (roof, floors, foundation) = (picked(c, "roof_framing"), picked(c, "floor_framing"), picked(c, "foundation"));
    let mut items = vec![line([-9.0, 0.0], [0.0, 0.0], Stroke::Ground), line([wide, 0.0], [wide + 9.0, 0.0], Stroke::Ground)];
    let conc = |id: &str, x0: f64, y0: f64, x1: f64, y1: f64| Item::Region { id: id.into(), points: rect(x0, y0, x1, y1), fill: Fill::Concrete };
    // Foundation.
    match foundation.as_str() {
        "slab_on_grade" => items.push(Item::Region {
            id: "found".into(),
            points: vec![[0.0, floor], [0.0, -2.0], [2.0, -2.0], [4.0, floor - 0.8], [wide - 4.0, floor - 0.8], [wide - 2.0, -2.0], [wide, -2.0], [wide, floor]],
            fill: Fill::Concrete,
        }),
        "mat" => items.push(conc("found", -2.0, -2.5, wide + 2.0, floor - 1.0)),
        "piers" => {
            for (k, x) in [0.0, wide / 2.0 - 1.0, wide - 2.0].into_iter().enumerate() {
                items.push(conc(&format!("pier-{k}"), x, -10.0, x + 2.0, floor - 1.0));
            }
        }
        kind => {
            let thick = if kind == "icf_wall_footing" { 1.4 } else { 0.8 };
            for (k, x) in [0.0, wide - thick].into_iter().enumerate() {
                items.push(conc(&format!("stem-{k}"), x, -4.0, x + thick, floor - 1.0));
                items.push(conc(&format!("strip-{k}"), x - 1.0, -5.0, x + thick + 1.0, -4.0));
            }
            if kind == "spread_footings" {
                items.push(conc("pad", wide / 2.0 - 2.0, -5.0, wide / 2.0 + 2.0, -4.0));
                items.push(line([wide / 2.0, -4.0], [wide / 2.0, floor - 1.0], Stroke::Outline));
            }
        }
    }
    // Floor and walls.
    let slab = matches!(floors.as_str(), "none" | "concrete_slab");
    if foundation != "slab_on_grade" {
        items.push(Item::Region { id: "floor".into(), points: rect(0.0, floor - 1.0, wide, floor), fill: if slab { Fill::Concrete } else { Fill::Structure } });
    }
    for (k, x) in [0.0, wide - 0.5].into_iter().enumerate() {
        items.push(Item::Region { id: format!("wall-{k}"), points: rect(x, floor, x + 0.5, eave), fill: Fill::Structure });
    }
    // Roof: pitched wood, or a flat deck.
    let (left, right, peak) = ([-2.0, eave - 1.0], [wide + 2.0, eave - 1.0], [wide / 2.0, eave + 9.0]);
    let at = |u: f64| [wide / 2.0 * u, eave + 9.0 * u];
    match roof.as_str() {
        "wood_trusses" | "cfs_trusses" => {
            items.extend([line(left, peak, Stroke::Outline), line(peak, right, Stroke::Outline), line([0.0, eave], [wide, eave], Stroke::Outline)]);
            for mirror in [false, true] {
                let m = |q: P2| if mirror { [wide - q[0], q[1]] } else { q };
                let (third, half) = ([wide / 3.0, eave], at(0.5));
                items.extend([line(m(half), m(third), Stroke::Outline), line(m(third), peak, Stroke::Outline)]);
            }
        }
        "wood_rafters" | "wood_i_joists" => {
            items.extend([line(left, peak, Stroke::Rebar), line(peak, right, Stroke::Rebar), line([0.0, eave], [wide, eave], Stroke::Hidden)]);
        }
        kind => items.push(Item::Region { id: "deck".into(), points: rect(-1.0, eave, wide + 1.0, eave + 1.5), fill: if kind == "concrete_slab" { Fill::Concrete } else { Fill::Structure } }),
    }
    let pitched = matches!(roof.as_str(), "wood_trusses" | "cfs_trusses" | "wood_rafters" | "wood_i_joists");
    items.push(label("roof-is", [wide / 2.0, if pitched { peak[1] + 2.0 } else { eave + 3.5 }], words(c, "roof_framing").to_lowercase(), Some(&p::pick("roof_framing"))));
    items.push(label("floor-is", [wide / 2.0, floor + 2.0], format!("floor: {}", words(c, "floor_framing").to_lowercase()), Some(&p::pick("floor_framing"))));
    let under = if foundation == "piers" { -12.0 } else { -7.5 };
    items.push(label("found-is", [wide / 2.0, under], words(c, "foundation").to_lowercase(), Some(&p::pick("foundation"))));
    view("in-framing", "A cut through the house (not to scale)", items)
}

/// A wall opening: the studs, the header over it and a post beside it, each
/// with the wood it is of.
fn wood(c: &DesignCriteria) -> View {
    use ses_wood::beam::products;
    let w = &c.materials.wood;
    let name = |p: Option<&products::Product>, key: &str| p.map_or_else(|| key.to_string(), |p| p.label.clone());
    let piece = |id: &str, x0: f64, y0: f64, x1: f64, y1: f64| Item::Region { id: id.into(), points: rect(x0, y0, x1, y1), fill: Fill::Structure };
    let mut items = vec![line([-3.0, 0.0], [47.0, 0.0], Stroke::Ground), piece("plate", 0.0, 24.0, 28.0, 25.0), piece("header", 7.0, 18.0, 21.0, 21.0)];
    for (k, x) in [0.0, 5.0, 22.0, 27.0].into_iter().enumerate() {
        items.push(piece(&format!("stud{k}"), x, 0.0, x + 1.0, 24.0));
    }
    items.push(piece("post", 38.0, 0.0, 41.0, 21.0));
    items.push(piece("beam", 32.0, 21.0, 47.0, 25.0));
    items.push(label("species", [14.0, 12.0], w.species.short().to_string(), Some(&p::wood("species"))));
    items.push(label("grade", [14.0, 8.0], w.grade.label().to_string(), Some(&p::wood("grade"))));
    items.push(label("lvl", [14.0, 28.0], name(products::scl(&w.lvl), &w.lvl).split(" (").next().unwrap_or_default().to_string(), Some(&p::wood("lvl"))));
    items.push(label("glulam", [40.0, 28.0], name(products::glulam(&w.glulam), &w.glulam), Some(&p::wood("glulam"))));
    view("in-wood", "The wood sheets start from: sawn studs, posts and headers, LVL and glulam beams", items)
}

/// Where the two strengths are used: the concrete, and the bars in it.
fn materials(c: &DesignCriteria) -> View {
    let mut items = vec![
        line([-14.0, 12.0], [-4.0, 12.0], Stroke::Ground),
        line([4.0, 12.0], [14.0, 12.0], Stroke::Ground),
        Item::Region { id: "stem".into(), points: rect(-4.0, 0.0, 4.0, 18.0), fill: Fill::Concrete },
        Item::Region { id: "strip".into(), points: rect(-10.0, -10.0, 10.0, 0.0), fill: Fill::Concrete },
        line([0.0, -7.0], [0.0, 16.5], Stroke::Rebar),
        line([-8.0, -7.0], [8.0, -7.0], Stroke::Rebar),
    ];
    items.push(Item::Arrow { id: "fc".into(), at: [4.0, 5.0], dir: [-6.0, 0.0], text: format!("f′c {} psi", fmt(c.materials.concrete_fc_psi)), input: Some(p::FC.into()) });
    items.push(Item::Arrow { id: "fy".into(), at: [-8.0, -7.0], dir: [6.0, 0.0], text: format!("fy {} psi", fmt(c.materials.rebar_fy_psi)), input: Some(p::FY.into()) });
    view("in-materials", "Concrete and its bars, where the strengths are used", items)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(v: &[View], path: &str) -> String {
        v.iter()
            .flat_map(|v| &v.sketch.items)
            .find_map(|i| match i {
                Item::Dim { text, input: Some(q), .. } | Item::Arrow { text, input: Some(q), .. } | Item::Label { text, input: Some(q), .. } if q == path => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("nothing shows {path}"))
    }

    /// Every pick on the screen has its place on a picture, whatever is picked.
    #[test]
    fn every_option_of_every_pick_draws_with_its_own_words() {
        let lib = library();
        let base = DesignCriteria::default();
        let frame = base.frame();
        for (group, _) in &lib.groups {
            for def in lib.in_group(group).filter(|d| d.answer == crate::definitions::Answer::Pick) {
                for o in def.options_in(&frame) {
                    let mut c = base.clone();
                    c.building_criteria.numbers.insert(ids::STORIES.into(), 2.0);
                    c.building_criteria.picks.insert(def.id.clone(), o.id.clone());
                    assert!(!text(&building_pictures(&c, group), &p::pick(&def.id)).is_empty(), "{} {}", def.id, o.id);
                }
            }
        }
    }

    #[test]
    fn a_change_shows_on_the_picture() {
        let mut c = DesignCriteria::default();
        assert_eq!(text(&all(&c), &p::number(ids::STORIES)), "1 story, assumed");
        assert_eq!(building_pictures(&c, "diaphragms").len(), 1, "one story has no floor diaphragm");
        c.building_criteria.numbers.insert(ids::STORIES.into(), 2.0);
        c.materials.concrete_fc_psi = 4000.0;
        assert_eq!(text(&all(&c), &p::number(ids::STORIES)), "2 stories");
        assert_eq!(text(&all(&c), p::FC), "f′c 4000 psi");
        assert_eq!(building_pictures(&c, "diaphragms").len(), 2);
    }
}
