//! The footing's worked steps: each check of [`super::check_footing`] with
//! its equation, the numbers in it and the answer.

use ses_calc::own::Replaced;

use super::*;

pub(super) fn n0(x: f64) -> String {
    let r = x.round() as i64;
    let s = r.abs().to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if r < 0 { format!("-{out}") } else { out }
}

fn by_case(x: &ByCase, unit: &str) -> String {
    let v: Vec<String> = CASES.iter().zip(x).filter(|(_, v)| **v != 0.0).map(|(c, v)| format!("{c} {} {unit}", n0(*v))).collect();
    if v.is_empty() { "none".into() } else { v.join(", ") }
}

fn chk(it: &FootingItem, text: String) -> Option<Check> {
    Some(Check { ok: it.ratio <= 1.0, text, ratio: Some(it.ratio) })
}

fn pct(it: &FootingItem) -> String {
    if it.ratio >= NO_CAPACITY { "no capacity".into() } else { format!("{:.0}% used", it.ratio * 100.0) }
}

struct Steps(Vec<Step>);

impl Steps {
    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, title: &str, refs: Vec<CodeRef>, formula: &str, subst: String, result: String, check: Option<Check>, note: &str) {
        let n = (self.0.len() + 1).to_string();
        self.0.push(Step { n, title: title.into(), refs, formula: formula.into(), subst, result, check, note: note.into() });
    }
}

pub(super) fn steps(i: &FootingInput, r: &FootingResult, own: &[Replaced]) -> Vec<Step> {
    let b = Basis::of(i);
    let spot = i.spot();
    let (w, l) = (i.width_ft, i.strip_ft());
    let per = if spot { "" } else { " per ft of wall" };
    let ld = &r.loads;
    let mut out = Steps(Vec::new());

    out.add(
        "Footing and its steel",
        vec![ibc("1809.4", "Depth and width of footings"), aci("Table 20.5.1.3.1", "Specified concrete cover")],
        "A = B·L",
        format!("A = {} ft × {} ft", trim(w), trim(l)),
        format!("A = {:.3} ft²", w * l),
        None,
        &format!("{}. f′c = {} psi, fy = {} psi, {} in of cover.", r.label, n0(i.fc), n0(i.fy), trim(b.cover)),
    );
    if !own.is_empty() {
        let (title, formula, was, now) = ses_calc::own::own_step(own, &i.own.why);
        out.add(&title, vec![], &formula, was, now, None, "The steps below work with these.");
    }
    let mut result = format!("shear: {};  moment: {}", by_case(&ld.v, "lb"), by_case(&ld.m, "ft·lb"));
    if !spot {
        result = format!("{result};  point load: {}", by_case(&ld.point, "lb"));
    }
    out.add(
        "Loads by case",
        vec![asce("2.4.1", "Allowable stress combinations"), asce("2.3.1", "Strength combinations")],
        "P = force flow + Σ psf × tributary area + Σ line loads + Σ point loads",
        format!("P{per}: {}", by_case(&ld.p, "lb")),
        result,
        None,
        "Unfactored. Each check runs every row of the project's ASCE 7: 2.4.1 and 2.4.5 on the soil, 2.3.1 and 2.3.6 on the concrete.",
    );
    let self_lb = ld.footing_lb + ld.stem_lb + ld.soil_lb;
    out.add(
        "Weight of the footing and the soil on it",
        vec![asce("3.1", "Dead loads")],
        "Wf = A·t·γc;  W = Wf + Wstem + Wsoil",
        format!(
            "Wf = {:.3} ft² × {:.4} ft × {} pcf;  W = {:.1} lb + {:.1} lb + {:.1} lb",
            w * l, i.thickness_in / 12.0, trim(b.gamma_c), ld.footing_lb, ld.stem_lb, ld.soil_lb
        ),
        format!("Wf = {:.1} lb;  W = {:.1} lb", ld.footing_lb, self_lb),
        None,
        &format!("The stem or pedestal is {} ft high. Soil fills from the footing's top to grade at {} pcf.", trim(i.stem_ft), trim(b.gamma_s)),
    );

    bearing(&mut out, i, r, &b);
    stability(&mut out, i, r, &b);
    strength(&mut out, i, r, &b);
    detail(&mut out, i, r, &b);
    if let Some(g) = &r.grade {
        grade(&mut out, i, r, g);
    }
    out.0
}

