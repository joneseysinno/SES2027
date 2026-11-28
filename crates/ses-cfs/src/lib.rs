//! AISI S100 cold-formed steel. Trait surface is ready; effective-width
//! section checks wait on a stud/joist property table.

use ses_check::{
    BeamDemand, BeamMaterial, BeamOption, CaseLoads, ColumnDemand, ColumnMaterial, ColumnOption,
    DesignMethod, DiaphragmMaterial, MaterialId, MemberOption, WallMaterial,
};

pub struct ColdFormed;

impl BeamMaterial for ColdFormed {
    fn material(&self) -> MaterialId {
        MaterialId::ColdFormed
    }

    fn design_beam(&self, _demand: &BeamDemand) -> Vec<BeamOption> {
        vec![BeamOption {
            option: MemberOption {
                material: MaterialId::ColdFormed,
                method: DesignMethod::Strength,
                section: String::new(),
                message: "Cold-formed: no stud/joist table in this build; AISI S100 effective-width design is a follow-on.".into(),
                passes: false,
                ratio: 0.0,
                self_weight: 0.0,
                steps: Vec::new(),
                link: CaseLoads::default(),
            },
            max_moment: 0.0,
            max_shear: 0.0,
            deflection_in: 0.0,
        }]
    }
}

impl ColumnMaterial for ColdFormed {
    fn material(&self) -> MaterialId {
        MaterialId::ColdFormed
    }

    fn design_column(&self, _demand: &ColumnDemand) -> Vec<ColumnOption> {
        vec![ColumnOption {
            option: MemberOption {
                material: MaterialId::ColdFormed,
                method: DesignMethod::Strength,
                section: String::new(),
                message: "Cold-formed: no section checked in this build.".into(),
                passes: false,
                ratio: 0.0,
                self_weight: 0.0,
                steps: Vec::new(),
                link: CaseLoads::default(),
            },
        }]
    }
}

impl WallMaterial for ColdFormed {
    fn material(&self) -> MaterialId {
        MaterialId::ColdFormed
    }
}

impl DiaphragmMaterial for ColdFormed {
    fn material(&self) -> MaterialId {
        MaterialId::ColdFormed
    }
}
