//! The connection page as a bigraph (ADR 0100): the yield limit equations,
//! the withdrawal values, every capacity and every ratio are formula nodes.
//! Tables, geometry and the choice of the governing combination are sealed
//! nodes that run the same `ses_wood::connection` Rust.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::Kernels;
use ses_calc::page::{CodeRef, Compute, Page};
use ses_wood::connection::{ConnectionInput, ConnectionResult, Fastener, FastenerCalc, Kind, Layout, Main, Side, check, fasteners, typed};
use ses_wood::joist::NDS;

use super::ID;

fn nds(loc: &str) -> CodeRef {
    CodeRef::new(NDS, loc)
}

pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: ConnectionInput = serde_json::from_value(input.clone()).ok()?;
    let r: ConnectionResult = serde_json::from_value(outcome.result.clone()).ok()?;
    Some(page_of(&i, &r))
}

const MAIN: [&str; 6] = ["PD", "PL", "PS", "PLr", "PW", "PE"];
const PULL: [&str; 6] = ["TD", "TL", "TS", "TLr", "TW", "TE"];
const CASES: [&str; 6] = ["D", "L", "S", "Lr", "W", "E"];

/// The checks with a force and a capacity: name, id, and which demand.
const FORCED: [(&str, &str, usize); 9] = [
    ("Lateral load", "lat", 0),
    ("Withdrawal", "wd", 1),
    ("Head pull-through", "head", 1),
    ("Download", "down", 0),
    ("Uplift", "up", 1),
    ("Tension", "ten", 0),
    ("Shear", "shear", 0),
    ("Lateral force", "side", 2),
    ("Lateral and withdrawal together", "both", 0),
];

/// The forced checks this result has, in page order.
fn forced(r: &ConnectionResult) -> Vec<(&'static str, &'static str, usize)> {
    FORCED.iter().filter(|f| r.items.iter().any(|x| x.name == f.0)).copied().collect()
}

/// What the combinations hand each check: its demand (two for both loads
/// together) and its CD, or the maker's load at that duration.
fn handed(r: &ConnectionResult) -> Vec<f64> {
    let mut out = Vec::new();
    for (name, id, k) in forced(r) {
        let Some(x) = r.items.iter().find(|x| x.name == name) else { continue };
        let c = r.combos.iter().find(|c| c.name == x.combo);
        if id == "both" {
            out.extend(c.map_or([0.0; 2], |c| [c.demand[0], c.demand[1]]));
        } else {
            out.push(x.demand);
        }
        out.push(match &r.hardware {
            Some(h) => c.map_or(0.0, |c| c.capacity[k]) / h.n,
            None => c.map_or(1.0, |c| c.cd),
        });
    }
    out
}