fn bearing(out: &mut Steps, i: &FootingInput, r: &FootingResult, b: &Basis) {
    let it = r.item("Bearing").expect("an item");
    let Some(s) = r.service_row("Bearing").or(r.service.first()) else { return };
    let (w, l) = (i.width_ft, i.strip_ft());
    let e = s.e_ft.abs();
    let dug = b.gamma_s * i.depth_in / 12.0;
    let (formula, mut subst) = if s.contact_ft <= 0.0 {
        ("e = M/N ≥ B/2", format!("e = {:.1} ft·lb / {:.1} lb", s.m.abs(), s.n))
    } else if e <= w / 6.0 {
        (
            "e = M/N ≤ B/6;  q = N/(B·L)·(1 + 6e/B)",
            format!("e = {:.1} ft·lb / {:.1} lb;  q = {:.1} lb / ({} ft × {} ft) × (1 + 6 × {:.4} ft / {} ft)", s.m.abs(), s.n, s.n, trim(w), trim(l), e, trim(w)),
        )
    } else {
        (
            "e = M/N > B/6;  q = 2N/(3L(B/2 − e))",
            format!("e = {:.1} ft·lb / {:.1} lb;  q = 2 × {:.1} lb / (3 × {} ft × ({} ft / 2 − {:.4} ft))", s.m.abs(), s.n, s.n, trim(l), trim(w), e),
        )
    };
    let mut formula = formula.to_string();
    let mut result = format!("e = {:.4} ft;  q = {}", e, if s.contact_ft > 0.0 { format!("{:.1} psf", s.q_max) } else { "none: the load is off the footing".into() });
    if i.net && s.contact_ft > 0.0 {
        formula.push_str(";  qnet = q − γs·D");
        subst.push_str(&format!(";  qnet = {:.1} psf − {} pcf × {:.3} ft", s.q_max, trim(b.gamma_s), i.depth_in / 12.0));
        result.push_str(&format!(";  qnet = {:.1} psf", (s.q_max - dug).max(0.0)));
    }
    out.add(
        "Soil bearing",
        vec![asce("2.4.1", "Allowable stress combinations"), aci("13.3.1.1", "Base area from unfactored loads"), ibc("1806.2", "Presumptive load-bearing values")],
        &formula,
        subst,
        result,
        chk(it, format!("{} ≤ {} psf", if it.ratio >= NO_CAPACITY { "off the footing".to_string() } else { n0(it.demand) }, n0(it.capacity))),
        &format!("{}. N is every load on the soil, the footing's own weight and the soil on it too.", s.name),
    );
}

fn stability(out: &mut Steps, i: &FootingInput, r: &FootingResult, b: &Basis) {
    let fs = if b.stability == 1.0 { String::new() } else { format!(" × {}", trim(b.stability)) };
    let it = r.item("Uplift").expect("an item");
    if it.demand > 0.0 && let Some(s) = r.service_row("Uplift") {
        out.add(
            "Uplift",
            vec![asce("2.4.1", "Allowable stress combinations")],
            "T ≤ (dead load factor) × ΣD",
            format!("T = {} lb;  dead load held = {} lb", n0(it.demand), n0(it.capacity)),
            format!("net on the soil {} lb", n0(s.n)),
            chk(it, format!("{} ≤ {} lb", n0(it.demand), n0(it.capacity))),
            &format!("{}{fs}. The 0.6 on dead load is the safety margin; the post, its base and the anchor bolt must carry T down to the footing.", s.name),
        );
    }
    let it = r.item("Overturning").expect("an item");
    if it.demand > 0.0 && let Some(s) = r.service_row("Overturning") {
        let half = i.width_ft / 2.0;
        let up = s.uplift / b.stability;
        out.add(
            "Overturning",
            vec![asce("2.4.1", "Allowable stress combinations")],
            "Mo = M + T·B/2;  Mr = (N + T)·B/2",
            format!(
                "Mo = {}({:.1} ft·lb + {:.1} lb × {:.3} ft);  Mr = {:.1} lb × {:.3} ft",
                if b.stability == 1.0 { String::new() } else { format!("{} × ", trim(b.stability)) },
                s.m.abs(), up, half, s.n + up, half
            ),
            format!("Mo = {:.1} ft·lb;  Mr = {:.1} ft·lb", s.over, s.resist),
            chk(it, format!("{} ≤ {} ft·lb", n0(s.over), n0(s.resist))),
            &format!("{}, about the edge the load tips toward. M is at the underside of the footing: moment + shear × its height + load × its offset.", s.name),
        );
    }
    let it = r.item("Sliding").expect("an item");
    if it.demand > 0.0 && let Some(s) = r.service_row("Sliding") {
        let passive = s.slide_hold - b.mu * s.n.max(0.0);
        out.add(
            "Sliding",
            vec![ibc("Table 1806.2", "Presumptive load-bearing values")],
            "V ≤ μ·N + qlat·(D² − (D − t)²)/2·L",
            format!("R = {} × {:.1} lb + {:.1} lb", trim(b.mu), s.n.max(0.0), passive),
            format!("R = {:.1} lb", s.slide_hold),
            chk(it, format!("{} ≤ {} lb", n0(s.slide), n0(s.slide_hold))),
            &format!("{}. Side soil counts on the footing's face only, not on the stem.", s.name),
        );
    }
}

