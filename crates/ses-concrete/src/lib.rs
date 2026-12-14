//! ACI 318-19 concrete section capacity, organized by behavior.

pub mod axial;
pub mod beam;
pub mod column;
pub mod detailing;
pub mod flexure;
pub mod rebar;
pub mod shear;
pub mod wall;

use ses_check::{
    BeamDemand, BeamMaterial, BeamOption, CaseLoad, CaseLoads, Check, ColumnDemand, ColumnMaterial,
    ColumnOption, DesignMethod, LoadCase, MaterialId, MemberOption, Step, WallDemand, WallMaterial,
    WallOption, aci,
};

pub use axial::phi_pn_max;
pub use beam::{ConcreteBeamInput, ConcreteBeamResult, check_beam};
pub use flexure::{RectSection, WhitneyResult, as_min, phi_mn_rect};
pub use rebar::{Bar, Layer};
pub use shear::{OneWayShear, OneWayShearResult, lambda_s, one_way_shear, phi_vc_one_way, phi_vc_punching};

/// Elastic modulus of reinforcement, psi (ACI 318-19 20.2.2.2).
pub const ES: f64 = 29_000_000.0;

pub struct Concrete;

impl BeamMaterial for Concrete {
    fn material(&self) -> MaterialId {
        MaterialId::Concrete
    }

    fn design_beam(&self, demand: &BeamDemand) -> Vec<BeamOption> {
        // Trial section for the multi-material design aid. The concrete beam
        // check is `concrete.beam`, not this 12×24 option.
        // 12×24, 3#5 bottom, f′c = 4000 psi, fy = 60 ksi.
        let b = 12.0;
        let h = 24.0;
        let cover = 1.5;
        let bar = Bar::N5;
        let as_ = 3.0 * bar.area();
        let d = h - cover - bar.dia() / 2.0;
        let fc = 4000.0;
        let fy = 60_000.0;

        let (mu, vu, link) = beam_demands(demand);
        let flex = phi_mn_rect(RectSection {
            b,
            d,
            as_,
            fc,
            fy,
            pu: 0.0,
        });
        let shear = phi_vc_one_way(b, d, fc, false);

        let flex_ratio = if flex.phi_mn > 0.0 {
            mu / flex.phi_mn
        } else {
            f64::INFINITY
        };
        let shear_ratio = if shear > 0.0 {
            vu / shear
        } else {
            f64::INFINITY
        };
        let ratio = flex_ratio.max(shear_ratio);
        let passes = ratio <= 1.0 && flex.ok;
        let self_weight = b * h / 144.0 * 150.0; // plf for normalweight

        let steps = vec![
            Step {
                n: "1".into(),
                title: "Factored moment from ASCE 7 strength combinations".into(),
                refs: vec![aci("5.3.1", "Load combinations referred to the general building code")],
                formula: "M_u = max over combinations".into(),
                subst: format!("M_u = {:.0} lb-ft", mu),
                result: format!("{:.0} lb-ft", mu),
                check: None,
                note: String::new(),
            },
            Step {
                n: "2".into(),
                title: "Flexural strength φM_n".into(),
                refs: vec![
                    aci("22.2.2.4.1", "Equivalent rectangular stress block"),
                    aci("Table 21.2.2", "φ for tension-controlled sections"),
                ],
                formula: "φM_n = φ A_s f_y (d − a/2)".into(),
                subst: format!(
                    "a = {:.3} in.; φ = {:.2}; A_s = {:.2} in²",
                    flex.a, flex.phi, as_
                ),
                result: format!("{:.0} lb-ft", flex.phi_mn),
                check: Some(Check {
                    ok: flex_ratio <= 1.0,
                    text: format!("M_u / φM_n = {:.2}", flex_ratio),
                    ratio: Some(flex_ratio),
                }),
                note: String::new(),
            },
            Step {
                n: "3".into(),
                title: "One-way shear strength φV_c".into(),
                refs: vec![aci("Table 22.5.5.1", "V_c"), aci("Table 21.2.1", "φ = 0.75 for shear")],
                formula: "φV_c = 0.75 × 2λ√f'c b_w d".into(),
                subst: format!("b_w = {b} in.; d = {d:.2} in.; f'c = {fc} psi"),
                result: format!("{:.0} lb", shear),
                check: Some(Check {
                    ok: shear_ratio <= 1.0,
                    text: format!("V_u / φV_c = {:.2}", shear_ratio),
                    ratio: Some(shear_ratio),
                }),
                note: String::new(),
            },
        ];

        vec![BeamOption {
            option: MemberOption {
                material: MaterialId::Concrete,
                method: DesignMethod::Strength,
                section: format!("12×24 with 3#5, f'c={fc:.0} psi"),
                message: if passes {
                    "Concrete beam passes strength checks.".into()
                } else {
                    "Concrete beam exceeds strength.".into()
                },
                passes,
                ratio,
                self_weight,
                steps,
                link,
            },
            max_moment: mu,
            max_shear: vu,
            deflection_in: 0.0,
        }]
    }
}

