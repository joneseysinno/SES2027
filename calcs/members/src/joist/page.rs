//! The floor joist page as a bigraph (ADR 0100).
//!
//! Lumber, LVL and LSL: the wood beam's page with the floor load on one
//! joist in front of it, and after it the least bearing, the load on what
//! holds the joists, the longest spans and the natural frequency. An
//! I-joist: its own page, from the maker's values, all formulas but the
//! lookups.

use ses_calc::evaluate::{Kernels, Reads};
use ses_calc::page::{CodeRef, Compute, Page, Pod};
use ses_wood::beam::{WoodBeamInput, check_beam, letter, service_reactions};
use ses_wood::floor_joist::{FloorJoistInput, FloorJoistResult, JoistKind, SPACINGS, check_floor_joist, dead_part, longest_span};
use ses_wood::joist::{IJOIST_KEY, NDS};

use super::ID;
use crate::wood_beam::page as beam;

fn nds(loc: &str) -> CodeRef {
    CodeRef::new(NDS, loc)
}

fn esr(loc: &str) -> CodeRef {
    CodeRef::new(ses_codes::catalog().edition_by_key(IJOIST_KEY).map(|e| e.id.clone()).unwrap_or_else(|| IJOIST_KEY.into()), loc)
}

const CASES: [&str; 4] = ["D", "L", "S", "Lr"];

/// The page's name for the longest span at `s` in.
fn span_at(s: f64) -> String {
    format!("Lmax{}", format!("{s:.1}").trim_end_matches(".0").replace('.', "_"))
}

pub fn page_of(i: &FloorJoistInput, r: &FloorJoistResult) -> Option<Page> {
    let b = i.to_beam().ok()?;
    let mut p = beam::page_of(&b, &r.beam);
    p.method = ID.into();
    if i.kind == JoistKind::IJoist {
        // The span is worked the same way; the rest is the maker's.
        p.pods.retain(|x| x.id == "span");
        p.values.retain(|x| x.pod == "span");
        p.computes.retain(|x| x.pod == "span");
    }
    p.pods.insert(0, Pod { id: "floor".into(), title: "Load on one joist".into() });
    floor(&mut p, i, r);
    if i.kind == JoistKind::IJoist {
        maker(&mut p, i, r)?;
    } else {
        for c in p.computes.iter_mut().filter(|c| ["line_loads", "combos", "reactions", "shape"].contains(&c.id.as_str())) {
            c.reads.extend(["wDj".into(), "wLj".into()]);
        }
    }
    least(&mut p, r);
    supports(&mut p, i, r);
    longest(&mut p, r);
    if let Some(f) = r.frequency_hz {
        p.worked("deflection", "fn", "f₁", "Natural frequency under dead load (advice, not a code check)", f, "Hz");
        p.compute(Compute::formula("fn", "Natural frequency of the floor", "deflection", "fn", &["L", "EI", "wD"], "pi/(2*(L*12)^2)*sqrt(EI*386.4/(wD/12))"));
    }
    Some(p)
}

/// The floor load over one joist spacing.
fn floor(p: &mut Page, i: &FloorJoistInput, r: &FloorJoistResult) {
    let s = r.spacing_in;
    p.input("floor", "s", "s", "Joist spacing", s, "in");
    p.input("floor", "qD", "qD", "Floor dead load", i.dead_psf, "psf");
    p.input("floor", "qL", "qL", "Floor live load", i.live_psf, "psf");
    for (id, q, case, v) in [("wDj", "qD", "dead", i.dead_psf), ("wLj", "qL", "live", i.live_psf)] {
        p.worked("floor", id, if case == "dead" { "wDf" } else { "wLf" }, &format!("Floor {case} load on one joist"), v * s / 12.0, "plf");
        p.compute(Compute::formula(id, &format!("Floor {case} load on one joist"), "floor", id, &[q, "s"], &format!("{q}*s/12")));
    }
}

