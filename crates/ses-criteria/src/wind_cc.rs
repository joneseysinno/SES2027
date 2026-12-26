//! Wind on components and cladding (ASCE 7 Ch. 30, low-rise h ≤ 60 ft):
//! its own sheet, because it answers a different question from the main
//! wind force resisting system. MWFRS pressures are averages over a whole
//! face, used for the building's shear and overturning. C&C pressures are
//! local gust peaks on a small area (one stud, one sheathing panel, one
//! fastener), highest at corners and edges, and they fall as the area a
//! piece collects from (its effective wind area) grows.
//!
//! Each element group (wall framing, wall cladding, roof framing, roof
//! cladding) gets its own effective wind area: framing from the parts
//! (span × span/3, 26.2), cladding as entered. Every pressure names the
//! building parts it acts on, saved as `value.on` edges, so a stud or truss
//! check can find the pressure on its wall or roof.

use serde::{Deserialize, Serialize};
use ses_calc::sketch::{Fill, Item, Sketch, Stroke, View};

use crate::frame::{Cited, Frame};
use crate::geometry::{Axis, Block, RoofForm, Side};
use crate::sheet::{SheetLine, SheetPod};
use crate::site::DesignCriteria;
use crate::wind_building::{Ctx, F, NO_BUILDING, block_height, edge_width, fmt, least_dimension, setup, structure};

/// Stud spacing assumed for the wall-framing effective width, ft (16 in).
const STUD_SPACING_FT: f64 = 16.0 / 12.0;
/// Truss or rafter spacing assumed for the roof-framing width, ft (24 in).
const ROOF_SPACING_FT: f64 = 2.0;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WindCcSheet {
    pub pods: Vec<SheetPod>,
    pub views: Vec<View>,
    pub notes: Vec<String>,
}

/// One group of elements that share an effective wind area.
struct Group {
    key: &'static str,
    label: &'static str,
    area: f64,
    source: String,
}

/// Effective wind area of a span `l` ft with members `s` ft apart: the
/// width need not be taken less than a third of the span (26.2).
fn framing_area(l: f64, s: f64) -> f64 {
    l * s.max(l / 3.0)
}

/// Up to this slope the low-slope figure is read, degrees.
pub(crate) const LOW_SLOPE_DEG: f64 = 7.0;

/// The coefficient figures for a sloped roof and how far to go from the
/// first to the second (hips between 27° and 45° interpolate).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Figure {
    loc: &'static str,
    next: Option<(&'static str, f64)>,
    /// True where zone 2 is on the ridge too and zone 3 at its ends (gables
    /// up to 27°).
    ridge_zone: bool,
}

/// The figure a sloped roof reads, or why it has none.
pub(crate) fn figure(form: RoofForm, theta: f64, frame: &Frame) -> Result<Figure, String> {
    let one = |loc, ridge_zone| Figure { loc, next: None, ridge_zone };
    let slope = fmt(theta);
    let f = match form {
        _ if theta > 45.0 => return Err(format!("Roof slope {slope}° is over 45°, past the Ch. 30 low-rise figures: the roof has no C&C pressures here.")),
        RoofForm::Mono => return Err(format!("A single-slope roof at {slope}° reads Fig. 30.3-5A or 30.3-5B, which are not in the library yet: the roof has no C&C pressures here.")),
        RoofForm::Hip if theta <= 20.0 => one("Fig. 30.3-2E", false),
        RoofForm::Hip if theta <= 27.0 => one("Fig. 30.3-2F", false),
        RoofForm::Hip => Figure { loc: "Fig. 30.3-2F", next: Some(("Fig. 30.3-2G", (theta - 27.0) / 18.0)), ridge_zone: false },
        _ if theta <= 20.0 => one("Fig. 30.3-2B", true),
        _ if theta <= 27.0 => one("Fig. 30.3-2C", true),
        _ => one("Fig. 30.3-2D", false),
    };
    let missing = [Some(f.loc), f.next.map(|n| n.0)].into_iter().flatten().any(|loc| frame.cite(F, loc).is_none());
    if missing {
        return Err(format!("The {} coefficients for a hip roof at {slope}° are not in the library: the roof has no C&C pressures here.", frame.edition_id(F)));
    }
    Ok(f)
}

/// GCp of `zone` at area `ae`, from the figure's curve.
pub(crate) fn sloped_gcp(frame: &Frame, f: &Figure, zone: &str, ae: f64) -> Option<Cited> {
    let read = |loc: &str| {
        let (_, t) = frame.table(F, loc)?;
        let v = |o: &str| t.value(&[zone], o);
        frame.eval_at(F, loc, &[("gA1", v("gA1")?), ("gG1", v("gG1")?), ("gA2", v("gA2")?), ("gG2", v("gG2")?), ("Ae", ae)]).ok()
    };
    let first = read(f.loc)?;
    let Some((loc, t)) = f.next else { return Some(first) };
    let second = read(loc)?;
    let value = first.value + (second.value - first.value) * t;
    let n = ses_calc::page_sheet::fmt_num;
    crate::work::hand_titled(
        frame,
        loc,
        "Between the 27° and 45° hip figures",
        "GCp",
        "GCp = GCp[27] + (GCp[45] - GCp[27])*t",
        format!("GCp = {} + ({} - {})*{}", n(first.value), n(second.value), n(first.value), n(t)),
        value,
    );
    Some(Cited { value, cite: second.cite })
}

/// Wind on a wall's studs in one zone of a block, as its size at the two
/// ends of the GCp line: 10 ft² and 500 ft² (Fig. 30.3-1). Outward wind is
/// the larger in both zones. A calculator with its own effective area reads
/// between them on the logarithm of the area.
#[derive(Debug, Clone, PartialEq)]
pub struct WallLine {
    /// The block's name.
    pub block: String,
    pub p10: f64,
    pub p500: f64,
}

