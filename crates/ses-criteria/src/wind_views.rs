//! Pictures for the wind sheets' worked steps and the short lists the
//! one-page result prints (ADR 0132). They read the sheet's own lines, so a
//! picture cannot show a number the sheet does not have.

use ses_calc::sketch::{Fill, Item, Sketch, Stroke, View};
use ses_calc::work::StepTable;

use crate::frame::Frame;
use crate::geometry::{Block, RoofForm};
use crate::sheet::{SheetLine, SheetPod};
use crate::site::DesignCriteria;
use crate::wind_building::{WindBuildingSheet, fmt, setup};
use crate::wind_cc::WindCcSheet;

pub(crate) fn value(pods: &[SheetPod], key: &str) -> Option<f64> {
    pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key).and_then(|l| l.value)
}

fn label(id: &str, at: [f64; 2], text: String) -> Item {
    Item::Label { id: id.into(), at, text, input: None }
}

/// Velocity pressure against height at the site: why a taller roof is
/// loaded more, and why nothing changes below 15 ft.
pub(crate) fn profile(c: &DesignCriteria, frame: &Frame) -> Option<View> {
    let (cx, _) = setup(c, frame).ok()?;
    let at = |z: f64| cx.qz(z, cx.kd).map(|q| q.0);
    let top = c.building.blocks.iter().map(|b| b.ridge_ft()).fold(30.0, f64::max).min(60.0).ceil();
    // One foot across is one psf at the widest, scaled to a readable shape.
    let q_top = at(top)?;
    let s = top * 0.9 / q_top;
    let mut points = vec![[0.0, 0.0]];
    let n = 24;
    for i in 0..=n {
        let z = top * f64::from(i) / f64::from(n);
        points.push([at(z)? * s, z]);
    }
    points.push([0.0, top]);
    let (q15, qt) = (at(15.0)?, q_top);
    let items = vec![
        Item::Line { a: [-top * 0.15, 0.0], b: [top * 1.2, 0.0], stroke: Stroke::Ground },
        Item::Region { id: "q-profile".into(), points, fill: Fill::Diagram },
        Item::Dim { id: "q-15".into(), a: [0.0, 0.0], b: [0.0, 15.0], offset: top * 0.08, text: "15 ft: constant below".into(), input: None },
        label("q-low", [q15 * s * 0.5, 7.5], format!("{} psf", fmt(q15))),
        label("q-top", [qt * s * 0.5, top + top * 0.07], format!("{} psf at {} ft", fmt(qt), fmt(top))),
    ];
    Some(View { id: "wind-profile".into(), title: "Velocity pressure with height at this site".into(), sketch: Sketch { items, ..Default::default() } })
}

/// The house cut open: inside pressure on every wall and the roof, all out
/// or all in, as Table 26.13-1 gives it with both signs.
pub(crate) fn inside(c: &DesignCriteria, pods: &[SheetPod], sheet: &str) -> Option<View> {
    let gcpi = value(pods, &format!("{sheet}/gcpi"))?;
    let kind = c.wind_building.enclosure.replace('_', " ");
    let mut items = vec![Item::Line { a: [-4.0, 0.0], b: [64.0, 0.0], stroke: Stroke::Ground }];
    for (x, sign, name) in [(0.0, 1.0, "out"), (34.0, -1.0, "in")] {
        let at = |u: f64, v: f64| [x + u, v];
        items.push(Item::Region { id: format!("house-{name}"), points: vec![at(0.0, 0.0), at(26.0, 0.0), at(26.0, 11.0), at(13.0, 17.0), at(0.0, 11.0)], fill: Fill::Structure });
        // How much of each wall is open, as a picture of the class.
        let (near, far) = match c.wind_building.enclosure.as_str() {
            "open" => (0.9, 0.9),
            "partially_enclosed" => (0.6, 0.0),
            "partially_open" => (0.35, 0.35),
            _ => (0.0, 0.0),
        };
        for (side, u, part) in [("near", 0.0, near), ("far", 25.0, far)] {
            if part > 0.0 {
                items.push(Item::Region { id: format!("gap-{side}-{name}"), points: vec![at(u, 0.0), at(u + 1.0, 0.0), at(u + 1.0, 11.0 * part), at(u, 11.0 * part)], fill: Fill::Opening });
            }
        }
        items.push(Item::Label { id: format!("gcpi-{name}"), at: at(13.0, 6.5), text: format!("GCpi {}{}", if sign > 0.0 { "+" } else { "−" }, fmt(gcpi)), input: Some(crate::wind_input_views::paths::GCPI.into()) });
        items.push(Item::Label { id: format!("class-{name}"), at: at(13.0, 2.5), text: kind.clone(), input: Some(crate::wind_input_views::paths::ENCLOSURE.into()) });
        // From inside, each arrow ends (or starts) at the surface.
        for (i, (u, v, nu, nv)) in [(0.0, 8.5, -1.0, 0.0), (26.0, 8.5, 1.0, 0.0), (6.5, 14.0, -0.42, 0.91), (19.5, 14.0, 0.42, 0.91)].into_iter().enumerate() {
            let (len, inner) = (3.0, at(u - nu * 3.0, v - nv * 3.0));
            let (tip, dir) = if sign > 0.0 { (at(u, v), [nu * len, nv * len]) } else { (inner, [-nu * len, -nv * len]) };
            items.push(Item::Arrow { id: format!("in-{name}-{i}"), at: tip, dir, text: String::new(), input: None });
        }
    }
    Some(View { id: "wind-inside".into(), title: format!("Inside pressure, {kind}: both signs are tried"), sketch: Sketch { items, ..Default::default() } })
}

