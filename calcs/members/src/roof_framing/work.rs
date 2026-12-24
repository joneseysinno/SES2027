//! The worked steps of the roof framing sheet, each with its picture.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::fbd::num;
use ses_calc::sketch::View;
use ses_calc::work::{StepCheck, Work, WorkStep};
use ses_wood::roof::{DeadOn, OwnValues, RoofInput, RoofItem, RoofKind, RoofResult, StepAt, assumed, beside, resolved};

use super::{describe, opened};

pub fn work(input: &Value, outcome: &Outcome) -> Work {
    match (serde_json::from_value::<RoofInput>(input.clone()), serde_json::from_value::<RoofResult>(outcome.result.clone())) {
        (Ok(i), Ok(r)) => work_of(&resolved(&i), &r),
        _ => Work::from_result(&outcome.result),
    }
}

struct Pad(Work);

impl Pad {
    /// Adds a step; the figures that go with it follow.
    fn step(&mut self, title: &str, formula: &str, subst: String, result: String, refs: &[&str]) -> &mut WorkStep {
        self.0.steps.push(WorkStep {
            title: title.into(),
            formula: formula.into(),
            subst,
            result,
            refs: refs.iter().map(|r| r.to_string()).collect(),
            ..Default::default()
        });
        self.0.steps.last_mut().expect("just added")
    }

    fn check(&mut self, title: &str, formula: &str, subst: String, it: &RoofItem, refs: &[&str]) {
        let unit = if it.unit.is_empty() { String::new() } else { format!(" {}", it.unit) };
        let result = format!("{}{unit} ≤ {}{unit} → {}", num(it.demand), num(it.capacity), pct(it.ratio));
        let s = self.step(title, formula, subst, result, refs);
        s.check = Some(StepCheck { ok: it.ratio <= 1.0, text: format!("{}: {}", it.combo, pct(it.ratio)), ratio: Some(it.ratio) });
    }

    fn n(&self) -> String {
        self.0.steps.len().to_string()
    }

    fn body(&mut self, b: Option<ses_calc::fbd::FreeBody>) {
        let n = self.n();
        if let Some(b) = b {
            self.0.add_body(&n, b);
        }
    }

    fn view(&mut self, id: &str, title: &str, sketch: ses_calc::sketch::Sketch) {
        let n = self.n();
        self.0.add_view(&n, View { id: id.into(), title: title.into(), sketch });
    }
}

fn pct(r: f64) -> String {
    if r < 1e6 { format!("{:.0}%", r * 100.0) } else { "no capacity".into() }
}

/// "R = 1.0 × 436 + 0.7 × 780 lb" for bearing `end` of combination `c`.
fn sum(r: &RoofResult, c: usize, end: usize) -> String {
    let c = &r.combos[c];
    let terms: Vec<String> = c
        .sets
        .iter()
        .zip(c.k)
        .filter_map(|(s, k)| s.map(|s| (k, [r.sets[s].low, r.sets[s].high][end])))
        .map(|(k, v)| format!("{} × {}", num(k), if v < 0.0 { format!("({v:.1})") } else { format!("{v:.1}") }))
        .collect();
    if terms.is_empty() { "0".into() } else { terms.join(" + ") }
}