/// The line of `block`, by its id: zone 5 (`corner`) or zone 4. `None` for
/// a porch, a block that is not there, a building over 60 ft, or no wind
/// speed yet.
pub fn wall_line(c: &DesignCriteria, frame: &Frame, block: &str, corner: bool) -> Option<WallLine> {
    let b = c.building.blocks.iter().find(|b| b.id == block && !b.porch)?;
    let (cx, _) = setup(c, frame).ok()?;
    let (cx, h) = (cx.on_block(c, b), block_height(c, b));
    if h > 60.0 {
        return None;
    }
    let (qh, ..) = cx.qz(h, cx.kd_cc)?;
    let at = |ae: f64| {
        let gcp = wall_gcp(c, frame, b, if corner { "GCp5n" } else { "GCp4n" }, ae)?.value;
        cx.p_cc(qh, gcp).map(f64::abs)
    };
    Some(WallLine { block: b.name.clone(), p10: at(10.0)?, p500: at(500.0)? })
}

/// The most wind on a wall's studs in any block that is not a porch, for a
/// wall nobody has put on one: each end of the line is the most of them all.
/// `Err` says what is missing, as when one block has no wall wind.
pub fn worst_wall_line(c: &DesignCriteria, frame: &Frame, corner: bool) -> Result<WallLine, String> {
    let of = |b: &Block| wall_line(c, frame, &b.id, corner).ok_or_else(|| format!("The wind sheet has no wall wind for {}. Pick this wall's block, or clear it to type the wind.", b.name));
    let lines = c.building.blocks.iter().filter(|b| !b.porch).map(of).collect::<Result<Vec<_>, _>>()?;
    let top = lines.iter().max_by(|a, b| a.p10.total_cmp(&b.p10)).ok_or("The wind sheet has no building yet. Enter the building's sizes, or type the wind.")?;
    let block = if lines.len() > 1 { format!("{}, the most of {} parts of the building", top.block, lines.len()) } else { top.block.clone() };
    Ok(WallLine { block, p10: top.p10, p500: lines.iter().map(|l| l.p500).fold(0.0, f64::max) })
}

/// A wall coefficient, cut 10% where the engineer takes the figure's note
/// for roofs of 10° or less.
pub(crate) fn wall_gcp(c: &DesignCriteria, frame: &Frame, b: &Block, sym: &str, ae: f64) -> Option<Cited> {
    let g = frame.eval(F, sym, &[("Ae", ae)]).ok()?;
    if !takes_reduction(c, b) {
        return Some(g);
    }
    let value = 0.9 * g.value;
    let n = ses_calc::page_sheet::fmt_num;
    crate::work::hand_titled(frame, "Fig. 30.3-1", "Wall coefficient cut 10%, roof 10° or less", "GCp", "GCp = 0.9*GCp[fig]", format!("GCp = 0.9*{}", n(g.value)), value);
    Some(Cited { value, ..g })
}

pub(crate) fn takes_reduction(c: &DesignCriteria, b: &Block) -> bool {
    c.wind_building.wall_reduction && b.slope_deg() <= 10.0
}

/// `p` or the 16 psf minimum of its sign (30.2.2), and whether it governs.
pub(crate) fn at_least(frame: &Frame, p: f64, inward: bool) -> (f64, bool) {
    let min = frame.eval(F, "pmincc", &[]).map_or(16.0, |m| m.value);
    if p.abs() >= min && (p >= 0.0) == inward { (p, false) } else { (if inward { min } else { -min }, true) }
}

/// The words for the 16 psf minimum, where it governs.
pub(crate) fn min_words(governs: bool, p: f64) -> String {
    if governs { format!("; {} psf raised to the 16 psf minimum (30.2.2)", fmt(p)) } else { String::new() }
}

/// Net uplift on a roof past its wall: the zone's suction on top and the
/// wall's inward coefficient underneath, no internal pressure.
pub(crate) fn overhang(cx: &Ctx, qh: f64, top: f64, ae: f64) -> Option<(Cited, f64)> {
    let wall = cx.frame.eval(F, "GCp4p", &[("Ae", ae)]).ok()?.value;
    let p = cx.frame.eval(F, "poh", &[("qh", qh), ("Kd", cx.kd_cc), ("GCpw", wall), ("GCp", top)]).ok()?;
    Some((p, wall))
}

/// The three sloped-roof zones in words.
fn zone_words(f: &Figure, form: RoofForm) -> [&'static str; 3] {
    match (form, f.ridge_zone) {
        (RoofForm::Hip, _) => ["zone 1 (field)", "zone 2 (hips and ridge)", "zone 3 (eaves)"],
        (_, true) => ["zone 1 (field and eaves)", "zone 2 (rakes and ridge)", "zone 3 (ridge ends)"],
        (_, false) => ["zone 1 (field, eaves and ridge)", "zone 2 (rakes)", "zone 3 (corners)"],
    }
}

/// The horizontal run a roof member spans for block `b`, and what it is.
fn roof_span(b: &Block, framing: Option<&str>) -> (f64, &'static str) {
    let across = match (b.roof, b.ridge) {
        (RoofForm::Flat, _) => b.length.min(b.width),
        (_, Axis::X) => b.width,
        (_, Axis::Y) => b.length,
    };
    let cos = b.slope_deg().to_radians().cos().max(0.1);
    match framing {
        Some("wood_rafters") => {
            let run = if matches!(b.roof, RoofForm::Gable | RoofForm::Hip) { across / 2.0 } else { across };
            (run / cos, "rafter, eave to ridge along the slope")
        }
        _ => (across, "truss or joist, wall to wall"),
    }
}