/// The checks of an I-joist against the maker's values.
fn maker(p: &mut Page, i: &FloorJoistInput, r: &FloorJoistResult) -> Option<()> {
    let ij = r.ijoist.as_ref()?;
    let j = i.product().ok()?;
    let n = i.plies();
    let l = r.beam.geometry.span_ft;
    let g = &r.beam.geometry;
    let d = &r.beam.deflection;
    p.pod("section", "Joist and the maker's values")
        .pod("loads", "Moment, shear and reaction")
        .pod("bending", "Bending")
        .pod("shear", "Shear")
        .pod("bearing", "Bearing")
        .pod("deflection", "Deflection")
        .pod("result", "Result");

    p.input("section", "n", "n", "Joists side by side", n, "");
    p.worked("section", "Mr", "Mr", "Maker's moment, one joist", j.moment_ft_lb, "ft·lb").note(j.label);
    p.worked("section", "Vr", "Vr", "Maker's shear, one joist", j.shear_lb, "lb");
    p.worked("section", "EIr", "EI", "Maker's stiffness, one joist", j.ei, "lb·in²");
    p.worked("section", "K", "K", "Maker's shear deflection coefficient", j.k, "");
    p.worked("section", "d", "d", "Joist depth", j.depth_in, "in");
    p.worked("section", "wt", "wt", "Joist weight", j.weight_plf, "plf");
    p.compute(
        Compute::sealed("maker", "Maker's values of the I-joist", "section", &["Mr", "Vr", "EIr", "K", "d", "wt"], &[], "Looks up the product in the maker's evaluation report; a value the engineer typed for it is used in its place. The report gives them for normal load duration, with no repetitive member increase.")
            .uses("the I-joist product")
            .uses("the engineer's own values")
            .cite(esr("Table 3"))
            .cite(esr("4.9")),
    );

    // Loads and statics of a simple span.
    let [wd, wl] = [r.beam.uniform[0], r.beam.uniform[1]];
    p.worked("loads", "wD", "wD", "Dead load on one joist line", wd, "plf");
    p.compute(if i.beam.self_weight {
        Compute::formula("wD", "Dead load with the joist's weight", "loads", "wD", &["wDj", "wt", "n"], "wDj + wt*n")
    } else {
        Compute::formula("wD", "Dead load (joist weight is in the floor's)", "loads", "wD", &["wDj"], "wDj")
    });
    let asce = ses_codes::combos::edition_id(&i.beam.asce7).unwrap_or_else(|| i.beam.asce7.clone());
    let combo = |name: &str| ij.combos.iter().find(|c| c.name == name);
    let (cd_d, cd_l) = (combo("D")?.cd, combo("D + L").map_or(1.0, |c| c.cd));
    p.worked("loads", "CDd", "CD,D", "Load duration factor, D", cd_d, "");
    p.worked("loads", "CDl", "CD,DL", "Load duration factor, D + L", cd_l, "");
    p.compute(
        Compute::sealed("durations", "Load duration factors", "loads", &["CDd", "CDl"], &[], "Reads CD of the shortest load in each combination: dead load alone is permanent, floor live load is ten years.")
            .uses("the engineer's own values")
            .cite(nds("Table 2.3.2"))
            .cite(esr("4.9")),
    );
    for (tag, sub, name, w, expr, reads) in [
        ("d", "D", "D", wd, "wD", &["wD", "L"][..]),
        ("t", "DL", "D + L", wd + wl, "(wD + wLj)", &["wD", "wLj", "L"][..]),
    ] {
        let (m, v) = (format!("M{tag}"), format!("V{tag}"));
        p.worked("loads", &m, &format!("M{sub}"), &format!("Moment at midspan, {name}"), w * l * l / 8.0, "ft·lb");
        p.compute(Compute::formula(&m, &format!("Moment, {name}"), "loads", &m, reads, &format!("{expr}*L^2/8")).cite(CodeRef::new(asce.clone(), "2.4.1")));
        p.worked("loads", &v, &format!("V{sub}"), &format!("End shear and reaction, {name}"), w * l / 2.0, "lb");
        p.compute(Compute::formula(&v, &format!("End shear and reaction, {name}"), "loads", &v, reads, &format!("{expr}*L/2")).cite(CodeRef::new(asce.clone(), "2.4.1")));
    }

    // Demand over the maker's value, both combinations, the larger governs.
    let lbs: Vec<String> = (0..g.names.len()).map(|e| format!("lb{}", letter(e))).collect();
    let rr = ij.reaction_lb / n;
    p.worked("bearing", "Rr", "Rr", "Maker's end reaction at the bearing provided, one joist", rr, "lb").note(format!("{:.2} in of bearing", ij.bearing_in));
    p.compute(
        Compute::sealed("end_reaction", "Maker's end reaction", "bearing", &["Rr"], &lbs.iter().map(String::as_str).collect::<Vec<_>>(), "Straight between the maker's values at 1 3/4 in and 3 1/2 in of bearing, for the shorter of the two ends; nothing under 1 3/4 in, no more over 3 1/2 in. No web stiffeners.")
            .uses("the I-joist product")
            .uses("the engineer's own values")
            .cite(esr("Table 3")),
    );
    let checks = [
        ("bending", "bend", "M", "Mr", "M", "Moment", "ft·lb", j.moment_ft_lb, [wd * l * l / 8.0, (wd + wl) * l * l / 8.0]),
        ("shear", "shear", "V", "Vr", "V", "Shear", "lb", j.shear_lb, [wd * l / 2.0, (wd + wl) * l / 2.0]),
        ("bearing", "bear", "V", "Rr", "R", "End reaction", "lb", rr, [wd * l / 2.0, (wd + wl) * l / 2.0]),
    ];
    for (pod, id, load, value, sym, what, unit, one, demand) in checks {
        let ratios: Vec<f64> = [("d", "D", "D", "CDd", cd_d, demand[0]), ("t", "DL", "D + L", "CDl", cd_l, demand[1])]
            .into_iter()
            .map(|(tag, sub, name, cd_id, cd, dem)| {
                let allow = format!("{sym}a{tag}");
                let q = format!("{id}_{tag}");
                let cap = one * n * cd;
                p.worked(pod, &allow, &format!("{sym}′{sub}"), &format!("{what} allowed, {name}"), cap, unit);
                p.compute(Compute::formula(&allow, &format!("{what} allowed, {name}"), pod, &allow, &[value, "n", cd_id], &format!("{value}*n*{cd_id}")).cite(esr("4.9")));
                let ratio = if cap > 0.0 { dem / cap } else { f64::INFINITY };
                p.worked(pod, &q, &format!("ratio{sub}"), &format!("{what} ratio, {name}"), ratio, "");
                let load = format!("{load}{tag}");
                p.compute(Compute::formula(&q, &format!("{what} check, {name}"), pod, &q, &[&load, &allow], &format!("{load}/{allow}")));
                ratio
            })
            .collect();
        let out = format!("{id}_ratio");
        p.result(pod, &out, &format!("{sym}/{sym}′"), &format!("{what} ratio"), ratios[0].max(ratios[1]), "");
        let (a, z) = (format!("{id}_d"), format!("{id}_t"));
        p.compute(Compute::formula(&out, &format!("{what} check"), pod, &out, &[&a, &z], &format!("max({a}, {z})")));
    }

    // Deflection: bending and shear, the maker's formula.
    p.worked("deflection", "EI", "EI", "Stiffness of the joist line", ij.ei, "lb·in²");
    p.compute(Compute::formula("ei", "Stiffness of the joist line", "deflection", "EI", &["EIr", "n"], "EIr*n"));
    let delta = |w: f64| 22.5 * w * l.powi(4) / ij.ei + 12.0 * w * l * l / (j.k * j.depth_in * 1e5 * n);
    let part = dead_part(i, r.beam.factors.kcr);
    p.input("deflection", "kD", "kD", "Share of dead load deflection in the total", part, "").note(match i.beam.total_basis {
        ses_wood::beam::TotalBasis::DeadPlusLive => "D + L",
        ses_wood::beam::TotalBasis::HalfDead => "0.5 D + L",
        ses_wood::beam::TotalBasis::Creep => "Kcr D + L, creep",
    });
    for (id, w, sym, what, v) in [("dD", "wD", "ΔD", "dead load", wd), ("dL", "wLj", "ΔL", "live load", wl)] {
        let (m, q) = (format!("{id}b"), format!("{id}v"));
        p.worked("deflection", &m, &format!("{sym},bend"), &format!("Deflection under {what}, bending"), 22.5 * v * l.powi(4) / ij.ei, "in");
        p.compute(Compute::formula(&m, &format!("Deflection under {what}, bending part (5wL⁴/384EI in these units)"), "deflection", &m, &[w, "L", "EI"], &format!("(22.5*{w}*L^4)/EI")).cite(esr("Table 3")));
        p.worked("deflection", &q, &format!("{sym},shear"), &format!("Deflection under {what}, shear"), 12.0 * v * l * l / (j.k * j.depth_in * 1e5 * n), "in");
        p.compute(
            Compute::formula(&q, &format!("Deflection under {what}, shear part (the maker's)"), "deflection", &q, &[w, "L", "K", "d", "n"], &format!("(12*{w}*L^2)/(K*d*100000*n)"))
                .cite(esr("Table 3")),
        );
        p.worked("deflection", id, sym, &format!("Deflection under {what}"), delta(v), "in");
        p.compute(Compute::formula(id, &format!("Deflection under {what}"), "deflection", id, &[&m, &q], &format!("{m} + {q}")));
    }
    p.worked("deflection", "dT", "ΔT", "Total deflection", d.total_in, "in");
    p.compute(Compute::formula("dT", "Total deflection", "deflection", "dT", &["kD", "dD", "dL"], "kD*dD + dL"));
    for (id, n_id, v, what, limit, dl, made) in [
        ("live", "nL", "dL", "Live", i.beam.live_limit, d.live_limit_in, d.live_in),
        ("total", "nT", "dT", "Total", i.beam.total_limit, d.total_limit_in, d.total_in),
    ] {
        let (a, q) = (format!("{v}a"), format!("{id}_ratio"));
        p.input("deflection", n_id, "n", &format!("{what} limit L/n"), limit, "");
        p.worked("deflection", &a, if id == "live" { "ΔL,allow" } else { "ΔT,allow" }, &format!("{what} deflection limit"), dl, "in");
        p.compute(Compute::formula(&a, &format!("{what} deflection limit"), "deflection", &a, &["L", n_id], &format!("L*12/{n_id}")).cite(CodeRef::new("IBC 2024", "Table 1604.3")));
        p.result("deflection", &q, if id == "live" { "ΔL/allow" } else { "ΔT/allow" }, &format!("{what} deflection ratio"), if dl > 0.0 { made / dl } else { 0.0 }, "");
        p.compute(Compute::formula(&q, &format!("{what} deflection check"), "deflection", &q, &[v, &a], &format!("{v}/{a}")));
    }
    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    let reads = ["bend_ratio", "shear_ratio", "bear_ratio", "live_ratio", "total_ratio"];
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &reads, &format!("max({})", reads.join(", "))));
    Some(())
}

