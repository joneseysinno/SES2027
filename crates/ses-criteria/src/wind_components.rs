//! Doors, windows, mullions, a rooftop curb: C&C for the pieces the
//! engineer names, each at its own size and place (ADR 0167).
//!
//! The four element groups of [`crate::wind_cc`] answer for the building's
//! own framing and cladding. A garage door is neither: it is ordered to a
//! design pressure. The pressures of a component are the figure's at its
//! own effective wind area, inward and outward, at strength level and at
//! the allowable stress level its rating is given in.

use crate::frame::{Cited, Frame};
use crate::geometry::{Block, RoofForm};
use crate::sheet::{SheetLine, SheetPod};
use crate::site::DesignCriteria;
use crate::wind_building::{Ctx, F, block_height, fmt};
use crate::wind_cc::{LOW_SLOPE_DEG, at_least, figure, min_words, overhang, sloped_gcp, wall_gcp};
use crate::wind_inputs::{Collects, Place, WindComponent, asd_factor};

/// What one component sees on one block.
struct Seen<'a> {
    block: &'a Block,
    h: f64,
    qh: f64,
    inward: Option<Side>,
    outward: Option<Side>,
}

/// One sign of the pressure, positive toward the surface.
struct Side {
    p: f64,
    how: String,
    cite: crate::frame::Cite,
}

/// Effective wind area and how it was found (26.2).
fn area(k: &WindComponent) -> (f64, String) {
    if let Some(a) = k.area_ft2.filter(|a| *a > 0.0) {
        return (a, "entered".into());
    }
    let (w, h) = (k.width_ft.max(0.0), k.height_ft.max(0.0));
    match k.collects {
        Collects::Unit => (w * h, format!("{} × {} ft", fmt(w), fmt(h))),
        Collects::Member => (h * w.max(h / 3.0), format!("span {} ft × the larger of {} ft and span/3", fmt(h), fmt(w))),
    }
}

/// The library's GCp for `place` on `b`: inward, outward.
fn figures(c: &DesignCriteria, frame: &Frame, b: &Block, place: Place, ae: f64) -> Result<(Option<Cited>, Option<Cited>), String> {
    let theta = b.slope_deg();
    let Some(zone) = place.zone() else {
        let out = if place == Place::Wall5 { "GCp5n" } else { "GCp4n" };
        return Ok((wall_gcp(c, frame, b, "GCp4p", ae), wall_gcp(c, frame, b, out, ae)));
    };
    if theta <= LOW_SLOPE_DEG {
        if place.overhang() {
            return Err("roof overhangs up to 7° read curves that are not in the library: type GCp".into());
        }
        let read = |sym: &str| frame.eval(F, sym, &[("Ae", ae)]).ok();
        return Ok((read("GCprp"), read(&format!("GCp{zone}n"))));
    }
    // An open porch reads the gable figure, as its own pod says.
    let form = if b.porch && b.roof != RoofForm::Hip { RoofForm::Gable } else { b.roof };
    let f = figure(form, theta, frame)?;
    Ok((sloped_gcp(frame, &f, "rp", ae), sloped_gcp(frame, &f, &format!("z{zone}"), ae)))
}

fn seen<'a>(c: &'a DesignCriteria, cx: &Ctx, b: &'a Block, k: &WindComponent, ae: f64) -> Result<Seen<'a>, String> {
    let frame = cx.frame;
    let cx = cx.on_block(c, b);
    if b.porch && k.place.zone().is_none() {
        return Err("a porch roof has no walls".into());
    }
    let h = block_height(c, b);
    if h > 60.0 {
        return Err("h is over 60 ft, past the low-rise figures".into());
    }
    let (qh, ..) = cx.qz(h, cx.kd_cc).ok_or("no velocity pressure")?;
    let typed = |g: Option<f64>| g.filter(|g| g.is_finite());
    let (own_in, own_out) = (typed(k.gcp_in).map(f64::abs), typed(k.gcp_out).map(|g| -g.abs()));
    let fig = if own_in.is_some() && own_out.is_some() { Ok((None, None)) } else { figures(c, frame, b, k.place, ae) };
    // A typed coefficient needs no figure; a missing one for the other sign
    // is only a reason to stop when nothing was typed.
    let (fig_in, fig_out) = match fig {
        Ok(f) => f,
        Err(_) if own_in.is_some() || own_out.is_some() => (None, None),
        Err(why) => return Err(why),
    };
    // Open below: the wall's push underneath, no internal pressure.
    let open = b.porch || k.place.overhang();
    let side = |own: Option<f64>, fig: Option<Cited>, inward: bool| {
        let (g, cite, whose) = match (own, fig) {
            (Some(g), _) => (g, frame.cite(F, "Eq. 30.3-1")?, ", typed"),
            (None, Some(c)) => (c.value, c.cite, ""),
            _ => return None,
        };
        if open && inward {
            return None;
        }
        if open {
            let (p, wall) = overhang(&cx, qh, g, ae)?;
            return Some(Side { p: -p.value, how: format!("GCp {}{whose} on top, {} underneath", fmt(g), fmt(wall)), cite: p.cite });
        }
        let raw = cx.p_cc(qh, g)?;
        let (p, min) = at_least(frame, raw, inward);
        Some(Side { p, how: format!("GCp {}{whose}, GCpi ±{}{}", fmt(g), fmt(cx.gcpi), min_words(min, raw)), cite })
    };
    Ok(Seen { block: b, h, qh, inward: side(own_in, fig_in, true), outward: side(own_out, fig_out, false) })
}