fn strength(out: &mut Steps, i: &FootingInput, r: &FootingResult, b: &Basis) {
    let Some(g) = r.strength_row("Bending") else { return };
    let (w, l) = (i.width_ft, i.strip_ft());
    let per = if i.spot() { "" } else { ", per ft of wall" };
    let area = w * l;
    let q = g.n / area;
    out.add(
        "Factored load and net soil pressure",
        vec![asce("2.3.1", "Strength combinations"), aci("13.2.6.1", "Design for factored loads and induced reactions")],
        "qu = N/(B·L);  qnet = qu − w",
        format!("qu = {:.1} lb / {:.3} ft²;  qnet = {:.1} psf − {:.1} psf", g.n, area, q, g.w_psf),
        format!("qu = {:.1} psf;  qnet = {:.1} psf", q, q - g.w_psf),
        None,
        &format!(
            "{}. w is the footing and the soil on it: they press on the ground right below and bend nothing.{}",
            g.name,
            if g.m.abs() > 1.0 { format!(" With M = {} ft·lb the pressure runs from {} to {} psf edge to edge.", n0(g.m), n0(g.q_left), n0(g.q_right)) } else { String::new() }
        ),
    );
    let mut dirs = vec![(&r.across, if i.spot() { "Bending across B" } else { "Bending across the footing" }, "B")];
    if let Some(a) = &r.along {
        dirs.push((a, "Bending along L", "L"));
    }
    if let Some((d, ..)) = dirs.iter().find(|(d, ..)| d.as_in2 > 0.0) {
        out.add(
            "Development of the bars",
            if i.hooked {
                vec![aci("25.4.3.1", "Development length of a standard hook")]
            } else {
                vec![aci("25.4.2.4", "Development length"), aci("Table 25.4.2.5", "Modification factors for development")]
            },
            if i.hooked { "ℓdh = fy·ψr·ψo·ψc/(55λ√f′c)·db^1.5 ≥ 8db, 6 in;  room = ℓ − cover" } else { "ℓd = (3/40)(fy/λ√f′c)·ψs/((cb/db) ≤ 2.5)·db ≥ 12 in;  room = ℓ − cover" },
            match (bar_terms(i), i.own.ld_in) {
                (Some((psi_s, k)), None) => format!(
                    "ℓd = 3 / 40 × {} / {:.3} × {} / {} × {} in;  room = {:.3} in − {} in",
                    trim(i.fy), b.lambda * i.fc.sqrt(), trim(psi_s), trim(k), trim(i.bar.dia()), d.short_ft * 12.0, trim(b.cover)
                ),
                _ => format!("room = {:.3} in − {} in", d.short_ft * 12.0, trim(b.cover)),
            },
            if i.hooked || i.own.ld_in.is_some() || d.ld_in <= 12.0 + 1e-9 {
                format!("room = {:.3} in;  needed {:.1} in for {}", d.short_ft * 12.0 - b.cover, d.ld_in, i.bar.label())
            } else {
                format!("ℓd = {:.2} in for {};  room = {:.3} in", d.ld_in, i.bar.label(), d.short_ft * 12.0 - b.cover)
            },
            None,
            if d.room_in >= d.ld_in {
                "The bars reach yield at the critical section."
            } else if d.fs > 0.0 {
                "The bars reach part of their yield at the critical section, in step with the room they have."
            } else {
                "The bars cannot reach their strength where the footing bends, so bending is checked as plain concrete. They still hold a crack together."
            },
        );
    }
    for (d, title, side) in &dirs {
        let (mu, combo, how) = if *side == "B" {
            let g = worst_by(&r.strength, |x| x.mu_b);
            (g.mu_b, &g.name, across(i, g))
        } else {
            let g = worst_by(&r.strength, |x| x.mu_l);
            let net = g.n / area - g.w_psf;
            (g.mu_l, &g.name, (net > 0.0).then(|| ("Mu = qnet·B·ℓ²/2", format!("Mu = {:.2} psf × {} ft × ({:.4} ft)² / 2", net, trim(w), d.ell_ft))))
        };
        let ratio = ratio_of(mu, d.phi_mn);
        let hp = (i.thickness_in - b.h_loss).max(0.0);
        let root = b.lambda * i.fc.sqrt();
        let (formula, subst, result, refs) = if d.reinforced {
            let a = d.as_in2 * d.fs / (0.85 * i.fc * d.b_in);
            (
                "a = As·fs/(0.85f′c·b);  φMn = φ·As·fs·(d − a/2)",
                format!(
                    "a = {:.3} in² × {:.0} psi / (0.85 × {} psi × {} in);  φMn = {:.3} × {:.3} in² × {:.0} psi × ({:.3} in − {:.4} in / 2)",
                    d.as_in2, d.fs, n0(i.fc), trim(d.b_in), d.phi, d.as_in2, d.fs, d.d_in, a
                ),
                format!("a = {:.4} in;  φMn = {} ft·lb", a, n0(d.phi_mn)),
                vec![aci("Table 13.2.7.1", "Location of the critical section"), aci("22.2", "Flexural strength"), aci("Table 21.2.2", "Strength reduction factor")],
            )
        } else {
            (
                "φMn = φ·5λ√f′c·b·(t − 2 in)²/6",
                format!("φMn = {} × 5 × {:.3} psi × {} in × ({} in)² / 6", trim(b.phi_p), root, trim(d.b_in), trim(hp)),
                format!("φMn = {} ft·lb", n0(d.phi_mn)),
                vec![aci("Table 13.2.7.1", "Location of the critical section"), aci("14.5.2.1", "Flexural strength of plain concrete"), aci("14.5.1.7", "Thickness where cast against soil")],
            )
        };
        let why = if d.reinforced {
            "Reinforced concrete.".to_string()
        } else if d.why.is_empty() {
            "Plain concrete, the stronger of the two.".to_string()
        } else {
            format!("Plain concrete: {}.", d.why)
        };
        let (formula, subst, result) = match how {
            Some((f, x)) => (format!("{f};  {formula}"), format!("{x};  {subst}"), format!("Mu = {mu:.1} ft·lb;  {result}")),
            None => (formula.to_string(), subst, result),
        };
        out.add(
            title,
            refs,
            &formula,
            subst,
            result,
            Some(Check { ok: ratio <= 1.0, text: format!("Mu = {} ≤ {} ft·lb", n0(mu), n0(d.phi_mn)), ratio: Some(ratio) }),
            &format!("{combo}{per}. Mu is the net pressure on the {:.3} ft past the critical section, times its arm. {why}", d.ell_ft),
        );
    }
    let it = r.item("Bending, top").expect("an item");
    if it.demand > 0.0 {
        out.add(
            "Bending with tension in the top",
            vec![aci("14.5.2.1", "Flexural strength of plain concrete")],
            "Mu = (w − q)·b·ℓ²/2 where the soil lets go;  φMn = φ·5λ√f′c·b·(t − 2 in)²/6",
            format!("Mu = {} ft·lb;  φMn = {} ft·lb", n0(it.demand), n0(it.capacity)),
            pct(it),
            chk(it, format!("{} ≤ {} ft·lb", n0(it.demand), n0(it.capacity))),
            &format!("{}. The footing and its soil hang from the support. There are no top bars, so plain concrete carries it.", it.combo),
        );
    }
    shear(out, i, r, b);
}

