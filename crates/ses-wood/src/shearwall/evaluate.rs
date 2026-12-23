//! The shear wall check, step by step: the four ways a wall can carry its
//! shear past its openings, then what every wall needs whichever way it
//! does: hold-downs, end posts, plate, sill bolts and drift.

use ses_check::{CalcError, Check, CodeRef, Step, awc_confirm};

use super::anchors::{Holdown, HoldownSite, SillBolt, holdowns, rate, spacing_for};
use super::checks::{EndPostInput, check_end_post, deflection_eq_4_3_1};
use super::methods::{Transfer, force_transfer, perforated_adjustment, pier_factors};
use super::own::{self, Factors, Post};
use super::portal::{self, Portal};
use super::{AnchorBolts, DesignMethod, Geometry, HoldownPick, Pier, PierForces, StrapPick, WoodShearwallInput, WoodShearwallResult, applied_story, combined};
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
struct Tip {
    b: f64,
    h: f64,
    /// To the centre of the post in compression, ft.
    to_post: f64,
    /// To the hold-down's centre, ft.
    to_rod: f64,
    arm: f64,
}

impl Tip {
    fn new(b: f64, h: f64, post_in: f64, rod_in: f64, off_in: Option<f64>) -> Result<Self, CalcError> {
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
        ((v * self.b * self.h - down * self.b * (self.b / 2.0 - self.to_post)) / self.arm).max(0.0)
    }

    fn compression(&self, v: f64, down: f64) -> f64 {
        (v * self.b * self.h + down * self.b * (self.b / 2.0 - self.to_rod)) / self.arm
    }
}