/// The components and cladding sheet in `frame`.
pub fn wind_cc(c: &DesignCriteria, frame: &Frame) -> WindCcSheet {
    let mut out = WindCcSheet::default();
    let (cx, common) = match setup(c, frame) {
        Ok(s) => s,
        Err(note) => {
            out.notes.push(note);
            return out;
        }
    };
    let wb = &c.wind_building;
    let cite = |loc: &str| frame.cite(F, loc);
    // The site values again, for reading; the value nodes are the MWFRS
    // sheet's (one number, one node).
    let common: Vec<SheetLine> = common
        .into_iter()
        .filter(|l| !l.key.ends_with("/kd") && !l.key.ends_with("/g"))
        .map(|mut l| {
            l.key = l.key.replace("wind_building/", "wind_cc/");
            l.concept = None;
            l
        })
        .collect();
    out.pods.extend(crate::wind_building::factor_pods(
        common,
        "Building factors for cladding (end of Ch. 26)",
        vec![
            "Pressures are the worst sign of internal pressure: + pushes on the surface, − pulls it off.".into(),
            "The whole building (shear, overturning, the roof diaphragm) is on Wind (MWFRS).".into(),
        ],
    ));
    if c.building.blocks.is_empty() {
        out.notes.push(NO_BUILDING.into());
        return out;
    }
    let parts = structure(c);
    let feet = |v: Option<f64>, own: f64| v.filter(|v| *v > 0.0).map_or(own, |v| v / 12.0);
    let (stud_ft, roof_ft) = (feet(wb.stud_spacing_in, STUD_SPACING_FT), feet(wb.roof_spacing_in, ROOF_SPACING_FT));
    let framing = c.building_criteria.pick(crate::definitions::library(), "roof_framing").map(str::to_string);
    for b in &c.building.blocks {
        let k = |f: &str| format!("wind_cc/{}/{f}", b.id);
        let h = block_height(c, b);
        let cx = cx.on_block(c, b);
        frame.at(&format!("{}: components and cladding", b.name));
        let Some((qh, _, qc)) = cx.qz(h, cx.kd_cc) else { continue };
        if b.porch {
            out.pods.push(porch_pod(&cx, b, h, qh, wb.roof_framing_ft2, wb.cc_area_ft2, framing.as_deref(), roof_ft));
            continue;
        }
        let faces = parts.faces(&b.id);
        let walls = faces.all();
        let walls_label = format!("all walls ({})", walls.len());
        let roof = vec![b.id.clone()];
        let roof_label = format!("roof ({})", b.name);
        let (lmin, _) = least_dimension(c, b);
        let a = edge_width(c, frame, lmin, h);
        let theta = b.slope_deg();
        let mut lines = vec![
            SheetLine::num(&k("h"), "h", "Mean roof height for wind", h, "ft", "Wind (MWFRS)").cite(cite("26.2")),
            SheetLine::num(&k("qh"), "qh", "Velocity pressure at h", qh, "psf", "0.00256 Kh Kzt Ke V²").cite(Some(qc.cite.clone())),
            SheetLine::num(&k("a"), "a", "Edge and corner zone width", a, "ft", format!("10% of the building's least dimension {} ft or 0.4h, not under 4% or 3 ft", fmt(lmin))).cite(cite("Fig. 28.3-1")).value_of("wind.edge_distance"),
        ];
        let story = if faces.story_ft > 0.0 { faces.story_ft } else { b.eave_ft / f64::from(b.stories.max(1)) };
        let wall_framing = match wb.wall_framing_ft2 {
            Some(v) => Group { key: "wall_framing", label: "Wall framing (studs)", area: v.max(1.0), source: "entered".into() },
            None => Group {
                key: "wall_framing",
                label: "Wall framing (studs)",
                area: framing_area(story, stud_ft),
                source: format!("stud span {} ft × max({} in, span/3)", fmt(story), fmt(stud_ft * 12.0)),
            },
        };
        let (span, what) = roof_span(b, framing.as_deref());
        let roof_framing = match wb.roof_framing_ft2 {
            Some(v) => Group { key: "roof_framing", label: "Roof framing", area: v.max(1.0), source: "entered".into() },
            None => Group {
                key: "roof_framing",
                label: "Roof framing",
                area: framing_area(span, roof_ft),
                source: format!("{what}: span {} ft × max({} in, span/3)", fmt(span), fmt(roof_ft * 12.0)),
            },
        };
        let cladding = |key: &'static str, label: &'static str| Group { key, label, area: wb.cc_area_ft2.max(1.0), source: "entered".into() };
        let wall_groups = [wall_framing, cladding("wall_cladding", "Wall cladding (sheathing, siding, fasteners)")];
        let roof_groups = [roof_framing, cladding("roof_cladding", "Roof cladding (sheathing, roofing, fasteners)")];
        for g in wall_groups.iter().chain(roof_groups.iter()) {
            lines.push(
                SheetLine::num(&k(&format!("{}/ae", g.key)), "Ae", &format!("{}: effective wind area", g.label), g.area, "ft²", g.source.clone())
                    .cite(cite("26.2"))
                    .value_of("wind.effective_area"),
            );
        }
        let mut notes = Vec::new();
        let mut zones_at = None;
        let pressure = |g: &Group, zone: &str, label: &str, gcp: Option<Cited>, on: &[String], on_label: &str, lines: &mut Vec<SheetLine>| {
            let gcp = gcp?;
            let raw = cx.p_cc(qh, gcp.value)?;
            let (p, min) = at_least(frame, raw, gcp.value >= 0.0);
            lines.push(
                SheetLine::num(&k(&format!("{}/{zone}", g.key)), "p", &format!("{}: {label}", g.label), p, "psf", format!("GCp {} at Ae {} ft², GCpi ±{}{}", fmt(gcp.value), fmt(g.area), fmt(cx.gcpi), min_words(min, raw)))
                    .cite(Some(gcp.cite))
                    .value_of("wind.cc_pressure")
                    .on(on.to_vec(), on_label),
            );
            Some(p)
        };
        let by = |sym: &str, ae: f64| frame.eval(F, sym, &[("Ae", ae)]).ok();
        if h <= 60.0 {
            for g in &wall_groups {
                for (zone, label, sym) in [("4p", "zones 4 and 5, inward", "GCp4p"), ("4n", "zone 4 (field), outward", "GCp4n"), ("5n", "zone 5 (corners, width a), outward", "GCp5n")] {
                    pressure(g, zone, label, wall_gcp(c, frame, b, sym, g.area), &walls, &walls_label, &mut lines);
                }
            }
            if theta <= LOW_SLOPE_DEG {
                for g in &roof_groups {
                    for (zone, label, sym) in [
                        ("rp", "inward", "GCprp"),
                        ("1p", "zone 1′ (interior), uplift", "GCp1pn"),
                        ("1", "zone 1, uplift", "GCp1n"),
                        ("2", "zone 2 (edges), uplift", "GCp2n"),
                        ("3", "zone 3 (corners), uplift", "GCp3n"),
                    ] {
                        pressure(g, zone, label, by(sym, g.area), &roof, &roof_label, &mut lines);
                    }
                }
                if !b.overhang.is_zero() {
                    notes.push("Roof overhangs up to 7° read the overhang curves of Fig. 30.3-2A, which are not in the library yet.".into());
                }
            } else {
                match figure(b.roof, theta, frame) {
                    Err(why) => notes.push(why),
                    Ok(f) => {
                        let words = zone_words(&f, b.roof);
                        for g in &roof_groups {
                            pressure(g, "rp", "all zones, inward", sloped_gcp(frame, &f, "rp", g.area), &roof, &roof_label, &mut lines);
                            for (n, words) in words.iter().enumerate() {
                                let zone = (n + 1).to_string();
                                pressure(g, &zone, &format!("{words}, uplift"), sloped_gcp(frame, &f, &format!("z{zone}"), g.area), &roof, &roof_label, &mut lines);
                            }
                        }
                        let o = [Side::North, Side::South, Side::East, Side::West].into_iter().map(|s| b.overhang.get(s)).fold(0.0, f64::max);
                        if o > 0.0 {
                            let ae = framing_area(o, roof_ft);
                            for (key, label, ae) in [("overhang_framing", "Overhang framing", ae), ("overhang_cladding", "Overhang cladding", wb.cc_area_ft2.max(1.0))] {
                                for (n, words) in words.iter().enumerate() {
                                    let zone = format!("z{}", n + 1);
                                    let Some(top) = sloped_gcp(frame, &f, &zone, ae) else { continue };
                                    let Some((p, wall)) = overhang(&cx, qh, top.value, ae) else { continue };
                                    lines.push(
                                        SheetLine::num(&k(&format!("{key}/{}", n + 1)), "p", &format!("{label}: {words}, net uplift"), p.value, "psf", format!("GCp {} on top, {} underneath at Ae {} ft²; overhang {} ft; positive is up", fmt(top.value), fmt(wall), fmt(ae), fmt(o)))
                                            .cite(Some(p.cite))
                                            .value_of("wind.overhang_uplift")
                                            .on(roof.clone(), roof_label.clone()),
                                    );
                                }
                            }
                        }
                        if frame.edition_id(F) == "ASCE 7-16" {
                            notes.push("7-16 roof coefficients are worked back from the 2021 IRC table, which stops at 100 ft²; larger areas keep the 100 ft² value (conservative). The 7-16 sub-zones 2n, 2r, 2e, 3r and 3e are grouped into zones 1, 2 and 3 by their coefficient.".into());
                        }
                        zones_at = Some(f);
                    }
                }
            }
            if takes_reduction(c, b) {
                notes.push("Wall GCp is cut 10%: the roof slope is 10° or less (Fig. 30.3-1 note).".into());
            } else if theta <= 10.0 {
                notes.push("Wall GCp may be reduced 10% where the roof slope is 10° or less (Fig. 30.3-1 note); not taken (conservative).".into());
            }
        } else {
            notes.push("h is over 60 ft: the low-rise C&C figures do not apply, and Ch. 30 Part 3 (h > 60 ft) is not in the library yet.".into());
        }
        if walls.is_empty() {
            notes.push("No walls are under this roof in Building parts, so wall pressures link to nothing.".into());
        }
        out.pods.push(SheetPod { id: format!("cc-{}", b.id), title: format!("{}: components and cladding", b.name), lines, notes });
        out.views.push(zones_view(b, a, zones_at.as_ref()));
    }
    out.pods.extend(crate::wind_components::pod(c, &cx));
    out
}

