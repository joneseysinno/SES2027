//! AISC 360-22 structural steel member checks.

pub mod shapes;

use ses_check::{
    BeamDemand, BeamMaterial, BeamOption, CaseLoad, CaseLoads, Check, ColumnDemand, ColumnMaterial,
    ColumnOption, DesignMethod, DiaphragmMaterial, MaterialId, MemberOption, Step,
    WallMaterial, aisc,
};

pub use shapes::{WShape, common_w_shapes};

pub struct Steel;

impl BeamMaterial for Steel {
    fn material(&self) -> MaterialId {
        MaterialId::Steel
    }

    fn design_beam(&self, demand: &BeamDemand) -> Vec<BeamOption> {
        let mut options = Vec::new();
        for shape in common_w_shapes() {
            options.push(check_beam(demand, shape));
        }
        options.sort_by(|a, b| {
            a.option
                .ratio
                .partial_cmp(&b.option.ratio)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        options
    }
}

impl ColumnMaterial for Steel {
    fn material(&self) -> MaterialId {
        MaterialId::Steel
    }

    fn design_column(&self, demand: &ColumnDemand) -> Vec<ColumnOption> {
        let shape = common_w_shapes()
            .into_iter()
            .find(|s| s.name == "W8×31")
            .unwrap_or_else(|| common_w_shapes()[0]);
        let fy = 50.0; // ksi
        let ag = shape.area;
        let ry = shape.ry;
        let k_l = demand.length_ft * 12.0; // in, K=1
        let slenderness = if ry > 0.0 { k_l / ry } else { 999.0 };
        let e = 29_000.0;
        let fe = std::f64::consts::PI.powi(2) * e / slenderness.powi(2);
        let fcr = if slenderness <= 4.71 * (e / fy).sqrt() {
            0.658_f64.powf(fy / fe) * fy
        } else {
            0.877 * fe
        };
        let pn = fcr * ag; // kips if area in in² and fcr in ksi
        let phi_pn = 0.9 * pn;
        let loads = ses_codes::combos::Loads::axial(&demand.loads);
        let pu = ses_codes::combos::governing(&demand.asce7, ses_codes::combos::Set::Strength, &loads)
            .map(|c| c.apply(&loads))
            .unwrap_or(f64::INFINITY)
            / 1000.0;
        let ratio = if phi_pn > 0.0 {
            pu / phi_pn
        } else {
            f64::INFINITY
        };
        vec![ColumnOption {
            option: MemberOption {
                material: MaterialId::Steel,
                method: DesignMethod::Strength,
                section: format!("{} Fy={fy} ksi", shape.name),
                message: if ratio <= 1.0 {
                    "Steel column passes AISC E3 (LRFD).".into()
                } else {
                    "Steel column exceeds φcPn.".into()
                },
                passes: ratio <= 1.0,
                ratio,
                self_weight: shape.weight * demand.length_ft,
                steps: vec![Step {
                    n: "1".into(),
                    title: "Compressive strength φcPn".into(),
                    refs: vec![aisc("E3", "Flexural buckling of members without slender elements")],
                    formula: "φcPn = 0.90 Fcr Ag".into(),
                    subst: format!("KL/r={slenderness:.1}; Fcr={fcr:.1} ksi"),
                    result: format!("{phi_pn:.1} kips"),
                    check: Some(Check {
                        ok: ratio <= 1.0,
                        text: format!("Pu / φcPn = {:.2}", ratio),
                        ratio: Some(ratio),
                    }),
                    note: String::new(),
                }],
                link: CaseLoads::default(),
            },
        }]
    }
}

impl WallMaterial for Steel {
    fn material(&self) -> MaterialId {
        MaterialId::Steel
    }
}

impl DiaphragmMaterial for Steel {
    fn material(&self) -> MaterialId {
        MaterialId::Steel
    }
}

fn check_beam(demand: &BeamDemand, shape: WShape) -> BeamOption {
    let fy = 50.0_f64; // ksi
    let l = demand.span_ft;
    // The governing row of the project's ASCE 7 2.3.1 (code library).
    let loads = ses_codes::combos::Loads::axial(&demand.loads_plf);
    let wu = ses_codes::combos::governing(&demand.asce7, ses_codes::combos::Set::Strength, &loads)
        .map(|c| c.apply(&loads))
        .unwrap_or(f64::INFINITY)
        / 1000.0; // kip/ft
    let mu = wu * l * l / 8.0; // kip-ft
    let vu = wu * l / 2.0; // kips

    // Compact W, Lb <= Lp → Mp = Fy Zx, φb = 0.90 (AISC F2)
    let mp = fy * shape.zx / 12.0; // kip-ft
    let phi_mn = 0.90 * mp;
    // Shear Ch. G: φv Vn = 1.00 × 0.6 Fy Aw Cv1 with Cv1=1.0 for most W webs
    let aw = shape.d * shape.tw;
    let phi_vn = 1.00 * 0.6 * fy * aw;

    let ratio_m = if phi_mn > 0.0 {
        mu / phi_mn
    } else {
        f64::INFINITY
    };
    let ratio_v = if phi_vn > 0.0 {
        vu / phi_vn
    } else {
        f64::INFINITY
    };
    let ratio = ratio_m.max(ratio_v);
    let braced = demand.unbraced_ft <= shape.lp;
    let mut link = CaseLoads::default();
    for load in &demand.loads_plf.loads {
        let r = load.axial * l / 2.0;
        link.push(CaseLoad::new(load.case, r, 0.0, 0.0));
    }

    BeamOption {
        option: MemberOption {
            material: MaterialId::Steel,
            method: DesignMethod::Strength,
            section: format!("{} Fy={fy} ksi", shape.name),
            message: if !braced {
                "Unbraced length exceeds Lp; LTB not checked in this build.".into()
            } else if ratio <= 1.0 {
                "Steel beam passes AISC F2 / G (LRFD).".into()
            } else {
                "Steel beam exceeds φMn or φVn.".into()
            },
            passes: braced && ratio <= 1.0,
            ratio: if braced { ratio } else { f64::INFINITY },
            self_weight: shape.weight,
            steps: vec![
                Step {
                    n: "1".into(),
                    title: "Flexural strength φbMn (Lb ≤ Lp)".into(),
                    refs: vec![aisc("F2.1", "Yielding (plastic moment)")],
                    formula: "φbMn = 0.90 Mp = 0.90 Fy Zx".into(),
                    subst: format!("Zx={:.1} in³; Lp={:.1} ft", shape.zx, shape.lp),
                    result: format!("{phi_mn:.1} kip-ft"),
                    check: Some(Check {
                        ok: braced && ratio_m <= 1.0,
                        text: format!("Mu / φbMn = {:.2}", ratio_m),
                        ratio: Some(ratio_m),
                    }),
                    note: String::new(),
                },
                Step {
                    n: "2".into(),
                    title: "Shear strength φvVn".into(),
                    refs: vec![aisc("G2.1", "Shear strength")],
                    formula: "φvVn = 1.00 × 0.6 Fy Aw".into(),
                    subst: format!("Aw = d tw = {:.2} in²", aw),
                    result: format!("{phi_vn:.1} kips"),
                    check: Some(Check {
                        ok: ratio_v <= 1.0,
                        text: format!("Vu / φvVn = {:.2}", ratio_v),
                        ratio: Some(ratio_v),
                    }),
                    note: String::new(),
                },
            ],
            link,
        },
        max_moment: mu * 1000.0, // lb-ft for consistency with other materials' reporting
        max_shear: vu * 1000.0,
        deflection_in: 0.0,
    }
}