/// One face pressure: the arrow points at the surface when it pushes and
/// away from it when it pulls. `n` is the way out of the surface.
fn push(id: &str, at: [f64; 2], n: [f64; 2], p: f64, reach: f64, name: &str) -> Item {
    let text = format!("{name}: {} psf", fmt(p));
    let far = [at[0] + n[0] * reach, at[1] + n[1] * reach];
    if p >= 0.0 {
        Item::Arrow { id: id.into(), at, dir: [-n[0] * reach, -n[1] * reach], text, input: None }
    } else {
        Item::Arrow { id: id.into(), at: far, dir: [n[0] * reach, n[1] * reach], text, input: None }
    }
}

/// A block cut along the wind, with the pressure on each face.
pub(crate) fn faces(b: &Block, pods: &[SheetPod], dir: &str) -> Option<View> {
    let p = |zone: &str| value(pods, &format!("wind_building/{}/{dir}/{zone}", b.id));
    let along = if dir == "ns" { b.width } else { b.length };
    let (e, r) = (b.eave_ft, b.ridge_ft());
    let across_ridge = (dir == "ns") == (b.ridge == crate::geometry::Axis::X);
    let gable = across_ridge && matches!(b.roof, RoofForm::Gable | RoofForm::Hip) && r > e;
    let mid = along / 2.0;
    let outline = if gable { vec![[0.0, 0.0], [along, 0.0], [along, e], [mid, r], [0.0, e]] } else { vec![[0.0, 0.0], [along, 0.0], [along, r], [0.0, r]] };
    let reach = (along * 0.12).max(4.0);
    let mut items = vec![Item::Line { a: [-reach * 1.5, 0.0], b: [along + reach * 1.5, 0.0], stroke: Stroke::Ground }, Item::Region { id: format!("w-{}", b.id), points: outline, fill: Fill::Structure }];
    let slope = if gable { ((r - e) / mid).atan() } else { 0.0 };
    let (nx, ny) = (slope.sin(), slope.cos());
    let roof_y = if gable { (e + r) / 2.0 } else { r };
    let pick = |a: &str, b: &str| p(a).map(|v| (v, a.to_string())).or_else(|| p(b).map(|v| (v, b.to_string())));
    let word = |k: &str| match k {
        "ww" | "lw" => "wall".to_string(),
        z => format!("zone {}", z.trim_start_matches('z')),
    };
    let (ww, lw) = if p("z5").is_some() { (pick("z5", "z5"), pick("z6", "z6")) } else { (pick("z1", "ww"), pick("z4", "lw")) };
    let mut on = vec![("ww", [0.0, e * 0.5], [-1.0, 0.0], ww.map(|(v, k)| (v, word(&k)))), ("lw", [along, e * 0.5], [1.0, 0.0], lw.map(|(v, k)| (v, word(&k))))];
    if p("r0").is_some() {
        // Strips by distance from the windward edge.
        let h = value(pods, &format!("wind_building/{}/h", b.id)).unwrap_or(r);
        for (k, name, from, to) in [("r0", "0 to h/2", 0.0, 0.5 * h), ("r1", "h/2 to h", 0.5 * h, h), ("r2", "h to 2h", h, 2.0 * h), ("r3", "beyond 2h", 2.0 * h, f64::MAX)] {
            let at = (from + to.min(along)) / 2.0;
            let y = if gable { e + (r - e) * at.min(along - at) / mid } else { r };
            let n = if at < mid { [-nx, ny] } else { [nx, ny] };
            on.push((k, [at, y], n, p(k).map(|v| (v, name.to_string()))));
        }
    } else {
        let windward = p("rw").map(|v| (v, "slope, pushing".to_string())).or_else(|| p("z2").map(|v| (v, word("z2"))));
        let leeward = p("rl").map(|v| (v, "slope".to_string())).or_else(|| p("z3").map(|v| (v, word("z3"))));
        on.push(("rw", [along * 0.25, roof_y], [-nx, ny], windward));
        on.push(("rl", [along * 0.75, roof_y], [nx, ny], leeward));
    }
    for (id, at, n, v) in on {
        if let Some((v, name)) = v {
            items.push(push(&format!("{id}-{}-{dir}", b.id), at, n, v, reach, &name));
        }
    }
    let name = if dir == "ns" { "north-south" } else { "east-west" };
    Some(View {
        id: format!("wind-faces-{}-{dir}", b.id),
        title: format!("{}: outside pressure, wind {name} (from the left)", b.name),
        sketch: Sketch { items, ..Default::default() },
    })
}

