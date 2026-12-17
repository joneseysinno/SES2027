//! The floor joist page as a bigraph (ADR 0100; plan stage F, wood family).
//!
//! Loads, moments, shears, capacities and deflections are formula nodes the
//! engineer can read. The Rust stays inside three sealed nodes with plain
//! names: the reference values (keyed by species and grade), the NDS
//! adjustment factors, and the maker's values of an I-joist.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::Kernels;
use ses_calc::page::{CodeRef, Compute, Page};
use ses_wood::joist::{JoistCheck, JoistSection, NDS, ijoist, nds_factors};
use ses_wood::lumber::values;
use ses_wood::section::SawnSection;

use super::{FloorJoistInput, ID};

fn nds(loc: &str) -> CodeRef {
    CodeRef::new(NDS, loc)
}

/// The page of a stored run; `None` when the input or result does not read.
pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: FloorJoistInput = serde_json::from_value(input.clone()).ok()?;
    let r: JoistCheck = serde_json::from_value(outcome.result.clone()).ok()?;
    page_of(&i, &r)
}

/// CD for occupancy live (ten years) from the code library.
fn cd_live() -> Option<f64> {
    ses_codes::catalog()
        .edition(NDS)
        .and_then(|e| e.provision("Table 2.3.2"))
        .and_then(|p| p.lookups.first())
        .and_then(|l| l.value(&["ten_years"], "CD"))
}

