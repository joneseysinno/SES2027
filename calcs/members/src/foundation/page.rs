//! The footing page as a bigraph (ADR 0100; plan stage F).
//!
//! Weights, soil pressure, the strength of the concrete with and without
//! bars, two-way shear strength, bearing and the limits are formula nodes.
//! Sealed nodes hold the Rust that runs every load combination and keeps
//! the row that governs each check, and that decides if bars count.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::{Kernels, Reads};
use ses_calc::page::{CodeRef, Compute, Page};
use ses_concrete::beta1;
use ses_concrete::footing::own::Basis;
use ses_concrete::footing::{
    Direction, FootingInput, FootingResult, ServiceRow, StrengthRow, bearing_areas, check_footing, critical_support, pressing,
};

use super::ID;
use super::describe::spot;

fn aci(loc: &str) -> CodeRef {
    CodeRef::new("ACI 318-19", loc)
}

/// The page of a stored run; `None` when the input or result does not read.
pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let (i, r) = run(input, outcome)?;
    page_of(&i, &r)
}

/// The input and result of a stored run. The input goes on the edition the
/// run used, which the project's criteria gave it.
pub(super) fn run(input: &Value, outcome: &Outcome) -> Option<(FootingInput, FootingResult)> {
    let r: FootingResult = serde_json::from_value(outcome.result.clone()).ok()?;
    let i: FootingInput = serde_json::from_value(input.clone()).ok()?;
    // Of several point loads along a wall, the one that is worked.
    Some((FootingInput { asce7: r.asce7.clone(), ..i.worked(&r) }, r))
}

/// `d/c` the way the check writes it: nothing acts is 0, no capacity 999.
fn ratio(d: &str, c: &str) -> String {
    format!("if({d} <= 0.000000001, 0, if({c} > 0.000000001, min({d}/({c}), 999), 999))")
}

/// What every sealed node reads.
const GEOMETRY: &[&str] = &["B", "Ls", "t", "D", "off", "hs", "cb", "cl", "fc", "fy", "qa"];

fn row<'a>(r: &'a FootingResult, name: &str) -> Option<&'a ServiceRow> {
    r.service_row(name).or(r.service.first())
}

/// The bearing row's N, M and allowable, then demand and capacity of
/// uplift, overturning and sliding.
fn asd(r: &FootingResult) -> Option<Vec<f64>> {
    let s = row(r, "Bearing")?;
    let mut out = vec![s.n, s.m, s.q_allow];
    for name in ["Uplift", "Overturning", "Sliding"] {
        let it = r.item(name)?;
        out.extend([it.demand, it.capacity]);
    }
    Some(out)
}

fn most(rows: &[StrengthRow], f: impl Fn(&StrengthRow) -> f64) -> f64 {
    rows.iter().map(f).fold(0.0, f64::max)
}

/// The largest factored actions of any row.
fn strength(r: &FootingResult) -> Vec<f64> {
    let s = &r.strength;
    vec![
        most(s, |x| x.mu_b),
        most(s, |x| x.mu_top),
        most(s, |x| x.vu_b),
        most(s, |x| x.mu_l),
        most(s, |x| x.vu_l),
        most(s, |x| x.vu_2_psi),
        most(s, |x| x.pu),
    ]
}

/// The stress the bars reach where the footing bends, psi; 0 where they do
/// not count.
fn counted(d: &Direction) -> f64 {
    if d.why.is_empty() { d.fs } else { 0.0 }
}

fn wall(r: &FootingResult) -> Option<Vec<f64>> {
    let g = r.grade.as_ref()?;
    let mut out = vec![g.down, g.spread_ft, g.up, g.up_hold, r.item("Grade beam")?.ratio];
    out.extend(g.beside.iter().flat_map(|b| [b.wall_ft, b.open_ft]));
    Some(out)
}