/// ψs, and cb/db as the straight bar's length uses it.
fn bar_terms(i: &FootingInput) -> Option<(f64, f64)> {
    if i.hooked {
        return None;
    }
    let psi_s = if i.bar.number() <= 6 { 0.8 } else { 1.0 };
    let db = i.bar.dia();
    // The length is (3/40)(fy/λ√f′c) ψs/k db: read k back from it.
    let ld = development(i);
    let k = 3.0 / 40.0 * i.fy / (Basis::of(i).lambda * i.fc.sqrt()) * psi_s / ld * db;
    (ld > 12.0 + 1e-9).then_some((psi_s, (k * 1000.0).round() / 1000.0))
}

/// The moment across B in one line, where the soil holds the whole
/// cantilever: straight pressure, `qe` at the edge and `qs` at the section.
fn across(i: &FootingInput, g: &StrengthRow) -> Option<(&'static str, String)> {
    let (b, l) = (i.width_ft, i.strip_ft());
    let half = critical_support(i).0 / 24.0;
    let side = |s: f64, edge: f64, far: f64| {
        let ell = b / 2.0 - s * i.offset_in / 12.0 - half;
        let at = edge + (far - edge) / b * ell;
        (l * ell * ell * (edge / 3.0 + at / 6.0 - g.w_psf / 2.0), ell, edge, at)
    };
    let (x, y) = (side(1.0, g.q_right, g.q_left), side(-1.0, g.q_left, g.q_right));
    let (mu, ell, edge, at) = if x.0 >= y.0 { x } else { y };
    if edge < 0.0 || at < 0.0 || (mu - g.mu_b).abs() > 1e-6 * g.mu_b.max(1.0) {
        return None;
    }
    if (edge - at).abs() < 1e-6 {
        return Some(("Mu = qnet·L·ℓ²/2", format!("Mu = {:.2} psf × {} ft × ({:.4} ft)² / 2", edge - g.w_psf, trim(l), ell)));
    }
    Some((
        "Mu = L·ℓ²·(qe/3 + qs/6 − w/2)",
        format!("Mu = {} ft × ({:.4} ft)² × ({:.2} psf / 3 + {:.2} psf / 6 − {:.2} psf / 2)", trim(l), ell, edge, at, g.w_psf),
    ))
}