/// Wind on an attached porch roof: open below, so the wall's push gets
/// under it and there is no internal pressure. It is loaded as a roof
/// overhang: the roof zone's suction on top, the wall's inward coefficient
/// underneath.
fn porch_pod(cx: &Ctx, b: &Block, h: f64, qh: f64, framing_ft2: Option<f64>, cladding_ft2: f64, framing: Option<&str>, roof_ft: f64) -> SheetPod {
    let frame = cx.frame;
    let k = |f: &str| format!("wind_cc/{}/{f}", b.id);
    let theta = b.slope_deg();
    let mut lines = vec![
        SheetLine::num(&k("h"), "h", "Mean roof height for wind", h, "ft", "the building the porch is on").cite(frame.cite(F, "26.2")),
        SheetLine::num(&k("qh"), "qh", "Velocity pressure at h", qh, "psf", "0.00256 Kh Kzt Ke V²").cite(frame.cite(F, "Eq. 26.10-1")),
    ];
    let mut notes = vec!["An open porch roof has no internal pressure: the wall's push acts on its underside, with the roof zone's suction on top (net uplift).".to_string()];
    // No figure covers a sloped, attached, open roof. A single slope takes
    // the gable's zones at its own slope: its outer edges are the rakes, its
    // edge at the wall the ridge.
    let form = if b.roof == RoofForm::Hip { RoofForm::Hip } else { RoofForm::Gable };
    let fig = if theta > LOW_SLOPE_DEG { figure(form, theta, frame).map(Some) } else { Ok(None) };
    match fig {
        Err(why) => notes.push(why),
        Ok(f) => {
            let words = match &f {
                Some(f) => zone_words(f, form),
                None => ["zone 1", "zone 2 (edges)", "zone 3 (corners)"],
            };
            let (span, what) = roof_span(b, framing);
            let ae = framing_ft2.map_or(framing_area(span, roof_ft), |v| v.max(1.0));
            for (key, label, ae, from) in [("roof_framing", "Porch framing", ae, if framing_ft2.is_some() { "entered".to_string() } else { format!("{what}: span {} ft × max({} in, span/3)", fmt(span), fmt(roof_ft * 12.0)) }), ("roof_cladding", "Porch cladding", cladding_ft2.max(1.0), "entered".to_string())] {
                lines.push(SheetLine::num(&k(&format!("{key}/ae")), "Ae", &format!("{label}: effective wind area"), ae, "ft²", from).cite(frame.cite(F, "26.2")).value_of("wind.effective_area"));
                for (n, words) in words.iter().enumerate() {
                    let top = match &f {
                        Some(f) => sloped_gcp(frame, f, &format!("z{}", n + 1), ae),
                        None => frame.eval(F, &format!("GCp{}n", n + 1), &[("Ae", ae)]).ok(),
                    };
                    let Some(top) = top else { continue };
                    let Some((p, wall)) = overhang(cx, qh, top.value, ae) else { continue };
                    lines.push(
                        SheetLine::num(&k(&format!("{key}/{}", n + 1)), "p", &format!("{label}: {words}, net uplift"), p.value, "psf", format!("GCp {} on top, {} underneath at Ae {} ft²; positive is up", fmt(top.value), fmt(wall), fmt(ae)))
                            .cite(Some(p.cite))
                            .value_of("wind.overhang_uplift")
                            .on(vec![b.id.clone()], format!("roof ({})", b.name)),
                    );
                }
            }
            notes.push(if b.roof == RoofForm::Hip { "The hip figure at the porch's slope is read for its top surface.".into() } else { "The gable figure at the porch's slope is read for its top surface: the single-slope figures (30.3-5A, 30.3-5B) are not in the library yet, and none covers an open attached roof. Engineer to confirm.".to_string() });
        }
    }
    SheetPod { id: format!("cc-{}", b.id), title: format!("{}: components and cladding", b.name), lines, notes }
}

