//! The wood shear wall's detailed results (ADR 0078, 0087): every step
//! beside a picture of what it works from. Overturning is a free body of the
//! pier (the whole wall for force transfer), drawn by `ses_calc::fbd`, with
//! the hold-down and the far post where the check puts them.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::fbd::{FreeBody, Load, On, Role, num};
use ses_calc::sketch::Fill;
use ses_calc::work::{StepTable, Work};
use ses_wood::shearwall::own::Factors;
use ses_wood::shearwall::{wall_name, DesignMethod, PierForces, WoodShearwallInput, WoodShearwallResult, applied_story};

use super::describe::{built, line_view, share_view, strap_fall_view, strap_view, transfer_view};

/// The pier with the most tension under its governing load: the uplift case
/// (`full` false) or the compression case.
pub fn pier_body(i: &WoodShearwallInput, r: &WoodShearwallResult, p: &PierForces, full: bool) -> FreeBody {
    let h = i.height_ft.max(1.0);
    let g = i.g_override.unwrap_or_else(|| ses_wood::lumber::values(i.framing_species, i.framing_grade).g);
    let f = Factors::of(&i.own, g, i.sds.unwrap_or(0.0));
    let (wind, seismic, dead) = applied_story(i);
    let whole = i.method == DesignMethod::ForceTransfer;
    let (tw, te) = if full { (p.compression_wind_lb, p.compression_seismic_lb) } else { (p.tension_wind_lb, p.tension_seismic_lb) };
    let by_wind = if tw == te { p.unit_shear_wind_plf >= p.unit_shear_seismic_plf } else { tw > te };
    let b = if whole { i.length_ft } else { p.width_ft }.max(0.5);
    let v = match (whole, by_wind) {
        (true, true) => f.f_w * wind / b,
        (true, false) => f.f_e * seismic / b,
        (false, true) => p.unit_shear_wind_plf,
        (false, false) => p.unit_shear_seismic_plf,
    };
    let (k, lateral) = match (full, by_wind) {
        (false, true) => (f.f_d, format!("{}W", num(f.f_w))),
        (false, false) => (f.f_de, format!("{}E", num(f.f_e))),
        (true, true) => (f.f_dc, format!("{}W", num(f.f_w))),
        (true, false) => (f.f_dce, format!("{}E", num(f.f_e))),
    };
    // Statics on the arm of the check; the tables' methods on the full width.
    let armed = matches!(i.method, DesignMethod::Segmented | DesignMethod::ForceTransfer);
    let (e_rod, e_post) = if armed {
        let post = r.end_off_in / 12.0;
        let rod_in = r.holdown.as_ref().map_or(1.0, |h| h.device.from_end_in);
        let half = ses_wood::section::SawnSection::from_nominal(i.end_post_nominal).b * i.end_post_plies.max(1) as f64 / 2.0;
        (post * rod_in / (rod_in + half), post * half / (rod_in + half))
    } else {
        (0.0, 0.0)
    };
    let (id, what) = if full { (format!("pier-{}-c", p.index), "chord compression") } else { (format!("pier-{}-t", p.index), "hold-down tension") };
    let name = if whole { "the whole wall".to_string() } else { format!("pier {}", p.index + 1) };
    let mut fb = FreeBody::new(id, format!("Free body, {name} ({} ft), {} D + {lateral}: {what}", num(b), num(k)));
    for (id, at) in [("BL", [0.0, 0.0]), ("BR", [b, 0.0]), ("TL", [0.0, h]), ("TR", [b, h]), ("T", [e_rod, 0.0]), ("C", [b - e_post, 0.0])] {
        fb.node(id, at);
    }
    for (id, a, z) in [("base", "BL", "BR"), ("top", "TL", "TR"), ("left", "BL", "TL"), ("right", "BR", "TR")] {
        fb.member(id, a, z, 0.0, Fill::Structure);
    }
    if fb.force("TL", [v * b, 0.0], format!("Shear on {name}, v b = {} plf × {} ft ({lateral}, ASD)", num(v), num(b)), Role::Applied) {
        fb.tag("V");
    }
    if fb.line("top", 0.0, b, k * dead, k * dead, [0.0, -1.0], format!("Dead load × {}", num(k)), Role::Applied) {
        fb.tag("wD");
    }
    let uplift = if by_wind && !full { f.f_w * i.uplift_plf } else { 0.0 };
    if fb.line("top", 0.0, b, uplift, uplift, [0.0, 1.0], format!("Roof uplift × {}", num(f.f_w)), Role::Applied) {
        fb.tag("wup");
    }
    // The header's pull, on the line of the hold-down.
    let header = if full { 0.0 } else if by_wind { p.header_wind_lb } else { p.header_seismic_lb };
    if header != 0.0 {
        fb.node("H", [e_rod, h]);
        if fb.force("H", [0.0, header], "Header beside it, net", Role::Applied) {
            fb.tag("H");
        }
    }
    fb.hold("T", "C", [0.0, 1.0]);
    // Name the reactions as a designer reads them.
    for a in fb.actions.iter_mut().filter(|a| a.role == Role::Reaction) {
        if let Load::Force { f } = a.load {
            let near = matches!(&a.on, On::Node { node } if node == "T");
            if f[0].abs() > f[1].abs() {
                a.tag = "Vb".into();
                a.what = "Sill bolts".into();
            } else if near && f[1] < 0.0 {
                a.tag = "T".into();
                a.what = "Hold-down, left".into();
            } else if f[1] > 0.0 {
                a.tag = if near { "C'".into() } else { "C".into() };
                a.what = format!("Post, {}", if near { "left" } else { "right" });
            }
        }
    }
    match i.method {
        DesignMethod::PortalFrame => fb.note("Drawn as if the leg stood alone. The header holds its top against turning, so the tested frame pulls less; APA TT-100 sets the strap."),
        _ => fb.note(format!("The sheet: T = {} lb; C = {} lb.", num(p.tension_lb), num(p.compression_lb))),
    }
    fb
}