pub fn work_of(i: &RoofInput, r: &RoofResult) -> Work {
    let mut w = Pad(Work::default());
    let ends = i.kind.ends();
    let cos = r.cos;
    let edition = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let asce = |loc: &str| format!("{edition} {loc}");

    let own = i.own_now().replaced(&assumed(&RoofInput { own: OwnValues::default(), ..i.clone() }));
    if !own.is_empty() {
        let (title, formula, subst, result) = ses_calc::own::own_step(&own, &i.own.why);
        w.step(&title, &formula, subst, result, &["Engineer"]);
        w.view("frame", "The member and its bearings", describe::frame(i));
    }

    // Geometry.
    let girder = i.kind == RoofKind::Girder;
    w.step(
        "Slope and tributary width",
        if girder { "cosθ = 12 / √(12² + rise²);  T = carried span / 2 + s / 2" } else { "cosθ = 12 / √(12² + rise²);  T = s / 12;  Ls = L / cosθ" },
        if girder {
            format!("cosθ = 12 / √(144 + {}^2);  T = {} / 2 + {} / 24", num(i.slope_in12), num(i.carried_ft), num(i.spacing_in))
        } else {
            format!("cosθ = 12 / √(144 + {}^2);  T = {} / 12;  Ls = {} / {:.4}", num(i.slope_in12), num(i.spacing_in), num(i.span_ft), cos)
        },
        if girder { format!("cosθ = {cos:.4}, T = {} ft", num(r.trib_ft)) } else { format!("cosθ = {cos:.4}, T = {} ft, Ls = {} ft", num(r.trib_ft), num(r.sloped_ft)) },
        &["Statics"],
    );
    w.view("frame", "The member and its bearings", describe::frame(i));

    // Loads by case.
    let plan = if i.dead_on == DeadOn::Slope { i.dead_psf / cos } else { i.dead_psf };
    let mut psf = vec![if i.dead_on == DeadOn::Slope { format!("D = {} psf / {cos:.4} = {} psf on the plan", num(i.dead_psf), num(plan)) } else { format!("D: {} psf on the plan", num(plan)) }];
    if i.overbuild_psf > 0.0 {
        psf.push(format!("overbuild: {} psf", num(i.overbuild_psf)));
    }
    if i.attic_dead_psf > 0.0 {
        psf.push(format!("attic dead: {} psf", num(i.attic_dead_psf)));
    }
    psf.push(format!("L: {} psf", num(i.attic_live())));
    psf.push(format!("S: {} psf balanced", num(i.snow_psf)));
    psf.push(format!("Lr: {} psf", num(i.roof_live_psf)));
    let list = r
        .sets
        .iter()
        .filter(|s| s.case != "D0" && s.case != "W")
        .map(|s| format!("{}{}: {} and {} lb", s.case, if s.name.is_empty() { String::new() } else { format!(" {}", s.name) }, num(s.low), num(s.high)))
        .collect::<Vec<_>>()
        .join(";  ");
    w.step(
        "Reactions by load case",
        "line load = psf × T;  R at each end from ΣM = 0 with the overhangs",
        psf.join(";  "),
        format!("At the {} and the {}, unfactored. {list}", ends[0], ends[1]),
        &[&asce("3.1"), &asce("4.8.2"), &asce("7.4")],
    );
    let dead = r.sets.iter().position(|s| s.case == "D");
    w.body(dead.map(|k| describe::set_body("dead", "Dead load", i, r, k)));
    if dead.is_none() {
        w.view("frame", "The member and its bearings", describe::frame(i));
    }

    if girder {
        let s = r.sets.iter().find(|s| s.case == "D").or(r.sets.first());
        if let Some(s) = s {
            let plf = s.strips.first().map_or(0.0, |t| t.w0);
            w.step(
                "Load from the trusses it carries",
                "w = reaction of the carried trusses per foot + half a space of roof;  R = w L / 2",
                format!("{}: R = {} plf × {} ft / 2", s.case.replace("D0", "D"), num(plf), num(i.span_ft)),
                format!("R = {} lb at each end;  every other case the same way", num(s.low)),
                &["Statics"],
            );
            w.body(dead.map(|k| describe::set_body("dead", "Dead load", i, r, k)));
            if dead.is_none() {
                w.view("frame", "The member and its bearings", describe::frame(i));
            }
        }
    }
    if let Some(k) = describe::uneven(r) {
        let s = &r.sets[k];
        let mut parts = Vec::new();
        if i.has_unbalanced() {
            parts.push(format!("leeward {} psf + {} psf over {} ft from the ridge, windward {} psf", num(i.lee()), num(i.surcharge().0), num(i.surcharge().1), num(i.windward())));
        }
        if i.drift_psf > 0.0 {
            parts.push(if i.step_at == StepAt::Beside {
                format!("drift {} psf at the wall, 0 at {} ft: {} psf on this member {} ft away, on the balanced snow", num(i.drift_psf), num(i.drift_ft), num(beside(i).0), num(i.beside_ft))
            } else {
                format!("drift {} psf falling to 0 over {} ft, on the balanced snow", num(i.drift_psf), num(i.drift_ft))
            });
        }
        if i.sliding_psf > 0.0 {
            parts.push(format!("sliding {} psf over {} ft, on the balanced snow", num(i.sliding_psf), num(i.sliding_ft)));
        }
        if i.ice_psf > 0.0 {
            parts.push(format!("ice {} psf on the overhangs", num(i.ice_psf)));
        }
        w.step(
            "Uneven snow",
            "each arrangement on its own: unbalanced, drift, sliding, eave ice",
            parts.join(";  "),
            format!("largest: {}, {} lb at the {} and {} lb at the {}", s.name, num(s.low), ends[0], num(s.high), ends[1]),
            &[&asce("7.6.1"), &asce("7.7.1"), &asce("7.9")],
        );
        w.body(describe::snow_body(i, r));
    }

    // Down.
    let e = describe::worst_down(i, r);
    let c = r.down[e];
    let down = [r.combos[c].low, r.combos[c].high][e];
    let cite = &r.combos[c].cite;
    w.step(&format!("Largest downward reaction, {}", r.combos[c].name), "R = Σ k·Rcase", format!("R = {}", sum(r, c, e)), format!("R = {} lb;  CD = {}", num(down), num(r.combos[c].cd)), &[cite]).note =
        format!("At the {}. The table lists every ASD combination with every arrangement of the snow and the wind; this one gives the most.", ends[e]);
    w.body(Some(describe::down_body(i, r)));

    if let Some(it) = r.item("Bearing on the plate") {
        w.check("Bearing on the plate", "fc⊥ = R / (b ℓb) ≤ Fc⊥, Cb = 1", format!("fc⊥ = {} lb / ({} in × {} in) = {} psi", num(down), num(r.bearing_b), num(i.seat_in), num(it.demand)), it, &["NDS 2024 3.10.2"]);
        w.view("wall", "At the bearing", describe::wall(i, r));
    }

    // Up.
    let e = describe::worst_up(i, r);
    let c = r.up[e];
    let least = [r.combos[c].low, r.combos[c].high][e];
    w.step(&format!("Net uplift, {}", r.combos[c].name), "R = Σ k·Rcase;  U = -R", format!("R = {}", sum(r, c, e)), format!("R = {} lb;  U = {} lb", num(least), num(r.uplift[e])), &[&r.combos[c].cite]).note = format!(
        "At the {}. {}",
        ends[e],
        if least < 0.0 { "A reaction below zero is uplift. Only the dead load that is sure to be there is counted on." } else { "The reaction is still above zero: dead load holds the member down." }
    );
    w.body(Some(describe::up_body(i, r)));

    if let Some(it) = r.item("Uplift tie") {
        let t = &r.tie;
        let lateral = i.lateral_along_lb > 0.0 || i.lateral_across_lb > 0.0;
        let term = |load: f64, one: f64| format!("{} / ({} × {})", num(load), num(t.each), num(one));
        let mut terms = vec![term(r.uplift[e], t.up)];
        if i.lateral_along_lb > 0.0 {
            terms.push(term(i.lateral_along_lb, t.f1));
        }
        if i.lateral_across_lb > 0.0 {
            terms.push(term(i.lateral_across_lb, t.f2));
        }
        let formula = if lateral { "U / (n·T) + F1 / (n·F1a) + F2 / (n·F2a) ≤ 1" } else { "U / (n·T) ≤ 1" };
        let page = opened::tie_page(i);
        let refs: &[&str] = if lateral { &["Simpson C-C-2026 p. 289", page] } else { &[page] };
        w.check("Uplift tie", formula, terms.join(" + "), it, refs);
        if let Some(s) = w.0.steps.last_mut() {
            s.note = format!("({}) {} on each member: {} to the member, {} to the wall. T is the maker's 160 column, already raised for wind.", num(t.each), t.model, t.member_fasteners, t.wall_fasteners);
        }
        w.view("wall", "At the bearing", describe::wall(i, r));
    }

    rafter_steps(&mut w, i, r);

    if let Some(k) = &r.ridge {
        w.step(
            "Ridge beam load",
            "w = top reaction of a rafter / spacing, from each side",
            format!("top reactions × {} / {} in: D = {} plf;  L = {} plf;  S = {} plf ({});  Lr = {} plf", num(12.0 * k.sides), num(i.spacing_in), num(k.w[0]), num(k.w[1]), num(k.w[2]), k.snow_name, num(k.w[3])),
            format!("{}: w = {} plf with {} plf of its own weight;  wind lifts {} plf (strength level)", k.combo, num(k.w_total), num(k.weight_plf), num(k.w_up)),
            &["Statics"],
        );
        w.body(describe::ridge_body(r, "ridge"));
        let each: Vec<String> = k.items.iter().map(|x| format!("{} {}", x.name.to_lowercase(), pct(x.ratio))).collect();
        let it = r.item("Ridge beam").cloned().unwrap_or_else(|| k.items[0].clone());
        w.check("Ridge beam", "M = w L² / 8, then every check of the wood beam sheet;  the lightest section that passes", format!("{}: M = {} × {}^2 / 8 = {} lb·ft;  {}", k.label, num(k.w_total), num(k.span_ft), num(k.m), each.join(", ")), &it, &["NDS 2024 3.3", "NDS 2024 3.4", "NDS 2024 3.5", "NDS 2024 3.10"]);
        w.body(describe::ridge_body(r, "ridge"));
    }

    if let Some(k) = &r.ledger {
        let y = &k.modes;
        let modes: Vec<String> = y.modes.iter().map(|(n, z)| format!("{n} {}", num(*z))).collect();
        w.step(
            "Ledger nail value",
            "Z = min(Im, Is, II, IIIm, IIIs, IV)",
            format!("{}: D = {} in;  ℓs = {} in ledger;  ℓm = {} in stud, past the sheathing;  modes {}", k.nail, num(y.d), num(y.ls), num(y.lm), modes.join(", ")),
            format!("Z = {} lb (mode {}){}", num(y.z), y.governs, if (k.z - y.z).abs() > 1e-9 { format!(";  {} lb used, set by the engineer", num(k.z)) } else { String::new() }),
            &["NDS 2024 12.3", "NDS 2024 Table 12.3.1A"],
        );
        let sketch = || describe::ledger(r).unwrap_or_default();
        w.view("ledger", "Ledger at one stud", sketch());
        for (name, load) in [("Ledger nails, down", k.down), ("Ledger nails, uplift", k.up)] {
            if let Some(it) = r.item(name) {
                let cd = it.capacity / (k.per_stud * k.z);
                w.check(name, "P = R·ss / s ≤ n·Z·CD", format!("{} lb at each stud;  {} × {} × {} = {} lb", num(load), num(k.per_stud), num(k.z), num(cd), num(it.capacity)), it, &["NDS 2024 Table 11.3.1", "NDS 2024 Table 2.3.2"]);
                w.view("ledger", "Ledger at one stud", sketch());
            }
        }
        let (formula, subst) = if i.by_maker {
            ("d ≥ the jack truss's heel", format!("heel = {} in", num(k.need)))
        } else {
            ("d ≥ the jack's plumb cut = djack / cosθ", format!("cut = {} / {cos:.4} = {} in", num(ses_wood::SawnSection::from_nominal(i.nominal).d), num(k.need)))
        };
        match r.item("Ledger depth") {
            Some(it) => w.check("Ledger depth", formula, subst, it, &["Detail"]),
            None => {
                w.step("Ledger depth", formula, subst, format!("{}: d = {} in", k.nominal, num(k.d)), &["Detail"]);
            }
        }
        w.view("ledger", "Ledger at one stud", sketch());
    }

    let mut out = w.0;
    out.key = key(i, r);
    for (starts, mut t) in opened::tables(i, r) {
        t.steps = out.steps.iter().enumerate().filter(|(_, s)| s.title.starts_with(starts)).map(|(k, s)| s.number(k)).collect();
        if !t.steps.is_empty() {
            out.tables.push(t);
        }
    }
    out.basis = opened::basis(i);
    out.checks = opened::checks(i, r);
    out.passes_on = Some(opened::passes_on(i, r));
    out.diagram = Some(describe::down_body(i, r).view());
    out.second = opened::second(i, r);
    out
}