/// The least bearing length whatever the load, and its place in the answer.
fn least(p: &mut Page, r: &FloorJoistResult) {
    if r.least_bearing.is_empty() {
        return;
    }
    let mut makes = Vec::new();
    let mut ratios = Vec::new();
    let mut worst = 0.0_f64;
    for e in &r.least_bearing {
        let k = r.beam.geometry.names.iter().position(|n| *n == e.end).unwrap_or(0);
        let x = letter(k);
        let (m, q, lb) = (format!("lmin{x}"), format!("least{x}"), format!("lb{x}"));
        p.worked("bearing", &m, &format!("ℓmin,{x}"), &format!("Least bearing length at {}", e.end), e.least_in, "in").note(e.on.clone());
        p.worked("bearing", &q, &format!("ratio{x}"), &format!("Least bearing ratio at {}", e.end), e.least_in / e.provided_in, "");
        p.compute(Compute::formula(&q, &format!("Least bearing check at {}", e.end), "bearing", &q, &[&m, &lb], &format!("{m}/{lb}")));
        worst = worst.max(e.least_in / e.provided_in);
        makes.push(m);
        ratios.push(q);
    }
    let mut c = Compute::sealed("least", "Least bearing the code asks for", "bearing", &makes.iter().map(String::as_str).collect::<Vec<_>>(), &[], "1 1/2 in on wood and 3 in on concrete or masonry, whatever the load; an I-joist needs its maker's 1 3/4 in on wood.")
        .uses("what each end bears on")
        .cite(CodeRef::new("IBC 2024", "2308.8.1"));
    if r.ijoist.is_some() {
        c = c.cite(esr("Table 3"));
    }
    p.compute(c);
    p.result("bearing", "least_ratio", "ℓmin/ℓb", "Least bearing ratio", worst, "");
    let reads: Vec<&str> = ratios.iter().map(String::as_str).collect();
    p.compute(Compute::formula("least_ratio", "Least bearing check", "bearing", "least_ratio", &reads, &format!("max({})", reads.join(", "))));
    if let Some(g) = p.computes.iter_mut().find(|c| c.id == "governs") {
        g.reads.push("least_ratio".into());
        g.expr = Some(format!("max({})", g.reads.join(", ")));
    }
    if let Some(v) = p.values.iter_mut().find(|v| v.id == "ratio") {
        v.value = r.ratio;
    }
}

