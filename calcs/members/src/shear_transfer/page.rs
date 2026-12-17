//! The diaphragm to wall shear transfer page as a bigraph (ADR 0100; plan
//! stage F, wood family).
//!
//! Every step of the load path is a formula node: unit shear, dowel bearing,
//! the six NDS yield modes, Z′, nails and clips per foot. The Rust stays
//! inside small sealed nodes with plain names: the ASD factors on W and E,
//! the load duration factor, the nail's size and the clip's catalog value.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::Kernels;
use ses_calc::page::{CodeRef, Compute, Page};
use ses_wood::joist::NDS;
use ses_wood::shear_transfer::{TransferCheck, TransferInput, clip, nail};

use super::ID;

fn nds(loc: &str) -> CodeRef {
    CodeRef::new(NDS, loc)
}

/// The page of a stored run; `None` when the input or result does not read.
pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: TransferInput = serde_json::from_value(input.clone()).ok()?;
    let r: TransferCheck = serde_json::from_value(outcome.result.clone()).ok()?;
    Some(page_of(&i, &r))
}

pub fn page_of(i: &TransferInput, r: &TransferCheck) -> Page {
    let y = &r.nail;
    let mode = |n: &str| y.modes.iter().find(|(m, _)| m == n).map_or(f64::NAN, |(_, z)| *z);
    let re = y.fem / y.fes;
    let rt = y.lm / y.ls;
    let mut p = Page::new(ID);
    p.pod("shear", "Unit shear at the wall")
        .pod("nail", "One edge nail")
        .pod("modes", "Yield modes (Table 12.3.1A)")
        .pod("nails", "Sheathing to blocking")
        .pod("clips", "Blocking to top plate")
        .pod("result", "Result");

    // Unit shear.
    p.input("shear", "Lw", "L", "Length of the wall line", i.length_ft, "ft");
    p.input("shear", "W", "W", "Diaphragm line force from wind (strength)", i.wind_lb, "lb");
    p.input("shear", "E", "E", "Diaphragm line force from seismic (strength)", i.seismic_lb, "lb");
    p.worked("shear", "kW", "kW", "ASD factor on W", r.k_w, "").note(r.row_w.clone());
    p.worked("shear", "kE", "kE", "ASD factor on E", r.k_e, "").note(r.row_e.clone());
    let asce = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    p.compute(
        Compute::sealed("asd", "ASD factors on wind and seismic", "shear", &["kW", "kE"], &[], "Takes the largest factor on W and on E among the ASD combinations of the adopted ASCE 7.")
            .uses("the adopted ASCE 7 edition")
            .cite(CodeRef::new(asce, "2.4.1")),
    );
    p.worked("shear", "vW", "vW", "ASD unit shear from wind", r.v_w, "plf");
    p.compute(Compute::formula("vW", "Unit shear from wind", "shear", "vW", &["kW", "W", "Lw"], "kW*max(W, 0)/Lw"));
    p.worked("shear", "vE", "vE", "ASD unit shear from seismic", r.v_e, "plf");
    p.compute(Compute::formula("vE", "Unit shear from seismic", "shear", "vE", &["kE", "E", "Lw"], "kE*max(E, 0)/Lw"));
    p.worked("shear", "v", "v", "Unit shear to transfer", r.v, "plf").note(format!("{} governs", r.governs));
    p.compute(Compute::formula("v", "Unit shear to transfer", "shear", "v", &["vW", "vE"], "max(vW, vE)"));

    // One nail.
    p.worked("nail", "D", "D", &format!("Shank diameter of a {}", i.nail), y.d, "in");
    p.worked("nail", "len", "ℓ", "Nail length", y.ls + y.lm, "in");
    p.worked("nail", "Fyb", "Fyb", "Bending yield strength", y.fyb, "psi");
    p.compute(Compute::sealed("nail_size", "Nail size", "nail", &["D", "len", "Fyb"], &[], "Reads the shank diameter and length of the nail named, and Fyb for that diameter.").uses("the nail named").cite(nds("Table 12.3.3")));
    p.input("nail", "ls", "ℓs", "Sheathing thickness (side member)", y.ls, "in");
    p.input("nail", "Gs", "Gs", "Specific gravity of the sheathing", i.sheathing_g, "");
    p.input("nail", "Gf", "Gm", "Specific gravity of the blocking", i.framing_g, "");
    p.worked("nail", "lm", "ℓm", "Penetration into the blocking", y.lm, "in");
    p.compute(Compute::formula("lm", "Penetration into the blocking", "nail", "lm", &["len", "ls"], "len - ls"));
    p.worked("nail", "Fes", "Fes", "Dowel bearing strength, sheathing", y.fes, "psi");
    p.compute(Compute::formula("fes", "Dowel bearing, sheathing", "nail", "Fes", &["Gs"], "16600*Gs^1.84").cite(nds("Table 12.3.3")));
    p.worked("nail", "Fem", "Fem", "Dowel bearing strength, blocking", y.fem, "psi");
    p.compute(Compute::formula("fem", "Dowel bearing, blocking", "nail", "Fem", &["Gf"], "16600*Gf^1.84").cite(nds("Table 12.3.3")));
    p.worked("nail", "Re", "Re", "Fem/Fes", re, "");
    p.compute(Compute::formula("re", "Bearing ratio Re", "nail", "Re", &["Fem", "Fes"], "Fem/Fes"));
    p.worked("nail", "Rt", "Rt", "ℓm/ℓs", rt, "");
    p.compute(Compute::formula("rt", "Length ratio Rt", "nail", "Rt", &["lm", "ls"], "lm/ls"));
    p.worked("nail", "Rd", "Rd", "Reduction term (KD for D ≤ 0.17 in.)", y.rd, "");
    p.compute(Compute::formula("rd", "Reduction term Rd", "nail", "Rd", &["D"], "if(D <= 0.17, 2.2, 10*D + 0.5)").cite(nds("Table 12.3.1B")));

    // Yield modes.
    let k1 = ((re + 2.0 * re * re * (1.0 + rt + rt * rt) + rt * rt * re.powi(3)).sqrt() - re * (1.0 + rt)) / (1.0 + re);
    let k2 = -1.0 + (2.0 * (1.0 + re) + 2.0 * y.fyb * (1.0 + 2.0 * re) * y.d * y.d / (3.0 * y.fem * y.lm * y.lm)).sqrt();
    let k3 = -1.0 + (2.0 * (1.0 + re) / re + 2.0 * y.fyb * (2.0 + re) * y.d * y.d / (3.0 * y.fem * y.ls * y.ls)).sqrt();
    let t = nds("Table 12.3.1A");
    p.worked("modes", "k1", "k1", "Mode II term", k1, "");
    p.compute(Compute::formula("k1", "k1", "modes", "k1", &["Re", "Rt"], "(sqrt(Re + 2*Re^2*(1 + Rt + Rt^2) + Rt^2*Re^3) - Re*(1 + Rt))/(1 + Re)").cite(t.clone()));
    p.worked("modes", "k2", "k2", "Mode IIIm term", k2, "");
    p.compute(Compute::formula("k2", "k2", "modes", "k2", &["Re", "Fyb", "D", "Fem", "lm"], "-1 + sqrt(2*(1 + Re) + 2*Fyb*(1 + 2*Re)*D^2/(3*Fem*lm^2))").cite(t.clone()));
    p.worked("modes", "k3", "k3", "Mode IIIs term", k3, "");
    p.compute(Compute::formula("k3", "k3", "modes", "k3", &["Re", "Fyb", "D", "Fem", "ls"], "-1 + sqrt(2*(1 + Re)/Re + 2*Fyb*(2 + Re)*D^2/(3*Fem*ls^2))").cite(t.clone()));
    for (id, label, reads, expr) in [
        ("ZIm", "Mode Im, blocking crushes", &["D", "lm", "Fem", "Rd"][..], "D*lm*Fem/Rd"),
        ("ZIs", "Mode Is, sheathing crushes", &["D", "ls", "Fes", "Rd"][..], "D*ls*Fes/Rd"),
        ("ZII", "Mode II, nail rotates", &["k1", "D", "ls", "Fes", "Rd"][..], "k1*D*ls*Fes/Rd"),
        ("ZIIIm", "Mode IIIm, one hinge in the blocking", &["k2", "D", "lm", "Fem", "Re", "Rd"][..], "k2*D*lm*Fem/((1 + 2*Re)*Rd)"),
        ("ZIIIs", "Mode IIIs, one hinge in the sheathing", &["k3", "D", "ls", "Fem", "Re", "Rd"][..], "k3*D*ls*Fem/((2 + Re)*Rd)"),
        ("ZIV", "Mode IV, two hinges", &["D", "Rd", "Fem", "Fyb", "Re"][..], "D^2/Rd*sqrt(2*Fem*Fyb/(3*(1 + Re)))"),
    ] {
        let name = &id[1..];
        p.worked("modes", id, &format!("Z{name}"), label, mode(name), "lb");
        p.compute(Compute::formula(id, label, "modes", id, reads, expr).cite(t.clone()));
    }
    p.worked("modes", "Z", "Z", "Reference lateral value of one nail", y.z, "lb").note(format!("mode {} governs", y.governs));
    p.compute(Compute::formula("Z", "Smallest yield mode", "modes", "Z", &["ZIm", "ZIs", "ZII", "ZIIIm", "ZIIIs", "ZIV"], "min(ZIm, ZIs, ZII, ZIIIm, ZIIIs, ZIV)").cite(nds("12.3")));

    // Sheathing to blocking.
    p.worked("nails", "CD", "CD", "Load duration, wind and seismic (ten minutes)", r.cd, "");
    p.compute(Compute::sealed("duration", "Load duration factor", "nails", &["CD"], &[], "Reads CD for ten minutes from Table 2.3.2.").cite(nds("Table 2.3.2")));
    p.worked("nails", "Zp", "Z′", "Adjusted lateral value", r.z_adj, "lb");
    p.compute(Compute::formula("zp", "Adjusted lateral value Z′", "nails", "Zp", &["Z", "CD"], "Z*CD").cite(nds("Table 11.3.1")));
    p.input("nails", "sn", "sn", "Edge nail spacing", i.nail_spacing_in, "in");
    p.worked("nails", "npf", "n", "Nails per foot", r.nails_per_ft, "/ft");
    p.compute(Compute::formula("npf", "Nails per foot", "nails", "npf", &["sn"], "12/sn"));
    let nail_item = &r.items[0];
    p.worked("nails", "nail_cap", "n Z′", "Allowed unit shear, edge nails", nail_item.capacity, "plf");
    p.compute(Compute::formula("nail_cap", "Allowed unit shear, edge nails", "nails", "nail_cap", &["Zp", "npf"], "Zp*npf"));
    p.result("nails", "nail_ratio", "v/nZ′", "Edge nails", nail_item.ratio, "");
    p.compute(Compute::formula("nail_ratio", "Edge nail check", "nails", "nail_ratio", &["v", "nail_cap"], "v/nail_cap"));

    // Blocking to top plate.
    p.worked("clips", "clip", "Pclip", "Allowable load of one clip (160 column)", r.clip_lb, "lb").note(r.clip_what.clone());
    p.compute(Compute::sealed("clip", "Clip value", "clips", &["clip"], &[], "Reads the maker's allowable in-plane load of the clip named, the smaller direction, for the framing species group.").uses("the clip named and the framing species group"));
    p.input("clips", "sc", "sc", "Clip spacing", i.clip_spacing_in, "in");
    p.worked("clips", "cpf", "n", "Clips per foot", r.clips_per_ft, "/ft");
    p.compute(Compute::formula("cpf", "Clips per foot", "clips", "cpf", &["sc"], "12/sc"));
    let clip_item = &r.items[1];
    p.worked("clips", "clip_cap", "n Pclip", "Allowed unit shear, clips", clip_item.capacity, "plf");
    p.compute(Compute::formula("clip_cap", "Allowed unit shear, clips", "clips", "clip_cap", &["clip", "cpf"], "clip*cpf"));
    p.result("clips", "clip_ratio", "v/nPclip", "Clips", clip_item.ratio, "");
    p.compute(Compute::formula("clip_ratio", "Clip check", "clips", "clip_ratio", &["v", "clip_cap"], "v/clip_cap"));

    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &["nail_ratio", "clip_ratio"], "max(nail_ratio, clip_ratio)"));
    p
}

/// The Rust inside the shear transfer page's sealed nodes.
pub fn kernels(i: &TransferInput, _r: &TransferCheck) -> Kernels {
    let mut k = Kernels::new();
    let asce7 = i.asce7.clone();
    k.add("asd", move |_| {
        let rows = ses_wood::combos::asd(&asce7, true)?;
        let top = |j: usize| rows.iter().map(|c| c.k[j]).filter(|x| *x > 0.0).fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))));
        Ok(vec![top(4).ok_or("no ASD row with wind")?, top(5).ok_or("no ASD row with seismic")?])
    });
    k.add("duration", |_| Ok(vec![ses_wood::combos::cd("ten_minutes")?]));
    let name = i.nail.clone();
    k.add("nail_size", move |_| {
        let (d, l, fyb) = nail(&name).ok_or_else(|| format!("\"{name}\" is not a nail SES knows"))?;
        Ok(vec![d, l, fyb])
    });
    let (c, spf) = (i.clip.clone(), i.spf);
    k.add("clip", move |_| {
        let (df, sp, _) = clip(&c).ok_or_else(|| format!("\"{c}\" is not a clip SES has values for"))?;
        Ok(vec![if spf { sp } else { df }])
    });
    k
}