/// An open porch roof: suction above, the wall's push below.
pub(crate) fn porch(b: &Block, net: Option<f64>) -> View {
    let (e, r) = (b.eave_ft, b.ridge_ft());
    let run = b.run_ft().max(1.0);
    let h = r + run * 0.35;
    let mut items = vec![
        Item::Line { a: [-run * 0.4, 0.0], b: [run * 1.4, 0.0], stroke: Stroke::Ground },
        Item::Region { id: format!("house-{}", b.id), points: vec![[run, 0.0], [run * 1.35, 0.0], [run * 1.35, h], [run, h]], fill: Fill::Structure },
        Item::Line { a: [0.0, e], b: [run, r], stroke: Stroke::Outline },
        Item::Line { a: [0.0, 0.0], b: [0.0, e], stroke: Stroke::Outline },
    ];
    let (y, reach) = ((e + r) / 2.0, (run * 0.3).max(2.0));
    let text = net.map(|p| format!("net up {} psf", fmt(p))).unwrap_or_else(|| "suction".into());
    items.push(Item::Arrow { id: format!("top-{}", b.id), at: [run * 0.5, y + reach], dir: [0.0, reach], text, input: None });
    items.push(Item::Arrow { id: format!("under-{}", b.id), at: [run * 0.5, y], dir: [0.0, reach], text: "wall push".into(), input: None });
    View { id: format!("wind-porch-{}", b.id), title: format!("{}: open porch roof", b.name), sketch: Sketch { items, ..Default::default() } }
}

/// The picture of each pod of the MWFRS sheet, by pod title.
pub(crate) fn building_pictures(c: &DesignCriteria, s: &WindBuildingSheet, frame: &Frame) -> Vec<(String, View)> {
    let mut out = Vec::new();
    for pod in &s.pods {
        if pod.id == "site" {
            out.extend(profile(c, frame).map(|v| (pod.title.clone(), v)));
        } else if pod.id == "common" {
            out.extend(inside(c, &s.pods, "wind_building").map(|v| (pod.title.clone(), v)));
        } else if pod.id == "totals" {
            out.extend(s.views.iter().map(|v| (pod.title.clone(), v.clone())));
        }
    }
    for b in &c.building.blocks {
        let title = |id: String| s.pods.iter().find(|p| p.id == id).map(|p| p.title.clone());
        if let Some(t) = title(format!("porch-{}", b.id)) {
            out.push((t, porch(b, value(&s.pods, &format!("wind_building/{}/up", b.id)))));
        }
        for dir in ["ns", "ew"] {
            let Some(v) = faces(b, &s.pods, dir) else { continue };
            if let Some(t) = title(format!("faces-{}-{dir}", b.id)) {
                out.push((t, v.clone()));
            }
            // The block's own steps add up both directions.
            if let Some(t) = title(format!("mwfrs-{}", b.id)) {
                out.push((t, v));
            }
        }
    }
    out
}

