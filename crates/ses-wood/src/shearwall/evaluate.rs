//! The shear wall check, step by step: the four ways a wall can carry its
//! shear past its openings, then what every wall needs whichever way it
//! does: hold-downs, end posts, plate, sill bolts and drift.

use ses_check::{CalcError, Check, CodeRef, Step, awc_confirm};

use super::anchors::{Holdown, HoldownSite, SillBolt, holdowns, rate, spacing_for};
use super::checks::{EndPostInput, check_end_post};
use super::methods::{Transfer, force_transfer, force_transfer_by, perforated_adjustment, pier_factors, strength_factor};
use super::own::{self, Factors, Post};
use super::portal::{self, Portal};
use super::movers::{Unit, piers_of, units};
use super::share::{Mover, share};
use super::strap_zone::{self, StrapZone};
use super::{Moved, AnchorBolts, DesignMethod, Geometry, HoldownPick, Pier, PierForces, StrapPick, WoodShearwallInput, WoodShearwallResult, applied_story, combined};
use crate::diaphragm::own::{factor, short};
use crate::lumber::values;
use crate::section::SawnSection;

fn sdpws(loc: &str, title: &str) -> CodeRef {
    awc_confirm(&format!("SDPWS 2021 {loc}"), title)
}

fn nds(loc: &str, title: &str) -> CodeRef {
    awc_confirm(&format!("NDS 2024 {loc}"), title)
}

fn asce(loc: &str, title: &str) -> CodeRef {
    ses_check::asce(&format!("ASCE 7-22 {loc}"), title)
}

fn bad(text: impl Into<String>) -> CalcError {
    CalcError::Invalid(text.into())
}

/// Demand over capacity; no demand is no problem.
fn over(demand: f64, capacity: f64) -> f64 {
    if demand <= 1e-9 {
        0.0
    } else if capacity > 0.0 {
        demand / capacity
    } else {
        f64::INFINITY
    }
}

fn check(ratio: f64, text: String) -> Option<Check> {
    Some(Check { ok: ratio <= 1.0 + 1e-9, text, ratio: Some(ratio) })
}

/// Wind and seismic side by side.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Both {
    w: f64,
    e: f64,
}

impl Both {
    fn max(self) -> f64 {
        self.w.max(self.e)
    }
}

/// The steps, and the worst ratio of each check.
#[derive(Default)]
struct Sheet {
    steps: Vec<Step>,
    worst: Vec<(&'static str, f64)>,
}

impl Sheet {
    fn step(&mut self, n: String, title: String, refs: Vec<CodeRef>, texts: [String; 3], check: Option<Check>, note: &str) {
        let [formula, subst, result] = texts;
        self.steps.push(Step { n, title, refs, formula, subst, result, check, note: note.into() });
    }

    fn ratio(&mut self, name: &'static str, r: f64) {
        match self.worst.iter_mut().find(|(n, _)| *n == name) {
            Some((_, w)) => *w = w.max(r),
            None => self.worst.push((name, r)),
        }
    }

    fn of(&self, name: &str) -> Option<f64> {
        self.worst.iter().find(|(n, _)| *n == name).map(|(_, r)| *r)
    }
}

/// Overturning of one pier: moments about the far end post's centre for the
/// hold-down, and about the hold-down for the far post.
pub(super) struct Tip {
    b: f64,
    h: f64,
    /// To the centre of the post in compression, ft.
    pub to_post: f64,
    /// To the hold-down's centre, ft.
    to_rod: f64,
    pub arm: f64,
}

impl Tip {
    pub fn new(b: f64, h: f64, post_in: f64, rod_in: f64, off_in: Option<f64>) -> Result<Self, CalcError> {
        let (mut to_post, mut to_rod) = (post_in / 24.0, rod_in / 12.0);
        if let Some(off) = off_in {
            // The engineer's own arm, shared between the ends as before.
            let sum = to_post + to_rod;
            let k = if sum > 0.0 { off / 12.0 / sum } else { 0.0 };
            (to_post, to_rod) = (to_post * k, to_rod * k);
        }
        let arm = b - to_post - to_rod;
        if arm <= 0.05 {
            return Err(bad(format!("A pier {b:.2} ft wide has no overturning arm left between its end posts")));
        }
        Ok(Self { b, h, to_post, to_rod, arm })
    }

    /// Hold-down tension under unit shear `v` with line load `down` (net,
    /// factored) along the pier.
    fn tension(&self, v: f64, down: f64) -> f64 {
        self.pull(v, down).max(0.0)
    }

    /// The same before it is known to be a pull: less than nothing is spare
    /// hold.
    fn pull(&self, v: f64, down: f64) -> f64 {
        (v * self.b * self.h - down * self.b * (self.b / 2.0 - self.to_post)) / self.arm
    }