/// The pod of components, or none when there are none.
pub(crate) fn pod(c: &DesignCriteria, cx: &Ctx) -> Option<SheetPod> {
    let frame = cx.frame;
    let list = &c.wind_building.components;
    if list.is_empty() {
        return None;
    }
    const TITLE: &str = "Doors, windows and other components";
    frame.at(TITLE);
    let asd = asd_factor(c);
    // The search over the blocks is not a step; only the block it ends on is.
    let quiet = c.frame();
    let search = Ctx { frame: &quiet, ..*cx };
    let mut lines = Vec::new();
    let mut notes = vec![
        "Each is found at its own effective wind area. + pushes on the surface, − pulls it off.".to_string(),
        format!("The ASD rows are {} of the strength rows: compare those with a door's or window's design pressure (DP) rating.", fmt(asd)),
    ];
    for k in list {
        let name = k.title();
        let (ae, how) = area(k);
        if ae <= 0.0 {
            notes.push(format!("{name}: give it a width and a height."));
            continue;
        }
        let on = |b: &&Block| match &k.block {
            Some(id) => *id == b.id,
            // Anywhere: an enclosed block, whose figures are its own.
            None => !b.porch,
        };
        let tried: Vec<_> = c.building.blocks.iter().filter(on).map(|b| (b, seen(c, &search, b, k, ae))).collect();
        if tried.is_empty() {
            notes.push(format!("{name}: its block is no longer in the building. Pick another."));
            continue;
        }
        // The block that pulls hardest; ties go to the hardest push.
        let size = |s: &Seen| {
            let p = |x: &Option<Side>| x.as_ref().map_or(0.0, |x| x.p.abs());
            (p(&s.outward), p(&s.inward))
        };
        let worst = tried.iter().filter_map(|(_, r)| r.as_ref().ok()).max_by(|a, b| size(a).partial_cmp(&size(b)).unwrap_or(std::cmp::Ordering::Equal));
        let skipped: Vec<String> = tried.iter().filter_map(|(b, r)| r.as_ref().err().map(|e| format!("{} ({e})", b.name))).collect();
        if !skipped.is_empty() {
            notes.push(format!("{name}: not found for {}.", skipped.join("; ")));
        }
        let Some(s) = worst.and_then(|s| seen(c, cx, s.block, k, ae).ok()) else { continue };
        let key = |f: &str| format!("wind_cc/component/{}/{f}", k.id);
        let at = format!("{}, {}", k.place.label(), s.block.name);
        lines.push(SheetLine::num(&key("ae"), "Ae", &format!("{name}: effective wind area"), ae, "ft²", format!("{how}; {at}, h {} ft, qh {} psf", fmt(s.h), fmt(s.qh))).cite(frame.cite(F, "26.2")).value_of("wind.effective_area"));
        let net = if s.block.porch || k.place.overhang() { "net uplift, open below" } else { "outward" };
        for (key_of, words, side) in [("in", "inward", &s.inward), ("out", net, &s.outward)] {
            let Some(x) = side else { continue };
            lines.push(SheetLine::num(&key(key_of), "p", &format!("{name}: {words}"), x.p, "psf", x.how.clone()).cite(Some(x.cite.clone())).value_of("wind.cc_pressure").on(vec![s.block.id.clone()], at.clone()));
            crate::work::hand_titled(frame, "2.4.1", &format!("{name}: {words}, ASD"), "p[ASD]", "p[ASD] = f[W]*p", format!("p[ASD] = {}*({})", fmt(asd), ses_calc::page_sheet::fmt_num(x.p)), asd * x.p);
            lines.push(SheetLine::num(&key(&format!("{key_of}_asd")), "p[ASD]", &format!("{name}: {words}, ASD ({}W)", fmt(asd)), asd * x.p, "psf", "for the rating or an ASD check").cite(frame.cite(F, "2.4.1")));
        }
        // What its fasteners share: on the piece itself, not the area the
        // code lets it average over.
        let own = k.width_ft.max(0.0) * k.height_ft.max(0.0);
        let most = [&s.inward, &s.outward].into_iter().flatten().map(|x| x.p.abs()).fold(0.0, f64::max);
        if own > 0.0 && most > 0.0 {
            lines.push(SheetLine::num(&key("force"), "F", &format!("{name}: largest force on it"), most * own, "lb", format!("{} psf on {} × {} ft, strength level", fmt(most), fmt(k.width_ft), fmt(k.height_ft))));
        }
    }
    Some(SheetPod { id: "components".into(), title: TITLE.into(), lines, notes })
}