/// Components drawn to one scale, a few to a picture, each with its size
/// and its two pressures.
pub(crate) fn openings(c: &DesignCriteria, pods: &[SheetPod]) -> Vec<View> {
    const IN_A_PICTURE: usize = 3;
    let listed: Vec<_> = c.wind_building.components.iter().filter(|k| value(pods, &format!("wind_cc/component/{}/ae", k.id)).is_some()).collect();
    listed
        .chunks(IN_A_PICTURE)
        .enumerate()
        .map(|(n, some)| {
            let tall = some.iter().map(|k| k.height_ft).fold(1.0, f64::max);
            let line = tall * 0.2;
            // Wide enough for the words under a narrow window.
            let slot = some.iter().map(|k| k.width_ft).fold(tall * 1.7, f64::max) * 1.15;
            let mut items = vec![Item::Line { a: [0.0, 0.0], b: [slot * some.len() as f64, 0.0], stroke: Stroke::Ground }];
            for (i, k) in some.iter().enumerate() {
                let mid = slot * (i as f64 + 0.5);
                let (l, r) = (mid - k.width_ft / 2.0, mid + k.width_ft / 2.0);
                items.push(Item::Region { id: format!("open-{}", k.id), points: vec![[l, 0.0], [r, 0.0], [r, k.height_ft], [l, k.height_ft]], fill: Fill::Structure });
                let p = |f: &str| value(pods, &format!("wind_cc/component/{}/{f}", k.id)).map(fmt);
                let mut words = vec![k.title()];
                words.extend(p("in").map(|v| format!("in {v} psf")));
                words.extend(p("out").map(|v| format!("out {v} psf")));
                for (j, w) in words.into_iter().enumerate() {
                    items.push(label(&format!("open-{}-{j}", k.id), [mid, -line * (j as f64 + 1.0)], w));
                }
            }
            let title = if listed.len() > IN_A_PICTURE { format!("Components, to scale ({} of {})", n + 1, listed.len().div_ceil(IN_A_PICTURE)) } else { "Components, to scale".into() };
            View { id: format!("wind-components-{n}"), title, sketch: Sketch { items, ..Default::default() } }
        })
        .collect()
}

/// The picture of each pod of the C&C sheet, by pod title.
pub(crate) fn cc_pictures(c: &DesignCriteria, s: &WindCcSheet, frame: &Frame) -> Vec<(String, View)> {
    let mut out = Vec::new();
    for pod in &s.pods {
        if pod.id == "site" {
            out.extend(profile(c, frame).map(|v| (pod.title.clone(), v)));
            continue;
        }
        if pod.id == "common" {
            out.extend(inside(c, &s.pods, "wind_cc").map(|v| (pod.title.clone(), v)));
            continue;
        }
        if pod.id == "components" {
            out.extend(openings(c, &s.pods).into_iter().map(|v| (pod.title.clone(), v)));
            continue;
        }
        let Some(b) = c.building.blocks.iter().find(|b| pod.id == format!("cc-{}", b.id)) else { continue };
        if b.porch {
            out.push((pod.title.clone(), porch(b, value(&s.pods, &format!("wind_cc/{}/roof_framing/1", b.id)))));
            continue;
        }
        out.extend(s.views.iter().filter(|v| v.id == format!("cc-zones-{}", b.id)).map(|v| (pod.title.clone(), v.clone())));
    }
    out
}

/// The line furthest from zero whose key passes `is`, with its block.
fn worst<'a>(c: &'a DesignCriteria, pods: &'a [SheetPod], sheet: &str, is: impl Fn(&str) -> bool) -> Option<(&'a SheetLine, &'a str)> {
    pods.iter()
        .flat_map(|p| &p.lines)
        .filter_map(|l| {
            let (id, rest) = l.key.strip_prefix(sheet)?.strip_prefix('/')?.split_once('/')?;
            let b = c.building.blocks.iter().find(|b| b.id == id)?;
            (is(rest) && l.value.is_some()).then_some((l, b.name.as_str()))
        })
        .max_by(|a, b| a.0.value.unwrap_or(0.0).abs().total_cmp(&b.0.value.unwrap_or(0.0).abs()))
}

