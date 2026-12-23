//! ACI 318-19 concrete section capacity, organized by behavior.

pub mod axial;
pub mod beam;
pub mod column;
pub mod detailing;
pub mod flexure;
pub mod footing;
pub mod rebar;
pub mod shear;
pub mod wall;

use ses_check::{
    BeamDemand, BeamMaterial, BeamOption, CaseLoad, CaseLoads, Check, ColumnDemand, ColumnMaterial,
    ColumnOption, DesignMethod, MaterialId, MemberOption, Step, WallDemand, WallMaterial,
    WallOption, aci,
};

pub use axial::phi_pn_max;
pub use beam::{ConcreteBeamInput, ConcreteBeamResult, check_beam};
pub use flexure::{RectSection, WhitneyResult, as_min, beta1, phi_mn_rect};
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

        // Every row of the project's ASCE 7 2.3.1 / 2.3.6 (code library),
        // each with its own axial: low axial can govern flexure.
        let axial = ses_codes::combos::Loads::axial(&demand.loads);
        let m_of = |case: ses_check::LoadCase| {
            demand.loads.loads.iter().filter(|l| l.case == case).map(|l| l.moment.abs()).sum::<f64>()
        };
        use ses_check::LoadCase as C;
        let moment = ses_codes::combos::Loads {
            d: m_of(C::Dead),
            l: m_of(C::Live),
            lr: m_of(C::RoofLive),
            s: m_of(C::Snow),
            r: m_of(C::Rain),
            w: m_of(C::Wind),
            e: m_of(C::Seismic),
            h: m_of(C::Earth),
        };
        let rows = ses_codes::combos::combos(
            if demand.asce7.is_empty() { ses_codes::combos::DEFAULT_ASCE7 } else { &demand.asce7 },
            ses_codes::combos::Set::Strength,
        )
        .unwrap_or_default();
        let mut flex = phi_mn_rect(RectSection { b, d, as_, fc, fy, pu: 0.0 });
        let mut ratio = if rows.is_empty() { f64::INFINITY } else { 0.0 };
        for c in &rows {
            let mu = c.apply(&moment);
            let f = phi_mn_rect(RectSection { b, d, as_, fc, fy, pu: c.apply(&axial) });
            let r = if f.phi_mn > 0.0 { mu / f.phi_mn } else { f64::INFINITY };
            if r > ratio {
                ratio = r;
                flex = f;
            }
        }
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
        // Governing row of the project's ASCE 7 2.3.1 / 2.3.6 (code library).
        let loads = ses_codes::combos::Loads::axial(&demand.loads);
        let pu = ses_codes::combos::governing(&demand.asce7, ses_codes::combos::Set::Strength, &loads)
            .map(|c| c.apply(&loads))
            .unwrap_or(f64::INFINITY);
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
    let mut link = CaseLoads::default();
    // Simple span: left reaction wL/2 per case, unfactored.
    for load in &demand.loads_plf.loads {
        link.push(CaseLoad::new(load.case, load.axial * l / 2.0, 0.0, 0.0));
    }
    // The governing row of the project's ASCE 7 2.3.1 (code library).
    let loads = ses_codes::combos::Loads::axial(&demand.loads_plf);
    let wu = ses_codes::combos::governing(&demand.asce7, ses_codes::combos::Set::Strength, &loads)
        .map(|c| c.apply(&loads))
        .unwrap_or(f64::INFINITY);
    let mu = wu * l * l / 8.0;
    let vu = wu * l / 2.0;
    (mu, vu, link)
}