/// The cases a support of this run gets load from.
fn cases_on(r: &FloorJoistResult) -> Vec<usize> {
    (0..4).filter(|c| r.beam.reactions[*c].max.iter().any(|v| *v != 0.0)).collect()
}

/// What the row of joists puts on each support: a wall or beam below reads
/// these as its line load.
fn supports(p: &mut Page, i: &FloorJoistInput, r: &FloorJoistResult) {
    p.pod("supports", "Load on what holds the joists");
    let cases = cases_on(r);
    if cases.is_empty() {
        return;
    }
    let mut reactions = Vec::new();
    for (k, name) in r.beam.geometry.names.iter().enumerate() {
        for c in &cases {
            let case = CASES[*c];
            let (rid, wid) = (format!("R{case}{}", letter(k)), format!("w{case}{}", letter(k)));
            let v = r.beam.reactions[*c].max[k];
            p.worked("supports", &rid, &format!("R{case},{}", letter(k)), &format!("{case} reaction of one joist at {name}, unfactored"), v, "lb");
            p.worked("supports", &wid, &format!("w{case},{}", letter(k)), &format!("{case} line load on the support at {name}, unfactored"), v * 12.0 / r.spacing_in, "plf");
            p.compute(Compute::formula(&wid, &format!("{case} line load on the support at {name}"), "supports", &wid, &[&rid, "s"], &format!("{rid}*12/s")));
            reactions.push(rid);
        }
    }
    let mut reads = beam::length_ids(&r.beam.geometry);
    reads.extend(if i.kind == JoistKind::IJoist { ["d", "wDj", "wLj"].map(String::from).to_vec() } else { ["b", "d", "wDj", "wLj"].map(String::from).to_vec() });
    let (makes, reads): (Vec<&str>, Vec<&str>) = (reactions.iter().map(String::as_str).collect(), reads.iter().map(String::as_str).collect());
    p.compute(
        Compute::sealed("service", "Reactions of one joist by case", "supports", &makes, &reads, "Statics of one joist under each load case alone, unfactored. With more than one span the live load is on the spans that load that support most.")
            .uses("the entered loads"),
    );
}