fn site_key(pods: &[SheetPod], sheet: &str) -> Vec<(String, String)> {
    ["v", "exposure", "gcpi"]
        .iter()
        .filter_map(|k| pods.iter().flat_map(|p| &p.lines).find(|l| l.key == format!("{sheet}/{k}")))
        .map(|l| (l.label.clone(), l.display()))
        .collect()
}

/// The MWFRS numbers a calc package needs: building shear and the worst of
/// each kind, naming its block. The rest is in the tables.
pub(crate) fn building_key(c: &DesignCriteria, s: &WindBuildingSheet) -> Vec<(String, String)> {
    const S: &str = "wind_building";
    let mut out = site_key(&s.pods, S);
    for k in ["v_ns", "v_ew"] {
        if let Some(l) = s.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == format!("{S}/{k}")) {
            out.push((format!("Wind shear V, {}", if k == "v_ns" { "north-south" } else { "east-west" }), l.display()));
        }
    }
    for (name, keys) in [
        ("Highest velocity pressure qh", &["qh"][..]),
        ("Largest diaphragm load, north-south", &["w_ns"]),
        ("Largest diaphragm load, east-west", &["w_ew"]),
        ("Largest eave overhang uplift", &["oh", "ohE"]),
    ] {
        if let Some((l, b)) = worst(c, &s.pods, S, |r| keys.contains(&r)) {
            out.push((format!("{name} ({b})"), l.display()));
        }
    }
    for (name, open) in [("Largest net roof uplift", false), ("Largest porch roof uplift", true)] {
        let hit = s
            .blocks
            .iter()
            .filter_map(|w| c.building.blocks.iter().find(|b| b.id == w.id && b.porch == open))
            .flat_map(|b| ["up", "upE"].map(|k| (value(&s.pods, &format!("{S}/{}/{k}", b.id)), b.name.as_str())))
            .filter_map(|(v, n)| Some((v?, n)))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((v, n)) = hit {
            out.push((format!("{name} ({n})"), format!("{v:.1} psf")));
        }
    }
    out
}

/// Shear, diaphragm load and uplift by block.
pub(crate) fn building_table(c: &DesignCriteria, s: &WindBuildingSheet) -> Option<StepTable> {
    if s.blocks.is_empty() {
        return None;
    }
    let cell = |id: &str, k: &str| value(&s.pods, &format!("wind_building/{id}/{k}")).map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
    Some(StepTable {
        steps: Vec::new(),
        title: "Wind by block, W at strength level".into(),
        head: ["Block", "h, ft", "qh, psf", "V N-S, kips", "V E-W, kips", "w N-S, plf", "w E-W, plf", "Uplift, psf", "End zones, psf"].map(String::from).to_vec(),
        rows: s
            .blocks
            .iter()
            .filter_map(|w| c.building.blocks.iter().find(|b| b.id == w.id))
            .map(|b| {
                let mut row = vec![b.name.clone()];
                row.extend(["h", "qh", "v_ns", "v_ew", "w_ns", "w_ew", "up", "upE"].map(|k| cell(&b.id, k)));
                row
            })
            .collect(),
    })
}