/// Block `b` in plan: roof zones 2 and 3 where a sloped-roof figure is
/// read (`f`), and the wall corner strips (zone 5) drawn just outside.
fn zones_view(b: &Block, a: f64, f: Option<&Figure>) -> View {
    // Drawn with the ridge along the page.
    let (len, wid) = match b.ridge {
        Axis::X => (b.length, b.width),
        Axis::Y => (b.width, b.length),
    };
    let (ax, ay, mid) = (a.min(len / 2.0), a.min(wid / 2.0), wid / 2.0);
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let mut two: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut three: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut words: Vec<([f64; 2], &str)> = Vec::new();
    let hip = b.roof == RoofForm::Hip;
    let inset = if hip { mid.min(len / 2.0) } else { 0.0 };
    if let Some(f) = f {
        words.push(([len / 2.0, (mid + wid) / 2.0], "1"));
        if hip {
            two.push(rect(inset, mid - ay, len - inset, mid + ay));
            three.extend([rect(0.0, 0.0, len, ay), rect(0.0, wid - ay, len, wid), rect(0.0, ay, ax, wid - ay), rect(len - ax, ay, len, wid - ay)]);
            words.extend([([len / 2.0, mid + ay / 2.0], "2"), ([len / 2.0, ay / 2.0], "3")]);
        } else {
            for (x0, x1) in [(0.0, ax), (len - ax, len)] {
                if f.ridge_zone {
                    two.extend([rect(x0, 0.0, x1, mid - ay), rect(x0, mid + ay, x1, wid)]);
                    three.push(rect(x0, mid - ay, x1, mid + ay));
                } else {
                    two.push(rect(x0, ay, x1, wid - ay));
                    three.extend([rect(x0, 0.0, x1, ay), rect(x0, wid - ay, x1, wid)]);
                }
            }
            if f.ridge_zone {
                two.push(rect(ax, mid - ay, len - ax, mid + ay));
                words.extend([([len / 2.0, mid + ay / 2.0], "2"), ([ax / 2.0, mid + ay / 2.0], "3")]);
            } else {
                words.extend([([ax / 2.0, mid + ay], "2"), ([ax / 2.0, ay / 2.0], "3")]);
            }
        }
    }
    let mut items = vec![Item::Region { id: format!("roof-{}", b.id), points: rect(0.0, 0.0, len, wid), fill: Fill::Structure }];
    let t = (a * 0.3).clamp(0.5, 2.0);
    let five = vec![
        rect(0.0, -t, ax, 0.0),
        rect(len - ax, -t, len, 0.0),
        rect(0.0, wid, ax, wid + t),
        rect(len - ax, wid, len, wid + t),
        rect(-t, 0.0, 0.0, ay),
        rect(-t, wid - ay, 0.0, wid),
        rect(len, 0.0, len + t, ay),
        rect(len, wid - ay, len + t, wid),
    ];
    for (z, set, fill) in [(2, two, Fill::Snow), (3, three, Fill::Diagram), (5, five, Fill::Diagram)] {
        for (i, points) in set.into_iter().enumerate() {
            items.push(Item::Region { id: format!("z{z}-{}-{i}", b.id), points, fill });
        }
    }
    if b.roof != RoofForm::Flat && b.roof != RoofForm::Mono {
        items.push(Item::Line { a: [inset, mid], b: [len - inset, mid], stroke: Stroke::Hidden });
    }
    for (at, text) in words {
        items.push(Item::Label { id: format!("zl{text}-{}", b.id), at, text: text.into(), input: None });
    }
    items.push(Item::Label { id: format!("zl4-{}", b.id), at: [len / 2.0, -t - 2.0], text: "wall 4".into(), input: None });
    items.push(Item::Label { id: format!("zl5-{}", b.id), at: [ax / 2.0, wid + t + 2.5], text: format!("wall 5, a = {} ft", fmt(a)), input: None });
    View {
        id: format!("cc-zones-{}", b.id),
        title: if f.is_some() { format!("{}: roof and wall zones, plan (ridge along the page)", b.name) } else { format!("{}: wall zones, plan", b.name) },
        sketch: Sketch { items, ..Default::default() },
    }
}

/// The components and cladding sheet in the project's adopted frame.
pub fn evaluate_wind_cc(c: &DesignCriteria) -> Result<WindCcSheet, ses_check::CalcError> {
    Ok(wind_cc(c, &c.frame()))
}