    fn compression(&self, v: f64, down: f64) -> f64 {
        (v * self.b * self.h + down * self.b * (self.b / 2.0 - self.to_rod)) / self.arm
    }
}

/// One wall by itself. `keep` is the hold-down its line was shared with; left
/// out, the sheet picks.
pub(super) fn wall(typed: &WoodShearwallInput, keep: Option<&Holdown>) -> Result<WoodShearwallResult, CalcError> {
    own::refuse(&typed.own).map_err(CalcError::Invalid)?;
    let input = &typed.live();
    let set = own::replaced(input);
    let (wind_lb, seismic_lb, dead_plf) = applied_story(input);
    let uplift_plf = input.uplift_plf;
    let geom = Geometry { length_ft: input.length_ft, height_ft: input.height_ft, openings: input.openings.clone() };
    geom.validate()?;
    let method = input.method;
    let is_portal = method == DesignMethod::PortalFrame;
    let h = input.height_ft;

    match method {
        DesignMethod::Segmented => {}
        DesignMethod::Perforated | DesignMethod::ForceTransfer => {
            let sides = || std::iter::once(&input.side_a).chain(input.side_b.as_ref());
            if sides().any(|s| !s.kind().is_wsp()) {
                return Err(bad(format!("{} design is limited to wood structural panel sheathing (SDPWS 4.3)", method.label())));
            }
            if sides().any(|s| !s.blocked()) {
                return Err(bad(format!("{} design requires blocked wood structural panels", method.label())));
            }
        }
        DesignMethod::PortalFrame if input.openings.is_empty() => return Err(bad("A portal frame needs an opening between or beside its legs.")),
        DesignMethod::PortalFrame if input.openings.iter().any(|o| o.sill_ft > 1e-6) => return Err(bad("A portal frame's opening goes down to the floor.")),
        DesignMethod::PortalFrame => {}
    }

    let piers = geom.piers()?;
    let sum_b: f64 = piers.iter().map(|p| p.width_ft).sum();
    if sum_b <= 0.0 {
        return Err(bad("Sum of pier lengths must be positive"));
    }

    let g = input.g_override.unwrap_or(values(input.framing_species, input.framing_grade).g);
    let f = Factors::of(&input.own, g, input.sds.unwrap_or(0.0));
    let v_asd = Both { w: f.f_w * wind_lb, e: f.f_e * seismic_lb };
    let (combined, vn_e_raw, combine_note) = combined(input)?;
    let mut sh = Sheet::default();

    sh.step(
        "1.1".into(),
        "Wall geometry and ASD story shear".into(),
        vec![nds("1.1.1.4", "Shear wall design per SDPWS"), asce("2.4.1", "ASD combinations with 0.6W"), asce("2.4.5", "ASD combinations with 0.7E")],
        [
            format!("V_ASD,wind = {} W; V_ASD,seis = {} E", short(f.f_w), short(f.f_e)),
            format!("Method = {}; L = {:.2} ft; h = {h:.2} ft; W = {wind_lb:.0} lb; E = {seismic_lb:.0} lb; Σb = {sum_b:.2} ft", method.label(), input.length_ft),
            format!("V_wind = {:.0} lb; V_seis = {:.0} lb", v_asd.w, v_asd.e),
        ],
        None,
        &format!(
            "{} pier{}: {}.{}",
            piers.len(),
            if piers.len() == 1 { "" } else { "s" },
            widths(&piers),
            if method == DesignMethod::Segmented && !input.openings.is_empty() { " The sheathing above and below openings is not counted." } else { "" }
        ),
    );
    if !set.is_empty() {
        let (title, formula, subst, result) = crate::own::own_step(&set, &input.own.why);
        sh.step("1.2".into(), title, vec![sdpws("4.1.4", "ASD reduction factors and nominal capacities")], [formula, subst, result], None, "");
    }

    let post_section = SawnSection::from_nominal(input.end_post_nominal);
    let post_in = post_section.b * input.end_post_plies.max(1) as f64;
    let site = HoldownSite {
        kind: input.holdown_kind,
        post_in,
        depth_in: post_section.d,
        dense: g >= 0.5 - 1e-9,
        stem_in: input.stem_in,
        place: input.holdown_place,
        cracked: input.cracked,
    };

    // Shear: what each pier must carry and what it may.
    let vn_w = combined.vn * f.species;
    let vn_e = if combined.wind_only { 0.0 } else { vn_e_raw * f.species };
    let allow = Both { w: vn_w / f.omega_w, e: vn_e / f.omega_e };
    let mut wall = Wall { v: vec![Both::default(); piers.len()], allow: vec![allow; piers.len()], factors: vec![1.0; piers.len()], co: None, transfer: None, portal: None, parts: Default::default() };
    let basis = Post::of(input);
    let ga = combined.ga;
    let post_net = (post_section.area * input.end_post_plies.max(1) as f64 - input.end_post_hole_area_in2).max(0.1);
    // Seismic movement is at strength level, its shear at ASD.
    let up = if v_asd.e > 0.0 { seismic_lb / v_asd.e } else { 1.0 };
    let segmented = method == DesignMethod::Segmented;
    let whole = method == DesignMethod::ForceTransfer;
    if segmented || whole {
        // How the piers share waits for the hold-down: its stretch is part
        // of their stiffness.
        narrow_piers(&mut wall, input, &geom, &piers, allow, &combined);
    } else if is_portal {
        portal_shear(&mut sh, &mut wall, input, &geom, &piers, v_asd, f.species)?;
    } else {
        panel_shear(&mut sh, &mut wall, input, &geom, &piers, v_asd, allow, &f, &combined, vn_e_raw, &combine_note)?;
    }

    // Overturning, with the hold-down that fits it: where a hold-down stands
    // sets the arm, so each one of the table is tried on its own arm.
    let ends = |device: Option<&Holdown>| -> Result<(Vec<PierForces>, f64), CalcError> {
        let rod_in = device.map_or(post_in / 2.0, |d| d.from_end_in);
        let mut out = Vec::new();
        let mut off = 0.0_f64;
        // The piers share the shear so that they move alike.
        let springs: Vec<Unit> = piers_of(input, device)?;
        let headers = own::header_pulls(input, &f, &piers);
        let shares = [(0, v_asd.w), (1, v_asd.e)].map(|(k, v)| share(&springs.iter().map(|s| s.by[k].clone()).collect::<Vec<Mover>>(), v).0);
        for (k, p) in piers.iter().enumerate() {
            let aspect = geom.aspect_height(p, method) / p.width_ft;
            let v = if segmented || whole { Both { w: shares[0][k] / p.width_ft, e: shares[1][k] / p.width_ft } } else { wall.v[k] };
            let mut at = PierForces {
                index: p.index,
                width_ft: p.width_ft,
                unit_shear_wind_plf: v.w,
                unit_shear_seismic_plf: v.e,
                aspect,
                factor: wall.factors[k],
                allow_wind_plf: wall.allow[k].w,
                allow_seismic_plf: wall.allow[k].e,
                ..Default::default()
            };
            let net = |tip: &Tip, v: Both| {
                let t = Both { w: tip.tension(v.w, f.f_d * dead_plf - f.f_w * uplift_plf), e: tip.tension(v.e, f.f_de * dead_plf) };
                let c = Both { w: tip.compression(v.w, f.f_dc * dead_plf), e: tip.compression(v.e, f.f_dce * dead_plf) };
                (t, c)
            };
            let edge = k == 0 || k + 1 == piers.len();
            let (t, c) = match method {
                DesignMethod::Segmented => {
                    let tip = Tip::new(p.width_ft, h, post_in, rod_in, input.own.end_off)?;
                    off = (tip.b - tip.arm) * 12.0;
                    at.arm_ft = tip.arm;
                    let (_, c) = net(&tip, v);
                    let [w, e] = headers[k].map(own::worse_end);
                    (at.header_wind_lb, at.header_seismic_lb) = (w, e);
                    // The header's pull stands on the hold-down's own line.
                    let t = Both {
                        w: (tip.pull(v.w, f.f_d * dead_plf - f.f_w * uplift_plf) + w).max(0.0),
                        e: (tip.pull(v.e, f.f_de * dead_plf) + e).max(0.0),
                    };
                    (t, c)
                }
                DesignMethod::ForceTransfer => {
                    let tip = Tip::new(input.length_ft, h, post_in, rod_in, input.own.end_off)?;
                    off = (tip.b - tip.arm) * 12.0;
                    at.arm_ft = tip.arm;
                    let (t, c) = net(&tip, Both { w: v_asd.w / input.length_ft, e: v_asd.e / input.length_ft });
                    if edge { (t, c) } else { (Both::default(), Both::default()) }
                }
                // SDPWS gives the ends V h / (Co Σb), with no arm in it.
                DesignMethod::Perforated => {
                    let half = p.width_ft / 2.0;
                    at.arm_ft = p.width_ft;
                    off = rod_in + post_in / 2.0;
                    let t = Both {
                        w: (v.w * h - (f.f_d * dead_plf - f.f_w * uplift_plf) * half).max(0.0),
                        e: (v.e * h - f.f_de * dead_plf * half).max(0.0),
                    };
                    let c = Both { w: v.w * h + f.f_dc * dead_plf * half, e: v.e * h + f.f_dce * dead_plf * half };
                    (if edge { t } else { Both::default() }, c)
                }
                DesignMethod::PortalFrame => {
                    let t = input.own.portal_t.unwrap_or(portal::HOLDOWN_LB);
                    at.arm_ft = p.width_ft;
                    off = rod_in + post_in / 2.0;
                    let on = |v: f64, d: f64| if v > 0.0 { t + d * dead_plf * p.width_ft } else { 0.0 };
                    let hold = |v: f64| if v > 0.0 { t } else { 0.0 };
                    (Both { w: hold(v.w), e: hold(v.e) }, Both { w: on(v.w, f.f_dc), e: on(v.e, f.f_dce) })
                }
            };
            (at.tension_wind_lb, at.tension_seismic_lb) = (t.w, t.e);
            (at.compression_wind_lb, at.compression_seismic_lb) = (c.w, c.e);
            (at.tension_lb, at.compression_lb) = (t.max(), c.max());
            if let Some(unit) = springs.get(k) {
                let (vw, ve) = (shares[0][k], shares[1][k]);
                let part = |v: f64, all: f64| if all > 0.0 { v / all } else { 0.0 };
                (at.takes_wind_lb, at.takes_seismic_lb) = (vw, ve);
                (at.share_wind, at.share_seismic) = (part(vw, v_asd.w), part(ve, v_asd.e));
                (at.move_wind_in, at.move_seismic_in) = (unit.by[0].moves(vw), unit.by[1].moves(ve));
                (at.stiff_wind, at.stiff_seismic) = (part(vw, at.move_wind_in), part(ve * up, at.move_seismic_in));
                if let [w, e] = unit.moved([vw, ve]).as_slice() {
                    (at.slip_wind_in, at.slip_seismic_in) = (w.slip_in, e.slip_in);
                }
            }
            out.push(at);
        }
        Ok((out, off))
    };
    let pull = |forces: &[PierForces]| Both {
        w: forces.iter().map(|p| p.tension_wind_lb).fold(0.0, f64::max),
        e: forces.iter().map(|p| p.tension_seismic_lb).fold(0.0, f64::max),
    };
    let ratio_of = |d: &Holdown, t: Both| over(t.w, d.allow_wind_lb).max(over(t.e, d.allow_seismic_lb));

    let table = holdowns(&site);
    let mut offers = Vec::new();
    let mut best: Option<usize> = None;
    for d in &table {
        let (forces, _) = ends(Some(d))?;
        let r = ratio_of(d, pull(&forces));
        if r <= 1.0 + 1e-9 && best.is_none() && !d.old {
            best = Some(offers.len());
        }
        offers.push(HoldownPick { device: d.clone(), ratio: r, typed: false });
    }
    let picked: Option<HoldownPick> = match &input.holdown_model {
        Some(name) => {
            let p = ses_hardware::find(name).ok_or_else(|| bad(format!("No hold-down named {name} in the maker's table")))?;
            let d = rate(p, &site).map_err(|why| bad(format!("{name} {why}")))?;
            let (forces, _) = ends(Some(&d))?;
            Some(HoldownPick { ratio: ratio_of(&d, pull(&forces)), device: d, typed: true })
        }
        // The strongest stands in when none holds, so the sheet says by how
        // much.
        None if keep.is_some() => keep.and_then(|d| offers.iter().find(|o| o.device.model == d.model)).cloned(),
        None => best.map(|k| offers[k].clone()).or_else(|| offers.last().cloned()),
    };
    let (mut forces, end_off_in) = ends(picked.as_ref().map(|p| &p.device))?;
    if segmented {
        wall.v = forces.iter().map(|p| Both { w: p.unit_shear_wind_plf, e: p.unit_shear_seismic_plf }).collect();
        panel_shear(&mut sh, &mut wall, input, &geom, &piers, v_asd, allow, &f, &combined, vn_e_raw, &combine_note)?;
        share_step(&mut sh, "3.3", method, &forces, v_asd, input.delta_a_in);
        shear_ratios(&mut sh, input, &wall, &f);
    } else if whole {
        let parts = [forces.iter().map(|p| p.share_wind).collect(), forces.iter().map(|p| p.share_seismic).collect()];
        wall.parts = parts;
        // The first step of the two that need the shares says how they came.
        let from = sh.steps.len();
        panel_shear(&mut sh, &mut wall, input, &geom, &piers, v_asd, allow, &f, &combined, vn_e_raw, &combine_note)?;
        let after = sh.steps[from..].iter().position(|s| s.n == "3.3").map_or(sh.steps.len(), |k| from + k);
        let mut shared = Sheet::default();
        share_step(&mut shared, "3.2", method, &forces, v_asd, input.delta_a_in);
        sh.steps.splice(after..after, shared.steps);
        // The worst of each pier's strip: beside, over and under openings.
        for (p, v) in forces.iter_mut().zip(&wall.v) {
            (p.unit_shear_wind_plf, p.unit_shear_seismic_plf) = (v.w, v.e);
        }
    } else if method == DesignMethod::Perforated {
        split_step(&mut sh, input, &forces, &wall, allow, combined.material_kind, combined.blocked);
    }
    let t = pull(&forces);
    let c = Both {
        w: forces.iter().map(|p| p.compression_wind_lb).fold(0.0, f64::max),
        e: forces.iter().map(|p| p.compression_seismic_lb).fold(0.0, f64::max),
    };
    overturning_step(&mut sh, input, &forces, &f, dead_plf, uplift_plf, t, c, wall.co);

    // The hold-down itself.
    let needed = t.max() > 1e-6;
    let picked = picked.filter(|p| needed || p.typed);
    if let Some(p) = &picked {
        let d = &p.device;
        let mut refs = vec![sdpws("4.3.6.4.2", "Uplift anchorage at shear wall ends")];
        if is_portal {
            refs.push(sdpws("4.3.5", "Shear wall types"));
        }
        let place = if d.cast { format!("; {} in. stem, {}, {} concrete", short(input.stem_in), input.holdown_place.label(), if input.cracked { "cracked" } else { "uncracked" }) } else { String::new() };
        sh.step(
            "4.2".into(),
            "Hold-down device".into(),
            refs,
            [
                "T_wind ≤ allowable for wind; T_seis ≤ allowable for seismic".into(),
                format!(
                    "T_wind = {:.0} lb; T_seis = {:.0} lb; allowable_wind = {:.0} lb; allowable_seis = {:.0} lb",
                    t.w, t.e, d.allow_wind_lb, d.allow_seismic_lb
                ),
                format!("{} {}", d.model, if p.ratio <= 1.0 + 1e-9 { "holds" } else { "does not hold" }),
            ],
            check(p.ratio, format!("T / allowable = {:.2}", p.ratio)),
            &format!(
                "{} with {}, on an end post {} in. thick{place}. Simpson's table, at the 160% column (no further increase). {}{}",
                d.model,
                d.fasteners,
                short(post_in),
                if p.typed { "Picked by the engineer. " } else { "The lightest in the table that holds. " },
                if d.cast { "The maker's table covers the strap in the concrete; the footing's weight against uplift is the footing sheet's." } else { "The anchor bolt and its embedment in the concrete are not checked here." }
            ),
        );
        sh.ratio("Hold-down", p.ratio);
    } else if needed {
        sh.step(
            "4.2".into(),
            "Hold-down device".into(),
            vec![sdpws("4.3.6.4.2", "Uplift anchorage at shear wall ends")],
            ["T ≤ allowable".into(), format!("T = {:.0} lb; end post {} in. thick", t.max(), short(post_in)), "The table has no value for this post".into()],
            check(f64::INFINITY, "no hold-down fits".into()),
            "Use a thicker end post or another kind of hold-down.",
        );
        sh.ratio("Hold-down", f64::INFINITY);
    } else {
        sh.step(
            "4.2".into(),
            "Hold-down device".into(),
            vec![sdpws("4.3.6.4.2", "Uplift anchorage at shear wall ends")],
            ["T = 0".into(), format!("T = {:.0} lb", t.max()), "None needed: the dead load holds the ends down".into()],
            None,
            "",
        );
    }

    // Straps at the corners of a force-transfer opening.
    let (strap, strap_zones) = match &wall.transfer {
        Some(t) => strap_steps(&mut sh, input, &geom, &piers, t, &wall.allow, site.dense)?,
        None => (None, Vec::new()),
    };

    // End posts, and the plate under them.
    let post = check_end_post(&EndPostInput {
        basis,
        given: &input.own,
        nominal: input.end_post_nominal,
        plies: input.end_post_plies,
        hole_area_in2: input.end_post_hole_area_in2,
        tension_lb: t.max(),
        compression_lb: c.max(),
    });
    sh.ratio("Tension", post.tension_ratio);
    sh.ratio("Compression", post.compression_ratio);
    sh.steps.extend(post.steps);
    let seat = post_section.area * input.end_post_plies.max(1) as f64;
    let seat_lb = basis.fcp * seat;
    let r_seat = over(c.max(), seat_lb);
    sh.step(
        "6.3".into(),
        "Sill plate bearing under the end post".into(),
        vec![nds("3.10.2", "Bearing perpendicular to grain")],
        [
            "C ≤ Fc⊥ A".into(),
            format!("Fc⊥ = {:.0} psi; A = {seat:.2} in²; C = {:.0} lb", basis.fcp, c.max()),
            format!("Fc⊥ A = {seat_lb:.0} lb"),
        ],
        check(r_seat, format!("C / (Fc⊥ A) = {r_seat:.2}")),
        "CD does not apply, and Cb is 1.0 at a plate's end. The plate is taken as the post's species. Another ply on the post is the usual cure.",
    );
    sh.ratio("Plate bearing", r_seat);

    let bolts = bolt_steps(&mut sh, input, &wall, &piers, g, is_portal);

    // Deflection.
    let held = picked.as_ref().map(|p| &p.device);
    let moved: Vec<Moved> = if is_portal {
        Vec::new()
    } else if segmented || whole {
        units(input, held)?.iter().zip(&forces).flat_map(|(u, p)| u.moved([p.takes_wind_lb, p.takes_seismic_lb])).collect()
    } else {
        units(input, held)?.iter().flat_map(|u| u.moved([v_asd.w, v_asd.e])).collect()
    };
    let of = |load: &'static str| moved.iter().filter(move |m| m.load == load);
    let (da_w, da_e) = (of("wind").map(|m| m.slip_in).fold(0.0, f64::max), of("seismic").map(|m| m.slip_in).fold(0.0, f64::max));
    let (defl_w, defl_e) = match &wall.portal {
        Some(p) => {
            let k: f64 = p.stiff.iter().sum();
            (over(v_asd.w, k), over(seismic_lb, k))
        }
        // The mean of the piers, each way (APA T555); else the most of any.
        None => ["wind", "seismic"].map(|load| if method == DesignMethod::ForceTransfer { of(load).map(|m| m.moves_in).sum::<f64>() / of(load).count().max(1) as f64 } else { of(load).map(|m| m.moves_in).fold(0.0, f64::max) }).into(),
    };
    if !segmented && !whole {
        for p in &mut forces {
            (p.slip_wind_in, p.slip_seismic_in) = (da_w, da_e);
        }
    }
    if let Some(p) = &wall.portal {
        let k: f64 = p.stiff.iter().sum();
        for (leg, own) in forces.iter_mut().zip(&p.stiff) {
            (leg.share_wind, leg.share_seismic) = (own / k, own / k);
            (leg.takes_wind_lb, leg.takes_seismic_lb) = (v_asd.w * own / k, v_asd.e * own / k);
            (leg.stiff_wind, leg.stiff_seismic) = (*own, *own);
            (leg.move_wind_in, leg.move_seismic_in) = (defl_w, defl_e);
        }
    }
    if is_portal {
        sh.step(
            "7.1".into(),
            "Portal frame deflection".into(),
            vec![sdpws("4.3.2", "Shear wall deflection")],
            [
                "δ = V / Σk; k = V_leg / δ_leg".into(),
                format!("V = {:.0} lb wind (ASD), {seismic_lb:.0} lb seismic (strength); Σk = {:.0} lb/in", v_asd.w, wall.portal.as_ref().map_or(0.0, |p| p.stiff.iter().sum::<f64>())),
                format!("δ_wind = {defl_w:.4} in; δ_seis = {defl_e:.4} in"),
            ],
            None,
            "APA TT-100 Table 1 gives the deflection at its allowable load; it is taken in proportion.",
        );
    } else {
        sh.step(
            "7.1".into(),
            "Shear wall deflection (Eq. 4.3-1)".into(),
            vec![sdpws("4.3.2", "Shear wall deflection"), sdpws("Eq. 4.3-1", "Shear wall deflection")],
            [
                if method == DesignMethod::ForceTransfer { "δi = 8vh³/(EAb) + vh/(1000 Ga) + h·Δa/b; δ = (δright + δleft) / 2, the same for every pier" } else { "δ = 8vh³/(EAb) + vh/(1000 Ga) + h·Δa/b" }.into(),
                format!("E = {:.0} psi; A = {post_net:.2} in²; Ga = {ga:.1}; Δa = {da_w:.3} in wind, {da_e:.3} in seismic", basis.e),
                format!("δ_wind = {defl_w:.4} in; δ_seis = {defl_e:.4} in"),
            ],
            None,
            &format!(
                "{}{} Wind uses ASD shear; seismic uses strength-level shear.",
                if method == DesignMethod::ForceTransfer { "Every pier's movement is the mean with the load each way, and with the shear shared by stiffness it is the same for all of them, so it is also APA T555's mean of the piers. A pier turning towards an opening stands on the sheathing below it, so it is only as tall as from that sill to the top of the wall. " } else { "" },
                match input.delta_a_in {
                    Some(0.0) => "Δa = 0: anchorage slip is ignored.",
                    Some(_) => "Δa as entered.",
                    None => "Δa is the hold-down's own stretch at its load, from the maker's table; the largest is shown.",
                }
            ),
        );
    }
    if let (Some(cd), Some(ie), Some(limit)) = (input.cd, input.ie, input.allowable_drift_in)
        && cd > 0.0
        && ie > 0.0
        && limit > 0.0
    {
        let delta = cd * defl_e / ie;
        let r = delta / limit;
        sh.step(
            "7.2".into(),
            "Seismic story drift".into(),
            vec![asce("12.12.1", "Allowable story drift")],
            [
                "Δ = Cd · δ / Ie".into(),
                format!("Cd = {cd}; Ie = {ie}; δ = {defl_e:.4} in; limit = {limit:.3} in"),
                format!("Δ = {delta:.4} in"),
            ],
            check(r, format!("{delta:.4} / {limit:.3} = {r:.2}")),
            "",
        );
        sh.ratio("Drift", r);
    }

    let worst = sh.worst.iter().map(|(_, r)| *r).fold(0.0, f64::max);
    // The pier whose shear is closest to its capacity speaks for the wall.
    let lead = |pick: fn(&Both) -> f64| {
        (0..piers.len())
            .max_by(|a, b| over(pick(&wall.v[*a]), pick(&wall.allow[*a])).total_cmp(&over(pick(&wall.v[*b]), pick(&wall.allow[*b]))))
            .map(|k| (pick(&wall.v[k]), pick(&wall.allow[k])))
            .unwrap_or_default()
    };
    let ((v_wind_plf, v_allow_wind_plf), (v_seismic_plf, v_allow_seismic_plf)) = (lead(|b| b.w), lead(|b| b.e));
    // Without SDS the vertical seismic part is unknown, unless the engineer
    // typed both dead load factors it goes into.
    let missing = (input.sds.is_none() && seismic_lb > 0.0 && (input.own.f_de.is_none() || input.own.f_dce.is_none()))
        .then(|| crate::own::missing("SDS", "the vertical seismic part 0.7 (0.2 SDS D) is left out and the hold-down tension is low"));
    let mut assumptions: Vec<String> = missing.iter().cloned().collect();
    assumptions.extend(notes(input, &f, combined.vn));
    if !set.is_empty() {
        assumptions.push(crate::own::own_note(&set, &input.own.why));
    }
    assumptions.extend(crate::own::left_out_notes(&typed.left_out(), "this wall"));
    let transfer = wall.transfer.map(|t| if t.by_wind { t.wind } else { t.seismic });
    Ok(WoodShearwallResult {
        passes: worst <= 1.0 + 1e-9 && missing.is_none(),
        missing,
        demand_capacity_ratio: worst,
        method,
        vn_plf: vn_w,
        ga_kip_in: ga,
        v_wind_plf,
        v_seismic_plf,
        v_allow_wind_plf,
        v_allow_seismic_plf,
        shear_ratio: sh.of("Shear").unwrap_or(0.0),
        aspect_ratio: sh.of("Aspect ratio").unwrap_or(0.0),
        co: wall.co,
        governing_tension_lb: t.max(),
        governing_compression_lb: c.max(),
        tension_ratio: post.tension_ratio,
        compression_ratio: post.compression_ratio,
        plate_ratio: r_seat,
        anchorage_ratio: bolts.as_ref().map(|b| b.ratio),
        holdown: picked,
        holdown_ratio: sh.of("Hold-down"),
        offers,
        end_off_in,
        bolts,
        strap,
        strap_zones,
        portal: wall.portal,
        deflection_wind_in: defl_w,
        deflection_seismic_in: defl_e,
        drift_ratio: sh.of("Drift"),
        moved,
        line: None,
        piers: forces,
        straps: transfer.as_ref().map(|t| t.straps.clone()).unwrap_or_default(),
        transfer,
        steps: sh.steps,
        assumptions,
    })
}

fn widths(piers: &[Pier]) -> String {
    piers.iter().map(|p| format!("{:.2} ft", p.width_ft)).collect::<Vec<_>>().join(", ")
}

/// Demand and capacity along the wall, pier by pier.
struct Wall {
    v: Vec<Both>,
    allow: Vec<Both>,
    factors: Vec<f64>,
    co: Option<f64>,
    transfer: Option<Transfers>,
    portal: Option<Portal>,
    /// Each pier's part of a force-transfer wall's shear, wind and seismic.
    parts: [Vec<f64>; 2],
}

/// A force-transfer wall under wind and under seismic, ASD.
struct Transfers {
    wind: Transfer,
    seismic: Transfer,
    /// V / L, plf.
    base: Both,
    /// Wind is the larger load.
    by_wind: bool,
}

#[allow(clippy::too_many_arguments)]
fn panel_shear(
    sh: &mut Sheet,
    wall: &mut Wall,
    input: &WoodShearwallInput,
    geom: &Geometry,
    piers: &[Pier],
    v_asd: Both,
    allow: Both,
    f: &Factors,
    combined: &super::FaceCapacity,
    vn_e: f64,
    combine_note: &str,
) -> Result<(), CalcError> {
    let method = input.method;
    let limit = input.own.aspect.unwrap_or_else(|| own::aspect_of(combined.material_kind, combined.blocked));
    for p in piers {
        let height = geom.aspect_height(p, method);
        let aspect = height / p.width_ft;
        let mut r = aspect / limit;
        let mut subst = format!("h = {height:.2} ft; b = {:.2} ft; {}", p.width_ft, combined.material_kind.label());
        let mut formula = format!("h/b ≤ {}", short(limit));
        let mut text = format!("h/b = {aspect:.2} ≤ {}", short(limit));
        if method == DesignMethod::ForceTransfer {
            let least = input.own.pier_min.unwrap_or(own::PIER_MIN);
            formula = format!("{formula}, h the opening's height; b ≥ {} ft", short(least));
            r = r.max(least / p.width_ft);
            text = format!("{text}; b = {:.2} ft ≥ {} ft", p.width_ft, short(least));
            subst.push_str(" beside the opening");
        }
        sh.step(
            format!("2.{}", p.index + 1),
            format!("Pier {} aspect ratio", p.index + 1),
            vec![sdpws("Table 4.3.4", "Maximum shear wall aspect ratio")],
            [formula, subst, format!("h/b = {aspect:.2}")],
            check(r, text),
            "",
        );
        sh.ratio("Aspect ratio", r);
    }

    sh.step(
        "3.1".into(),
        "Nominal unit shear capacity".into(),
        vec![awc_confirm(combined.table, "Nominal unit shear capacity vn and apparent stiffness Ga")],
        [
            match input.own.species {
                Some(k) => format!("vn,adj = vn × {}", short(k)),
                None => "vn,adj = vn × (1 − (0.5 − G)) for G < 0.50".into(),
            },
            format!("vn = {:.0} plf{}; species factor = {}; Ga = {:.1} kip/in; {combine_note}", combined.vn, if (vn_e - combined.vn).abs() > 0.5 { format!(" wind, {vn_e:.0} plf seismic") } else { String::new() }, short(f.species), combined.ga),
            format!("vn,adj = {:.0} plf", combined.vn * f.species),
        ],
        None,
        "",
    );

    narrow_piers(wall, input, geom, piers, allow, combined);
    let factors = wall.factors.clone();

    match method {
        DesignMethod::Perforated => {
            let Co { co, sum_ft: sum, percent, max_ho } = co_of(input, geom, piers, combined)?;
            wall.co = Some(co);
            sh.step(
                "3.2".into(),
                "Perforated shear capacity adjustment Co".into(),
                vec![sdpws("Table 4.3.5.6", "Shear capacity adjustment factor Co")],
                [
                    match input.own.co {
                        Some(_) => "Co as set by the engineer".into(),
                        None => "Co from ΣLi / L and the tallest opening; Li = b, or b × factor for a pier over 2:1".into(),
                    },
                    format!("ΣLi = {sum:.2} ft; ΣLi/L = {:.1}%; max ho/h = {max_ho:.2}", percent * 100.0),
                    format!("Co = {co:.3}"),
                ],
                None,
                "A straight line between the table's rows, and the taller of two opening heights. vmax = V / (Co ΣLi).",
            );
            wall.v = vec![Both { w: v_asd.w / (co * sum), e: v_asd.e / (co * sum) }; piers.len()];
            wall.allow = vec![allow; piers.len()];
        }
        DesignMethod::ForceTransfer => {
            let part = |k: usize, v: f64| if v > 0.0 { force_transfer_by(geom, v, &wall.parts[k]) } else { force_transfer(geom, 0.0) };
            let (tw, te) = (part(0, v_asd.w)?, part(1, v_asd.e)?);
            // One unit of shear tells every part's worst.
            let most = |t: &Transfer, k: usize| t.pier_plf[k].abs().max(t.corner_plf[k].abs()).max(t.band_plf);
            wall.v = (0..piers.len()).map(|k| Both { w: most(&tw, k), e: most(&te, k) }).collect();
            // Strap loads are not cut by 2.0 or 2.8: the larger ASD load.
            let by_wind = v_asd.w >= v_asd.e;
            let (name, t) = if by_wind { ("wind", &tw) } else { ("seismic", &te) };
            let list = |v: &[f64]| v.iter().map(|x| format!("{x:.0}")).collect::<Vec<_>>().join(", ");
            sh.step(
                "3.3".into(),
                "Force-transfer: shear in every part of the wall".into(),
                vec![sdpws("4.3.5.2", "Force transfer around openings")],
                [
                    "H = V h / L; band va = H / (ha + hb); pier vi = Vi / b; Ti = Vi L / V − b; strap F = va Ti; corner = vi − F / b".into(),
                    format!("V = {:.0} lb ({name}); H = {:.0} lb; ha + hb = {:.2} ft at the tallest opening", v_asd.max(), t.end_lb, t.band_ft),
                    format!("Band {:.0} plf; piers {} plf; corners {} plf", t.band_plf, list(&t.pier_plf), list(&t.corner_plf)),
                ],
                None,
                "The Diekmann method as APA T555 lays it out, but with each pier's shear Vi by its stiffness, from the step before, where T555 goes by width. Statics settles the rest: Ti is the length of opening the pier answers for, and the corner's strap carries va Ti. Any split Vi balances every piece, so SDPWS 4.3.5.2's rational analysis is free to take this one. Where Ti is below zero the pier takes less than its own width's shear, and its strap works the other way.",
            );
            let base = Both { w: v_asd.w / geom.length_ft, e: v_asd.e / geom.length_ft };
            wall.transfer = Some(Transfers { wind: tw, seismic: te, base, by_wind });
        }
        _ => {
            if factors.iter().any(|k| *k < 1.0 - 1e-9) {
                let list: Vec<String> = piers.iter().zip(&factors).map(|(p, k)| format!("pier {}: {k:.3}", p.index + 1)).collect();
                sh.step(
                    "3.2".into(),
                    "Narrow-pier factor".into(),
                    vec![sdpws("4.3.3.2", "Aspect ratio factor")],
                    ["factor = 1.25 − 0.125 h/b where h/b > 2".into(), format!("h = {:.2} ft; b = {}", geom.height_ft, widths(piers)), list.join("; ")],
                    None,
                    "For wind and seismic alike, on capacity only. The larger 2b/h cut belongs to sharing by strength (the exception in 4.3.5.5.1) and is not taken: here a narrow pier's softness is in its share of the shear already.",
                );
            }
            return Ok(());
        }
    }
    shear_ratios(sh, input, wall, f);
    Ok(())
}

/// A perforated wall's Co, with the lengths and heights it comes from.
pub(super) struct Co {
    pub co: f64,
    pub sum_ft: f64,
    percent: f64,
    max_ho: f64,
}

pub(super) fn co_of(input: &WoodShearwallInput, geom: &Geometry, piers: &[Pier], face: &super::FaceCapacity) -> Result<Co, CalcError> {
    let cut: Vec<f64> = piers.iter().zip(own_factors(input, geom, piers, face)).map(|(p, k)| p.width_ft * k.w.min(k.e)).collect();
    let (table, percent, max_ho) = perforated_adjustment(geom, &cut)?;
    Ok(Co { co: input.own.co.unwrap_or(table), sum_ft: cut.iter().sum(), percent, max_ho })
}

/// What each pier's sheathing may carry, with the narrow-pier factor on it.
fn narrow_piers(wall: &mut Wall, input: &WoodShearwallInput, geom: &Geometry, piers: &[Pier], allow: Both, combined: &super::FaceCapacity) {
    let both = own_factors(input, geom, piers, combined);
    // A perforated wall counts them in its length instead.
    if input.method != DesignMethod::Perforated {
        wall.allow = both.iter().map(|k| Both { w: allow.w * k.w, e: allow.e * k.e }).collect();
    }
    wall.factors = both.iter().map(|k| k.w.min(k.e)).collect();
}

/// Each pier's narrow-pier factor, or the engineer's own.
fn own_factors(input: &WoodShearwallInput, geom: &Geometry, piers: &[Pier], combined: &super::FaceCapacity) -> Vec<Both> {
    let method = input.method;
    let factors = pier_factors(geom, piers, method, combined.material_kind, combined.blocked);
    let slender: Vec<bool> = piers.iter().zip(&factors).map(|(p, k)| *k < 1.0 - 1e-9 || geom.aspect_height(p, method) / p.width_ft > 2.0 + 1e-9).collect();
    let own_factor = |given: Option<f64>, k: usize| given.filter(|_| slender[k] || !slender.iter().any(|s| *s)).unwrap_or(factors[k]);
    (0..piers.len()).map(|k| Both { w: own_factor(input.own.slim_w, k), e: own_factor(input.own.slim_e, k) }).collect()
}

/// A perforated wall's shear by its piers' stiffness, beside the uniform
/// shear the code checks. Co was found from tests of whole walls and goes with
/// vmax = V / (Co ΣLi), so the split does not change that check. It is held to
/// the sheathing's full allowable, which is more than the code asks.
fn split_step(sh: &mut Sheet, input: &WoodShearwallInput, forces: &[PierForces], wall: &Wall, allow: Both, kind: super::MaterialKind, blocked: bool) {
    if forces.len() < 2 {
        return;
    }
    let of = |p: &PierForces| Both { w: p.takes_wind_lb / p.width_ft, e: p.takes_seismic_lb / p.width_ft };
    let may = |p: &PierForces| {
        let k = strength_factor(kind, blocked, input.height_ft / p.width_ft);
        Both { w: allow.w * k, e: allow.e * k }
    };
    let ratio = |p: &PierForces| over(of(p).w, may(p).w).max(over(of(p).e, may(p).e));
    let Some(p) = forces.iter().max_by(|a, b| ratio(a).total_cmp(&ratio(b))) else { return };
    let r = ratio(p);
    let by_wind = over(of(p).w, may(p).w) >= over(of(p).e, may(p).e);
    let (load, v, a, code) = if by_wind { ("wind", of(p).w, may(p).w, over(wall.v[0].w, allow.w)) } else { ("seismic", of(p).e, may(p).e, over(wall.v[0].e, allow.e)) };
    let vmax = if by_wind { wall.v[0].w } else { wall.v[0].e };
    let each = |of: fn(&PierForces) -> (f64, f64)| forces.iter().map(|p| format!("V{} = {:.0} lb ({:.0}%)", p.index + 1, of(p).0, of(p).1 * 100.0)).collect::<Vec<_>>().join("; ");
    let governs = if r > code + 1e-9 { "The stiffest pier's ratio is the larger here, so it governs over the code's." } else { "The code's ratio is the larger here, so it governs." };
    sh.step(
        "3.6".into(),
        "Stiffness split beside the code's check".into(),
        vec![sdpws("Eq. 4.3-1", "Shear wall deflection"), sdpws("Table 4.3.5.6", "Shear capacity adjustment factor Co")],
        [
            "δ1 = δ2 = δi; ΣVi = V; vi = Vi / bi ≤ v_allow × narrow-pier factor".into(),
            format!("wind: {}; seismic: {}", each(|p| (p.takes_wind_lb, p.share_wind)), each(|p| (p.takes_seismic_lb, p.share_seismic))),
            format!("Pier {}: v = {v:.1} plf {load}; may carry {a:.1} plf; the code's vmax = {vmax:.1} plf", p.index + 1),
        ],
        check(r, format!("{v:.1} / {a:.1} = {r:.2}")),
        &format!("SDPWS checks a perforated wall as one length at a uniform vmax = V / (Co ΣLi), and its hold-downs and anchorage at the same vmax: Co comes from tests of whole walls and leaves no choice of split. That check stands as written. This one is added: the piers taken as if in a line, sharing V by equal deflection. {governs}"),
    );
    sh.ratio("Shear", r);
}

/// How the piers share the shear.
fn share_step(sh: &mut Sheet, n: &str, method: DesignMethod, forces: &[PierForces], v_asd: Both, typed: Option<f64>) {
    if forces.len() < 2 {
        return;
    }
    let most = |of: fn(&PierForces) -> f64| forces.iter().map(of).fold(0.0, f64::max);
    let each = |load: &str, of: fn(&PierForces) -> f64| forces.iter().map(|p| format!("V{},{load} = {:.0} lb", p.index + 1, of(p))).collect::<Vec<_>>().join("; ");
    let widths: Vec<String> = forces.iter().map(|p| format!("b{} = {:.2} ft", p.index + 1, p.width_ft)).collect();
    sh.step(
        n.into(),
        "Shear shared by equal deflection".into(),
        vec![sdpws("4.3.5.5.1", "Shear distribution to shear walls in a line"), sdpws("Eq. 4.3-1", "Shear wall deflection")],
        [
            "δ = 8 Vi h³ / (E A bi²) + Vi h / (1000 Ga bi) + h Δai / bi; V = ΣVi; ki = Vi / δ".into(),
            format!("Vwind = {:.0} lb; Vseis = {:.0} lb; {}", v_asd.w, v_asd.e, widths.join("; ")),
            format!(
                "{}; {}; δwind = {:.4} in; δseis = {:.4} in",
                each("w", |p| p.takes_wind_lb),
                each("e", |p| p.takes_seismic_lb),
                most(|p| p.move_wind_in),
                most(|p| p.move_seismic_in),
            ),
        ],
        None,
        match typed {
            _ if method == DesignMethod::ForceTransfer => "The piers beside the openings are tied along the top, so one δ for all: wind at ASD, seismic at strength. A wider pier is stiffer, so it takes more than its width's part. Each pier's δ is the mean with the load each way, hi being the wall's height, or from the sill up where the pier turns towards an opening (APA T555). T555 itself splits by width; SDPWS asks for a rational analysis and names no split.",
            Some(d) if d > 0.0 => "A wider pier is stiffer, so it takes more. The hold-down slip typed is taken at every pier.",
            _ => "One δ for every pier: wind at ASD, seismic at strength. A wider pier is stiffer, so it takes more than its width's part. Each hold-down stretches with its own pull, and only once the dead load no longer holds the pier down, so the sharing is found by trial until every pier moves the same. The hold-down is picked with its own stretch in the sharing.",
        },
    );
}

fn shear_ratios(sh: &mut Sheet, input: &WoodShearwallInput, wall: &Wall, f: &Factors) {
    let worst = |pick: fn(&Both) -> f64| wall.v.iter().zip(&wall.allow).map(|(v, a)| over(pick(v), pick(a))).fold(0.0, f64::max);
    shear_steps(sh, input, wall, f, worst(|b| b.w), worst(|b| b.e));
}

fn shear_steps(sh: &mut Sheet, input: &WoodShearwallInput, wall: &Wall, f: &Factors, rw: f64, re: f64) {
    let worst = |pick: fn(&Both) -> f64| {
        (0..wall.v.len())
            .max_by(|a, b| over(pick(&wall.v[*a]), pick(&wall.allow[*a])).total_cmp(&over(pick(&wall.v[*b]), pick(&wall.allow[*b]))))
            .map(|k| (k + 1, pick(&wall.v[k]), pick(&wall.allow[k])))
            .unwrap_or((1, 0.0, 0.0))
    };
    let narrow = if wall.factors.iter().any(|k| *k < 1.0 - 1e-9) && input.method != DesignMethod::Perforated { " × narrow-pier factor" } else { "" };
    for (n, name, (pier, v, allow), omega, lf, r, load) in [
        ("3.4", "Wind", worst(|b| b.w), f.omega_w, f.f_w, rw, "W"),
        ("3.5", "Seismic", worst(|b| b.e), f.omega_e, f.f_e, re, "E"),
    ] {
        let none = allow <= 0.0 && load == "E";
        sh.step(
            n.into(),
            format!("{name} unit shear (ASD)"),
            vec![sdpws("4.1.4", "ASD reduction factor")],
            [
                format!("v ≤ v_allow = vn,adj / {}{narrow}; v from {}{load}", factor(omega), short(lf)),
                format!("Pier {pier}: v = {v:.1} plf; v_allow = {allow:.1} plf"),
                format!("v / v_allow = {r:.2}"),
            ],
            check(r, format!("{v:.1} / {allow:.1} = {r:.2}")),
            if none { "The table gives this sheathing for wind only; it has no seismic capacity." } else { "" },
        );
        sh.ratio("Shear", r);
    }
}

fn portal_shear(sh: &mut Sheet, wall: &mut Wall, input: &WoodShearwallInput, geom: &Geometry, piers: &[Pier], v_asd: Both, species: f64) -> Result<(), CalcError> {
    let height = input.portal_height_ft.unwrap_or(input.height_ft).min(input.height_ft);
    let sum_b: f64 = piers.iter().map(|p| p.width_ft).sum();
    let least = piers.iter().map(|p| p.width_ft * 12.0).fold(f64::INFINITY, f64::min);
    let (low, high) = portal::OPENING_FT;
    let widest = geom.openings.iter().map(|o| o.width_ft).fold(0.0, f64::max);
    let narrowest = geom.openings.iter().map(|o| o.width_ft).fold(f64::INFINITY, f64::min);
    let r = [portal::MIN_LEG_IN / least, height / portal::MAX_HEIGHT_FT, input.height_ft / portal::MAX_TOTAL_FT, widest / high, low / narrowest].into_iter().fold(0.0, f64::max);
    sh.step(
        "2.1".into(),
        "Portal frame limits".into(),
        vec![sdpws("4.3.5", "Shear wall types")],
        [
            format!(
                "leg ≥ {} in; portal height ≤ {} ft; wall with pony wall ≤ {} ft; {} ft ≤ opening ≤ {} ft",
                portal::MIN_LEG_IN, portal::MAX_HEIGHT_FT, portal::MAX_TOTAL_FT, low, high
            ),
            format!("narrowest leg = {least:.1} in; portal height = {height:.2} ft; wall = {:.2} ft; opening = {widest:.2} ft", input.height_ft),
            if r <= 1.0 + 1e-9 { "Inside the tested range".into() } else { "Outside the tested range".to_string() },
        ],
        check(r, format!("closest limit at {r:.2}")),
        "APA Technical Topic TT-100, a tested assembly: outside these limits it has no value.",
    );
    sh.ratio("Aspect ratio", r);
    let mut legs = Vec::new();
    for p in piers {
        let table = portal::leg(p.width_ft, height).map_or(0.0, |l| l.0);
        legs.push((p.width_ft, input.own.portal_v.unwrap_or(table) * species));
    }
    let allow_e: f64 = legs.iter().map(|l| l.1).sum();
    let allow_w = allow_e * input.own.portal_w.unwrap_or(portal::WIND);
    // The legs move together under one header, so each takes shear by its
    // stiffness: its table load over its table deflection.
    let stiff = portal::stiffness(input, piers, species);
    let sum_k: f64 = stiff.iter().sum();
    let wind = input.own.portal_w.unwrap_or(portal::WIND);
    let part = |k: usize| if sum_k > 0.0 { stiff[k] / sum_k } else { legs[k].0 / sum_b };
    let worst = |v: f64, by: f64| (0..legs.len()).map(|k| over(v * part(k), legs[k].1 * by)).fold(0.0, f64::max);
    let (rw, re) = (worst(v_asd.w, wind), worst(v_asd.e, 1.0));
    let each = legs.iter().enumerate().map(|(k, (b, v))| format!("b{0} = {b:.2} ft; V_leg{0} = {v:.0} lb; k{0} = {1:.0} lb/in", k + 1, stiff[k])).collect::<Vec<_>>().join("; ");
    sh.step(
        "3.1".into(),
        "Portal frame capacity".into(),
        vec![sdpws("4.3.5", "Shear wall types"), asce("2.4.1", "Basic combinations")],
        [
            format!("V_leg × SG ≥ V ki / Σk, ki = V_leg / δ_leg; wind = {} × V_leg", short(input.own.portal_w.unwrap_or(portal::WIND))),
            format!("{each}; SG = {}; demand_wind = {:.0} lb; demand_seis = {:.0} lb", short(species), v_asd.w, v_asd.e),
            format!("V_seis = {allow_e:.0} lb; V_wind = {allow_w:.0} lb"),
        ],
        check(rw.max(re), format!("wind {rw:.2}; seismic {re:.2}")),
        "SG is the species factor. Leg values are APA TT-100 Table 1, straight lines between 16 and 24 in. legs and 8 and 10 ft heights. A leg wider than 24 in. counts as 24 in. The legs move together, so each takes shear by its stiffness.",
    );
    sh.ratio("Shear", rw.max(re));
    sh.step(
        "3.2".into(),
        "Portal frame details".into(),
        vec![sdpws("4.3.6", "Construction requirements")],
        [
            "Build it as it was tested".into(),
            format!(
                "header ≥ 3 × 11-1/4 in. net, over the legs' full width; {:.0} lb strap, header to jack stud, each side; {:.0} lb strap hold-down at each edge of each leg",
                portal::HEADER_STRAP_LB,
                input.own.portal_t.unwrap_or(portal::HOLDOWN_LB)
            ),
            "Sheathing ≥ 3/8 in., 8d common at 3 in. on all framing and in a 3 in. grid into the header; double 2x4 posts; a 5/8 in. sill bolt in each leg; #4 top and bottom in the footing".into(),
        ],
        None,
        "APA TT-100 Figure 1. No steel header. The sheathing cards on this sheet do not apply.",
    );
    // Along each leg, so that the pictures and the bolts can use it.
    wall.v = legs.iter().enumerate().map(|(k, (b, _))| Both { w: v_asd.w * part(k) / b, e: v_asd.e * part(k) / b }).collect();
    wall.allow = legs.iter().map(|(b, v)| Both { w: v / b * input.own.portal_w.unwrap_or(portal::WIND), e: v / b }).collect();
    wall.portal = Some(Portal { height_ft: height, legs, allow_wind_lb: allow_w, allow_seismic_lb: allow_e, stiff });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn overturning_step(sh: &mut Sheet, input: &WoodShearwallInput, forces: &[PierForces], f: &Factors, dead: f64, uplift: f64, t: Both, c: Both, co: Option<f64>) {
    let lead = forces.iter().max_by(|a, b| a.tension_lb.total_cmp(&b.tension_lb).then(a.compression_lb.total_cmp(&b.compression_lb)));
    let Some(p) = lead else { return };
    let dead_says = format!("D = {dead:.0} plf{}", if uplift > 0.0 { format!("; roof uplift = {uplift:.0} plf") } else { String::new() });
    let result = format!("T = {:.0} lb wind, {:.0} lb seismic; C = {:.0} lb wind, {:.0} lb seismic", t.w, t.e, c.w, c.e);
    let headers = input.method == DesignMethod::Segmented && !input.openings.is_empty() && (input.uplift_plf > 0.0 || input.header_dead_plf.is_some_and(|d| d > 0.0));
    let header_says = if headers { format!("; H = {:.0} lb wind, {:.0} lb seismic", p.header_wind_lb, p.header_seismic_lb) } else { String::new() };
    let header_note = match input.header_dead_plf {
        _ if !headers => String::new(),
        Some(d) => format!(" H is what the header over the opening beside the pier pulls up on that end's post: half the opening's width × (uplift − {d:.0} plf dead on the header), factored. The header's push down goes to its trimmers and is not in C."),
        None => " H is what the header over the opening beside the pier pulls up on that end's post: half the opening's width × uplift, factored. No dead load on the header is entered, so none is taken off.".to_string(),
    };
    let factors = format!("Dead load factors: {} and {} resisting (wind, seismic), {} and {} adding.", short(f.f_d), short(f.f_de), short(f.f_dc), short(f.f_dce));
    let (title, refs, formula, subst, note) = match input.method {
        DesignMethod::Perforated => (
            "Perforated overturning (wall-end holdowns)",
            vec![sdpws("4.3.6.1.3", "Tension and compression chords of perforated shear walls")],
            "T = V h / (Co ΣLi) − f D b/2; C = V h / (Co ΣLi) + f D b/2".to_string(),
            format!("Co = {:.3}; vmax = {:.1} plf wind, {:.1} plf seismic; h = {:.2} ft; {dead_says}; b = {:.2} ft", co.unwrap_or(1.0), p.unit_shear_wind_plf, p.unit_shear_seismic_plf, input.height_ft, p.width_ft),
            "Hold-downs at the two wall ends only, with the dead load on the end pier. Between them the bottom plate also needs vmax plf of uplift anchorage at the full-height sheathing (SDPWS 4.3.6.4.2).".to_string(),
        ),
        DesignMethod::PortalFrame => (
            "Portal frame hold-downs and posts",
            vec![sdpws("4.3.6.1.2", "Tension and compression chords")],
            "T = the strap the tested frame needs; C = T + f D b".to_string(),
            format!("T = {:.0} lb each edge of each leg; {dead_says}; widest leg = {:.2} ft", t.max(), forces.iter().map(|p| p.width_ft).fold(0.0, f64::max)),
            "The header holds the top of each leg against turning, so the pull is less than for a pier alone. APA TT-100 asks for a strap rather than giving a force.".to_string(),
        ),
        m => (
            "Holdown tension and chord compression (each pier end)",
            vec![sdpws("4.3.6.1.2", "Tension and compression chords"), asce("2.4.5", "0.6D − 0.7Ev and D + 0.7Ev")],
            format!("T = [V h − f D b (b/2 − e1)] / arm{}; C = [V h + f D b (b/2 − e2)] / arm; arm = b − e1 − e2", if headers { " + H" } else { "" }),
            format!(
                "{} v = {:.1} plf wind, {:.1} plf seismic; b = {:.2} ft; h = {:.2} ft; arm = {:.2} ft; {dead_says}{header_says}",
                if m == DesignMethod::ForceTransfer { "Whole wall:".to_string() } else { format!("Pier {}:", p.index + 1) },
                if m == DesignMethod::ForceTransfer { f.f_w * applied_story(input).0 / input.length_ft } else { p.unit_shear_wind_plf },
                if m == DesignMethod::ForceTransfer { f.f_e * applied_story(input).1 / input.length_ft } else { p.unit_shear_seismic_plf },
                if m == DesignMethod::ForceTransfer { input.length_ft } else { p.width_ft },
                input.height_ft,
                p.arm_ft
            ),
            format!("e1 is to the centre of the far end post and e2 to the hold-down.{header_note}"),
        ),
    };
    sh.step("4.1".into(), title.into(), refs, [formula, subst, result], None, &format!("{note} {factors}"));
}

/// The strap at every corner, and how far it runs into the pier.
fn strap_steps(sh: &mut Sheet, input: &WoodShearwallInput, geom: &Geometry, piers: &[Pier], t: &Transfers, allow: &[Both], dense: bool) -> Result<(Option<StrapPick>, Vec<StrapZone>), CalcError> {
    let lead = if t.by_wind { &t.wind } else { &t.seismic };
    let force = lead.straps.iter().map(|s| s.left_lb.abs().max(s.right_lb.abs())).fold(0.0, f64::max);
    let loads = [
        strap_zone::Load { name: "wind", transfer: &t.wind, base_plf: t.base.w, allow: allow.iter().map(|a| a.w).collect() },
        strap_zone::Load { name: "seismic", transfer: &t.seismic, base_plf: t.base.e, allow: allow.iter().map(|a| a.e).collect() },
    ];
    let slim = input.own.strap_slim;
    let bare = strap_zone::needs(geom, piers, &loads, slim);
    let fitted = |s: &ses_hardware::OpeningStrap| {
        let mut z = bare.clone();
        strap_zone::fit(&mut z, geom, s.length / 2.0, (!s.coil).then_some(s.length / 2.0), input.strap_reach_in.filter(|r| *r > 0.0));
        let worst = z.iter().map(|z| z.ratio).fold(0.0, f64::max);
        (z, worst)
    };
    let all = ses_hardware::opening_straps(dense);
    let found = match &input.strap_model {
        Some(name) => Some(all.iter().find(|s| s.model.eq_ignore_ascii_case(name.trim())).ok_or_else(|| bad(format!("No opening strap named {name} for this framing")))?),
        // The lightest that holds and is long enough. Where the pier is too
        // short for any, the lightest coil that holds shows by how much.
        None => all
            .iter()
            .find(|s| s.allowable >= force && fitted(s).1 <= 1.0 + 1e-9)
            .or_else(|| all.iter().find(|s| s.allowable >= force && s.coil))
            .or(all.last()),
    };
    let Some(s) = found else { return Ok((None, Vec::new())) };
    let r = over(force, s.allowable);
    let each: Vec<String> = lead.straps.iter().map(|s| format!("opening {}: {:.0} lb left, {:.0} lb right", s.opening_index + 1, s.left_lb, s.right_lb)).collect();
    sh.step(
        "5.1".into(),
        "Force-transfer straps".into(),
        vec![sdpws("4.3.5.2", "Force transfer around openings")],
        [
            "F = va Ti at each corner, Ti the length of opening its pier answers for; F ≤ strap allowable".into(),
            format!("{}; {} allowable = {:.0} lb", each.join("; "), s.model, s.allowable),
            format!("{} at every corner, {}", s.model, s.fasteners),
        ],
        check(r, format!("{force:.0} / {:.0} = {r:.2}", s.allowable)),
        "At least half the nails each side of the corner. The strap follows the header above and the sill below.",
    );
    sh.ratio("Straps", r);

    let (zones, worst) = fitted(s);
    let side = |z: &StrapZone| format!("opening {} {}", z.opening_index + 1, if z.left { "left" } else { "right" });
    if let Some(z) = zones.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)) {
        let all: Vec<String> = zones.iter().map(|z| if z.across { format!("{}: across the {:.2} ft pier", side(z), z.pier_ft) } else { format!("{}: {:.0} in", side(z), z.reach_in) }).collect();
        sh.step(
            "5.2".into(),
            "Strap length into the pier".into(),
            vec![sdpws("4.3.5.2", "Force transfer around openings")],
            [
                match slim {
                    Some(r) => format!("v0 = V / L; s1 = v0 T / (va − v0); s2 = v0 T ho / (hb (va + v0)); s3 = F / va; s4 = Lnails; s5 = ho / {}; s = max(s1, s2, s3, s4, s5)", short(r)),
                    None => "v0 = V / L; s1 = v0 T / (va − v0); s2 = v0 T ho / (hb (va + v0)); s3 = F / va; s4 = Lnails; s = max(s1, s2, s3, s4)".into(),
                },
                format!(
                    "F = {:.0} lb; v0 = {:.1} plf; va = {:.1} plf; T = {:.2} ft; ho = {:.2} ft; hb = {:.2} ft; Lnails = {:.2} ft",
                    z.force_lb, z.base_plf, z.allow_plf, z.share_ft, z.height_ft, z.band_ft, z.need_strap_ft
                ),
                format!(
                    "s1 = {:.2} ft; s2 = {:.2} ft; s3 = {:.2} ft; s4 = {:.2} ft; {}s = {:.2} ft",
                    z.need_beside_ft,
                    z.need_corner_ft,
                    z.need_nails_ft,
                    z.need_strap_ft,
                    if slim.is_some() { format!("s5 = {:.2} ft; ", z.need_shape_ft) } else { String::new() },
                    z.need_ft
                ),
            ],
            check(worst, format!("{}: {:.2} ft needed, {} = {worst:.2}", side(z), z.need_ft, z.governs)),
            &format!("Worked at {} under {}. Strap and blocking past the corner: {}. {}", side(z), z.load, all.join("; "), zone_note(z, worst)),
        );
        sh.ratio("Strap length", worst);
    }
    let reach_in = zones.iter().map(|z| z.reach_in).fold(0.0, f64::max);
    let trouble = zones.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)).and_then(|z| zone_trouble(z, worst));
    let pick = StrapPick { model: s.model.clone(), allowable_lb: s.allowable, force_lb: force, fasteners: s.fasteners.clone(), ratio: r, reach_in, length_ratio: worst, trouble };
    Ok((Some(pick), zones))
}