pub fn page_of(i: &FootingInput, r: &FootingResult) -> Option<Page> {
    let b = Basis::of(i);
    let is_spot = spot(i);
    let (l, t) = (i.strip_ft(), i.thickness_in);
    let mut p = Page::new(ID);
    p.pod("footing", "Footing and support").pod("loads", "Weights and combinations").pod("soil", "Soil").pod("across", if is_spot { "Bending and shear across B" } else { "Bending and shear across the footing" });
    if is_spot {
        p.pod("along", "Bending and shear along L").pod("punch", "Two-way shear");
    }
    p.pod("detail", "Bearing on concrete and limits");
    if r.grade.is_some() {
        p.pod("wall", "Point load on the wall");
    }
    p.pod("result", "Result");

    p.input("footing", "B", "B", "Footing width", i.width_ft, "ft");
    p.input("footing", "Ls", "L", if is_spot { "Footing length" } else { "Length worked (a foot of wall)" }, l, "ft");
    p.input("footing", "t", "t", "Footing thickness", t, "in");
    p.input("footing", "D", "D", "Bottom below grade", i.depth_in, "in");
    p.input("footing", "off", "off", "Support off centre along B", i.offset_in, "in");
    p.input("footing", "hs", "hs", "Height of the stem or pedestal", i.stem_ft, "ft");
    p.input("footing", "cb", "cb", "Support along B", i.support_b_in, "in");
    p.input("footing", "cl", "cl", "Support along L", if is_spot { i.support_l_in } else { 12.0 }, "in");
    p.input("footing", "fc", "f′c", "Concrete strength", i.fc, "psi");
    p.input("footing", "fy", "fy", "Steel yield", i.fy, "psi");
    p.input("footing", "db", "db", "Bar diameter", i.bar.dia(), "in");
    p.input("footing", "Ab", "Ab", "Area of one bar", i.bar.area(), "in²");
    p.input("footing", "cv", "cover", "Clear cover", b.cover, "in");
    p.input("footing", "lam", "λ", "Lightweight concrete factor", b.lambda, "");
    p.input("footing", "hl", "Δh", "Thickness not counted, plain concrete", b.h_loss, "in");
    p.input("footing", "phip", "φp", "Strength reduction factor, plain concrete", b.phi_p, "");
    p.input("footing", "phiv", "φv", "Strength reduction factor, shear with bars", b.phi_v, "");
    p.input("footing", "lams", "λs", "Size effect factor", b.lambda_s, "");
    p.worked("footing", "hp", "h", "Thickness counted, plain concrete", (t - b.h_loss).max(0.0), "in");
    p.compute(Compute::formula("hp", "Thickness counted", "footing", "hp", &["t", "hl"], "max(t - hl, 0)").cite(aci("14.5.1.7")));

    // Weights.
    p.input("loads", "gc", "γc", "Unit weight of concrete", b.gamma_c, "pcf");
    p.input("loads", "gs", "γs", "Unit weight of the soil", b.gamma_s, "pcf");
    let ld = &r.loads;
    for (id, sym, label, x, reads, expr) in [
        ("Wf", "Wf", "Footing weight", ld.footing_lb, &["B", "Ls", "t", "gc"][..], "B*Ls*t/12*gc"),
        ("Wst", "Wstem", "Stem or pedestal weight", ld.stem_lb, &["cb", "cl", "hs", "gc"][..], "cb*cl/144*hs*gc"),
        ("Wso", "Wsoil", "Soil over the footing", ld.soil_lb, &["B", "Ls", "cb", "cl", "D", "t", "gs"][..], "max(B*Ls - cb*cl/144, 0)*max(D - t, 0)/12*gs"),
        ("W", "W", "Footing, stem and soil", ld.footing_lb + ld.stem_lb + ld.soil_lb, &["Wf", "Wst", "Wso"][..], "Wf + Wst + Wso"),
    ] {
        p.worked("loads", id, sym, label, x, "lb");
        p.compute(Compute::formula(id, label, "loads", id, reads, expr));
    }
    p.input("soil", "qa", "qa", "Allowable bearing", i.allowable_pressure_psf, "psf");

    // Every service row.
    let asce = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let s = row(r, "Bearing")?;
    let a = asd(r)?;
    let names = ["Nq", "Mq", "qal", "Tup", "Hold", "Mo", "Mr", "Vs", "Rs"];
    for ((id, sym, label, unit), x) in [
        ("Nq", "N", "Load on the soil, bearing row", "lb"),
        ("Mq", "M", "Moment at the underside, bearing row", "lb·ft"),
        ("qal", "qa", "Allowable bearing in that row", "psf"),
        ("Tup", "T", "Uplift", "lb"),
        ("Hold", "ΣD", "Factored dead load against it", "lb"),
        ("Mo", "Mo", "Overturning moment", "lb·ft"),
        ("Mr", "Mr", "Resisting moment", "lb·ft"),
        ("Vs", "V", "Sliding force", "lb"),
        ("Rs", "R", "Friction and lateral bearing", "lb"),
    ]
    .into_iter()
    .zip(&a)
    {
        p.worked("loads", id, sym, label, *x, unit).note(match id {
            "Nq" | "Mq" | "qal" => s.name.clone(),
            "Tup" | "Hold" => r.item("Uplift").map(|x| x.combo.clone()).unwrap_or_default(),
            "Mo" | "Mr" => r.item("Overturning").map(|x| x.combo.clone()).unwrap_or_default(),
            _ => r.item("Sliding").map(|x| x.combo.clone()).unwrap_or_default(),
        });
    }
    let mut reads = GEOMETRY.to_vec();
    reads.push("W");
    p.compute(
        Compute::sealed("asd", "Allowable stress combinations on the soil", "loads", &names, &reads, "Runs every allowable stress combination of the adopted ASCE 7 (wind and seismic both ways) with the footing's own weight as dead load, and keeps the row that governs bearing, uplift, overturning and sliding.")
            .uses("the loads by case and the adopted ASCE 7 edition")
            .uses("friction, lateral bearing and the extra stability factor")
            .cite(CodeRef::new(asce.clone(), "2.4.1")),
    );
    let u = strength(r);
    let mut outs = vec![
        ("Mub", "Mu", "Largest moment across B", "lb·ft"),
        ("Mut", "Mu,top", "Largest moment with tension in the top", "lb·ft"),
        ("Vub", "Vu", "Largest shear across B", "lb"),
        ("Mul", "Mu,L", "Largest moment along L", "lb·ft"),
        ("Vul", "Vu,L", "Largest shear along L", "lb"),
        ("vu2", "vu", "Largest two-way shear stress", "psi"),
        ("Pu", "Pu", "Largest load of the support on the footing", "lb"),
    ];
    let keep = |id: &str| is_spot || !["Mul", "Vul", "vu2"].contains(&id);
    let mut ids = Vec::new();
    for ((id, sym, label, unit), x) in outs.drain(..).zip(&u) {
        if keep(id) {
            p.worked("loads", id, sym, label, *x, unit);
            ids.push(id);
        }
    }
    p.compute(
        Compute::sealed("lrfd", "Strength combinations on the concrete", "loads", &ids, &reads, "Runs every strength combination of the adopted ASCE 7, finds the soil pressure of each, cuts the footing at its critical sections and keeps the largest moment and shear of any row.")
            .uses("the loads by case and the adopted ASCE 7 edition")
            .uses("the depth that carries shear, with or without bars")
            .cite(CodeRef::new(asce, "2.3.1"))
            .cite(aci("Table 13.2.7.1")),
    );

    // Soil.
    let e = if s.n > 0.0 { s.m.abs() / s.n } else { 0.0 };
    p.worked("soil", "e", "e", "Load off centre", e, "ft");
    p.compute(Compute::formula("e", "Load off centre", "soil", "e", &["Mq", "Nq"], "if(Nq > 0, abs(Mq)/Nq, 0)"));
    p.worked("soil", "q", "q", "Largest soil pressure (0 where the load is off the footing)", s.q_max, "psf");
    p.compute(
        Compute::formula("q", "Soil pressure", "soil", "q", &["Nq", "e", "B", "Ls"], "if(Nq <= 0, 0, if(e >= B/2 - 0.000000001, 0, if(e <= B/6, Nq/(B*Ls)*(1 + 6*e/B), 2*Nq/(3*Ls*(B/2 - e)))))")
            .cite(aci("13.3.1.1")),
    );
    p.input("soil", "net", "net", "Allowable is net (1) or gross (0)", if i.net { 1.0 } else { 0.0 }, "");
    let bearing = r.item("Bearing")?;
    p.worked("soil", "qd", "q", "Pressure checked", bearing.demand, "psf");
    p.compute(Compute::formula("qd", "Pressure checked", "soil", "qd", &["Nq", "e", "B", "qal", "q", "net", "gs", "D"], "if(Nq <= 0, 0, if(e >= B/2 - 0.000000001, 999*qal, max(q - net*gs*D/12, 0)))"));
    for (id, sym, label, name, d, c) in [
        ("r_bearing", "q/qa", "Bearing", "Bearing", "qd", "qal"),
        ("r_uplift", "T/ΣD", "Uplift", "Uplift", "Tup", "Hold"),
        ("r_over", "Mo/Mr", "Overturning", "Overturning", "Mo", "Mr"),
        ("r_slide", "V/R", "Sliding", "Sliding", "Vs", "Rs"),
    ] {
        p.result("soil", id, sym, label, r.item(name)?.ratio, "");
        p.compute(Compute::formula(id, label, "soil", id, &[d, c], &ratio(d, c)));
    }

    // One-way strength, each direction.
    p.input("across", "bone", "β1", "Stress block factor", beta1(i.fc), "");
    direction(&mut p, i, "across", "b", &r.across, l * 12.0, "Ls*12", "Ls");
    if let Some(a) = &r.along {
        direction(&mut p, i, "along", "l", a, i.width_ft * 12.0, "B*12", "B");
    }
    let (mut mr, mut vr) = (ratio("Mub", "Mnb"), ratio("Vub", "Vnb"));
    let (mut mreads, mut vreads) = (vec!["Mub", "Mnb"], vec!["Vub", "Vnb"]);
    if is_spot {
        mr = format!("max({mr}, {})", ratio("Mul", "Mnl"));
        vr = format!("max({vr}, {})", ratio("Vul", "Vnl"));
        mreads.extend(["Mul", "Mnl"]);
        vreads.extend(["Vul", "Vnl"]);
    }
    let pod = if is_spot { "along" } else { "across" };
    for (id, sym, label, name, reads, expr) in [
        ("r_bend", "Mu/φMn", "Bending", "Bending", mreads, mr),
        ("r_shear", "Vu/φVn", "One-way shear", "One-way shear", vreads, vr),
        ("r_top", "Mu/φMn", "Bending, top", "Bending, top", vec!["Mut", "Mpb"], ratio("Mut", "Mpb")),
    ] {
        p.result(pod, id, sym, label, r.item(name)?.ratio, "");
        p.compute(Compute::formula(id, label, pod, id, &reads, &expr));
    }
    let mut all = vec!["r_bearing", "r_uplift", "r_over", "r_slide", "r_bend", "r_top", "r_shear"];

    // The support as the critical sections see it.
    if let Some(q) = &r.punching {
        let (sb, sl) = critical_support(i);
        p.input("punch", "sb", "sb", "Support along B, as the critical section sees it", sb, "in");
        p.input("punch", "sl", "sl", "Support along L", sl, "in");
        p.input("punch", "als", "αs", "Column location factor", b.alpha_s, "");
        let both = q.reinforced;
        p.worked("punch", "two", "bars", "Bars count both ways (1) or not (0)", if both { 1.0 } else { 0.0 }, "");
        p.compute(Compute::formula("two", "Bars both ways", "punch", "two", &["rfb", "rfl"], "min(rfb, rfl)"));
        for (id, sym, label, x, unit, reads, expr, loc) in [
            ("dp", "d", "Depth in two-way shear", q.d_in, "in", &["two", "db1", "dl1", "t", "hl"][..], "if(two > 0, (db1 + dl1)/2, max(t - hl, 0.1))", "22.6.4.1"),
            ("c1", "c1", "Critical section along B", q.c1, "in", &["sb", "dp"][..], "sb + dp", "22.6.4.1"),
            ("c2", "c2", "Critical section along L", q.c2, "in", &["sl", "dp"][..], "sl + dp", "22.6.4.1"),
            ("bo", "bo", "Critical perimeter", q.bo, "in", &["c1", "c2"][..], "2*(c1 + c2)", "22.6.4.1"),
            ("beta", "β", "Long side over short side", q.beta, "", &["sb", "sl"][..], "max(sb, sl)/min(sb, sl)", "22.6.5.3"),
            (
                "phivc",
                "φvn",
                "Two-way shear strength",
                q.phi_vc_psi,
                "psi",
                &["two", "phiv", "beta", "als", "dp", "bo", "lams", "lam", "fc", "phip"][..],
                "if(two > 0, phiv*min(4, 2 + 4/beta, 2 + als*dp/bo)*lams*lam*sqrt(fc), phip*min(4/3 + 8/(3*beta), 8/3)*lam*sqrt(fc))",
                if both { "Table 22.6.5.2" } else { "Table 14.5.5.1" },
            ),
        ] {
            p.worked("punch", id, sym, label, x, unit);
            p.compute(Compute::formula(id, label, "punch", id, reads, expr).cite(aci(loc)));
        }
        p.result("punch", "r_two", "vu/φvn", "Two-way shear", r.item("Two-way shear")?.ratio, "");
        p.compute(Compute::formula("r_two", "Two-way shear", "punch", "r_two", &["vu2", "phivc"], &ratio("vu2", "phivc")));
        all.push("r_two");
    }

    // Bearing on concrete and the limits.
    let (pb, pl) = pressing(i);
    let (a1, a2) = bearing_areas(i);
    p.input("detail", "pb", "pb", "Side that presses on the footing, along B", pb, "in");
    p.input("detail", "pl", "pl", "Side that presses on the footing, along L", if is_spot { pl } else { 12.0 }, "in");
    p.input("detail", "phibr", "φb", "Strength reduction factor, bearing", b.phi_b, "");
    p.worked("detail", "A1", "A1", "Loaded area", a1, "in²");
    p.compute(Compute::formula("A1", "Loaded area", "detail", "A1", &["pb", "pl"], "pb*pl"));
    p.worked("detail", "A2", "A2", "Area the load spreads to", a2, "in²");
    p.compute(if is_spot {
        Compute::formula("A2", "Area the load spreads to", "detail", "A2", &["pb", "pl", "t", "B", "Ls", "off"], "(pb + 2*max(min(2*t, B*6 - abs(off) - pb/2, Ls*6 - pl/2), 0))*(pl + 2*max(min(2*t, B*6 - abs(off) - pb/2, Ls*6 - pl/2), 0))").cite(aci("22.8.3.2"))
    } else {
        Compute::formula("A2", "Area the load spreads to", "detail", "A2", &["pb", "t", "B", "off"], "(pb + 2*max(min(2*t, B*6 - abs(off) - pb/2), 0))*12").cite(aci("22.8.3.2"))
    });
    p.worked("detail", "phiBn", "φBn", "Design bearing strength", r.item("Bearing on concrete")?.capacity, "lb");
    p.compute(Compute::formula("phiBn", "Design bearing strength", "detail", "phiBn", &["phibr", "fc", "A1", "A2"], "phibr*0.85*fc*A1*min(sqrt(A2/A1), 2)").cite(aci("22.8.3.2")));
    p.result("detail", "r_press", "Pu/φBn", "Bearing on concrete", r.item("Bearing on concrete")?.ratio, "");
    p.compute(Compute::formula("r_press", "Bearing on concrete", "detail", "r_press", &["Pu", "phiBn"], &ratio("Pu", "phiBn")));

    p.input("detail", "tmin", "t,min", "Least thickness, plain", b.t_min, "in");
    p.input("detail", "dmin", "d,min", "Least depth to bars", b.d_min, "in");
    let (rf, d) = if is_spot { ("min(rfb, rfl)", "min(db1, dl1)") } else { ("rfb", "db1") };
    let plain = format!("if({rf} > 0, {}, {})", ratio("dmin", d), ratio("tmin", "t"));
    let steel = r.item("Thickness and steel")?;
    p.result("detail", "r_thick", "limits", "Thickness and steel", steel.ratio, "");
    if is_spot {
        p.compute(Compute::formula("r_thick", "Thickness and steel", "detail", "r_thick", &["rfb", "rfl", "db1", "dl1", "dmin", "tmin", "t"], &plain).cite(aci("14.3.2.1")).cite(aci("13.3.1.2")));
    } else {
        p.input("detail", "rl", "ρ,long", "Least lengthwise steel ratio", b.rho_long, "");
        p.input("detail", "nl", "n", "Lengthwise bars", i.bars_l.round(), "");
        p.input("detail", "nbar", "#", "Bar number", i.bar.number() as f64, "");
        p.worked("detail", "Aslm", "As,min", "Least lengthwise steel", b.rho_long * i.width_ft * 12.0 * t, "in²");
        p.compute(Compute::formula("Aslm", "Least lengthwise steel", "detail", "Aslm", &["rl", "B", "t"], "rl*B*12*t").cite(aci("14.1.4")));
        p.worked("detail", "Asl", "As", "Lengthwise steel", i.bars_l.round() * i.bar.area(), "in²");
        p.compute(Compute::formula("Asl", "Lengthwise steel", "detail", "Asl", &["nl", "Ab"], "nl*Ab"));
        let long = format!("if(rl > 0, if(nl < 2, 999, if(nbar < 4, 999, {0})), {0})", ratio("Aslm", "Asl"));
        p.compute(Compute::formula("r_thick", "Thickness and steel", "detail", "r_thick", &["rfb", "db1", "dmin", "tmin", "t", "rl", "nl", "nbar", "Aslm", "Asl"], &format!("max({long}, {plain})")).cite(aci("14.1.4")).cite(aci("14.3.2.1")));
    }
    p.input("detail", "frost", "frost", "Frost depth", i.frost_in, "in");
    p.input("detail", "Dmin", "D,min", "Least depth below grade", b.depth_min, "in");
    p.input("detail", "Bmin", "B,min", "Least width", b.b_min, "in");
    p.result("detail", "r_depth", "limits", "Depth and width", r.item("Depth and width")?.ratio, "");
    let deep = "max(Dmin, frost)";
    p.compute(
        Compute::formula("r_depth", "Depth and width", "detail", "r_depth", &["Bmin", "B", "Dmin", "frost", "D"], &format!("max({}, {})", ratio("Bmin", "(B*12)"), ratio(deep, "D")))
            .cite(CodeRef::new("IBC 2024", "1809.4"))
            .cite(CodeRef::new("IBC 2024", "1809.5")),
    );
    all.extend(["r_press", "r_thick", "r_depth"]);

    if let Some(g) = &r.grade {
        let x = wall(r)?;
        let open = g.beside.as_ref();
        if open.is_some() {
            p.input("wall", "near", "La", "Wall away from the opening", i.near_ft, "ft");
            p.input("wall", "far", "Lb", "Wall past the opening's side", i.far_ft, "ft");
            p.input("wall", "open", "Lo", "Opening beside the load", i.open_ft, "ft");
            p.worked("wall", "sa", "a", "Soil it needs under the wall", x[5], "ft");
            p.worked("wall", "sb", "b", "Soil it needs under the opening", x[6], "ft");
        } else {
            p.input("wall", "near", "a", "Wall to the nearer end", i.near_ft.min(i.far_ft), "ft");
            p.input("wall", "far", "b", "Wall to the farther end", i.near_ft.max(i.far_ft), "ft");
        }
        p.worked("wall", "Pdn", "P", "Point load down", x[0], "lb").note(g.down_combo.clone());
        p.worked("wall", "s", "s", "Length of soil it needs", x[1], "ft");
        p.worked("wall", "Tw", "T", "Hold-down force", x[2], "lb").note(g.up_combo.clone());
        p.worked("wall", "Tmax", "Tmax", "Most the wall holds", x[3], "lb");
        p.result("wall", "r_grade", "ratio", "Grade beam", x[4], "").note(g.mu_combo.clone());
        let mut reads = GEOMETRY.to_vec();
        reads.extend(["W", "near", "far"]);
        let mut gives = vec!["Pdn", "s", "Tw", "Tmax", "r_grade"];
        if open.is_some() {
            reads.push("open");
            gives.extend(["sa", "sb"]);
        }
        p.compute(
            Compute::sealed("wallbeam", "The wall as a beam in the ground", "wall", &gives, &reads, "Runs the combinations for the point load: down, it finds the length of soil with bearing to spare; up, the most the wall holds as it turns about its far end. Then it bends the stem and footing together under the factored load.")
                .uses("the point load and the wall load by case")
                .uses("the bars in the footing and in the top of the stem")
                .cite(aci("13.3.2.1")),
        );
        let point = r.item("Point load on the soil")?.ratio;
        if open.is_some() {
            p.result("wall", "r_point", "a/La", "Point load on the soil", point, "");
            p.compute(Compute::formula("r_point", "Point load on the soil", "wall", "r_point", &["sa", "near", "sb", "open"], &format!("max({}, {})", ratio("sa", "near"), ratio("sb", "(open/2)"))));
        } else {
            p.result("wall", "r_point", "s/2a", "Point load on the soil", point, "");
            p.compute(Compute::formula("r_point", "Point load on the soil", "wall", "r_point", &["s", "near"], &ratio("s", "(2*near)")));
        }
        p.result("wall", "r_hold", "T/Tmax", "Hold-down", r.item("Hold-down")?.ratio, "");
        p.compute(Compute::formula("r_hold", "Hold-down", "wall", "r_hold", &["Tw", "Tmax"], &ratio("Tw", "Tmax")));
        all.extend(["r_point", "r_hold", "r_grade"]);
    }

    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &all, &format!("max({})", all.join(", "))));
    Some(p)
}