fn rafter_steps(w: &mut Pad, i: &RoofInput, r: &RoofResult) {
    let Some(k) = &r.rafter else { return };
    let section = || describe::section(i);
    const PIC: (&str, &str) = ("section", "Rafter at the birdsmouth");
    if let Some(it) = r.item("Rafter bending") {
        w.check(
            "Rafter bending",
            "fb = M / S ≤ Fb′ = Fb CD CF Cr, CL = 1 (sheathing holds the top edge)",
            format!("fb = {} × 12 / {} = {} psi;  Fb′ = {} × {} × {} × {} = {} psi", num(k.m), num(k.s), num(it.demand), num(k.fb), num(k.m_cd), num(k.cf), num(k.cr), num(k.fb_adj)),
            it,
            &["NDS 2024 3.3", "NDS 2024 4.3.6", "NDS 2024 4.3.9", "NDS 2024 Table 2.3.2"],
        );
        w.body(describe::bending_body(i, r));
    }
    if let Some(it) = r.item("Birdsmouth depth") {
        w.check("Birdsmouth depth", "seat × sinθ ≤ d / 4", format!("{} in × √(1 - {:.4}^2) = {} in;  {} / 4 = {} in", num(i.cut_in), r.cos, num(k.notch), num(k.d), num(it.capacity)), it, &["NDS 2024 4.4.3"]);
        w.view(PIC.0, PIC.1, section());
    }
    if let Some(it) = r.item("Shear at the birdsmouth") {
        w.check(
            "Shear at the birdsmouth",
            "V ≤ (2/3) Fv′ b dn (dn / d)²",
            format!("dn = {} - {} = {:.3} in;  2 / 3 × {} × {} × {} × {:.3} × ({:.3} / {})^2 = {} lb", num(k.d), num(k.notch), k.dn, num(k.fv), num(k.v_low_cd), num(k.b), k.dn, k.dn, num(k.d), num(it.capacity)),
            it,
            &["NDS 2024 3.4.3.2", "NDS 2024 Eq. 3.4-3"],
        );
        w.view(PIC.0, PIC.1, section());
    }
    if let Some(it) = r.item("Shear at the top") {
        w.check("Shear at the top", "V ≤ (2/3) Fv′ b d", format!("2 / 3 × {} × {} × {} × {} = {} lb", num(k.fv), num(k.v_high_cd), num(k.b), num(k.d), num(it.capacity)), it, &["NDS 2024 3.4.2"]);
        w.body(describe::bending_body(i, r));
    }
    if let Some(it) = r.item("Rafter tail") {
        w.check("Rafter tail", "fb = M / (b·dn² / 6) ≤ Fb′", format!("fb = {} × 12 / ({} × {:.3}^2 / 6) = {} psi;  Fb′ = {} × {} × {} × {} = {} psi", num(k.m_tail), num(k.b), k.dn, num(it.demand), num(k.fb), num(k.m_tail_cd), num(k.cf), num(k.cr), num(it.capacity)), it, &["NDS 2024 3.3", "NDS 2024 4.4.3"]);
        w.view(PIC.0, PIC.1, section());
    }
    if let (Some(a), Some(b)) = (r.item("Rafter live deflection"), r.item("Rafter total deflection")) {
        for (it, n, name) in [(a, i.live_limit, "Rafter live deflection"), (b, i.total_limit, "Rafter total deflection")] {
            w.check(name, "Δ from the moment diagram, square to the rafter;  limit = Ls / n", format!("EI = {} × {} lb·in²;  limit = {} × 12 / {} = {} in;  Δ = {} in", num(k.e), num(k.i), num(r.sloped_ft), num(n), num(it.capacity), num(it.demand)), it, &["NDS 2024 3.5", "IBC 2024 Table 1604.3"]);
            w.body(describe::bending_body(i, r));
        }
    }
    if let Some(it) = r.item("Rafter bending in uplift") {
        w.check(
            "Rafter bending in uplift",
            "M = w·Ls² / 8;  RB = √(ℓe·d / b²);  FbE = 1.20·Emin / RB²;  fb = M / S ≤ Fb*·CL",
            format!("ℓu = {} ft;  ℓe = {} in;  RB = {};  FbE = {} psi;  Fb* = {} psi;  CL = {:.3};  fb = {} × 12 / {} = {} psi;  Fb′ = {} × {:.3} = {} psi", num(k.lu_up_ft), num(k.le_in), num(k.rb), num(k.fbe), num(k.fb_star_up), k.cl, num(k.m_up), num(k.s), num(it.demand), num(k.fb_star_up), k.cl, num(it.capacity)),
            it,
            &["NDS 2024 3.3.3", "NDS 2024 Eq. 3.3-5", "NDS 2024 Eq. 3.3-6"],
        );
        w.body(Some(describe::up_body(i, r)));
    }
    if let Some(it) = r.item("Slenderness in uplift") {
        w.check("Slenderness in uplift", "RB ≤ 50", format!("RB = {}", num(k.rb)), it, &["NDS 2024 3.3.3"]);
        w.view(PIC.0, PIC.1, section());
    }
    if let (Some(h), Some(a), Some(b)) = (&r.hanger, r.item("Hanger, down"), r.item("Hanger, uplift")) {
        let what = if h.face_fasteners.is_empty() { h.model.clone() } else { format!("{}, {} in the {} and {} in the rafter", h.model, h.face_fasteners, i.kind.ends()[1], h.rafter_fasteners) };
        w.check("Hanger, down", "top reaction ≤ the maker's load at the duration of the combination", format!("{what};  {} lb at CD = {}", num(h.down), num(h.cd)), a, &["Simpson C-C-2026 p. 126"]);
        w.body(Some(describe::combo_body("top", "Top end down", i, r, r.down[1])));
        w.check("Hanger, uplift", "top uplift ≤ the maker's 160 column", format!("{};  {} lb", h.model, num(h.up)), b, &["Simpson C-C-2026 p. 126"]);
        w.body(Some(describe::up_body(i, r)));
    }
}