fn worst_by(rows: &[StrengthRow], f: impl Fn(&StrengthRow) -> f64) -> &StrengthRow {
    rows.iter().reduce(|a, b| if f(b) > f(a) + 1e-9 { b } else { a }).expect("a strength row")
}

fn shear(out: &mut Steps, i: &FootingInput, r: &FootingResult, b: &Basis) {
    let it = r.item("One-way shear").expect("an item");
    // The direction that governs: its strength is the one on the item.
    let d = match &r.along {
        Some(a) if (a.phi_vn - it.capacity).abs() < 1e-6 && (r.across.phi_vn - it.capacity).abs() >= 1e-6 => a,
        _ => &r.across,
    };
    let root = b.lambda * i.fc.sqrt();
    let (formula, subst, refs) = if d.reinforced {
        let rho = d.as_in2 / (d.b_in * d.d_in);
        let k = (8.0 * b.lambda_s * rho.cbrt()).min(5.0);
        (
            "φVc = φ·8λs·λ·ρw^(1/3)·√f′c·b·d,  8λs·ρw^(1/3) ≤ 5",
            format!("φVc = {} × {:.4} × {:.3} psi × {} in × {:.3} in", trim(b.phi_v), k, root, trim(d.b_in), d.dv_in),
            vec![aci("13.2.7.2", "Critical section for shear"), aci("Table 22.5.5.1", "Vc for nonprestressed members"), aci("13.2.6.2", "Size effect in shallow foundations")],
        )
    } else {
        (
            "φVn = φ·(4/3)·λ√f′c·b·(t − 2 in)",
            format!("φVn = {} × 4 / 3 × {:.3} psi × {} in × {} in", trim(b.phi_p), root, trim(d.b_in), trim(d.dv_in)),
            vec![aci("Table 14.5.5.1", "Shear strength of plain concrete"), aci("14.4.3.2", "Critical sections in plain footings")],
        )
    };
    let name = if d.reinforced { "φVc" } else { "φVn" };
    out.add(
        "One-way shear",
        refs,
        formula,
        subst,
        format!("{name} = {} lb", n0(d.phi_vn)),
        chk(it, format!("Vu = {} ≤ {} lb", n0(it.demand), n0(it.capacity))),
        &format!(
            "{}. Cut {:.2} in from the critical section for bending; the cantilever is {:.2} in{}.",
            it.combo,
            d.dv_in,
            d.ell_ft * 12.0,
            if d.dv_in >= d.ell_ft * 12.0 { ", so the cut is off the footing and nothing shears" } else { "" }
        ),
    );
    if let Some(p) = r.punching.as_ref().filter(|p| p.applies) {
        let it = r.item("Two-way shear").expect("an item");
        let g = worst_by(&r.strength, |x| x.vu_2_psi);
        let k = if p.reinforced { p.phi_vc_psi / (b.phi_v * b.lambda_s * root) } else { p.phi_vc_psi / (b.phi_p * root) };
        out.add(
            "Two-way shear",
            vec![
                if p.reinforced { aci("Table 22.6.5.2", "vc for two-way members") } else { aci("Table 14.5.5.1", "Shear strength of plain concrete") },
                aci("8.4.4.2", "Moment transferred by eccentric shear"),
            ],
            if p.reinforced {
                "Vu = qnet·(B·L − c1·c2);  bo = 2(c1 + c2);  φvc = φ·min(4, 2 + 4/β, 2 + αs·d/bo)·λs·λ√f′c;  vu = Vu/(bo·d) + γv·M·(c1/2)/Jc"
            } else {
                "Vu = qnet·(B·L − c1·c2);  bo = 2(c1 + c2);  φvn = φ·(4/3 + 8/3β ≤ 8/3)·λ√f′c;  vu = Vu/(bo·h) + γv·M·(c1/2)/Jc"
            },
            format!(
                "Vu = {:.2} psf × ({:.3} ft² − {:.4} ft²);  bo = 2 × ({:.3} in + {:.3} in);  φv = {} × {:.4} × {:.3} psi;  vu = {:.1} lb / ({:.3} in × {:.3} in) + {:.4} × {:.1} in·lb × {:.4} in / {:.1} in⁴",
                g.n / (i.width_ft * i.strip_ft()) - g.w_psf, i.width_ft * i.strip_ft(), p.c1 * p.c2 / 144.0, p.c1, p.c2, trim(if p.reinforced { b.phi_v * b.lambda_s } else { b.phi_p }), k, root, g.vu_2, p.bo, p.d_in, p.gamma_v, g.m_2 * 12.0, p.c1 / 2.0, p.jc
            ),
            format!("Vu = {:.1} lb;  bo = {:.3} in;  φv = {:.1} psi;  vu = {:.2} psi", g.vu_2, p.bo, p.phi_vc_psi, g.vu_2_psi),
            chk(it, format!("{:.1} ≤ {:.1} psi", it.demand, it.capacity)),
            &format!("{}. The support pushes a pyramid through the footing; soil under the pyramid does not count in Vu.", g.name),
        );
    }
}