/// One direction's strength, with bars and without. `k` ends its ids.
#[allow(clippy::too_many_arguments)]
fn direction(p: &mut Page, i: &FootingInput, pod: &str, k: &str, d: &Direction, width: f64, width_expr: &str, width_reads: &str) {
    let id = |s: &str| format!("{s}{k}");
    let layer = if k == "b" { 0.5 } else { 1.5 };
    let as_ = d.as_in2;
    let fs = counted(d);
    let (de, a) = (d.d_in, as_ * fs / (0.85 * i.fc * width));
    let c = a / beta1(i.fc);
    let et = if c > 0.0 { 0.003 * (de - c) / c } else { 1.0 };
    let ety = fs / 29e6;
    let phi = i.own.phi_f.unwrap_or(if et >= ety + 0.003 { 0.9 } else if et <= ety { 0.65 } else { 0.65 + 0.25 * (et - ety) / 0.003 });
    let rf = if d.reinforced { 1.0 } else { 0.0 };
    let (w, dd, asn, f, an, etn, ph, mr, mp, rfn, mn, dv, vn) = (id("w"), format!("d{k}1"), id("As"), id("fs"), id("a"), id("et"), id("phi"), id("Ms"), id("Mp"), id("rf"), id("Mn"), id("dv"), id("Vn"));
    p.input(pod, &asn, "As", "Steel that crosses the critical section", as_, "in²");
    let mut add = |id: &str, sym: &str, label: &str, x: f64, unit: &str, reads: &[&str], expr: &str, loc: &str| {
        p.worked(pod, id, sym, label, x, unit);
        p.compute(Compute::formula(id, label, pod, id, reads, expr).cite(aci(loc)));
    };
    add(&w, "b", "Width that bends", width, "in", &[width_reads], width_expr, "13.2.7.1");
    add(&dd, "d", "Depth to the bars", de, "in", &["t", "cv", "db"], &format!("t - cv - {layer}*db"), "20.5.1.3.1");
    p.worked(pod, &f, "fs", "Stress the bars reach (0: not counted)", fs, "psi");
    p.compute(
        Compute::sealed(&format!("develop{k}"), "Do the bars count", pod, &[&f], GEOMETRY, "Checks the bars' depth, amount and spacing, and the length they have past the critical section against the development length. Bars that fail any of these are not counted.")
            .uses("the bars, hooks and limits")
            .cite(aci("25.4.2.4"))
            .cite(aci("7.6.1.1")),
    );
    if i.own.phi_f.is_some() {
        p.input(pod, &ph, "φ", "Strength reduction factor, set by the engineer", phi, "");
    }
    let mut add = |id: &str, sym: &str, label: &str, x: f64, unit: &str, reads: &[&str], expr: &str, loc: &str| {
        p.worked(pod, id, sym, label, x, unit);
        p.compute(Compute::formula(id, label, pod, id, reads, expr).cite(aci(loc)));
    };
    add(&an, "a", "Depth of the stress block", a, "in", &[&asn, &f, "fc", &w], &format!("{asn}*{f}/(0.85*fc*{w})"), "22.2");
    if i.own.phi_f.is_none() {
        add(&etn, "εt", "Strain in the bars", et, "", &[&an, "bone", &dd], &format!("if({an} > 0, 0.003*({dd} - {an}/bone)/({an}/bone), 1)"), "22.2");
        add(&ph, "φ", "Strength reduction factor", phi, "", &[&etn, &f], &format!("if({etn} >= {f}/29000000 + 0.003, 0.9, if({etn} <= {f}/29000000, 0.65, 0.65 + 0.25*({etn} - {f}/29000000)/0.003))"), "Table 21.2.2");
    }
    add(&mr, "φMn", "Moment strength with bars", d.phi_mn_bars, "lb·ft", &[&ph, &asn, &f, &dd, &an], &format!("{ph}*{asn}*{f}*({dd} - {an}/2)/12"), "22.2");
    add(&mp, "φMn", "Moment strength, plain concrete", d.phi_mn_plain, "lb·ft", &["phip", "lam", "fc", &w, "hp"], &format!("phip*min(5*lam*sqrt(fc), 0.85*fc)*{w}*hp^2/6/12"), "14.5.2.1");
    add(&rfn, "bars", "Works with bars (1) or as plain concrete (0)", rf, "", &[&mr, &mp], &format!("if({mr} > 0, if({mr} >= {mp}, 1, 0), 0)"), "14.5.2.1");
    add(&mn, "φMn", "Moment strength used", d.phi_mn, "lb·ft", &[&mr, &mp], &format!("max({mr}, {mp})"), "13.3.2.1");
    add(&dv, "d", "Depth in shear", d.dv_in, "in", &[&rfn, &dd, "hp"], &format!("if({rfn} > 0, {dd}, hp)"), "13.2.7.2");
    add(
        &vn,
        "φVn",
        "One-way shear strength",
        d.phi_vn,
        "lb",
        &[&rfn, "phiv", "lams", &asn, &w, &dv, "lam", "fc", "phip"],
        &format!("if({rfn} > 0, phiv*min(8*lams*({asn}/({w}*max({dv}, 0.001)))^(1/3), 5)*lam*sqrt(fc)*{w}*{dv}, phip*4/3*lam*sqrt(fc)*{w}*{dv})"),
        if d.reinforced { "Table 22.5.5.1" } else { "Table 14.5.5.1" },
    );
}