pub fn work(input: &Value, outcome: &Outcome) -> Work {
    let (Ok(typed), Ok(r)) = (
        serde_json::from_value::<WoodShearwallInput>(input.clone()),
        serde_json::from_value::<WoodShearwallResult>(outcome.result.clone()),
    ) else {
        return Work::from_result(&outcome.result);
    };
    let own = |k| typed.wall_of_line(&r, k).live();
    let mut w = of_wall(&own(0), &r);
    let Some(line) = &r.line else { return w };
    for (k, o) in line.others.iter().enumerate() {
        join(&mut w, of_wall(&own(k + 1), o), k + 1, &format!("Wall {}: {}, {} ft long, {} ft high", k + 1, o.method.label(), num(own(k + 1).length_ft), num(own(k + 1).height_ft)));
    }
    // The line's shears hold the main wall's.
    w.key.retain(|(k, _)| k != "Loads, strength level");
    w.key.truncate(ses_calc::work::SUMMARY_KEY_ROWS - 1);
    let at = |f: fn(&ses_wood::shearwall::WallOfLine) -> f64| line.walls.iter().enumerate().map(|(k, p)| format!("{}: {} lb", wall_name(k).to_lowercase(), num(f(p)))).collect::<Vec<_>>().join(", ");
    w.key.insert(1, ("Line shear, strength level".into(), format!("W {}; E {}", at(|p| p.wind_lb), at(|p| p.seismic_lb))));
    let shares = line_view(&typed, Some(&r));
    let steps: Vec<String> = w.titles().into_iter().filter(|(_, t)| t.contains("shared among its walls")).map(|(n, _)| n).collect();
    for n in &steps {
        w.figures.retain_mut(|f| {
            f.steps.retain(|s| s != n);
            !f.steps.is_empty()
        });
        w.add_view(n, shares.clone());
    }
    w.tables.push(StepTable { steps, ..super::opened::line_table(line) });
    w.diagram = Some(shares);
    w.second.extend(super::opened::line_second(&typed, line));
    w
}

