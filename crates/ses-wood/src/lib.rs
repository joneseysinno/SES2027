//! AWC NDS 2024 wood member checks and SDPWS 2021 diaphragms / shear walls.

pub mod beam;
pub mod column;
pub mod diaphragm;
pub mod joist;
pub mod lumber;
pub mod section;
pub mod shearwall;
pub mod stud;

use ses_check::{
    BeamDemand, BeamMaterial, BeamOption, CaseLoad, CaseLoads, Check, ColumnDemand, ColumnMaterial,
    ColumnOption, DesignMethod, DiaphragmMaterial, LoadCase, MaterialId, MemberOption, Step,
    WallMaterial, awc,
};

pub use lumber::{Grade, Species, tension_size_factor, values};
pub use section::{Nominal, SawnSection};

pub struct Wood;

impl BeamMaterial for Wood {
    fn material(&self) -> MaterialId {
        MaterialId::Wood
    }

    fn design_beam(&self, demand: &BeamDemand) -> Vec<BeamOption> {
        let candidates = [
            (Species::DougFirLarch, Grade::No2, Nominal::N2x10),
            (Species::DougFirLarch, Grade::No2, Nominal::N2x12),
            (Species::Spf, Grade::No2, Nominal::N2x10),
            (Species::Spf, Grade::No2, Nominal::N2x12),
        ];
        let mut options = Vec::new();
        for (species, grade, nom) in candidates {
            options.push(check_beam(demand, species, grade, nom));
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

impl ColumnMaterial for Wood {
    fn material(&self) -> MaterialId {
        MaterialId::Wood
    }

    fn design_column(&self, demand: &ColumnDemand) -> Vec<ColumnOption> {
        let species = Species::DougFirLarch;
        let grade = Grade::No2;
        let nom = Nominal::N4x4;
        let v = values(species, grade);
        let sec = SawnSection::from_nominal(nom);
        let cd = governing_cd(&demand.loads);
        let fc_star = v.fc * cd * v.cm * v.ct;
        // Column stability factor Cp for visually graded, le/d based.
        let le = demand.length_ft * 12.0;
        let d = sec.d.min(sec.b);
        let le_d = if d > 0.0 { le / d } else { 999.0 };
        let e_min = v.e_min;
        let fc_e = 0.822 * e_min / (le_d * le_d);
        let c = 0.8;
        let ratio_c = if fc_star > 0.0 { fc_e / fc_star } else { 0.0 };
        let cp = ((1.0 + ratio_c) / (2.0 * c)
            - (((1.0 + ratio_c) / (2.0 * c)).powi(2) - ratio_c / c).sqrt())
        .clamp(0.0, 1.0);
        let fc_prime = fc_star * cp;
        let pn = fc_prime * sec.area; // lb ASD
        let p_asd: f64 = demand
            .loads
            .loads
            .iter()
            .map(|l| match l.case {
                LoadCase::Dead => l.axial,
                LoadCase::Live | LoadCase::RoofLive | LoadCase::Snow => l.axial,
                _ => l.axial,
            })
            .sum();
        // Service combination D+L for ASD
        let p = demand.loads.axial(LoadCase::Dead)
            + demand.loads.axial(LoadCase::Live)
            + demand
                .loads
                .axial(LoadCase::Snow)
                .max(demand.loads.axial(LoadCase::RoofLive));
        let ratio = if pn > 0.0 { p / pn } else { f64::INFINITY };
        let _ = (p_asd, fc_e);
        vec![ColumnOption {
            option: MemberOption {
                material: MaterialId::Wood,
                method: DesignMethod::Asd,
                section: format!("{} {} {}", species.label(), grade.label(), nom.label()),
                message: if ratio <= 1.0 {
                    "Wood column passes ASD compression.".into()
                } else {
                    "Wood column exceeds Fc'.".into()
                },
                passes: ratio <= 1.0,
                ratio,
                self_weight: sec.area / 144.0 * 35.0 * demand.length_ft,
                steps: vec![Step {
                    n: "1".into(),
                    title: "Column stability factor Cp".into(),
                    refs: vec![awc("3.7.1", "Column stability factor Cp")],
                    formula: "Fc' = Fc CD CM Ct Cp".into(),
                    subst: format!("CD={cd:.2}; le/d={le_d:.1}; Cp={cp:.3}"),
                    result: format!("Fc' = {:.0} psi; P' = {:.0} lb", fc_prime, pn),
                    check: Some(Check {
                        ok: ratio <= 1.0,
                        text: format!("P / P' = {:.2}", ratio),
                        ratio: Some(ratio),
                    }),
                    note: "Beam CD / CL / Cr do not apply; this column uses Cp.".into(),
                }],
                link: CaseLoads::default(),
            },
        }]
    }
}

impl WallMaterial for Wood {
    fn material(&self) -> MaterialId {
        MaterialId::Wood
    }
}

impl DiaphragmMaterial for Wood {
    fn material(&self) -> MaterialId {
        MaterialId::Wood
    }
}

fn governing_cd(loads: &CaseLoads) -> f64 {
    let mut cd = 0.9_f64;
    for load in &loads.loads {
        if load.is_present() {
            cd = cd.max(load.case.wood_cd());
        }
    }
    cd
}

fn check_beam(
    demand: &BeamDemand,
    species: Species,
    grade: Grade,
    nom: Nominal,
) -> BeamOption {
    let v = values(species, grade);
    let sec = SawnSection::from_nominal(nom);
    let l = demand.span_ft;
    let wd = demand.loads_plf.axial(LoadCase::Dead);
    let wl = demand.loads_plf.axial(LoadCase::Live);
    let ws = demand
        .loads_plf
        .axial(LoadCase::Snow)
        .max(demand.loads_plf.axial(LoadCase::RoofLive));
    // ASD: D+L and D+S separately; take governing
    let w_live = wd + wl;
    let w_snow = wd + ws;
    let (w, cd) = if (w_snow * l * l / 8.0) > (w_live * l * l / 8.0) && ws > 0.0 {
        (w_snow, 1.15)
    } else if wl > 0.0 {
        (w_live, 1.0)
    } else {
        (wd, 0.9)
    };
    let m = w * l * l / 8.0 * 12.0; // lb-in
    let shear = w * l / 2.0; // lb
    let cf = size_factor(nom);
    let cm = 1.0;
    let ct = 1.0;
    let cl = 1.0; // fully braced assumed when unbraced_ft == 0
    let cr = 1.0;
    let fb_prime = v.fb * cd * cm * ct * cl * cf * cr;
    let fv_prime = v.fv * cd * cm * ct;
    let e_prime = v.e * cm * ct;
    let fb_req = if sec.s > 0.0 { m / sec.s } else { f64::INFINITY };
    let fv_req = if sec.area > 0.0 {
        1.5 * shear / sec.area
    } else {
        f64::INFINITY
    };
    let defl = 5.0 * (wl.max(ws) + wd) * l.powi(4) * 1728.0 / (384.0 * e_prime * sec.i);
    let ratio_b = if fb_prime > 0.0 {
        fb_req / fb_prime
    } else {
        f64::INFINITY
    };
    let ratio_v = if fv_prime > 0.0 {
        fv_req / fv_prime
    } else {
        f64::INFINITY
    };
    let ratio = ratio_b.max(ratio_v);
    let mut link = CaseLoads::default();
    for load in &demand.loads_plf.loads {
        let r = load.axial * l / 2.0;
        link.push(CaseLoad::new(load.case, r, 0.0, 0.0));
    }
    BeamOption {
        option: MemberOption {
            material: MaterialId::Wood,
            method: DesignMethod::Asd,
            section: format!("{} {} {}", species.label(), grade.label(), nom.label()),
            message: if ratio <= 1.0 {
                "Wood beam passes ASD bending and shear.".into()
            } else {
                "Wood beam exceeds allowable stress.".into()
            },
            passes: ratio <= 1.0,
            ratio,
            self_weight: sec.area / 144.0 * 35.0,
            steps: vec![
                Step {
                    n: "1".into(),
                    title: "Adjusted allowable bending Fb'".into(),
                    refs: vec![awc("3.3", "Bending members"), awc("4.3", "Adjustment factors")],
                    formula: "Fb' = Fb CD CM Ct CL CF Cr".into(),
                    subst: format!(
                        "Fb={:.0}; CD={cd}; CF={cf:.2}; CL={cl}; Cr={cr}",
                        v.fb
                    ),
                    result: format!("{:.0} psi", fb_prime),
                    check: Some(Check {
                        ok: ratio_b <= 1.0,
                        text: format!("fb / Fb' = {:.2}", ratio_b),
                        ratio: Some(ratio_b),
                    }),
                    note: "Column Cp does not apply to this beam.".into(),
                },
                Step {
                    n: "2".into(),
                    title: "Adjusted allowable shear Fv'".into(),
                    refs: vec![awc("3.4.2", "Shear design")],
                    formula: "Fv' = Fv CD CM Ct".into(),
                    subst: format!("Fv={:.0}; CD={cd}", v.fv),
                    result: format!("{:.0} psi", fv_prime),
                    check: Some(Check {
                        ok: ratio_v <= 1.0,
                        text: format!("fv / Fv' = {:.2}", ratio_v),
                        ratio: Some(ratio_v),
                    }),
                    note: String::new(),
                },
            ],
            link,
        },
        max_moment: m / 12.0,
        max_shear: shear,
        deflection_in: defl,
    }
}

/// Bending size factor CF from the code library (Table 4A, Select
/// Structural to No.3); 4x4 posts take the 4 in. thick Fb line.
fn size_factor(nom: Nominal) -> f64 {
    let stock = lumber::Stock::visual(Species::DougFirLarch, Grade::No2);
    lumber::size_factors(&stock, joist::width_key(nom), matches!(nom, Nominal::N4x4)).map(|f| f.fb).unwrap_or(1.0)
}