pub fn page_of(i: &FloorJoistInput, r: &JoistCheck) -> Option<Page> {
    let d = &i.demand;
    let sec = &i.section;
    let n = sec.plies() as f64;
    let l = d.span_ft;
    let mut p = Page::new(ID);
    p.pod("loads", "Loads on one joist")
        .pod("section", "Section")
        .pod("material", "Material")
        .pod("bending", "Bending")
        .pod("shear", "Shear")
        .pod("deflection", "Deflection")
        .pod("result", "Result");

    // Loads (simply supported, uniform).
    p.input("loads", "L", "L", "Span", l, "ft");
    p.input("loads", "s", "s", "Joist spacing", d.spacing_in, "in");
    p.input("loads", "qD", "qD", "Floor dead load", d.dead_psf, "psf");
    p.input("loads", "qL", "qL", "Floor live load", d.live_psf, "psf");
    let trib = d.spacing_in / 12.0;
    p.worked("loads", "trib", "t", "Tributary width", trib, "ft");
    p.compute(Compute::formula("trib", "Tributary width", "loads", "trib", &["s"], "s/12"));
    p.worked("loads", "wD", "wD", "Dead line load", r.dead_plf, "plf");
    p.compute(Compute::formula("wD", "Dead line load", "loads", "wD", &["qD", "trib"], "qD*trib"));
    p.worked("loads", "wL", "wL", "Live line load", r.live_plf, "plf");
    p.compute(Compute::formula("wL", "Live line load", "loads", "wL", &["qL", "trib"], "qL*trib"));
    p.worked("loads", "w", "w", "Dead + live line load", r.dead_plf + r.live_plf, "plf");
    p.compute(Compute::formula("w", "Dead + live line load", "loads", "w", &["wD", "wL"], "wD + wL"));
    p.worked("loads", "R", "R", "Support reaction, dead + live", r.reaction_lb, "lb");
    p.compute(Compute::formula("reaction", "Support reaction", "loads", "R", &["w", "L"], "w*L/2"));

    // Section.
    p.input("section", "n", "n", &format!("Plies of {}", r.section), n, "");
    let cd = match sec {
        JoistSection::Sawn { nominal, species, grade, .. } => {
            let s = SawnSection::from_nominal(*nominal);
            let v = values(*species, *grade);
            let f = nds_factors(*nominal, d.spacing_in <= 24.0).ok()?;
            p.input("section", "b", "b", "Width of one ply", s.b, "in");
            p.input("section", "d", "d", "Depth", s.d, "in");
            p.worked("section", "A", "A", "Area of one ply", s.area, "in²");
            p.compute(Compute::formula("area", "Area", "section", "A", &["b", "d"], "b*d"));
            p.worked("section", "S", "S", "Section modulus of one ply", s.s, "in³");
            p.compute(Compute::formula("modulus", "Section modulus", "section", "S", &["b", "d"], "b*d^2/6"));
            p.worked("section", "I", "I", "Moment of inertia of one ply", s.i, "in⁴");
            p.compute(Compute::formula("inertia", "Moment of inertia", "section", "I", &["b", "d"], "b*d^3/12"));

            for (id, sym, label, x) in [
                ("Fb", "Fb", "Reference bending value", v.fb),
                ("Fv", "Fv", "Reference shear value", v.fv),
                ("E", "E", "Modulus of elasticity", v.e),
                ("CM", "CM", "Wet service factor", v.cm),
                ("Ct", "Ct", "Temperature factor", v.ct),
            ] {
                p.worked("material", id, sym, label, x, if id == "CM" || id == "Ct" { "" } else { "psi" });
            }
            p.compute(
                Compute::sealed("reference", "Reference design values", "material", &["Fb", "Fv", "E", "CM", "Ct"], &[], "Looks up Fb, Fv and E for the species and grade (Supplement Table 4A), and dry service at normal temperature.")
                    .uses("species and grade")
                    .key("species", species.key())
                    .key("grade", grade.key())
                    .cite(nds("Table 4A")),
            );
            for (id, sym, label, x) in [
                ("CDL", "CD", "Load duration, occupancy live (ten years)", f.cd_live),
                ("CDD", "CD", "Load duration, dead only (permanent)", f.cd_dead),
                ("Cr", "Cr", "Repetitive member factor", f.cr),
                ("CF", "CF", "Size factor on Fb", f.cf),
            ] {
                p.worked("material", id, sym, label, x, "");
            }
            p.compute(
                Compute::sealed("factors", "Adjustment factors", "material", &["CDL", "CDD", "Cr", "CF"], &["s"], "Reads CD from Table 2.3.2, Cr from 4.3.9 (three or more joists at 24 in or less) and CF for the depth from Table 4A.")
                    .uses("the nominal size")
                    .cite(nds("Table 2.3.2"))
                    .cite(nds("4.3.9"))
                    .cite(nds("Table 4A")),
            );

            // Bending (3.3).
            p.worked("bending", "M", "M", "Moment, dead + live", r.items[0].demand, "ft·lb");
            p.compute(Compute::formula("M", "Moment, dead + live", "bending", "M", &["w", "L"], "w*L^2/8"));
            p.worked("bending", "MD", "MD", "Moment, dead only", r.items[1].demand, "ft·lb");
            p.compute(Compute::formula("MD", "Moment, dead only", "bending", "MD", &["wD", "L"], "wD*L^2/8"));
            p.worked("bending", "Ma", "Fb′S", "Allowed moment, dead + live", r.items[0].capacity, "ft·lb");
            p.compute(Compute::formula("Ma", "Allowed moment, dead + live", "bending", "Ma", &["Fb", "CDL", "CM", "Ct", "CF", "Cr", "S", "n"], "Fb*CDL*CM*Ct*CF*Cr*S*n/12").cite(nds("3.3")));
            p.worked("bending", "MaD", "Fb′S", "Allowed moment, dead only", r.items[1].capacity, "ft·lb");
            p.compute(Compute::formula("MaD", "Allowed moment, dead only", "bending", "MaD", &["Fb", "CDD", "CM", "Ct", "CF", "Cr", "S", "n"], "Fb*CDD*CM*Ct*CF*Cr*S*n/12").cite(nds("3.3")));
            p.result("bending", "bend_ratio", "M/Fb′S", "Bending, dead + live", r.items[0].ratio, "");
            p.compute(Compute::formula("bend_ratio", "Bending check, dead + live", "bending", "bend_ratio", &["M", "Ma"], "M/Ma"));
            p.result("bending", "bendD_ratio", "MD/Fb′S", "Bending, dead only", r.items[1].ratio, "");
            p.compute(Compute::formula("bendD_ratio", "Bending check, dead only", "bending", "bendD_ratio", &["MD", "MaD"], "MD/MaD"));

            // Shear (3.4).
            p.worked("shear", "V", "V", "Shear, dead + live", r.items[2].demand, "lb");
            p.compute(Compute::formula("V", "Shear, dead + live", "shear", "V", &["w", "L"], "w*L/2"));
            p.worked("shear", "VD", "VD", "Shear, dead only", r.items[3].demand, "lb");
            p.compute(Compute::formula("VD", "Shear, dead only", "shear", "VD", &["wD", "L"], "wD*L/2"));
            p.worked("shear", "Va", "Fv′(2A/3)", "Allowed shear, dead + live", r.items[2].capacity, "lb");
            p.compute(Compute::formula("Va", "Allowed shear, dead + live", "shear", "Va", &["Fv", "CDL", "CM", "Ct", "A", "n"], "Fv*CDL*CM*Ct*(2/3)*A*n").cite(nds("3.4")));
            p.worked("shear", "VaD", "Fv′(2A/3)", "Allowed shear, dead only", r.items[3].capacity, "lb");
            p.compute(Compute::formula("VaD", "Allowed shear, dead only", "shear", "VaD", &["Fv", "CDD", "CM", "Ct", "A", "n"], "Fv*CDD*CM*Ct*(2/3)*A*n").cite(nds("3.4")));
            p.result("shear", "shear_ratio", "V/V′", "Shear, dead + live", r.items[2].ratio, "");
            p.compute(Compute::formula("shear_ratio", "Shear check, dead + live", "shear", "shear_ratio", &["V", "Va"], "V/Va"));
            p.result("shear", "shearD_ratio", "VD/V′", "Shear, dead only", r.items[3].ratio, "");
            p.compute(Compute::formula("shearD_ratio", "Shear check, dead only", "shear", "shearD_ratio", &["VD", "VaD"], "VD/VaD"));

            p.worked("deflection", "EI", "EI", "Bending stiffness", v.e * s.i * n, "lb·in²");
            p.compute(Compute::formula("EI", "Bending stiffness", "deflection", "EI", &["E", "I", "n"], "E*I*n"));
            f.cd_live
        }
        JoistSection::IJoist { key, .. } => {
            let j = ijoist(key)?;
            let cd = cd_live()?;
            p.worked("material", "Mp", "M", "Maker's allowable moment, one ply", j.moment_ft_lb, "ft·lb");
            p.worked("material", "Vp", "V", "Maker's allowable shear, one ply", j.shear_lb, "lb");
            p.worked("material", "EIp", "EI", "Maker's bending stiffness, one ply", j.ei, "lb·in²");
            p.compute(
                Compute::sealed("product", "Maker's values", "material", &["Mp", "Vp", "EIp"], &[], &format!("Reads the maker's allowable moment, shear and stiffness of the {} (100% load duration, dry).", j.label))
                    .uses("the I-joist picked"),
            );
            p.worked("material", "CDL", "CD", "Load duration, occupancy live (ten years)", cd, "");
            p.compute(Compute::sealed("factors", "Load duration factor", "material", &["CDL"], &[], "Reads CD for ten years from Table 2.3.2.").cite(nds("Table 2.3.2")));

            p.worked("bending", "M", "M", "Moment, dead + live", r.items[0].demand, "ft·lb");
            p.compute(Compute::formula("M", "Moment, dead + live", "bending", "M", &["w", "L"], "w*L^2/8"));
            p.worked("bending", "Ma", "M′", "Allowed moment", r.items[0].capacity, "ft·lb");
            p.compute(Compute::formula("Ma", "Allowed moment", "bending", "Ma", &["Mp", "CDL", "n"], "Mp*CDL*n"));
            p.result("bending", "bend_ratio", "M/M′", "Bending, dead + live", r.items[0].ratio, "");
            p.compute(Compute::formula("bend_ratio", "Bending check", "bending", "bend_ratio", &["M", "Ma"], "M/Ma"));

            p.worked("shear", "V", "V", "Shear, dead + live", r.items[1].demand, "lb");
            p.compute(Compute::formula("V", "Shear, dead + live", "shear", "V", &["w", "L"], "w*L/2"));
            p.worked("shear", "Va", "V′", "Allowed shear", r.items[1].capacity, "lb");
            p.compute(Compute::formula("Va", "Allowed shear", "shear", "Va", &["Vp", "CDL", "n"], "Vp*CDL*n"));
            p.result("shear", "shear_ratio", "V/V′", "Shear, dead + live", r.items[1].ratio, "");
            p.compute(Compute::formula("shear_ratio", "Shear check", "shear", "shear_ratio", &["V", "Va"], "V/Va"));

            p.worked("deflection", "EI", "EI", "Bending stiffness", j.ei * n, "lb·in²");
            p.compute(Compute::formula("EI", "Bending stiffness", "deflection", "EI", &["EIp", "n"], "EIp*n"));
            cd
        }
    };
    let _ = cd;

    // Deflection (3.5), bending only.
    let k = r.items.len();
    let (dl, dt) = (&r.items[k - 2], &r.items[k - 1]);
    p.input("deflection", "nL", "nL", "Live load limit, L/n", d.live_limit, "");
    p.input("deflection", "nT", "nT", "Total load limit, L/n", d.total_limit, "");
    p.worked("deflection", "dL", "ΔL", "Live load deflection", dl.demand, "in");
    p.compute(Compute::formula("dL", "Live load deflection", "deflection", "dL", &["wL", "L", "EI"], "5*(wL/12)*(L*12)^4/(384*EI)").cite(nds("3.5")));
    p.worked("deflection", "dT", "ΔT", "Total load deflection", dt.demand, "in");
    p.compute(Compute::formula("dT", "Total load deflection", "deflection", "dT", &["w", "L", "EI"], "5*(w/12)*(L*12)^4/(384*EI)").cite(nds("3.5")));
    p.worked("deflection", "limL", "L/nL", "Live load limit", dl.capacity, "in");
    p.compute(Compute::formula("limL", "Live load limit", "deflection", "limL", &["L", "nL"], "L*12/nL"));
    p.worked("deflection", "limT", "L/nT", "Total load limit", dt.capacity, "in");
    p.compute(Compute::formula("limT", "Total load limit", "deflection", "limT", &["L", "nT"], "L*12/nT"));
    p.result("deflection", "dL_ratio", "ΔL/(L/nL)", "Live load deflection", dl.ratio, "");
    p.compute(Compute::formula("dL_ratio", "Live load deflection check", "deflection", "dL_ratio", &["dL", "limL"], "dL/limL"));
    p.result("deflection", "dT_ratio", "ΔT/(L/nT)", "Total load deflection", dt.ratio, "");
    p.compute(Compute::formula("dT_ratio", "Total load deflection check", "deflection", "dT_ratio", &["dT", "limT"], "dT/limT"));

    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    let reads: Vec<&str> = ["bend_ratio", "bendD_ratio", "shear_ratio", "shearD_ratio", "dL_ratio", "dT_ratio"]
        .into_iter()
        .filter(|id| p.get(id).is_some())
        .collect();
    let expr = format!("max({})", reads.join(", "));
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &reads, &expr));
    Some(p)
}

/// The Rust inside the joist page's sealed nodes.
pub fn kernels(i: &FloorJoistInput) -> Kernels {
    let mut k = Kernels::new();
    match i.section.clone() {
        JoistSection::Sawn { nominal, species, grade, .. } => {
            k.add("reference", move |_| {
                let v = values(species, grade);
                Ok(vec![v.fb, v.fv, v.e, v.cm, v.ct])
            });
            k.add("factors", move |r| {
                let f = nds_factors(nominal, r.get("s")? <= 24.0)?;
                Ok(vec![f.cd_live, f.cd_dead, f.cr, f.cf])
            });
        }
        JoistSection::IJoist { key, .. } => {
            k.add("product", move |_| {
                let j = ijoist(&key).ok_or_else(|| format!("No I-joist {key} in the product list"))?;
                Ok(vec![j.moment_ft_lb, j.shear_lb, j.ei])
            });
            k.add("factors", |_| Ok(vec![cd_live().ok_or("NDS Table 2.3.2 is missing")?]));
        }
    }
    k
}