pub fn page_of(i: &ConnectionInput, r: &ConnectionResult) -> Page {
    let mut p = Page::new(ID);
    p.pod("forces", "Forces");
    for (ids, v, what) in [(MAIN, &r.main, "Force"), (PULL, &r.pull, "Pull or uplift")] {
        for (k, id) in ids.iter().enumerate() {
            p.input("forces", id, &format!("{}{}", &id[..1], CASES[k]), &format!("{what}, {}", CASES[k]), v[k], "lb");
        }
    }
    p.input("forces", "HW", "HW", "Sideways force, wind", i.lateral_w_lb, "lb");
    p.input("forces", "HE", "HE", "Sideways force, seismic", i.lateral_e_lb, "lb");
    match &r.fastener {
        Some(f) => dowel(&mut p, i, r, f),
        None => {
            p.pod("connector", "Connector");
            let h = r.hardware.as_ref();
            p.worked("connector", "n", "n", "Connectors sharing the force", h.map_or(1.0, |h| h.n), "").note(r.label.clone());
            p.compute(Compute::sealed("count", "How many", "connector", &["n"], &[], "The number typed, or the run over the spacing.").uses("the number or the spacing"));
        }
    }
    p.pod("checks", "Checks");
    // The governing combination of each check.
    let hw = r.hardware.is_some();
    let (mut ids, vals) = (Vec::new(), handed(r));
    for (name, id, _) in forced(r) {
        let demands: Vec<(String, &str)> = if id == "both" { vec![("Vb".into(), "V"), ("Tb".into(), "T")] } else { vec![(format!("d_{id}"), "force")] };
        for (d, sym) in demands {
            ids.push((d, sym.to_string(), format!("Force of the governing combination, {}", name.to_lowercase()), "lb", name));
        }
        if hw {
            ids.push((format!("one_{id}"), "load".into(), format!("Maker's load of one, {}", name.to_lowercase()), "lb", name));
        } else {
            ids.push((format!("cd_{id}"), "CD".into(), format!("Load duration factor, {}", name.to_lowercase()), "", name));
        }
    }
    for ((id, sym, what, unit, name), v) in ids.iter().zip(&vals) {
        let combo = r.items.iter().find(|x| x.name == *name).map(|x| x.combo.clone()).unwrap_or_default();
        p.worked("checks", id, sym, what, *v, unit).note(combo);
    }
    let makes: Vec<&str> = ids.iter().map(|x| x.0.as_str()).collect();
    let reads: Vec<&str> = MAIN.iter().chain(&PULL).copied().chain(["HW", "HE"]).collect();
    let asce = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    if !makes.is_empty() {
        p.compute(
            Compute::sealed("combos", "ASD load combinations", "checks", &makes, &reads, "Runs every ASD combination of the adopted ASCE 7 with its load duration and keeps the one that uses each check the most.")
                .uses("the adopted ASCE 7 edition")
                .uses("the capacities")
                .cite(CodeRef::new(asce, "2.4.1"))
                .cite(nds("Table 2.3.2")),
        );
    }
    let mut ratios: Vec<String> = Vec::new();
    let mut ratio = |p: &mut Page, id: &str, name: &str, reads: &[&str], expr: &str| {
        let rid = format!("r_{id}");
        let v = r.items.iter().find(|x| x.name == name).map_or(0.0, |x| x.ratio);
        p.result("checks", &rid, "ratio", name, v, "");
        p.compute(Compute::formula(&format!("check_{id}"), name, "checks", &rid, reads, expr));
        ratios.push(rid);
    };
    for (name, id, k) in forced(r) {
        if id == "both" {
            let lag = r.fastener.as_ref().is_some_and(|f| f.lag);
            let expr = if lag { "(Vb^2/(n*cd_both*Zall) + Tb^2/(n*cd_both*Wall))/sqrt(Vb^2 + Tb^2)" } else { "Tb/(n*cd_both*Wall) + Vb/(n*cd_both*Zall)" };
            ratio(&mut p, id, name, &["Vb", "Tb", "n", "cd_both", "Zall", "Wall"], expr);
            continue;
        }
        let x = r.items.iter().find(|x| x.name == name);
        let (cap, d) = (format!("cap_{id}"), format!("d_{id}"));
        p.worked("checks", &cap, "capacity", &format!("Capacity, {}", name.to_lowercase()), x.map_or(0.0, |x| x.capacity), "lb");
        let (reads, expr) = if hw {
            (vec!["n".to_string(), format!("one_{id}")], format!("n*one_{id}"))
        } else {
            let one = ["Zall", if id == "head" { "WHall" } else { "Wall" }][k];
            (vec!["n".to_string(), format!("cd_{id}"), one.to_string()], format!("n*cd_{id}*{one}"))
        };
        let reads: Vec<&str> = reads.iter().map(String::as_str).collect();
        p.compute(Compute::formula(&format!("capacity_{id}"), &format!("Capacity, {}", name.to_lowercase()), "checks", &cap, &reads, &expr));
        ratio(&mut p, id, name, &[&d, &cap], &format!("if({d} <= 0, 0, if({cap} > 0, {d}/{cap}, 99))"));
    }
    if r.items.iter().any(|x| x.name == "Penetration") {
        ratio(&mut p, "pen", "Penetration", &["pmin", "p"], "if(p > 0, pmin/p, 99)");
    }
    if r.items.iter().any(|x| x.name == "Spacing and distances") {
        ratio(&mut p, "geo", "Spacing and distances", &["least", "have"], "if(have > 0, least/have, 99)");
    }
    p.pod("result", "Result");
    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    let reads: Vec<&str> = ratios.iter().map(String::as_str).collect();
    let expr = if reads.len() == 1 { reads[0].to_string() } else { format!("max({})", reads.join(", ")) };
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &reads, &expr));
    p
}