fn zone_note(z: &StrapZone, worst: f64) -> String {
    let how = "At the corner the strap and its blocking hold more than the sheathing can take, so both run on, nailed to the sheathing at the edge spacing, until the force is spread to va or less, or across the whole pier if it never is. The part of the pier beside them, s wide, takes the force; beyond it the wall carries v0, as if there were no opening. T is the length of opening this pier answers for. The equations are APA T555's own with s in place of the pier's width, so the strap's force is counted once. End the blocking on a stud. Below a door there is no strap: the sill plate does its work.";
    format!("{how}{}", zone_trouble(z, worst).map_or(String::new(), |t| format!(" {t}")))
}

/// What is wrong at the worst corner, and what would put it right.
fn zone_trouble(z: &StrapZone, worst: f64) -> Option<String> {
    if worst <= 1.0 + 1e-9 {
        return None;
    }
    let (va, b) = (z.allow_plf, z.pier_ft);
    let full = z.reach_in >= b * 12.0 - 1e-6;
    Some(if full && !z.is_down() {
        format!(
            "Strap and blocking across the full {b:.2} ft pier are not enough: the sheathing would carry {:.0} plf and may carry {va:.0}. Nail closer or sheathe both faces so that it may carry at least {:.0} plf, widen the pier, make the opening shorter, or design the piers as separate walls.",
            z.full_plf, z.full_plf
        )
    } else if !z.is_down() {
        format!("Stopped at {:.0} in, the sheathing would carry {:.0} plf and may carry {va:.0}. Run a longer strap and its blocking {:.0} in past the corner.", z.reach_in, z.plf_at(z.reach_in / 12.0), (z.need_ft * 12.0 - 1e-6).ceil())
    } else {
        format!("The sheathing holds, but {} asks for {:.2} ft and there is {:.2} ft.", z.governs, z.need_ft, z.need_ft / z.ratio.max(1e-9))
    })
}