pub fn evaluate(typed: &WoodShearwallInput) -> Result<WoodShearwallResult, CalcError> {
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
    let mut wall = Wall { v: vec![Both::default(); piers.len()], allow: vec![allow; piers.len()], factors: vec![1.0; piers.len()], co: None, transfer: None, portal: None };
    if is_portal {
        portal_shear(&mut sh, &mut wall, input, &geom, &piers, v_asd, f.species)?;
    } else {
        panel_shear(&mut sh, &mut wall, input, &geom, &piers, v_asd, allow, &f, &combined, vn_e_raw, &combine_note)?;
    }

    // Overturning, with the hold-down that fits it: where a hold-down stands
    // sets the arm, so each one of the table is tried on its own arm.
    let ends = |rod_in: f64| -> Result<(Vec<PierForces>, f64), CalcError> {
        let mut out = Vec::new();
        let mut off = 0.0_f64;
        for (k, p) in piers.iter().enumerate() {
            let aspect = geom.aspect_height(p, method) / p.width_ft;
            let v = wall.v[k];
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
                    net(&tip, v)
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
        let (forces, _) = ends(d.from_end_in)?;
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
            let (forces, _) = ends(d.from_end_in)?;
            Some(HoldownPick { ratio: ratio_of(&d, pull(&forces)), device: d, typed: true })
        }
        // The strongest stands in when none holds, so the sheet says by how
        // much.
        None => best.map(|k| offers[k].clone()).or_else(|| offers.last().cloned()),
    };
    let rod_in = picked.as_ref().map_or(post_in / 2.0, |p| p.device.from_end_in);
    let (forces, end_off_in) = ends(rod_in)?;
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
    let strap = match &wall.transfer {
        Some((_, tr)) => strap_step(&mut sh, input, tr, site.dense)?,
        None => None,
    };

    // End posts, and the plate under them.
    let basis = Post::of(input);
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
    let area = post.area_in2.max(0.1);
    let ga = combined.ga;
    let stretch = |t_lb: f64, allow_lb: f64| match (input.delta_a_in, &picked) {
        (Some(d), _) => d,
        (None, Some(p)) if allow_lb > 0.0 => p.device.stretch_in * t_lb / allow_lb,
        _ => 0.0,
    };
    let up = if v_asd.e > 0.0 { seismic_lb / v_asd.e } else { 1.0 };
    let (da_w, da_e) = match &picked {
        Some(p) => (stretch(t.w, p.device.allow_wind_lb), stretch(t.e * up, p.device.allow_seismic_lb)),
        None => (stretch(0.0, 0.0), stretch(0.0, 0.0)),
    };
    let defl = |v: f64, b: f64, da: f64| deflection_eq_4_3_1(v, h, b, basis.e, area, ga, da);
    let (defl_w, defl_e) = match (&wall.portal, method) {
        (Some(p), _) => {
            let table = piers.iter().filter_map(|x| portal::leg(x.width_ft, p.height_ft)).map(|l| l.1).fold(0.0, f64::max);
            (table * over(v_asd.w, p.allow_seismic_lb), table * over(seismic_lb, p.allow_seismic_lb))
        }
        (_, DesignMethod::Perforated) => {
            let v = wall.v[0];
            (defl(v.w, sum_b, da_w), defl(v.e * up, sum_b, da_e))
        }
        _ => piers.iter().zip(&wall.v).fold((0.0_f64, 0.0_f64), |(a, b), (p, v)| (a.max(defl(v.w, p.width_ft, da_w)), b.max(defl(v.e * up, p.width_ft, da_e)))),
    };
    if is_portal {
        sh.step(
            "7.1".into(),
            "Portal frame deflection".into(),
            vec![sdpws("4.3.2", "Shear wall deflection")],
            [
                "δ = δ_table × V / V_table".into(),
                format!("V = {:.0} lb wind (ASD), {seismic_lb:.0} lb seismic (strength); V_table = {:.0} lb", v_asd.w, wall.portal.as_ref().map_or(0.0, |p| p.allow_seismic_lb)),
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
                "δ = 8vh³/(EAb) + vh/(1000 Ga) + h·Δa/b".into(),
                format!("E = {:.0} psi; A = {area:.2} in²; Ga = {ga:.1}; Δa = {da_w:.3} in wind, {da_e:.3} in seismic", basis.e),
                format!("δ_wind = {defl_w:.4} in; δ_seis = {defl_e:.4} in"),
            ],
            None,
            &format!(
                "{} Wind uses ASD shear; seismic uses strength-level shear.",
                match input.delta_a_in {
                    Some(0.0) => "Δa = 0: anchorage slip is ignored.",
                    Some(_) => "Δa as entered.",
                    None => "Δa is the hold-down's own stretch at its load, from the maker's table.",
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
    let mut assumptions = notes(input, &f, combined.vn);
    if !set.is_empty() {
        assumptions.push(crate::own::own_note(&set, &input.own.why));
    }
    assumptions.extend(crate::own::left_out_notes(&typed.left_out(), "this wall"));
    let transfer = wall.transfer.map(|(_, t)| t);
    Ok(WoodShearwallResult {
        passes: worst <= 1.0 + 1e-9,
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
        portal: wall.portal,
        deflection_wind_in: defl_w,
        deflection_seismic_in: defl_e,
        drift_ratio: sh.of("Drift"),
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
    /// Which load governs, and the shears under it.
    transfer: Option<(&'static str, Transfer)>,
    portal: Option<Portal>,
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

    let (mut factors, share) = pier_factors(geom, piers, method, combined.material_kind, combined.blocked);
    let slender: Vec<bool> = piers.iter().zip(&factors).map(|(p, k)| *k < 1.0 - 1e-9 || geom.aspect_height(p, method) / p.width_ft > 2.0 + 1e-9).collect();
    let own_factor = |given: Option<f64>, k: usize| given.filter(|_| slender[k] || !slender.iter().any(|s| *s));
    let fw: Vec<f64> = (0..piers.len()).map(|k| own_factor(input.own.slim_w, k).unwrap_or(factors[k])).collect();
    let fe: Vec<f64> = (0..piers.len()).map(|k| own_factor(input.own.slim_e, k).unwrap_or(factors[k])).collect();
    for (k, v) in factors.iter_mut().enumerate() {
        *v = fw[k].min(fe[k]);
    }
    wall.factors = factors.clone();

    match method {
        DesignMethod::Perforated => {
            let cut: Vec<f64> = piers.iter().zip(&factors).map(|(p, k)| p.width_ft * k).collect();
            let sum: f64 = cut.iter().sum();
            let (table, percent, max_ho) = perforated_adjustment(geom, &cut)?;
            let co = input.own.co.unwrap_or(table);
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
        }
        DesignMethod::ForceTransfer => {
            let (tw, te) = (force_transfer(geom, v_asd.w)?, force_transfer(geom, v_asd.e)?);
            // One unit of shear tells every part's worst.
            let most = |t: &Transfer, k: usize| t.pier_plf[k].max(t.corner_plf[k].abs()).max(t.band_plf);
            wall.v = (0..piers.len()).map(|k| Both { w: most(&tw, k), e: most(&te, k) }).collect();
            wall.allow = (0..piers.len()).map(|k| Both { w: allow.w * fw[k], e: allow.e * fe[k] }).collect();
            let rw = (0..piers.len()).map(|k| over(wall.v[k].w, wall.allow[k].w)).fold(0.0, f64::max);
            let re = (0..piers.len()).map(|k| over(wall.v[k].e, wall.allow[k].e)).fold(0.0, f64::max);
            // Strap loads are not cut by 2.0 or 2.8: the larger ASD load.
            let (name, t) = if v_asd.w >= v_asd.e { ("wind", tw) } else { ("seismic", te) };
            let list = |v: &[f64]| v.iter().map(|x| format!("{x:.0}")).collect::<Vec<_>>().join(", ");
            sh.step(
                "3.2".into(),
                "Force-transfer: shear in every part of the wall".into(),
                vec![sdpws("4.3.5.2", "Force transfer around openings")],
                [
                    "H = V h / L; band va = H / (ha + hb); pier Vi = (V / L)(b + its share of the openings beside it) / b; corner = Vi − strap force / b".into(),
                    format!("V = {:.0} lb ({name}); H = {:.0} lb; ha + hb = {:.2} ft at the tallest opening", v_asd.max(), t.end_lb, t.band_ft),
                    format!("Band {:.0} plf; piers {} plf; corners {} plf", t.band_plf, list(&t.pier_plf), list(&t.corner_plf)),
                ],
                None,
                "The Diekmann method as APA T555 lays it out. An opening is shared by the piers beside it in proportion to their widths.",
            );
            wall.transfer = Some((name, t));
            shear_steps(sh, input, wall, f, rw, re);
            return Ok(());
        }
        _ => {
            // Piers share by strength where they differ, evenly where they do not.
            let sum = |k: &[f64]| piers.iter().zip(k).map(|(p, f)| p.width_ft * f).sum::<f64>();
            let even = vec![1.0; piers.len()];
            let (kw, ke) = if share { (&fw, &fe) } else { (&even, &even) };
            let (sw, se) = (sum(kw), sum(ke));
            wall.v = (0..piers.len()).map(|k| Both { w: v_asd.w * kw[k] / sw, e: v_asd.e * ke[k] / se }).collect();
            wall.allow = (0..piers.len()).map(|k| Both { w: allow.w * fw[k], e: allow.e * fe[k] }).collect();
            if slender.iter().any(|s| *s) {
                let list: Vec<String> = (0..piers.len()).map(|k| format!("pier {}: factor {:.3}, v = {:.0} plf wind, {:.0} plf seismic", k + 1, factors[k], wall.v[k].w, wall.v[k].e)).collect();
                sh.step(
                    "3.2".into(),
                    "Narrow-pier factor and shear on each pier".into(),
                    vec![sdpws("4.3.3.2", "Aspect ratio factor"), sdpws("4.3.5.5.1", "Shear distribution to walls in a line")],
                    [
                        if share { "factor = 2b/h where h/b > 2; S = Σ b × factor; v = V × factor / S".into() } else { "factor = 1.25 − 0.125 h/b where h/b > 2; v = V / Σb".into() },
                        format!("S = {:.2} ft for piers of {}", sum(&factors), widths(piers)),
                        list.join("; "),
                    ],
                    None,
                    if share {
                        "The piers differ in width, so they share the shear by strength, which the code allows once every pier over 2:1 is cut by 2b/h, for wind and seismic alike. The other choice is to give them equal deflection."
                    } else {
                        "The piers are alike, so they deflect alike and only the strength factor applies, for wind and seismic alike."
                    },
                );
            }
        }
    }
    if method == DesignMethod::Perforated {
        wall.allow = vec![allow; piers.len()];
        wall.factors = factors;
    }
    let rw = (0..piers.len()).map(|k| over(wall.v[k].w, wall.allow[k].w)).fold(0.0, f64::max);
    let re = (0..piers.len()).map(|k| over(wall.v[k].e, wall.allow[k].e)).fold(0.0, f64::max);
    shear_steps(sh, input, wall, f, rw, re);
    Ok(())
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
        ("3.3", "Wind", worst(|b| b.w), f.omega_w, f.f_w, rw, "W"),
        ("3.4", "Seismic", worst(|b| b.e), f.omega_e, f.f_e, re, "E"),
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
    let (rw, re) = (over(v_asd.w, allow_w), over(v_asd.e, allow_e));
    let each = legs.iter().map(|(b, v)| format!("V_leg = {v:.0} lb for {b:.2} ft")).collect::<Vec<_>>().join("; ");
    sh.step(
        "3.1".into(),
        "Portal frame capacity".into(),
        vec![sdpws("4.3.5", "Shear wall types"), asce("2.4.1", "Basic combinations")],
        [
            format!("V_seis = Σ V_leg × SG; V_wind = {} × V_seis", short(input.own.portal_w.unwrap_or(portal::WIND))),
            format!("{each}; SG = {}; demand_wind = {:.0} lb; demand_seis = {:.0} lb", short(species), v_asd.w, v_asd.e),
            format!("V_seis = {allow_e:.0} lb; V_wind = {allow_w:.0} lb"),
        ],
        check(rw.max(re), format!("wind {rw:.2}; seismic {re:.2}")),
        "SG is the species factor. Leg values are APA TT-100 Table 1, straight lines between 16 and 24 in. legs and 8 and 10 ft heights. A leg wider than 24 in. counts as 24 in.",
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
    wall.v = legs.iter().map(|(b, v)| { let k = if allow_e > 0.0 { v / allow_e } else { b / sum_b }; Both { w: v_asd.w * k / b, e: v_asd.e * k / b } }).collect();
    wall.allow = legs.iter().map(|(b, v)| Both { w: v / b * input.own.portal_w.unwrap_or(portal::WIND), e: v / b }).collect();
    wall.portal = Some(Portal { height_ft: height, legs, allow_wind_lb: allow_w, allow_seismic_lb: allow_e });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn overturning_step(sh: &mut Sheet, input: &WoodShearwallInput, forces: &[PierForces], f: &Factors, dead: f64, uplift: f64, t: Both, c: Both, co: Option<f64>) {
    let lead = forces.iter().max_by(|a, b| a.tension_lb.total_cmp(&b.tension_lb).then(a.compression_lb.total_cmp(&b.compression_lb)));
    let Some(p) = lead else { return };
    let dead_says = format!("D = {dead:.0} plf{}", if uplift > 0.0 { format!("; roof uplift = {uplift:.0} plf") } else { String::new() });
    let result = format!("T = {:.0} lb wind, {:.0} lb seismic; C = {:.0} lb wind, {:.0} lb seismic", t.w, t.e, c.w, c.e);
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
            "T = [V h − f D b (b/2 − e1)] / arm; C = [V h + f D b (b/2 − e2)] / arm; arm = b − e1 − e2".to_string(),
            format!(
                "{} v = {:.1} plf wind, {:.1} plf seismic; b = {:.2} ft; h = {:.2} ft; arm = {:.2} ft; {dead_says}",
                if m == DesignMethod::ForceTransfer { "Whole wall:".to_string() } else { format!("Pier {}:", p.index + 1) },
                if m == DesignMethod::ForceTransfer { f.f_w * applied_story(input).0 / input.length_ft } else { p.unit_shear_wind_plf },
                if m == DesignMethod::ForceTransfer { f.f_e * applied_story(input).1 / input.length_ft } else { p.unit_shear_seismic_plf },
                if m == DesignMethod::ForceTransfer { input.length_ft } else { p.width_ft },
                input.height_ft,
                p.arm_ft
            ),
            "e1 is to the centre of the far end post and e2 to the hold-down.".to_string(),
        ),
    };
    sh.step("4.1".into(), title.into(), refs, [formula, subst, result], None, &format!("{note} {factors}"));
}

fn strap_step(sh: &mut Sheet, input: &WoodShearwallInput, t: &Transfer, dense: bool) -> Result<Option<StrapPick>, CalcError> {
    let force = t.straps.iter().map(|s| s.left_lb.max(s.right_lb)).fold(0.0, f64::max);
    let all = ses_hardware::opening_straps(dense);
    let found = match &input.strap_model {
        Some(name) => Some(all.iter().find(|s| s.model.eq_ignore_ascii_case(name.trim())).ok_or_else(|| bad(format!("No opening strap named {name} for this framing")))?),
        None => all.iter().find(|s| s.allowable >= force).or(all.last()),
    };
    let Some(s) = found else { return Ok(None) };
    let r = over(force, s.allowable);
    let each: Vec<String> = t.straps.iter().map(|s| format!("opening {}: {:.0} lb left, {:.0} lb right", s.opening_index + 1, s.left_lb, s.right_lb)).collect();
    sh.step(
        "5.1".into(),
        "Force-transfer straps".into(),
        vec![sdpws("4.3.5.2", "Force transfer around openings")],
        [
            "F = va × opening width, shared by the piers beside it by width; F ≤ strap allowable".into(),
            format!("{}; {} allowable = {:.0} lb", each.join("; "), s.model, s.allowable),
            format!("{} at every corner, {}", s.model, s.fasteners),
        ],
        check(r, format!("{force:.0} / {:.0} = {r:.2}", s.allowable)),
        "Half the nails each side of the corner, into blocking as long as the strap runs into the pier. The strap follows the header above and the sill below.",
    );
    sh.ratio("Straps", r);
    Ok(Some(StrapPick { model: s.model.clone(), allowable_lb: s.allowable, force_lb: force, fasteners: s.fasteners.clone(), ratio: r }))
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
        Some((_, t)) => t.pier_plf.iter().chain(&t.corner_plf).map(|x| x.abs()).fold(0.0, f64::max),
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
    if input.sds.is_none() && applied_story(input).1 > 0.0 {
        out.push("SDS is blank, so the vertical seismic part 0.7 (0.2 SDS D) is left out and the hold-down tension is low. Type SDS or link it to the seismic criteria.".into());
    }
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