/// What goes on the drawings and to the truss maker, for the one page.
fn key(i: &RoofInput, r: &RoofResult) -> Vec<(String, String)> {
    let ends = i.kind.ends();
    let mut out = vec![("Member".to_string(), r.label.clone())];
    for (k, name) in ends.iter().enumerate() {
        let c = &r.combos[r.down[k]];
        out.push((format!("Down at the {name} (ASD)"), format!("{} lb, {}", num([c.low, c.high][k]), c.name)));
    }
    out.push(("Net uplift (ASD)".into(), format!("{} lb at the {}, {} lb at the {}", num(r.uplift[0]), ends[0], num(r.uplift[1]), ends[1])));
    out.push(("Tie".into(), format!("({}) {}: {} lb each", num(r.tie.each), r.tie.model, num(r.tie.up))));
    if let Some(h) = &r.hanger {
        out.push((format!("Hanger at the {}", ends[1]), h.model.clone()));
    }
    if let Some(k) = &r.ridge {
        out.push(("Ridge beam".into(), format!("{}, {} ft", k.label, num(k.span_ft))));
    }
    if let Some(k) = &r.ledger {
        out.push(("Ledger".into(), format!("{} with ({}) {} in each stud at {} in", k.nominal, num(k.per_stud), k.nail, num(i.stud_spacing_in))));
    }
    if i.kind.is_truss() {
        out.push((
            "Loads for the truss maker".into(),
            {
                let corner = i.wind_corner().map_or(String::new(), |(a, b)| format!("; at corners {} and {}", num(a), num(b)));
                format!("roof D {} psf, Lr {}, attic D {} and L {}, wind up {} and {} on overhangs{corner} (strength)", num(i.dead_psf), num(i.roof_live_psf), num(i.attic_dead_psf), num(i.attic_live()), num(i.wind_up()), num(i.wind_overhang()))
            },
        ));
        let mut snow = vec![format!("{} psf balanced", num(i.snow_psf))];
        if i.has_unbalanced() {
            snow.push(format!("unbalanced {} windward, {} + {} over {} ft leeward", num(i.windward()), num(i.lee()), num(i.surcharge().0), num(i.surcharge().1)));
        }
        match i.step_at {
            StepAt::None => {}
            StepAt::Beside => snow.push(format!("drift {} along the member", num(beside(i).0))),
            _ if i.drift_psf > 0.0 => snow.push(format!("drift {} to 0 over {} ft", num(i.drift_psf), num(i.drift_ft))),
            _ => {}
        }
        out.push(("Snow for the truss maker".into(), snow.join("; ")));
    }
    out
}