fn bolt_steps(sh: &mut Sheet, input: &WoodShearwallInput, wall: &Wall, piers: &[Pier], g: f64, is_portal: bool) -> Option<AnchorBolts> {
    let bolt = SillBolt {
        dia_in: input.sill_bolt_dia_in,
        sill_in: input.sill_in,
        embed_in: input.own.embed.unwrap_or(own::EMBED),
        g,
        fem: input.own.fem.unwrap_or(own::FEM),
        fyb: input.own.fyb.unwrap_or(own::FYB),
    };
    let cd = input.own.cd.unwrap_or(1.6);
    let (mode, z) = bolt.z();
    let allow = match input.bolt_allowable_lb.filter(|a| *a > 0.0) {
        Some(a) => a,
        None => {
            sh.step(
                "6.4".into(),
                "Sill bolt lateral value".into(),
                vec![nds("Table 12.3.1A", "Yield limit equations"), nds("Table 12.3.3", "Dowel bearing strengths")],
                [
                    "Z′ = Z CD, Z the least of the yield modes; Fes = 11200 G".into(),
                    format!(
                        "D = {} in; plate = {} in; embedment = {} in; Fes = {:.0} psi; Fem = {:.0} psi; Fyb = {:.0} psi; CD = {cd}",
                        short(bolt.dia_in), short(bolt.sill_in), short(bolt.embed_in), bolt.fes(), bolt.fem, bolt.fyb
                    ),
                    format!("Z = {z:.0} lb (mode {mode}); Z′ = {:.0} lb", z * cd),
                ],
                None,
                "Along the grain. The concrete itself is not checked: the building code lets the NDS value stand for bolts in a wood sill with its stated edge distance and embedment.",
            );
            z * cd
        }
    };
    let v = wall.v.iter().map(|b| b.max()).fold(0.0, f64::max);
    // The base of a force-transfer wall carries the shear beside the openings.
    let v = match &wall.transfer {
        Some(t) => [&t.wind, &t.seismic].into_iter().flat_map(|t| t.pier_plf.iter().chain(&t.corner_plf)).map(|x| x.abs()).fold(0.0, f64::max),
        None => v,
    };
    let typed = input.bolt_spacing_in.filter(|s| *s > 0.0);
    let spacing = typed.unwrap_or_else(|| spacing_for(v, allow));
    let hold = allow * 12.0 / spacing;
    let r = over(v, hold);
    // Two at least in each piece of plate, one near each end.
    let count: Vec<u32> = piers.iter().map(|p| ((p.width_ft * 12.0 / spacing).ceil() as u32 + 1).max(2)).collect();
    sh.step(
        "6.5".into(),
        "Sill anchorage".into(),
        vec![sdpws("4.3.6.4.1", "Anchorage for in-plane shear")],
        [
            "v ≤ Z′ × 12 / s".into(),
            format!("v = {v:.1} plf; Z′ = {allow:.0} lb; s = {} in", short(spacing)),
            format!("Z′ × 12 / s = {hold:.0} plf"),
        ],
        check(r, format!("{v:.1} / {hold:.1} = {r:.2}")),
        &format!(
            "{} At least two bolts in each length of plate{}. Plate washers 3 × 3 × 0.229 in., reaching within 1/2 in. of the sheathed edge of the plate (SDPWS 4.3.6.4.3).",
            if typed.is_some() { "Spacing as entered." } else { "The widest usual spacing that holds." },
            if is_portal { ", and the 5/8 in. bolt of the portal detail" } else { "" }
        ),
    );
    sh.ratio("Anchorage", r);
    Some(AnchorBolts { dia_in: bolt.dia_in, sill_in: bolt.sill_in, allowable_lb: allow, spacing_in: spacing, per_pier: count, ratio: r })
}