fn detail(out: &mut Steps, i: &FootingInput, r: &FootingResult, b: &Basis) {
    let it = r.item("Bearing on concrete").expect("an item");
    let (a1, a2) = bearing_areas(i);
    out.add(
        "Support bearing on the footing",
        vec![aci("22.8.3.2", "Design bearing strength"), aci("Table 21.2.1", "Strength reduction factors")],
        "φBn = φ·0.85f′c·A1·(√(A2/A1) ≤ 2)",
        format!("φBn = {} × 0.85 × {} psi × {:.2} in² × {:.4}", trim(b.phi_b), n0(i.fc), a1, (a2 / a1).sqrt().min(2.0)),
        format!("φBn = {} lb", n0(it.capacity)),
        chk(it, format!("Pu = {} ≤ {} lb", n0(it.demand), n0(it.capacity))),
        &format!("{}. A2 = {} in²: the load spreads 2 to 1 through the footing until it meets an edge.", it.combo, n0(a2)),
    );
    let it = r.item("Thickness and steel").expect("an item");
    let spot = i.spot();
    let mut subst = format!("least thickness {} in, plain;  least d = {} in, bars", trim(b.t_min), trim(b.d_min));
    if !spot {
        subst = format!("As,min = {} × {} in × {} in", trim(b.rho_long), trim(i.width_ft * 12.0), trim(i.thickness_in));
    }
    out.add(
        "Thickness and steel",
        if spot {
            vec![aci("14.3.2.1", "Least thickness of plain footings"), aci("13.3.1.2", "Overall depth for bottom reinforcement"), aci("7.6.1.1", "Minimum flexural reinforcement")]
        } else {
            vec![aci("14.1.4", "Plain concrete in Seismic Design Categories D to F"), aci("14.3.2.1", "Least thickness of plain footings"), aci("13.3.1.2", "Overall depth for bottom reinforcement")]
        },
        if spot { "t ≥ 8 in plain;  d ≥ 6 in with bars" } else { "As ≥ 0.002·B·t in two #4 or more;  t ≥ 8 in plain" },
        subst,
        if spot {
            format!("t = {} in, d = {:.2} in", trim(i.thickness_in), r.across.d_in)
        } else {
            format!("As,min = {:.3} in²;  ({}) {} give {:.2} in²", b.rho_long * i.width_ft * 12.0 * i.thickness_in, trim(i.bars_l), i.bar.label(), i.bars_l.round() * i.bar.area())
        },
        chk(it, format!("{}: {} needed, {} there", it.combo, trim(it.demand), trim(it.capacity))),
        if spot { "" } else { "Lengthwise bars carry the footing over soft spots and openings, and tie the corners." },
    );
    let it = r.item("Depth and width").expect("an item");
    out.add(
        "Depth and width",
        vec![ibc("1809.4", "Depth and width of footings"), ibc("1809.5", "Frost protection")],
        "D ≥ frost depth and 12 in;  B ≥ 12 in",
        format!("frost {} in;  least D {} in;  least B {} in", trim(i.frost_in), trim(b.depth_min), trim(b.b_min)),
        format!("D = {} in;  B = {} in", trim(i.depth_in), trim(i.width_ft * 12.0)),
        chk(it, format!("{}: {} ≥ {} in", it.combo, trim(it.capacity), trim(it.demand))),
        "D is from grade to the underside of the footing.",
    );
}