impl WallMaterial for Concrete {
    fn material(&self) -> MaterialId {
        MaterialId::Concrete
    }

    fn design_wall(&self, demand: &WallDemand) -> Vec<WallOption> {
        // 12 in strip, #5 @ 12, same Whitney function as the beam.
        let b = demand.width_ft * 12.0;
        let h = 8.0;
        let bar = Bar::N5;
        let spacing = 12.0;
        let as_ = bar.area() * 12.0 / spacing;
        let d = h - 0.75 - bar.dia() / 2.0;
        let fc = 4000.0;
        let fy = 60_000.0;

        let mu = demand.loads.loads.iter().map(|l| l.moment.abs()).sum::<f64>() * 1.6;
        let pu = demand.loads.loads.iter().map(|l| l.axial).sum::<f64>() * 1.2;
        let flex = phi_mn_rect(RectSection {
            b,
            d,
            as_,
            fc,
            fy,
            pu,
        });
        let ratio = if flex.phi_mn > 0.0 {
            mu / flex.phi_mn
        } else {
            f64::INFINITY
        };
        vec![WallOption {
            option: MemberOption {
                material: MaterialId::Concrete,
                method: DesignMethod::Strength,
                section: format!("{h:.0} in. wall, {} @ {spacing} in.", bar.label()),
                message: if ratio <= 1.0 && flex.ok {
                    "Out-of-plane wall strip passes.".into()
                } else {
                    "Out-of-plane wall strip exceeds strength.".into()
                },
                passes: ratio <= 1.0 && flex.ok,
                ratio,
                self_weight: h / 12.0 * 150.0 * demand.width_ft,
                steps: Vec::new(),
                link: demand.loads.clone(),
            },
        }]
    }
}

impl ColumnMaterial for Concrete {
    fn material(&self) -> MaterialId {
        MaterialId::Concrete
    }

    fn design_column(&self, demand: &ColumnDemand) -> Vec<ColumnOption> {
        let b = 16.0;
        let h = 16.0;
        let fc = 4000.0;
        let fy = 60_000.0;
        let as_ = 4.0 * Bar::N7.area();
        let ag = b * h;
        let pn_max = phi_pn_max(ag, as_, fc, fy, false);
        let pu = demand
            .loads
            .loads
            .iter()
            .map(|l| match l.case {
                LoadCase::Dead => 1.2 * l.axial,
                LoadCase::Live => 1.6 * l.axial,
                _ => 1.0 * l.axial,
            })
            .sum::<f64>();
        let ratio = if pn_max > 0.0 { pu / pn_max } else { f64::INFINITY };
        vec![ColumnOption {
            option: MemberOption {
                material: MaterialId::Concrete,
                method: DesignMethod::Strength,
                section: format!("{b:.0}×{h:.0} with 4#7, f'c={fc:.0}"),
                message: if ratio <= 1.0 {
                    "Concrete column within φP_n,max (simplified).".into()
                } else {
                    "Concrete column exceeds φP_n,max.".into()
                },
                passes: ratio <= 1.0,
                ratio,
                self_weight: ag / 144.0 * 150.0 * demand.length_ft,
                steps: Vec::new(),
                link: CaseLoads::default(),
            },
        }]
    }
}

fn beam_demands(demand: &BeamDemand) -> (f64, f64, CaseLoads) {
    let l = demand.span_ft;
    let mut mu = 0.0_f64;
    let mut vu = 0.0_f64;
    let mut link = CaseLoads::default();
    // Simple span: wL²/8 and wL/2 per case, then strength factors for governing.
    for load in &demand.loads_plf.loads {
        let w = load.axial; // plf stored in axial for line loads
        let m = w * l * l / 8.0; // lb-ft
        let v = w * l / 2.0; // lb
        link.push(CaseLoad::new(load.case, v, 0.0, 0.0)); // left reaction = V
        let (fm, fv) = match load.case {
            LoadCase::Dead => (1.2, 1.2),
            LoadCase::Live | LoadCase::RoofLive | LoadCase::Snow | LoadCase::Rain => (1.6, 1.6),
            LoadCase::Wind | LoadCase::Seismic => (1.0, 1.0),
            LoadCase::Earth => (1.6, 1.6),
        };
        mu = mu.max(fm * m);
        vu = vu.max(fv * v);
        // Also accumulate absolute for a simple D+L check
        let _ = (m, v);
    }
    // Governing from summed strength combination 1.2D+1.6L
    let wd = demand.loads_plf.axial(LoadCase::Dead);
    let wl = demand.loads_plf.axial(LoadCase::Live)
        + demand
            .loads_plf
            .axial(LoadCase::Snow)
            .max(demand.loads_plf.axial(LoadCase::RoofLive));
    let wu = 1.2 * wd + 1.6 * wl;
    mu = wu * l * l / 8.0;
    vu = wu * l / 2.0;
    (mu, vu, link)
}