pub fn line<'a>(s: &'a WindCcSheet, key: &str) -> Option<&'a SheetLine> {
    s.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Adoption;
    use crate::geometry::BuildingGeometry;
    use crate::site::WindExposure;
    use crate::wind_inputs::{Collects, Place, WindComponent};

    fn box_building(adoption: Adoption, eave: f64) -> DesignCriteria {
        let mut c = DesignCriteria::default();
        c.adoption = adoption;
        c.wind_site.wind_speed_mph = 115.0;
        c.wind_site.wind_exposure = WindExposure::C;
        c.building = BuildingGeometry::from_parts(crate::parts::Structure::from_blocks(&[Block {
            length: 60.0,
            width: 40.0,
            eave_ft: eave,
            roof: RoofForm::Flat,
            pitch: 0.0,
            ..Block::new("b1", "Main")
        }]));
        c
    }

    #[test]
    fn cladding_takes_the_worst_internal_pressure() {
        let c = box_building(Adoption::Ibc2024, 12.0);
        let s = wind_cc(&c, &c.frame());
        let qh = line(&s, "wind_cc/b1/qh").unwrap().value.unwrap();
        let r3 = line(&s, "wind_cc/b1/roof_cladding/3").unwrap().value.unwrap();
        assert!((r3 - qh * 0.85 * (-3.2 - 0.18)).abs() < 1e-9);
        let wp = line(&s, "wind_cc/b1/wall_cladding/4p").unwrap().value.unwrap();
        assert!((wp - qh * 0.85 * (1.0 + 0.18)).abs() < 1e-9);
    }

    #[test]
    fn framing_uses_its_own_effective_area() {
        let c = box_building(Adoption::Ibc2024, 12.0);
        let s = wind_cc(&c, &c.frame());
        // One 12 ft story: 12 × 4 = 48 ft² for a stud.
        let ae = line(&s, "wind_cc/b1/wall_framing/ae").unwrap().value.unwrap();
        assert!((ae - 48.0).abs() < 1e-9, "{ae}");
        let qh = line(&s, "wind_cc/b1/qh").unwrap().value.unwrap();
        let g = -(1.4 - 0.6 * (48.0f64 / 10.0).ln() / 50.0f64.ln());
        let p = line(&s, "wind_cc/b1/wall_framing/5n").unwrap().value.unwrap();
        assert!((p - qh * 0.85 * (g - 0.18)).abs() < 1e-9, "{p}");
        // A flat roof's trusses span the 40 ft width: 40 × 40/3 ft².
        let roof = line(&s, "wind_cc/b1/roof_framing/ae").unwrap().value.unwrap();
        assert!((roof - 40.0 * 40.0 / 3.0).abs() < 1e-9);
        // Framing sees less than cladding.
        let clad = line(&s, "wind_cc/b1/wall_cladding/5n").unwrap().value.unwrap();
        assert!(p > clad, "framing {p} vs cladding {clad}");
    }

    #[test]
    fn pressures_name_the_parts_they_act_on() {
        let c = box_building(Adoption::Ibc2024, 12.0);
        let s = wind_cc(&c, &c.frame());
        let wall = line(&s, "wind_cc/b1/wall_cladding/5n").unwrap();
        assert_eq!(wall.on.len(), 4, "{:?}", wall.on);
        assert!(wall.on.iter().all(|id| id.starts_with("b1/w1")));
        let roof = line(&s, "wind_cc/b1/roof_cladding/2").unwrap();
        assert_eq!(roof.on, vec!["b1".to_string()]);
    }

    fn get(s: &WindCcSheet, key: &str) -> f64 {
        line(s, key).unwrap_or_else(|| panic!("no {key}")).value.unwrap()
    }

    #[test]
    fn a_wall_on_no_block_takes_the_most_wind_of_any() {
        let mut c = box_building(Adoption::Ibc2024, 12.0);
        let alone = worst_wall_line(&c, &c.frame(), true).unwrap();
        assert_eq!(alone, wall_line(&c, &c.frame(), "b1", true).unwrap());
        // Zone 5: GCp 1.4 at 10 ft² and 0.8 at 500 ft², GCpi 0.18.
        assert!((alone.p10 / alone.p500 - 1.58 / 0.98).abs() < 1e-6, "{alone:?}");
        let tall = Block { eave_ft: 40.0, ..Block { name: "Tower".into(), id: "b2".into(), ..c.building.blocks[0].clone() } };
        let porch = Block { porch: true, eave_ft: 50.0, id: "p".into(), ..tall.clone() };
        c.building.blocks.extend([tall, porch]);
        let most = worst_wall_line(&c, &c.frame(), true).unwrap();
        assert!(most.p10 > alone.p10 && most.block.starts_with("Tower, the most of 2"), "{most:?}");
        // One the low-rise figures do not reach: nothing is guessed.
        c.building.blocks[1].eave_ft = 70.0;
        assert!(worst_wall_line(&c, &c.frame(), true).unwrap_err().contains("Tower"));
        c.building.blocks.clear();
        assert!(worst_wall_line(&c, &c.frame(), true).is_err());
    }

    #[test]
    fn a_two_story_house_loads_the_walls_of_both_stories() {
        let mut c = box_building(Adoption::Ibc2021, 10.0);
        c.building = BuildingGeometry::from_parts(crate::parts::starters::two_story_with_porches());
        let s = wind_cc(&c, &c.frame());
        let main = c.building.blocks.iter().find(|b| !b.porch).unwrap();
        let on = &line(&s, &format!("wind_cc/{}/wall_framing/4n", main.id)).unwrap().on;
        assert!(on.len() >= 8, "{on:?}");
    }

    /// The 2024 IRC prints Fig. 30.3-2B to 2G as ASD psf at 30 ft, exposure
    /// B: 0.6 × 0.00256 × 0.70 × 0.85 × V² × (GCp − 0.18). Our curves must
    /// give its numbers back.
    #[test]
    fn sloped_roof_curves_give_the_irc_table_back() {
        let q = 0.6 * 0.85 * 0.00256 * 0.70 * 90.0 * 90.0;
        let frame = Frame::release(Adoption::Ibc2024);
        for (form, theta, zone, ae, want) in [
            (RoofForm::Gable, 14.0, "z1", 10.0, -16.2),
            (RoofForm::Gable, 14.0, "z1", 100.0, -8.6),
            (RoofForm::Gable, 14.0, "z2", 20.0, -18.4),
            (RoofForm::Gable, 14.0, "z3", 50.0, -18.7),
            (RoofForm::Gable, 25.0, "z1", 50.0, -9.7),
            (RoofForm::Gable, 25.0, "z2", 100.0, -10.2),
            (RoofForm::Gable, 25.0, "z3", 50.0, -15.3),
            (RoofForm::Gable, 35.0, "z1", 100.0, -7.3),
            (RoofForm::Gable, 35.0, "z2", 50.0, -12.2),
            (RoofForm::Gable, 35.0, "z3", 20.0, -17.3),
            (RoofForm::Hip, 18.0, "z2", 50.0, -14.7),
            (RoofForm::Hip, 18.0, "z3", 100.0, -13.8),
            (RoofForm::Hip, 25.0, "z1", 20.0, -10.4),
            (RoofForm::Hip, 45.0, "z3", 100.0, -8.7),
        ] {
            let f = figure(form, theta, &frame).unwrap();
            let g = sloped_gcp(&frame, &f, zone, ae).unwrap().value;
            assert!((q * (g - 0.18) - want).abs() < 0.08, "{form:?} {theta} {zone} {ae}: {} vs {want}", q * (g - 0.18));
        }
        // 27° to 45° hips read between the two figures (35°, 20 ft², zone 3).
        let f = figure(RoofForm::Hip, 35.0, &frame).unwrap();
        assert!((sloped_gcp(&frame, &f, "z3", 20.0).unwrap().value + 1.82).abs() < 0.006);
    }

    /// The 2021 IRC's own rows at 180 mph for the 7-16 curves.
    #[test]
    fn the_7_16_curves_give_the_2021_irc_table_back() {
        let q = 0.6 * 0.85 * 0.00256 * 0.70 * 180.0 * 180.0;
        let frame = Frame::release(Adoption::Ibc2021);
        for (form, theta, rows) in [
            (RoofForm::Gable, 14.0, [("z1", [-64.6, -64.6, -39.4, -20.2]), ("z2", [-94.2, -81.4, -64.2, -51.3]), ("z3", [-112.0, -96.0, -74.7, -58.7])]),
            (RoofForm::Gable, 25.0, [("z1", [-49.9, -49.8, -42.4, -36.5]), ("z2", [-79.4, -69.6, -56.6, -46.8]), ("z3", [-94.2, -79.4, -58.7, -58.7])]),
            (RoofForm::Gable, 35.0, [("z1", [-58.7, -49.8, -37.9, -29.0]), ("z2", [-64.6, -57.8, -48.6, -41.8]), ("z3", [-79.4, -70.5, -58.7, -49.8])]),
            (RoofForm::Hip, 14.0, [("z1", [-58.7, -58.7, -45.3, -35.0]), ("z2", [-76.5, -68.9, -58.8, -51.3]), ("z3", [-82.4, -74.1, -63.1, -54.8])]),
            (RoofForm::Hip, 25.0, [("z1", [-46.8, -41.5, -34.4, -29.0]), ("z2", [-64.6, -57.8, -48.6, -41.8]), ("z3", [-64.6, -57.8, -48.6, -41.8])]),
        ] {
            let f = figure(form, theta, &frame).unwrap();
            for (zone, want) in rows {
                for (ae, want) in [10.0, 20.0, 50.0, 100.0].into_iter().zip(want) {
                    let p = q * (sloped_gcp(&frame, &f, zone, ae).unwrap().value - 0.18);
                    assert!((p - want).abs() < 0.9, "{form:?} {theta} {zone} {ae}: {p} vs {want}");
                }
            }
        }
        assert!(figure(RoofForm::Hip, 35.0, &frame).is_err(), "not in the 7-16 library: said, not guessed");
    }

    /// Bailey on ASCE 7-22, worked by hand outside SES. Ke at 5,457 ft is
    /// e^(−0.0000362 × 5457) = 0.8208. Great room: eave 15.15 ft, 6:12 over
    /// 37.6 ft, h = 19.85 ft, Kh = 2.41 (19.85/2460)^(2/9.8) = 0.9009, qh =
    /// 0.00256 × 0.9009 × 0.8208 × 115² = 25.03 psf.
    #[test]
    fn bailey_matches_the_hand_calculation() {
        let c = crate::examples::bailey();
        let s = wind_cc(&c, &c.frame());
        let near = |key: &str, want: f64| assert!((get(&s, key) - want).abs() < 0.05, "{key}: {} vs {want}", get(&s, key));
        near("wind_cc/great/qh", 25.03);
        near("wind_cc/great/a", 5.25);
        // Trusses span 37.6 ft: Ae 471 ft², past the end of every curve of
        // Fig. 30.3-2C: 21.28 × (−0.8, −1.2, −1.4 less 0.18).
        near("wind_cc/great/roof_framing/ae", 471.25);
        near("wind_cc/great/roof_framing/1", -20.85);
        near("wind_cc/great/roof_framing/2", -29.36);
        near("wind_cc/great/roof_framing/3", -33.62);
        near("wind_cc/great/roof_cladding/3", -67.66);
        // Overhang at 10 ft²: 21.28 × (1.0 + 3.0).
        near("wind_cc/great/overhang_cladding/3", 85.11);
        // The porch takes the great room's qh, not its own eave's.
        near("wind_cc/porch/qh", 25.03);
        // 4:12 is 18.4°, Fig. 30.3-2B; 7.4 ft × 2.47 = 18.25 ft² (a truss
        // spans level): 21.28 × (0.9539 + 1.7347).
        near("wind_cc/porch/roof_framing/1", 57.2);
    }

    #[test]
    fn a_wing_uses_the_whole_houses_least_dimension() {
        let mut c = crate::examples::bailey();
        let east = c.building.blocks.iter().find(|b| b.id == "east").unwrap().clone();
        assert!((least_dimension(&c, &east).0 - 52.5).abs() < 1e-6);
        c.wind_building.least_dimension_ft = Some(30.0);
        assert_eq!(least_dimension(&c, &east), (30.0, "entered".to_string()));
    }

    #[test]
    fn small_pressures_are_raised_to_16_psf() {
        let mut c = box_building(Adoption::Ibc2024, 12.0);
        c.wind_site.wind_speed_mph = 85.0;
        c.wind_site.wind_exposure = WindExposure::B;
        let s = wind_cc(&c, &c.frame());
        assert_eq!(get(&s, "wind_cc/b1/roof_framing/rp"), 16.0);
        assert!(get(&s, "wind_cc/b1/wall_cladding/5n") <= -16.0);
        assert!(line(&s, "wind_cc/b1/roof_framing/rp").unwrap().source.contains("30.2.2"));
    }

    #[test]
    fn a_single_slope_roof_says_which_figure_is_missing() {
        let mut c = box_building(Adoption::Ibc2024, 12.0);
        c.building.blocks[0].roof = RoofForm::Mono;
        c.building.blocks[0].pitch = 3.0;
        let s = wind_cc(&c, &c.frame());
        assert!(line(&s, "wind_cc/b1/roof_cladding/2").is_none());
        assert!(s.pods.iter().flat_map(|p| &p.notes).any(|n| n.contains("30.3-5B")));
    }

    fn door(c: &mut DesignCriteria, place: Place) {
        c.wind_building.components = vec![WindComponent { place, ..WindComponent::sized(&[], "Entry", 3.0, 80.0 / 12.0) }];
    }

    fn at(c: &DesignCriteria, key: &str) -> f64 {
        line(&wind_cc(c, &c.frame()), &format!("wind_cc/{key}")).unwrap_or_else(|| panic!("no {key}")).value.unwrap()
    }

    #[test]
    fn a_door_gets_its_own_pressure_and_its_rating() {
        let mut c = box_building(Adoption::Ibc2024, 12.0);
        door(&mut c, Place::Wall5);
        // 3 ft × 6 ft 8 in = 20 ft², on the figure's log scale.
        let t = 2.0f64.ln() / 50.0f64.ln();
        let qk = at(&c, "b1/qh") * 0.85;
        let (pin, pout) = (qk * (1.0 - 0.3 * t + 0.18), -qk * (1.4 - 0.6 * t + 0.18));
        assert!((at(&c, "component/c1/ae") - 20.0).abs() < 1e-9);
        assert!((at(&c, "component/c1/in") - pin).abs() < 1e-9);
        assert!((at(&c, "component/c1/out") - pout).abs() < 1e-9);
        assert!((at(&c, "component/c1/out_asd") - 0.6 * pout).abs() < 1e-9);
        assert!((at(&c, "component/c1/force") + pout * 20.0).abs() < 1e-9);
        // A member collects over at least a third of its span.
        c.wind_building.components[0] = WindComponent { collects: Collects::Member, width_ft: 1.0, height_ft: 9.0, ..c.wind_building.components[0].clone() };
        assert!((at(&c, "component/c1/ae") - 27.0).abs() < 1e-9);
    }

    #[test]
    fn a_component_anywhere_takes_the_block_that_pulls_hardest() {
        let mut c = box_building(Adoption::Ibc2024, 12.0);
        c.building.blocks.push(Block { x: 60.0, eave_ft: 30.0, length: 40.0, width: 40.0, roof: RoofForm::Flat, pitch: 0.0, ..Block::new("b2", "Tall") });
        c.building.blocks_edited();
        door(&mut c, Place::Wall5);
        let any = at(&c, "component/c1/out");
        c.wind_building.components[0].block = Some("b2".into());
        assert_eq!(any, at(&c, "component/c1/out"));
        c.wind_building.components[0].block = Some("b1".into());
        assert!(at(&c, "component/c1/out") > any, "less suction on the low block");
        // A block that was taken out says so and stops nothing.
        c.wind_building.components[0].block = Some("gone".into());
        let s = wind_cc(&c, &c.frame());
        assert!(line(&s, "wind_cc/component/c1/out").is_none());
        assert!(s.pods.iter().flat_map(|p| &p.notes).any(|n| n.contains("no longer in the building")));
    }

    #[test]
    fn a_typed_coefficient_works_where_there_is_no_figure() {
        // A single slope over 7°: its figures are not in the library.
        let mut c = box_building(Adoption::Ibc2024, 12.0);
        c.building = BuildingGeometry::from_parts(crate::parts::Structure::from_blocks(&[Block { roof: RoofForm::Mono, pitch: 3.0, ..Block::new("b1", "Shed") }]));
        door(&mut c, Place::Roof2);
        assert!(line(&wind_cc(&c, &c.frame()), "wind_cc/component/c1/out").is_none());
        // The sign is the sheet's, whichever way it was typed.
        for g in [1.6, -1.6] {
            c.wind_building.components[0].gcp_out = Some(g);
            let want = -(at(&c, "b1/qh") * 0.85 * (1.6 + 0.18));
            assert!((at(&c, "component/c1/out") - want).abs() < 1e-9);
        }
    }

    #[test]
    fn the_wall_note_and_the_spacings_are_the_engineers_choice() {
        let mut c = box_building(Adoption::Ibc2024, 12.0);
        let qk = at(&c, "b1/qh") * 0.85;
        c.wind_building.wall_reduction = true;
        assert!((at(&c, "b1/wall_cladding/5n") + qk * (0.9 * 1.4 + 0.18)).abs() < 1e-9);
        // 60 in is more than a third of the 12 ft story.
        c.wind_building.stud_spacing_in = Some(60.0);
        assert!((at(&c, "b1/wall_framing/ae") - 60.0).abs() < 1e-9);
    }
}