fn notes(input: &WoodShearwallInput, f: &Factors, vn: f64) -> Vec<String> {
    let mut out = vec![
        format!(
            "ASD: {}W and {}E with allowables vn/{} (wind) and vn/{} (seismic), SDPWS 2021 4.1.4. The factors are the same in ASCE 7-16 and 7-22.",
            short(f.f_w),
            short(f.f_e),
            factor(f.omega_w),
            short(f.omega_e)
        ),
        "Table vn and Ga values, and the SDPWS section numbers marked ? in the code library, are to be checked against the printed SDPWS.".into(),
        "Connector values are Simpson's published loads typed into the library. No engineer has checked them against the printed pages yet.".into(),
    ];
    if applied_story(input).1 > 0.0 {
        out.push("E is used as entered: multiply it by the redundancy factor ρ first (ASCE 7 12.3.4, 1.3 in SDC D to F unless shown to be 1.0).".into());
    }
    if input.method != DesignMethod::PortalFrame && vn > 980.0 {
        out.push("Over 350 plf of seismic allowable on a face, SDC D to F walls need 3x framing, or two 2x nailed together, where panels meet, with staggered nails (SDPWS 4.3.7.1).".into());
    }
    out.push("One storey: tension from walls stacked above is not added here.".into());
    out.push("Design aid only. A licensed engineer must review before relying on these values.".into());
    out
}