/// The longest clear span at each usual spacing.
fn longest(p: &mut Page, r: &FloorJoistResult) {
    if r.spans.is_empty() {
        return;
    }
    p.pod("spans", "Longest clear span of this joist");
    let ids: Vec<String> = r.spans.iter().map(|x| span_at(x.spacing_in)).collect();
    for (id, x) in ids.iter().zip(&r.spans) {
        p.worked("spans", id, "ℓmax", &format!("Longest clear span at {} in", ses_calc::fbd::num(x.spacing_in)), x.clear_ft, "ft").note(format!("{} governs", x.governs));
    }
    let mut c = Compute::sealed(
        "longest",
        "Longest clear span at each spacing",
        "spans",
        &ids.iter().map(String::as_str).collect::<Vec<_>>(),
        &["qD", "qL", "nL", "nT"],
        "Runs every check above again at other spans until the governing ratio is 1.0. Moment grows with the span squared, shear and reaction with the span, and deflection over its limit with the span cubed, so each try lands close and a few settle it.",
    )
    .uses("the joist and its bearing")
    .cite(CodeRef::new("IBC 2024", "Table 1604.3"));
    if r.spans.len() > SPACINGS.len() {
        c.reads.push("s".into());
    }
    p.compute(c);
}

/// The Rust inside the page's sealed nodes: the same functions the check
/// runs, fed the page's numbers.
pub fn kernels(i: &FloorJoistInput, r: &FloorJoistResult) -> Option<Kernels> {
    let b = i.to_beam().ok()?;
    let mut k = beam::kernels(&b, &r.beam);
    let ij = i.kind == JoistKind::IJoist;
    {
        let i = i.clone();
        k.add("least", move |_| {
            Ok(check_floor_joist(&i)?.least_bearing.iter().map(|e| e.least_in).collect())
        });
    }
    {
        let (b, g, cases) = (b.clone(), r.beam.geometry.clone(), cases_on(r));
        k.add("service", move |r| {
            let mut now: WoodBeamInput = b.clone();
            if let (Some(row), d, l) = (now.loads.first_mut(), r.get("wDj")?, r.get("wLj")?) {
                row.cases = vec![ses_calc::loads::CaseAmount::new("dead", d, "plf"), ses_calc::loads::CaseAmount::new("live", l, "plf")];
            }
            let (sec, _) = if ij { ses_wood::beam::section_of(&now)? } else { beam::sized(&now, r.get("b")?, r.get("d")?)? };
            let all = service_reactions(&now, &sec, &beam::geometry_from(&g, r)?)?;
            Ok((0..g.names.len()).flat_map(|s| cases.iter().map(|c| all[*c].max[s]).collect::<Vec<_>>()).collect())
        });
    }
    {
        let (i, at) = (i.clone(), r.spans.iter().map(|x| x.spacing_in).collect::<Vec<_>>());
        k.add("longest", move |r: &Reads| {
            let mut t = i.clone();
            (t.dead_psf, t.live_psf) = (r.get("qD")?, r.get("qL")?);
            (t.beam.live_limit, t.beam.total_limit) = (r.get("nL")?, r.get("nT")?);
            at.iter()
                .map(|s| {
                    let usual = SPACINGS.iter().any(|x| (x - s).abs() < 1e-6);
                    t.beam.spacing_in = Some(if usual { *s } else { r.maybe("s").unwrap_or(*s) });
                    longest_span(&t).map(|(l, _)| l).ok_or_else(|| "no span passes".to_string())
                })
                .collect()
        });
    }
    if ij {
        let one = i.clone();
        k.add("maker", move |_| {
            let j = one.product()?;
            Ok(vec![j.moment_ft_lb, j.shear_lb, j.ei, j.k, j.depth_in, j.weight_plf])
        });
        let beam = b.clone();
        k.add("durations", move |_| {
            let r = check_beam(&beam)?;
            let cd = |name: &str| r.combos.iter().find(|c| c.name == name).map(|c| c.cd);
            Ok(vec![cd("D").ok_or("no dead load combination")?, cd("D + L").unwrap_or(1.0)])
        });
        let (one, ends) = (i.clone(), b.supports.len());
        k.add("end_reaction", move |r| {
            let j = one.product()?;
            let lb = (0..ends).map(|e| r.get(&format!("lb{}", letter(e)))).collect::<Result<Vec<_>, _>>()?.into_iter().fold(f64::INFINITY, f64::min);
            let own = one.ij.reaction_lb.filter(|_| one.ij.product == one.ijoist);
            Ok(vec![own.unwrap_or_else(|| ses_wood::floor_joist::end_reaction(&j, lb))])
        });
    }
    Some(k)
}