/// Another wall's working after the first's, its steps numbered "W1-3.1".
fn join(w: &mut Work, mut o: Work, wall: usize, group: &str) {
    let named = |n: &str| format!("W{wall}-{n}");
    for s in &mut o.steps {
        s.n = named(&s.n);
        s.group = group.into();
    }
    for f in &mut o.figures {
        f.steps.iter_mut().for_each(|n| *n = named(n));
        f.view.id = format!("wall{wall}-{}", f.view.id);
        f.view.title = format!("Wall {wall}: {}", f.view.title);
        if let Some(b) = &mut f.body {
            (b.id, b.title) = (f.view.id.clone(), f.view.title.clone());
        }
    }
    for t in &mut o.tables {
        t.steps.iter_mut().for_each(|n| *n = named(n));
        t.title = format!("Wall {wall}: {}", t.title);
    }
    // One row speaks for the wall, or a line would not fit its page; its
    // steps hold every check.
    if let Some(mut c) = o.checks.into_iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)) {
        c.label = format!("Wall {wall}, its worst: {}", c.label.to_lowercase());
        w.checks.push(c);
    }
    for s in &mut o.second {
        s.what = format!("Wall {wall}: {}", s.what);
    }
    let of = |what: &str| o.key.iter().find(|(k, _)| k == what).map(|(_, v)| v.clone()).unwrap_or_default();
    // What the drawings need of it.
    w.key.push((format!("Wall {wall} ends"), format!("T {}; {}; sill bolts {}", of("Hold-down tension T"), of("Hold-down"), of("Sill bolts"))));
    w.steps.extend(o.steps);
    w.figures.extend(o.figures);
    w.tables.extend(o.tables);
    w.second.extend(o.second);
    // One column for each pier of the line, under the same rows.
    if let (Some(a), Some(b)) = (&mut w.passes_on, o.passes_on) {
        a.head.extend(b.head.into_iter().skip(1).map(|h| format!("Wall {wall}, {}", h.to_lowercase())));
        for row in &mut a.rows {
            let from = b.rows.iter().find(|r| r.first() == row.first());
            row.extend((1..b.rows.first().map_or(1, Vec::len)).map(|k| from.and_then(|r| r.get(k)).cloned().unwrap_or_else(|| "—".into())));
        }
    }
}

