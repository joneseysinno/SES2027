//! The wood a project is framed with (ADR 0222): the species and grade of
//! its sawn lumber, its glulam and its LVL. A sheet takes them from the
//! project until the engineer picks another on the sheet.

use serde::{Deserialize, Serialize};

use crate::beam::products;
use crate::lumber::{Grade, Species};

/// The fields of a member sheet that hold its wood. Typing one makes the
/// wood the sheet's own.
pub const STOCK_FIELDS: &[&str] = &["/species", "/grading", "/grade", "/msr", "/glulam", "/scl"];

/// Who picks a sheet's wood.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StockFrom {
    /// Building criteria.
    Project,
    /// The sheet. Every sheet saved before there was a choice reads as this.
    #[default]
    Sheet,
}

impl StockFrom {
    /// For a field missing from a stored sheet, whatever its struct's own
    /// default is.
    pub fn sheet() -> Self {
        Self::Sheet
    }

    pub fn follows(self) -> bool {
        self == Self::Project
    }
}

/// The wood a project uses unless a sheet says otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WoodStock {
    pub species: Species,
    /// One of [`Self::GRADES`].
    pub grade: Grade,
    /// Glulam combination of beams ("24F-V4").
    pub glulam: String,
    /// LVL product of beams.
    pub lvl: String,
}

impl Default for WoodStock {
    fn default() -> Self {
        Self { species: Species::DougFirLarch, grade: Grade::No2, glulam: "24F-V4".into(), lvl: products::default_beam_scl() }
    }
}

impl WoodStock {
    /// The grades listed for every size a project mixes: dimension lumber
    /// (Table 4A, 4B) and timbers (Table 4D).
    pub const GRADES: [Grade; 3] = [Grade::SelectStructural, Grade::No1, Grade::No2];

    /// The LVL beam products of the code library.
    pub fn lvls() -> Vec<(String, String)> {
        products::beam_scl().filter(|p| p.family == "LVL").map(|p| (p.key.clone(), p.label.clone())).collect()
    }

    /// What is wrong with it, in words for the engineer.
    pub fn problem(&self) -> Option<String> {
        if !Self::GRADES.contains(&self.grade) {
            return Some(format!("{} is not graded for every size of lumber and timber. Pick Select Structural, No.1 or No.2, and set other grades on the sheet.", self.grade.label()));
        }
        if products::glulam(&self.glulam).is_none() {
            return Some(format!("\"{}\" is not a glulam combination SES knows.", self.glulam));
        }
        if products::scl(&self.lvl).is_none_or(|p| p.family != "LVL") {
            return Some(format!("\"{}\" is not an LVL product SES knows.", self.lvl));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beam::{MemberKind, SizeTry, WoodBeamInput, check_beam, size_options};
    use crate::column::{ColumnKind, Post, WoodColumnInput, check_column};
    use crate::floor_joist::{FloorJoistInput, JoistTry};
    use crate::roof::RoofInput;
    use crate::stud::StudInput;

    fn hem_fir() -> WoodStock {
        WoodStock { species: Species::HemFir, grade: Grade::No1, glulam: "24F-V8".into(), ..WoodStock::default() }
    }

    #[test]
    fn what_a_project_starts_with_is_what_new_sheets_had() {
        let w = WoodStock::default();
        assert_eq!(w.problem(), None);
        let b = WoodBeamInput::default();
        assert_eq!((b.species, b.grade, &b.glulam, &b.scl), (w.species, w.grade, &w.glulam, &w.lvl));
        assert_eq!(SizeTry::defaults(), b.usual_tries());
        assert_eq!(JoistTry::defaults(), FloorJoistInput::default().usual_tries());
    }

    #[test]
    fn every_project_grade_has_values_for_a_ply_and_a_timber() {
        for species in Species::ALL {
            for grade in WoodStock::GRADES {
                for post in [Post::P4x4, Post::P6x6] {
                    let i = WoodColumnInput { kind: ColumnKind::Sawn, post, species, grade, ..WoodColumnInput::default() };
                    check_column(&i).unwrap_or_else(|e| panic!("{post:?} {species:?} {grade:?}: {e}"));
                }
            }
        }
    }

    #[test]
    fn a_new_sheet_follows_the_project_and_an_old_one_does_not() {
        let w = hem_fir();
        let new = WoodBeamInput::default().with_stock(&w);
        assert_eq!((new.species, new.grade, new.glulam.as_str()), (Species::HemFir, Grade::No1, "24F-V8"));
        // Saved before the choice was there: the field is missing.
        let old = |v: serde_json::Value| {
            let mut v = v;
            v.as_object_mut().unwrap().remove("wood_from");
            v
        };
        let b: WoodBeamInput = serde_json::from_value(old(serde_json::to_value(WoodBeamInput::default()).unwrap())).unwrap();
        assert_eq!(b.with_stock(&w), b);
        let c: WoodColumnInput = serde_json::from_value(old(serde_json::to_value(WoodColumnInput::default()).unwrap())).unwrap();
        assert_eq!(c.with_stock(&w), c);
        let s: StudInput = serde_json::from_value(old(serde_json::to_value(StudInput::default()).unwrap())).unwrap();
        assert_eq!(s.with_stock(&w), s);
        let r: RoofInput = serde_json::from_value(old(serde_json::to_value(RoofInput::default()).unwrap())).unwrap();
        assert_eq!(r.with_stock(&w), r);
        let j: FloorJoistInput = serde_json::from_value(old(serde_json::to_value(FloorJoistInput::default()).unwrap())).unwrap();
        assert_eq!(j.with_stock(&w), j);
    }

    #[test]
    fn picking_other_wood_from_the_table_keeps_it() {
        let i = WoodBeamInput::default().with_stock(&hem_fir());
        let rows = size_options(&i, &i.usual_tries());
        let own = rows.iter().find(|o| o.pick.member == MemberKind::Sawn).unwrap();
        assert!(i.with_option(own).wood_from.follows(), "the project's own lumber");
        let other = size_options(&i, &SizeTry::defaults());
        let dfl = other.iter().find(|o| o.pick.member == MemberKind::Sawn).unwrap();
        let kept = i.with_option(dfl);
        assert_eq!(kept.wood_from, StockFrom::Sheet);
        assert_eq!(kept.with_stock(&hem_fir()).species, Species::DougFirLarch);
    }

    #[test]
    fn a_post_and_a_header_of_one_project_read_their_own_tables() {
        // DF-L No.2: 900 psi in Table 4A, 875 psi as a beam in Table 4D.
        let fb = |m| {
            let i = WoodBeamInput { member: m, plies: 1.0, ..WoodBeamInput::default() }.with_stock(&WoodStock::default());
            check_beam(&i).unwrap().factors.fb
        };
        assert_eq!((fb(MemberKind::Sawn), fb(MemberKind::Timber)), (900.0, 875.0));
    }

    #[test]
    fn a_grade_only_some_sizes_have_is_refused() {
        assert!(WoodStock { grade: Grade::Stud, ..WoodStock::default() }.problem().is_some());
        assert!(WoodStock { lvl: "nothing".into(), ..WoodStock::default() }.problem().is_some());
    }
}