/// Say which of the point loads along the wall is worked, before its steps.
pub(super) fn along(steps: &mut Vec<Step>, rows: &[PointRow], at: usize) {
    let on = ["Point load spread along the wall", "Hold-down lifting the wall", "Stem and footing as a grade beam"];
    let k = steps.iter().position(|s| on.contains(&s.title.as_str())).unwrap_or(steps.len());
    let mut order: Vec<&PointRow> = rows.iter().collect();
    order.sort_by(|a, b| b.ratio.total_cmp(&a.ratio));
    let pct = |r: f64| if r >= NO_CAPACITY { "no capacity".to_string() } else { format!("{:.0}%", r * 100.0) };
    let list: Vec<String> = order.iter().take(6).map(|r| format!("{} {}", r.label, pct(r.ratio))).collect();
    let more = if rows.len() > 6 { format!(";  {} more under these", rows.len() - 6) } else { String::new() };
    let r = &rows[at];
    steps.insert(k, Step {
        n: String::new(),
        title: "Point loads along the wall".into(),
        refs: vec![aci("13.3.2.1", "Design per one-way slab and beam chapters")],
        formula: "every point load is checked where it stands; the worst is worked below".into(),
        subst: format!("{}{more}", list.join(";  ")),
        result: format!("{}: {}", r.label, by_case(&r.load, "lb")),
        check: Some(Check { ok: r.ratio <= 1.0, text: format!("{} governs", r.governs), ratio: Some(r.ratio) }),
        note: "A header or beam brings its share of the roof, floors and wall to its ends as point loads on the stem wall. The wall load over an opening is in them, so it is not on the footing as a line load too.".into(),
    });
    for (k, s) in steps.iter_mut().enumerate() {
        s.n = (k + 1).to_string();
    }
}