/// (least, there) of the distance that is closest to its least.
fn tightest(f: &FastenerCalc) -> Option<(f64, f64)> {
    f.distances.iter().map(|d| (d.least, d.have)).max_by(|a, b| (a.0 * b.1).total_cmp(&(b.0 * a.1)))
}

/// Dowel bearing by the small-dowel formula, not a table or a typed value.
fn plain(i: &ConnectionInput, f: &FastenerCalc) -> bool {
    let o = i.own_now();
    f.d < 0.25 && i.side != Side::Steel && i.main == Main::Wood && o.fem.is_none() && o.fes.is_none()
}

fn dowel(p: &mut Page, i: &ConnectionInput, r: &ConnectionResult, f: &FastenerCalc) {
    let o = i.own_now();
    p.pod("fastener", "The fastener and the wood").pod("modes", "Yield modes (Table 12.3.1A)").pod("factors", "Adjustment factors").pod("pull", "Withdrawal and head pull-through");
    p.worked("fastener", "D", "D", &format!("Diameter, {}", fasteners::size_label(i)), f.d, "in");
    p.worked("fastener", "Dr", "Dr", "Root diameter (D where there is no thread)", f.dr, "in");
    p.worked("fastener", "E", "E", "Tapered tip", f.tip, "in");
    p.worked("fastener", "Fyb", "Fyb", "Bending yield strength", f.fyb, "psi");
    p.compute(Compute::sealed("size", "Fastener size", "fastener", &["D", "Dr", "E", "Fyb"], &[], "Reads the diameter, root, tip and Fyb of the size picked.").uses("the size picked").cite(nds("12.3.6")));
    p.worked("fastener", "Gm", "Gm", "Specific gravity, main member", f.g_main, "");
    p.worked("fastener", "Gs", "Gs", "Specific gravity, side member", f.g_side, "");
    p.compute(Compute::sealed("gravity", "Specific gravity", "fastener", &["Gm", "Gs"], &[], "Reads G of each species or panel.").uses("the species and the side member").cite(nds("Table 12.3.3")));
    for (id, sym, what, v) in [("ls", "ℓs", "Bearing length, side member", f.ls), ("lm", "ℓm", "Bearing length, main member", f.lm), ("p", "p", "Penetration", f.p), ("pmin", "pmin", "Least penetration", f.p_min), ("pt", "pt", "Length in withdrawal", f.pt)] {
        p.worked("fastener", id, sym, what, v, "in");
    }
    p.compute(Compute::sealed("lengths", "Bearing lengths", "fastener", &["ls", "lm", "p", "pmin", "pt"], &["D", "E"], "Splits the fastener's length between the members, leaves half the tapered tip out of bearing, and gives the least penetration.").uses("the members' thicknesses and the fastener's length").cite(nds("12.3.5")));
    p.worked("fastener", "Fem", "Fem", "Dowel bearing strength, main member", f.fem, "psi");
    p.worked("fastener", "Fes", "Fes", "Dowel bearing strength, side member", f.fes, "psi");
    if plain(i, f) {
        p.compute(Compute::formula("fem", "Dowel bearing, main member", "fastener", "Fem", &["Gm"], "16600*Gm^1.84").cite(nds("Table 12.3.3")));
        p.compute(Compute::formula("fes", "Dowel bearing, side member", "fastener", "Fes", &["Gs"], "16600*Gs^1.84").cite(nds("Table 12.3.3")));
    } else {
        p.compute(Compute::sealed("bearing", "Dowel bearing strengths", "fastener", &["Fem", "Fes"], &["Gm", "Gs", "D"], "From G, the diameter and the angle to the grain (Hankinson), or the value of steel or concrete, or the engineer's.").uses("the angle between force and grain").cite(nds("Table 12.3.3")));
    }
    for (id, what, v) in [("Rd1", "Reduction term, mode I", f.rd[0]), ("Rd2", "Reduction term, mode II", f.rd[1]), ("Rd3", "Reduction term, modes III and IV", f.rd[2])] {
        p.worked("modes", id, "Rd", what, v, "");
    }
    p.compute(Compute::sealed("reduction", "Reduction terms", "modes", &["Rd1", "Rd2", "Rd3"], &["D", "Dr"], "KD for a small dowel; 4, 3.6 and 3.2 times Kθ for a large one.").uses("the largest angle to grain").cite(nds("Table 12.3.1B")));
    let t = nds("Table 12.3.1A");
    p.worked("modes", "Re", "Re", "Fem/Fes", f.re, "");
    p.compute(Compute::formula("re", "Bearing ratio Re", "modes", "Re", &["Fem", "Fes"], "Fem/Fes"));
    p.worked("modes", "k3", "k3", "Mode IIIs term", f.k3, "");
    p.compute(Compute::formula("k3", "k3", "modes", "k3", &["Re", "Fyb", "Dr", "Fem", "ls"], "-1 + sqrt(2*(1 + Re)/Re + 2*Fyb*(2 + Re)*Dr^2/(3*Fem*ls^2))").cite(t.clone()));
    if !f.double {
        p.worked("modes", "Rt", "Rt", "ℓm/ℓs", f.rt, "");
        p.compute(Compute::formula("rt", "Length ratio Rt", "modes", "Rt", &["lm", "ls"], "lm/ls"));
        p.worked("modes", "k1", "k1", "Mode II term", f.k1, "");
        p.compute(Compute::formula("k1", "k1", "modes", "k1", &["Re", "Rt"], "(sqrt(Re + 2*Re^2*(1 + Rt + Rt^2) + Rt^2*Re^3) - Re*(1 + Rt))/(1 + Re)").cite(t.clone()));
        p.worked("modes", "k2", "k2", "Mode IIIm term", f.k2, "");
        p.compute(Compute::formula("k2", "k2", "modes", "k2", &["Re", "Fyb", "Dr", "Fem", "lm"], "-1 + sqrt(2*(1 + Re) + 2*Fyb*(1 + 2*Re)*Dr^2/(3*Fem*lm^2))").cite(t.clone()));
    }
    let two = if f.double { "2*" } else { "" };
    let mut ids = Vec::new();
    for (m, z) in &f.modes {
        let (what, reads, expr): (_, &[&str], String) = match m.as_str() {
            "Im" => ("Mode Im, the main member crushes", &["Dr", "lm", "Fem", "Rd1"], "Dr*lm*Fem/Rd1".into()),
            "Is" => ("Mode Is, the side member crushes", &["Dr", "ls", "Fes", "Rd1"], format!("{two}Dr*ls*Fes/Rd1")),
            "II" => ("Mode II, the fastener turns", &["k1", "Dr", "ls", "Fes", "Rd2"], "k1*Dr*ls*Fes/Rd2".into()),
            "IIIm" => ("Mode IIIm, one hinge in the main member", &["k2", "Dr", "lm", "Fem", "Re", "Rd3"], "k2*Dr*lm*Fem/((1 + 2*Re)*Rd3)".into()),
            "IIIs" => ("Mode IIIs, one hinge near the side member", &["k3", "Dr", "ls", "Fem", "Re", "Rd3"], format!("{two}k3*Dr*ls*Fem/((2 + Re)*Rd3)")),
            _ => ("Mode IV, two hinges", &["Dr", "Rd3", "Fem", "Fyb", "Re"], format!("{two}Dr^2/Rd3*sqrt(2*Fem*Fyb/(3*(1 + Re)))")),
        };
        let id = format!("Z{m}");
        p.worked("modes", &id, &format!("Z{m}"), what, *z, "lb");
        p.compute(Compute::formula(&id, what, "modes", &id, reads, &expr).cite(t.clone()));
        ids.push(id);
    }
    let reads: Vec<&str> = ids.iter().map(String::as_str).collect();
    p.worked("modes", "Z", "Z", "Reference lateral value", f.z, "lb").note(format!("mode {} governs", f.governs));
    p.compute(Compute::formula("Z", "Smallest yield mode", "modes", "Z", &reads, &format!("min({})", reads.join(", "))).cite(nds("12.3")));

    for (id, sym, what, v) in [
        ("CM", "CM", "Wet service factor", f.cm),
        ("Ct", "Ct", "Temperature factor", f.ct),
        ("Cg", "Cg", "Group action factor", f.cg),
        ("Cdel", "CΔ", "Geometry factor", f.c_delta),
        ("Ceg", "Ceg", "End grain factor", f.ceg),
        ("Ctn", "Ctn", "Toe-nail factor", f.ctn),
        ("C", "C", "Other factor", f.other),
        ("CMw", "CM", "Wet service factor, withdrawal", f.cm_w),
        ("Cegw", "Ceg", "End grain factor, withdrawal", f.ceg_w),
        ("Ctnw", "Ctn", "Toe-nail factor, withdrawal", f.ctn_w),
    ] {
        p.worked("factors", id, sym, what, v, "");
    }
    p.compute(
        Compute::sealed("factors", "Adjustment factors", "factors", &["CM", "Ct", "Cg", "Cdel", "Ceg", "Ctn", "C", "CMw", "Cegw", "Ctnw"], &["D", "ls", "lm"], "Moisture, temperature, group action by Eq. 11.3-1, geometry from the distances, end grain and toe-nails, or the engineer's values.")
            .uses("moisture, temperature and the layout")
            .cite(nds("Table 11.3.1"))
            .cite(nds("Eq. 11.3-1"))
            .cite(nds("12.5.1")),
    );
    p.worked("factors", "Zall", "Z′/CD", "Lateral value of one, every factor but CD", f.z_all, "lb");
    p.compute(Compute::formula("zall", "Adjusted lateral value", "factors", "Zall", &["Z", "CM", "Ct", "Cg", "Cdel", "Ceg", "Ctn", "C"], "Z*CM*Ct*Cg*Cdel*Ceg*Ctn*C").cite(nds("Table 11.3.1")));
    p.worked("factors", "n", "n", "Fasteners sharing the force", f.n, "");
    p.input("factors", "rows", "rows", "Rows", f.rows, "");
    if i.layout == Layout::Line {
        p.input("factors", "run", "run", "Length of the run", i.run_ft, "ft");
        p.input("factors", "s", "s", "Spacing", i.spacing_in, "in");
        p.compute(Compute::formula("n", "Fasteners along the run", "factors", "n", &["rows", "run", "s"], "rows*run*12/s"));
    } else {
        p.input("factors", "per_row", "per row", "Fasteners in a row", f.per_row, "");
        p.compute(Compute::formula("n", "Fasteners in the group", "factors", "n", &["rows", "per_row"], "rows*per_row"));
    }
    if let Some((least, have)) = tightest(f) {
        p.worked("factors", "least", "least", "Least distance allowed, the tightest one", least, "in");
        p.worked("factors", "have", "there", "That distance as built", have, "in");
        p.compute(Compute::sealed("distances", "Spacing, end and edge distances", "factors", &["least", "have"], &["D", "ls", "lm"], "Compares each distance with its least value and keeps the tightest.").uses("the layout").cite(nds("12.5.1")));
    }

    p.worked("pull", "W", "W", "Withdrawal value (0: may not be loaded so)", f.w, "lb/in");
    let expr = match i.fastener {
        Fastener::Nail => Some(("1380*Gm^2.5*D", "12.2.3")),
        Fastener::WoodScrew => Some(("2850*Gm^2*D", "12.2.2")),
        Fastener::Lag => Some(("1800*Gm^1.5*D^0.75", "12.2.1")),
        Fastener::Bolt => None,
    };
    match expr {
        Some((e, loc)) if o.w.is_none() && f.no_pull.is_empty() => {
            p.compute(Compute::formula("w", "Withdrawal value", "pull", "W", &["Gm", "D"], e).cite(nds(loc)));
        }
        _ => {
            p.compute(Compute::sealed("w", "Withdrawal value", "pull", &["W"], &[], "The engineer's value, or none where the code allows none.").uses("the fastener").cite(nds("12.2")));
        }
    }
    p.worked("pull", "Wall", "W′p/CD", "Withdrawal of one, every factor but CD", f.w_all, "lb");
    p.compute(Compute::formula("wall", "Adjusted withdrawal value", "pull", "Wall", &["W", "pt", "CMw", "Ct", "Cegw", "Ctnw"], "W*pt*CMw*Ct*Cegw*Ctnw").cite(nds("Table 11.3.1")));
    if r.items.iter().any(|x| x.name == "Head pull-through") {
        p.worked("pull", "DH", "DH", "Head diameter", f.head_d, "in");
        p.compute(Compute::sealed("head", "Nail head", "pull", &["DH"], &[], "Reads the head diameter of the nail picked.").uses("the nail picked").cite(nds("Table L4")));
        p.worked("pull", "WH", "WH", "Head pull-through value", f.head, "lb");
        if o.wh.is_none() {
            p.compute(Compute::formula("wh", "Head pull-through value", "pull", "WH", &["DH", "Gs", "ls"], "690*3.141592653589793*DH*Gs^2*min(ls, 2.5*DH)").cite(nds("12.2.5")));
        } else {
            p.compute(Compute::sealed("wh", "Head pull-through value", "pull", &["WH"], &[], "The engineer's value.").uses("the engineer's value").cite(nds("12.2.5")));
        }
        p.worked("pull", "WHall", "WH′/CD", "Head pull-through of one, every factor but CD", f.head_all, "lb");
        p.compute(Compute::formula("whall", "Adjusted head pull-through", "pull", "WHall", &["WH", "CM", "Ct"], "WH*CM*Ct"));
    }
}