/// The C&C numbers a calc package needs: the worst of each element group.
pub(crate) fn cc_key(c: &DesignCriteria, s: &WindCcSheet) -> Vec<(String, String)> {
    let mut out = site_key(&s.pods, "wind_cc");
    let open = |id: &str| c.building.blocks.iter().any(|b| b.porch && b.id == id);
    let enclosed: Vec<SheetPod> = s.pods.iter().filter(|p| !open(p.id.trim_start_matches("cc-"))).cloned().collect();
    let porches: Vec<SheetPod> = s.pods.iter().filter(|p| open(p.id.trim_start_matches("cc-"))).cloned().collect();
    for (name, pods, keys) in [
        ("Studs, inward", &enclosed, &["wall_framing/4p"][..]),
        ("Studs at corners, outward", &enclosed, &["wall_framing/5n"]),
        ("Wall sheathing at corners", &enclosed, &["wall_cladding/5n"]),
        ("Roof framing, field", &enclosed, &["roof_framing/1"]),
        ("Roof framing, zone 2", &enclosed, &["roof_framing/2"]),
        ("Roof framing, zone 3", &enclosed, &["roof_framing/3"]),
        ("Roof sheathing, zone 3", &enclosed, &["roof_cladding/3"]),
        ("Overhang framing, net uplift", &enclosed, &["overhang_framing/1", "overhang_framing/2", "overhang_framing/3"]),
        ("Porch framing, field, net uplift", &porches, &["roof_framing/1"]),
        ("Porch framing, zone 3, net uplift", &porches, &["roof_framing/3"]),
    ] {
        if let Some((l, b)) = worst(c, pods, "wind_cc", |r| keys.contains(&r)) {
            out.push((format!("{name} ({b})"), l.display()));
        }
    }
    out
}

/// Pressures by block and element group, zones across.
pub(crate) fn cc_table(c: &DesignCriteria, s: &WindCcSheet) -> Vec<StepTable> {
    let cell = |id: &str, k: &str| value(&s.pods, &format!("wind_cc/{id}/{k}")).map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
    let mut walls = Vec::new();
    let mut roofs = Vec::new();
    for b in &c.building.blocks {
        for (g, name) in [("wall_framing", "studs"), ("wall_cladding", "sheathing")] {
            if value(&s.pods, &format!("wind_cc/{}/{g}/ae", b.id)).is_some() {
                let mut row = vec![format!("{}, {name}", b.name)];
                row.extend(["ae", "4p", "4n", "5n"].map(|z| cell(&b.id, &format!("{g}/{z}"))));
                walls.push(row);
            }
        }
        for (g, name) in [("roof_framing", "framing"), ("roof_cladding", "sheathing"), ("overhang_framing", "overhang framing, up"), ("overhang_cladding", "overhang sheathing, up")] {
            if value(&s.pods, &format!("wind_cc/{}/{g}/1", b.id)).is_some() {
                let up = if b.porch { ", up" } else { "" };
                let mut row = vec![format!("{}, {name}{up}", b.name)];
                row.extend(["ae", "rp", "1", "2", "3"].map(|z| cell(&b.id, &format!("{g}/{z}"))));
                roofs.push(row);
            }
        }
    }
    let mut out = Vec::new();
    // What a door or window is ordered to comes first.
    out.extend(components_table(c, s));
    for (title, head, rows) in [
        ("Wall pressures, psf", &["Block and element", "Ae, ft²", "Zones 4, 5 in", "Zone 4 out", "Zone 5 out"][..], walls),
        ("Roof pressures, psf", &["Block and element", "Ae, ft²", "Inward", "Zone 1", "Zone 2", "Zone 3"], roofs),
    ] {
        if !rows.is_empty() {
            out.push(StepTable { steps: Vec::new(), title: title.into(), head: head.iter().map(|h| h.to_string()).collect(), rows });
        }
    }
    out
}

/// Every door, window and other component with its pressures.
pub(crate) fn components_table(c: &DesignCriteria, s: &WindCcSheet) -> Option<StepTable> {
    let cell = |id: &str, f: &str| value(&s.pods, &format!("wind_cc/component/{id}/{f}")).map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
    let rows: Vec<Vec<String>> = c
        .wind_building
        .components
        .iter()
        .filter(|k| value(&s.pods, &format!("wind_cc/component/{}/ae", k.id)).is_some())
        .map(|k| {
            let mut row = vec![k.title(), format!("{} × {}", fmt(k.width_ft), fmt(k.height_ft)), k.place.label().to_string()];
            row.extend(["ae", "in", "out", "in_asd", "out_asd"].map(|f| cell(&k.id, f)));
            row
        })
        .collect();
    (!rows.is_empty()).then(|| StepTable {
        steps: Vec::new(),
        title: "Doors, windows and other components, psf (W at strength level, and ASD for a DP rating)".into(),
        head: ["Component", "Size, ft", "Where", "Ae, ft²", "In, W", "Out, W", "In, ASD", "Out, ASD"].map(String::from).to_vec(),
        rows,
    })
}