fn grade(out: &mut Steps, i: &FootingInput, r: &FootingResult, g: &GradeBeam) {
    let it = r.item("Point load on the soil").expect("an item");
    if let Some(b) = g.beside.as_ref().filter(|_| g.down > 0.0) {
        let tidy = |v: f64| if v >= NO_CAPACITY { "no soil left".to_string() } else { format!("{v:.3} ft") };
        out.add(
            "Point load spread along the wall",
            vec![asce("2.4.1", "Allowable stress combinations"), ibc("1806.2", "Presumptive load-bearing values"), aci("13.3.2.1", "Design per one-way slab and beam chapters")],
            "ra = qa·B − w;  rb = qa·B − w0;  a = P/(ra + √(ra·rb));  b = P/(rb + √(ra·rb))",
            format!("P = {:.1} lb;  ra = {:.1} plf under the wall;  rb = {:.1} plf under the opening", g.down, g.spare_plf, b.open_spare_plf),
            format!("a = {} under the wall;  b = {} under the opening", tidy(b.wall_ft), tidy(b.open_ft)),
            chk(it, format!("a ≤ {} ft of wall;  b ≤ {} ft, half the opening", trim(b.wall_have_ft), trim(b.open_have_ft))),
            &format!("{}. The load on the wall over the opening is in P, through the header, so none of it is on the soil there: w0 is the footing, the stem and the soil on it. The stem and footing act as one stiff beam, so the soil left pushes back evenly on each side, and ra·a² = rb·b² keeps it balanced about P. The stem is taken to run on under the opening; where it is cut down, enter the lower stem height.", g.down_combo),
        );
    } else if let Some(k) = g.pier.filter(|_| g.down > 0.0) {
        out.add(
            "Point load spread along the wall",
            vec![asce("2.4.1", "Allowable stress combinations"), ibc("1806.2", "Presumptive load-bearing values"), aci("13.3.2.1", "Design per one-way slab and beam chapters")],
            "r = qa·B − w0;  s = P/(r − w) on the pier, else (P + w·c)/r;  s ≤ 2 × the pier's half and half the smaller opening",
            format!("P = {:.1} lb;  r = {:.1} plf;  w = {:.1} plf of wall on a pier c = {} ft long", g.down, g.spare_plf, k.wall_plf, trim(k.ft)),
            if g.spread_ft >= NO_CAPACITY { "no soil is left for it".into() } else { format!("s = {:.3} ft", g.spread_ft) },
            chk(it, format!("{} ≤ {} ft", trim((g.spread_ft * 100.0).round() / 100.0), trim(g.spread_have_ft))),
            &format!("{}. A narrow pier between two openings brings one load: both headers' ends. The wall over the openings is in them, so past the pier only w0, the footing, the stem and the soil on it, is on the soil. The stem and footing are taken to run on under both openings.", g.down_combo),
        );
    } else if g.down > 0.0 {
        out.add(
            "Point load spread along the wall",
            vec![asce("2.4.1", "Allowable stress combinations"), ibc("1806.2", "Presumptive load-bearing values")],
            "spare = qa·B − w;  s = P/spare ≤ 2 × the wall to the nearer end",
            format!("s = {:.1} lb / {:.1} plf", g.down, g.spare_plf),
            if g.spread_ft >= NO_CAPACITY { "no soil is left for it".into() } else { format!("s = {:.3} ft", g.spread_ft) },
            chk(it, format!("{} ≤ {} ft", trim((g.spread_ft * 100.0).round() / 100.0), trim(g.spread_have_ft))),
            &format!("{}. The wall already uses part of the soil; the point load takes what is left, over the length it needs.", g.down_combo),
        );
    }
    let it = r.item("Hold-down").expect("an item");
    if g.up > 0.0 {
        let (near, far) = (i.near_ft.min(i.far_ft), i.near_ft.max(i.far_ft));
        out.add(
            "Hold-down lifting the wall",
            vec![asce("2.4.1", "Allowable stress combinations")],
            "T ≤ w(a + b)²/2b",
            format!("Tmax = {:.1} plf × ({} ft + {} ft)² / (2 × {} ft)", g.weight_plf, trim(near), trim(far), trim(far)),
            format!("Tmax = {} lb", n0(g.up_hold)),
            chk(it, format!("T = {} ≤ {} lb", n0(g.up), n0(g.up_hold))),
            &format!("{}. The wall turns about its far end as the hold-down lifts it, so at the very end of a wall only half its weight counts. Count the wall round a corner.", g.up_combo),
        );
    }
    let it = r.item("Grade beam").expect("an item");
    out.add(
        "Stem and footing as a grade beam",
        vec![aci("13.3.2.1", "Design per one-way slab and beam chapters"), aci("22.2", "Flexural strength"), aci("Table 22.5.5.1", "Vc for nonprestressed members")],
        if g.beside.is_some() { "down: Mu = Pa·a/2 = Pb·b/2;  up: Mu = Tu²/8w, or by statics near an end;  h = stem + t" } else if g.pier.is_some() { "down: Mu = (Pu + wu·c)·s/8 − wu·c²/8;  up: Mu = Tu²/8w, or by statics near an end;  h = stem + t" } else { "down: Mu = Pu·s/8;  up: Mu = Tu²/8w, or by statics near an end;  h = stem + t" },
        format!("h = {:.2} in + {} in", i.stem_ft * 12.0, trim(i.thickness_in)),
        format!(
            "h = {:.2} in;  bottom {} of {} ft·lb;  top {} of {} ft·lb;  shear {} of {} lb",
            g.h_in, n0(g.mu_bottom), n0(g.phi_mn_bottom), n0(g.mu_top), n0(g.phi_mn_top), n0(g.vu), n0(g.phi_vn)
        ),
        chk(it, format!("{} ≤ {} {}", n0(it.demand), n0(it.capacity), it.unit)),
        &format!("{}. Bottom bars: ({}) {} in the footing. Top bars: ({}) in the stem.", g.mu_combo, trim(i.bars_l), i.bar.label(), trim(i.top_bars)),
    );
}