/// The working of one wall under its own loads. `i` is the live input.
fn of_wall(i: &WoodShearwallInput, r: &WoodShearwallResult) -> Work {
    let mut w = Work::of_steps(&r.steps);
    // "AWC NDS SDPWS 2021 4.3.4": the edition alone, as the library has it,
    // so the electronic audit can look each one up.
    for cite in w.steps.iter_mut().flat_map(|s| &mut s.refs) {
        if let Some(at) = ["SDPWS 2021", "NDS 2024", "ASCE 7-22"].iter().find_map(|e| cite.find(e)) {
            cite.drain(..at);
        }
    }
    let (wind, seismic, dead) = applied_story(i);
    let most = |of: fn(&PierForces) -> f64| r.piers.iter().max_by(|a, b| of(a).total_cmp(&of(b))).cloned().unwrap_or_default();
    let (pulled, pressed) = (most(|p| p.tension_lb), most(|p| p.compression_lb));
    for (n, t) in w.titles() {
        let has = |list: &[&str]| list.iter().any(|x| t.contains(x));
        if has(&["Strap length"]) {
            w.add_view(&n, strap_view(i, r));
            if let Some(v) = strap_fall_view(r) {
                w.add_view(&n, v);
            }
        } else if let (true, Some(tr)) = (has(&["Force-transfer"]), &r.transfer) {
            w.add_view(&n, transfer_view(i, tr));
        } else if has(&["equal deflection", "Portal frame capacity", "Stiffness split"]) {
            w.add_view(&n, share_view(i, r));
        } else if has(&["Holdown tension", "overturning", "hold-downs and posts"]) {
            w.add_body(&n, pier_body(i, r, &pulled, false));
            w.add_body(&n, pier_body(i, r, &pressed, true));
        } else if has(&["End-post compression", "Sill plate bearing"]) {
            w.add_body(&n, pier_body(i, r, &pressed, true));
        } else if has(&["Hold-down device", "End-post tension", "Sill anchorage", "unit shear (ASD)"]) {
            w.add_body(&n, pier_body(i, r, &pulled, false));
        } else {
            w.add_view(&n, built(i));
        }
    }
    let ends = |h: Option<&ses_wood::shearwall::HoldownPick>| h.map_or("none needed".to_string(), |h| format!("{}, {}", h.device.model, h.device.fasteners));
    w.key = vec![
        ("Wall".into(), if i.method == DesignMethod::PortalFrame { i.method.label().into() } else { format!("{}; {}", super::sizing::type_label(i), i.method.label()) }),
        ("Loads, strength level".into(), format!("W {} lb, E {} lb, D {} plf", num(wind), num(seismic), num(dead))),
        ("End posts".into(), format!("({}) {}", i.end_post_plies.max(1), i.post())),
        ("Hold-down tension T".into(), format!("{} lb", num(r.governing_tension_lb))),
        ("Hold-down".into(), ends(r.holdown.as_ref())),
        ("Post compression C".into(), format!("{} lb", num(r.governing_compression_lb))),
        ("Sill bolts".into(), r.bolts.as_ref().map_or("not checked".into(), |b| format!("{} in at {} in", num(b.dia_in), num(b.spacing_in)))),
    ];
    if let Some(s) = &r.strap {
        w.key.push(("Corner straps".into(), format!("{} for {} lb", s.model, num(s.force_lb))));
        w.key.push(("Strap and blocking past the corner".into(), super::opened::strap_lengths(r)));
        if let Some(why) = &s.trouble {
            w.key.push(("Strap length does not do".into(), why.clone()));
        }
    }
    if r.piers.len() > 1 && r.piers.iter().any(|p| p.share_wind + p.share_seismic > 0.0) {
        w.key.push(("Shear on each pier (ASD)".into(), super::opened::shares(r)));
    }
    for (starts, mut t) in super::opened::tables(i, r) {
        t.steps = w.titles().into_iter().filter(|(_, title)| title.contains(starts)).map(|(n, _)| n).collect();
        if !t.steps.is_empty() {
            w.tables.push(t);
        }
    }
    w.basis = super::opened::basis();
    w.checks = super::opened::checks(i, r);
    w.passes_on = super::opened::passes_on(i, r);
    w.diagram = Some(match &r.transfer {
        Some(_) => strap_view(i, r),
        None if r.piers.len() > 1 => share_view(i, r),
        None => pier_body(i, r, &pulled, false).view(),
    });
    w.second = super::opened::second(i, r);
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shearwall::evaluate_wood_shearwall;

    /// The picture and the check are the same statics.
    #[test]
    fn the_free_body_gives_the_sheets_t_and_c() {
        let headers = WoodShearwallInput { uplift_plf: 300.0, header_dead_plf: Some(100.0), ..WoodShearwallInput::garage_door_example() };
        let bracket = WoodShearwallInput { holdown_kind: ses_wood::shearwall::HoldownKind::Screwed, uplift_plf: 80.0, ..WoodShearwallInput::garage_door_example() };
        for i in [
            WoodShearwallInput::simple_example(),
            WoodShearwallInput::garage_door_example(),
            bracket,
            headers,
            WoodShearwallInput::perforated_example(),
            WoodShearwallInput::force_transfer_example(),
        ] {
            let r = evaluate_wood_shearwall(&i).unwrap();
            let p = r.piers.iter().max_by(|a, b| a.tension_lb.total_cmp(&b.tension_lb)).unwrap();
            for (full, tag, want) in [(false, "T", p.tension_lb), (true, "C", p.compression_lb)] {
                let b = pier_body(&i, &r, p, full);
                assert!(b.closes(1e-6), "{:?}", b.residual());
                let got = b.actions.iter().find(|a| a.tag == tag).map_or(0.0, |a| match a.load {
                    Load::Force { f } => f[1].abs(),
                    _ => 0.0,
                });
                assert!((got - want).abs() < 1.0, "{} {tag}: {got} against {want}", i.method.label());
            }
        }
    }
}