/// The Rust inside the sealed nodes.
pub fn kernels(i: &ConnectionInput, r: &ConnectionResult) -> Kernels {
    let mut k = Kernels::new();
    let i = std::sync::Arc::new(i.clone());
    {
        let i = i.clone();
        // The model the sheet settled on; new forces do not trade it.
        let model = r.hardware.as_ref().map(|h| h.model.clone()).unwrap_or_default();
        k.add("combos", move |reads| {
            let row = |ids: [&str; 6]| -> Result<_, String> {
                let v = ids.map(|id| reads.get(id));
                let mut cases = Vec::new();
                for (c, v) in ["dead", "live", "snow", "roof_live", "wind", "seismic"].iter().zip(v) {
                    cases.push((*c, v?));
                }
                Ok(vec![typed("page", &cases)])
            };
            let mut t = (*i).clone();
            t.loads = Default::default();
            t.forces = row(MAIN)?;
            t.pull = row(PULL)?;
            t.lateral_w_lb = reads.get("HW")?;
            t.lateral_e_lb = reads.get("HE")?;
            if t.kind != Kind::Fasteners && t.model.trim().is_empty() {
                t.own = t.own_now();
                t.own.stock.clear();
                t.model = model.clone();
            }
            Ok(handed(&check(&t)?))
        });
    }
    if let Some(h) = &r.hardware {
        let n = h.n;
        k.add("count", move |_| Ok(vec![n]));
        return k;
    }
    let calc = |i: &std::sync::Arc<ConnectionInput>, f: fn(&FastenerCalc) -> Vec<f64>| {
        let i = i.clone();
        move |_: &ses_calc::evaluate::Reads<'_>| Ok(f(&fasteners::fastener(&i)?))
    };
    k.add("size", calc(&i, |f| vec![f.d, f.dr, f.tip, f.fyb]));
    k.add("gravity", calc(&i, |f| vec![f.g_main, f.g_side]));
    k.add("lengths", calc(&i, |f| vec![f.ls, f.lm, f.p, f.p_min, f.pt]));
    k.add("bearing", calc(&i, |f| vec![f.fem, f.fes]));
    k.add("reduction", calc(&i, |f| f.rd.to_vec()));
    k.add("factors", calc(&i, |f| vec![f.cm, f.ct, f.cg, f.c_delta, f.ceg, f.ctn, f.other, f.cm_w, f.ceg_w, f.ctn_w]));
    k.add("distances", calc(&i, |f| tightest(f).map_or(vec![0.0, 0.0], |t| vec![t.0, t.1])));
    k.add("w", calc(&i, |f| vec![f.w]));
    k.add("head", calc(&i, |f| vec![f.head_d]));
    k.add("wh", calc(&i, |f| vec![f.head]));
    k
}