/// The check with the page's numbers in it.
fn again(i: &FootingInput, r: &Reads) -> Result<FootingResult, String> {
    let mut t = i.clone();
    t.width_ft = r.get("B")?;
    let (l, cl) = (r.get("Ls")?, r.get("cl")?);
    if spot(i) {
        (t.length_ft, t.support_l_in) = (l, cl);
    }
    t.thickness_in = r.get("t")?;
    t.depth_in = r.get("D")?;
    t.offset_in = r.get("off")?;
    t.stem_ft = r.get("hs")?;
    t.support_b_in = r.get("cb")?;
    t.fc = r.get("fc")?;
    t.fy = r.get("fy")?;
    t.allowable_pressure_psf = r.get("qa")?;
    check_footing(&t)
}

/// The Rust inside the footing page's sealed nodes.
pub fn kernels(i: &FootingInput) -> Kernels {
    let mut k = Kernels::new();
    let i = std::sync::Arc::new(i.clone());
    let none = || "no combination has load".to_string();
    {
        let i = i.clone();
        k.add("asd", move |r| {
            let _ = r.get("W")?;
            asd(&again(&i, r)?).ok_or_else(none)
        });
    }
    {
        let i = i.clone();
        k.add("lrfd", move |r| {
            let _ = r.get("W")?;
            let u = strength(&again(&i, r)?);
            Ok(if spot(&i) { u } else { vec![u[0], u[1], u[2], u[6]] })
        });
    }
    {
        let i = i.clone();
        k.add("developb", move |r| Ok(vec![counted(&again(&i, r)?.across)]));
    }
    {
        let i = i.clone();
        k.add("developl", move |r| Ok(vec![again(&i, r)?.along.as_ref().map_or(0.0, counted)]));
    }
    k.add("wallbeam", move |r| {
        let mut t = (*i).clone();
        (t.near_ft, t.far_ft) = (r.get("near")?, r.get("far")?);
        if t.open_ft > 0.0 {
            t.open_ft = r.get("open")?;
        }
        let _ = r.get("W")?;
        wall(&again(&t, r)?).ok_or_else(|| "no point load".to_string())
    });
    k
}
