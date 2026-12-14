//! Reference design values for sawn lumber, read from the code library
//! (NDS Supplement Tables 4A, 4B, 4C and 4D in `nds-2024.code`).
//!
//! No number lives here. Species and grade are keys into the library's
//! lookups, so a corrected value is a library edit (and a checked row on the
//! code library screen), never a Rust change:
//!
//! * Table 4A: Douglas Fir-Larch, Hem-Fir, Spruce-Pine-Fir, every grade,
//!   with the size factors CF (Select Structural to No.3, and Stud /
//!   Construction / Standard / Utility).
//! * Table 4B: Southern Pine, every grade, by width (values are already for
//!   the size, so CF is 1.0 except 4 in. thick and 8 in. and wider).
//! * Table 4C: machine stress rated (MSR) lumber by grade; Fv, Fc⊥ and G come
//!   from the species group (footnote 2).
//! * Table 4D: posts and timbers.

use serde::{Deserialize, Serialize};

use crate::joist::NDS;
use crate::section::Nominal;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Species {
    DougFirLarch,
    Spf,
    HemFir,
    SouthernPine,
}

impl Species {
    pub const ALL: [Species; 4] = [Species::DougFirLarch, Species::HemFir, Species::Spf, Species::SouthernPine];

    pub fn label(self) -> &'static str {
        match self {
            Self::DougFirLarch => "Douglas Fir-Larch",
            Self::Spf => "Spruce-Pine-Fir",
            Self::HemFir => "Hem-Fir",
            Self::SouthernPine => "Southern Pine",
        }
    }

    /// Short label for a section callout ("DF-L").
    pub fn short(self) -> &'static str {
        match self {
            Self::DougFirLarch => "DF-L",
            Self::Spf => "SPF",
            Self::HemFir => "HF",
            Self::SouthernPine => "SP",
        }
    }

    /// Serde name, for a choice list.
    pub fn id(self) -> &'static str {
        match self {
            Self::DougFirLarch => "DougFirLarch",
            Self::Spf => "Spf",
            Self::HemFir => "HemFir",
            Self::SouthernPine => "SouthernPine",
        }
    }

    /// Row key in the code library lookups.
    pub fn key(self) -> &'static str {
        match self {
            Self::DougFirLarch => "DFL",
            Self::Spf => "SPF",
            Self::HemFir => "HF",
            Self::SouthernPine => "SP",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Grade {
    SelectStructural,
    /// No.1 & Btr (DF-L and Hem-Fir only).
    No1AndBetter,
    No1,
    #[default]
    No2,
    No3,
    Stud,
    Construction,
    Standard,
    Utility,
    /// Southern Pine density grades (Table 4B only).
    DenseSelectStructural,
    NonDenseSelectStructural,
    No1Dense,
    No1NonDense,
    No2Dense,
    No2NonDense,
}

impl Grade {
    pub const ALL: [Grade; 15] = [
        Grade::DenseSelectStructural,
        Grade::SelectStructural,
        Grade::NonDenseSelectStructural,
        Grade::No1AndBetter,
        Grade::No1Dense,
        Grade::No1,
        Grade::No1NonDense,
        Grade::No2Dense,
        Grade::No2,
        Grade::No2NonDense,
        Grade::No3,
        Grade::Stud,
        Grade::Construction,
        Grade::Standard,
        Grade::Utility,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SelectStructural => "Sel.Str.",
            Self::No1AndBetter => "No.1&Btr",
            Self::No1 => "No.1",
            Self::No2 => "No.2",
            Self::No3 => "No.3",
            Self::Stud => "Stud",
            Self::Construction => "Const.",
            Self::Standard => "Std.",
            Self::Utility => "Util.",
            Self::DenseSelectStructural => "D.Sel.Str.",
            Self::NonDenseSelectStructural => "ND Sel.Str.",
            Self::No1Dense => "No.1 D",
            Self::No1NonDense => "No.1 ND",
            Self::No2Dense => "No.2 D",
            Self::No2NonDense => "No.2 ND",
        }
    }

    /// Long name for a choice list.
    pub fn name(self) -> &'static str {
        match self {
            Self::SelectStructural => "Select Structural",
            Self::No1AndBetter => "No.1 & Btr (DF-L, Hem-Fir)",
            Self::No1 => "No.1",
            Self::No2 => "No.2",
            Self::No3 => "No.3",
            Self::Stud => "Stud",
            Self::Construction => "Construction (2x4 only)",
            Self::Standard => "Standard (2x4 only)",
            Self::Utility => "Utility (2x4 only)",
            Self::DenseSelectStructural => "Dense Select Structural (SP)",
            Self::NonDenseSelectStructural => "Non-Dense Select Structural (SP)",
            Self::No1Dense => "No.1 Dense (SP)",
            Self::No1NonDense => "No.1 Non-Dense (SP)",
            Self::No2Dense => "No.2 Dense (SP)",
            Self::No2NonDense => "No.2 Non-Dense (SP)",
        }
    }

    /// Serde name, for a choice list.
    pub fn id(self) -> &'static str {
        match self {
            Self::SelectStructural => "SelectStructural",
            Self::No1AndBetter => "No1AndBetter",
            Self::No1 => "No1",
            Self::No2 => "No2",
            Self::No3 => "No3",
            Self::Stud => "Stud",
            Self::Construction => "Construction",
            Self::Standard => "Standard",
            Self::Utility => "Utility",
            Self::DenseSelectStructural => "DenseSelectStructural",
            Self::NonDenseSelectStructural => "NonDenseSelectStructural",
            Self::No1Dense => "No1Dense",
            Self::No1NonDense => "No1NonDense",
            Self::No2Dense => "No2Dense",
            Self::No2NonDense => "No2NonDense",
        }
    }

    /// Row key in the code library lookups.
    pub fn key(self) -> &'static str {
        match self {
            Self::SelectStructural => "SS",
            Self::No1AndBetter => "No1Btr",
            Self::No1 => "No1",
            Self::No2 => "No2",
            Self::No3 => "No3",
            Self::Stud => "Stud",
            Self::Construction => "Const",
            Self::Standard => "Std",
            Self::Utility => "Util",
            Self::DenseSelectStructural => "DSS",
            Self::NonDenseSelectStructural => "NDSS",
            Self::No1Dense => "No1D",
            Self::No1NonDense => "No1ND",
            Self::No2Dense => "No2D",
            Self::No2NonDense => "No2ND",
        }
    }

    /// Light framing grades: tabulated for 2 to 4 in. wide only.
    pub fn is_light_framing(self) -> bool {
        matches!(self, Self::Construction | Self::Standard | Self::Utility)
    }

    /// Stud and light framing grades, which carry their own size factors.
    pub fn has_own_size_factors(self) -> bool {
        matches!(self, Self::Stud) || self.is_light_framing()
    }

    fn is_sp_density(self) -> bool {
        matches!(
            self,
            Self::DenseSelectStructural
                | Self::NonDenseSelectStructural
                | Self::No1Dense
                | Self::No1NonDense
                | Self::No2Dense
                | Self::No2NonDense
        )
    }

    /// The nearest grade the species has, for callers that cannot fail
    /// (stud walls, diaphragm framing): a Southern Pine density grade on
    /// another species is its plain grade, No.1&Btr on SPF or SP is No.1.
    fn nearest_for(self, s: Species) -> Grade {
        match (s, self) {
            (Species::SouthernPine, Grade::No1AndBetter) => Grade::No1,
            (Species::SouthernPine, g) => g,
            (Species::Spf, Grade::No1AndBetter) => Grade::No1,
            (_, Grade::DenseSelectStructural | Grade::NonDenseSelectStructural) => Grade::SelectStructural,
            (_, Grade::No1Dense | Grade::No1NonDense) => Grade::No1,
            (_, Grade::No2Dense | Grade::No2NonDense) => Grade::No2,
            (_, g) => g,
        }
    }
}

/// How the lumber is graded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grading {
    /// Visually graded (Tables 4A, 4B).
    #[default]
    Visual,
    /// Machine stress rated (Table 4C).
    Msr,
}

/// The MSR grades the library holds (Table 4C), strongest last.
pub fn msr_grades() -> Vec<&'static str> {
    table("Table 4C")
        .and_then(|p| p.lookups.iter().find(|l| l.axes.len() == 1 && l.axes[0] == "grade"))
        .map(|l| l.rows.iter().map(|r| r.keys[0].as_str()).collect())
        .unwrap_or_default()
}

/// (serde name, label) of every species, for a choice list.
pub fn species_choices() -> Vec<(&'static str, &'static str)> {
    Species::ALL.iter().map(|s| (s.id(), s.label())).collect()
}

/// (serde name, label) of every visual grade, for a choice list.
pub fn grade_choices() -> Vec<(&'static str, &'static str)> {
    Grade::ALL.iter().map(|g| (g.id(), g.name())).collect()
}

/// (key, label) of the MSR grades in the library, for a choice list.
pub fn msr_choices() -> Vec<(&'static str, &'static str)> {
    msr_grades().into_iter().map(|g| (g, g)).collect()
}

/// What a piece of lumber is: species, grading and grade.
#[derive(Debug, Clone, PartialEq)]
pub struct Stock<'a> {
    pub species: Species,
    pub grading: Grading,
    pub grade: Grade,
    /// MSR grade ("2400f-2.0E") when `grading` is MSR.
    pub msr: &'a str,
}

impl Stock<'_> {
    pub fn visual(species: Species, grade: Grade) -> Stock<'static> {
        Stock { species, grading: Grading::Visual, grade, msr: "" }
    }

    pub fn label(&self) -> String {
        match self.grading {
            Grading::Visual => format!("{} {}", self.species.short(), self.grade.label()),
            Grading::Msr => format!("{} MSR {}", self.species.short(), self.msr),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Values {
    pub fb: f64,
    pub ft: f64,
    pub fv: f64,
    pub fc: f64,
    /// Compression perpendicular to grain (bearing on a plate).
    pub fc_perp: f64,
    pub e: f64,
    pub e_min: f64,
    /// Specific gravity for SDPWS diaphragm framing adjustment (NDS Supplement).
    pub g: f64,
    pub cm: f64,
    pub ct: f64,
}

/// Size factors CF for one piece.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizeFactors {
    pub fb: f64,
    pub ft: f64,
    pub fc: f64,
}

fn table(loc: &str) -> Option<&'static ses_codes::outline::Provision> {
    ses_codes::catalog().edition(NDS).and_then(|e| e.provision(loc))
}

/// All outputs of the first lookup in `loc` with `axes` whose row matches.
fn row(loc: &str, axes: &[&str], keys: &[&str], outs: &[&str]) -> Option<Vec<f64>> {
    let l = table(loc)?
        .lookups
        .iter()
        .find(|l| l.axes.len() == axes.len() && l.axes.iter().zip(axes).all(|(a, b)| a == b))?;
    outs.iter().map(|o| l.value(keys, o)).collect()
}

const OUTS: [&str; 7] = ["Fb", "Ft", "Fv", "Fcp", "Fc", "E", "Emin"];

fn from_row(v: &[f64], g: f64) -> Values {
    Values { fb: v[0], ft: v[1], fv: v[2], fc_perp: v[3], fc: v[4], e: v[5], e_min: v[6], g, cm: 1.0, ct: 1.0 }
}

/// Library width class of a dressed width, in ("2-4", "6", "8", "10", "12").
pub fn width_class(d_in: f64) -> &'static str {
    if d_in <= 3.6 {
        "2-4"
    } else if d_in <= 5.6 {
        "6"
    } else if d_in <= 7.3 {
        "8"
    } else if d_in <= 9.3 {
        "10"
    } else {
        "12"
    }
}

/// Reference values of a piece `width` wide (a width class from
/// [`width_class`]), dry. Errors name what the library lacks.
pub fn lumber(stock: &Stock<'_>, width: &str) -> Result<Values, String> {
    let s = stock.species;
    if stock.grading == Grading::Msr {
        let v = row("Table 4C", &["grade"], &[stock.msr], &["Fb", "Ft", "Fc", "E", "Emin"])
            .ok_or_else(|| format!("Table 4C has no MSR grade {}", stock.msr))?;
        let sp = row("Table 4C", &["species"], &[s.key()], &["G", "Fv", "Fcp"])
            .ok_or_else(|| format!("Table 4C has no species values for {}", s.label()))?;
        return Ok(Values { fb: v[0], ft: v[1], fc: v[2], e: v[3], e_min: v[4], g: sp[0], fv: sp[1], fc_perp: sp[2], cm: 1.0, ct: 1.0 });
    }
    let g = stock.grade;
    if g.is_light_framing() && width != "2-4" {
        return Err(format!("{} grade is tabulated for 2 to 4 in. wide lumber only", g.name()));
    }
    if s == Species::SouthernPine {
        let v = row("Table 4B", &["grade", "width_in"], &[g.key(), width], &OUTS)
            .ok_or_else(|| format!("Table 4B has no Southern Pine {} {width} in. wide", g.name()))?;
        let sg = row("Table 4B", &["species"], &["SP"], &["G"]).map(|v| v[0]).unwrap_or(0.55);
        return Ok(from_row(&v, sg));
    }
    if g.is_sp_density() {
        return Err(format!("{} is a Southern Pine grade; {} has no such grade", g.name(), s.label()));
    }
    // Stud 8 in. and wider takes the No.3 line (Table 4A footnote).
    let g = if g == Grade::Stud && matches!(width, "8" | "10" | "12") { Grade::No3 } else { g };
    let v = row("Table 4A", &["species", "grade"], &[s.key(), g.key()], &OUTS)
        .ok_or_else(|| format!("Table 4A has no {} {}", s.label(), g.name()))?;
    let sg = row("Table 4A", &["species"], &[s.key()], &["G"]).map(|v| v[0]).unwrap_or(0.42);
    Ok(from_row(&v, sg))
}

/// Size factors for `stock`, `width` wide (a width class), 4 in. thick or not.
pub fn size_factors(stock: &Stock<'_>, width: &str, four_thick: bool) -> Result<SizeFactors, String> {
    if stock.grading == Grading::Msr {
        return Ok(SizeFactors { fb: 1.0, ft: 1.0, fc: 1.0 });
    }
    let cf = |loc: &str, axes: &[&str], keys: &[&str]| -> Option<f64> { row(loc, axes, keys, &["CF"]).map(|v| v[0]) };
    if stock.species == Species::SouthernPine {
        let fb = if four_thick { cf("Table 4B", &["width_in", "property", "thickness_in"], &[width, "Fb", "4"]).unwrap_or(1.0) } else { 1.0 };
        return Ok(SizeFactors { fb, ft: 1.0, fc: 1.0 });
    }
    let g = stock.grade;
    let stud_wide = g == Grade::Stud && matches!(width, "8" | "10" | "12");
    if g.has_own_size_factors() && !stud_wide {
        let one = |p: &str| {
            cf("Table 4A", &["grade", "width_in", "property"], &[g.key(), width, p])
                .ok_or_else(|| format!("Table 4A has no {p} size factor for {} {width} in. wide", g.name()))
        };
        return Ok(SizeFactors { fb: one("Fb")?, ft: one("Ft")?, fc: one("Fc")? });
    }
    let one = |p: &str| {
        cf("Table 4A", &["width_in", "property"], &[width, p]).ok_or_else(|| format!("Table 4A has no {p} size factor for {width} in. wide"))
    };
    let fb = if four_thick {
        cf("Table 4A", &["width_in", "property", "thickness_in"], &[width, "Fb", "4"]).map(Ok).unwrap_or_else(|| one("Fb"))?
    } else {
        one("Fb")?
    };
    Ok(SizeFactors { fb, ft: one("Ft")?, fc: one("Fc")? })
}

/// Timber use class (Table 4D): beams and stringers are more than 2 in.
/// deeper than wide; posts and timbers are squarer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimberUse {
    BeamsStringers,
    PostsTimbers,
}

impl TimberUse {
    /// The class of a b x d timber by nominal size (in.).
    pub fn of_nominal(b_nom: f64, d_nom: f64) -> Self {
        if d_nom.max(b_nom) > d_nom.min(b_nom) + 2.0 { Self::BeamsStringers } else { Self::PostsTimbers }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::BeamsStringers => "BS",
            Self::PostsTimbers => "PT",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BeamsStringers => "beams and stringers",
            Self::PostsTimbers => "posts and timbers",
        }
    }
}

/// Timbers 5 in. x 5 in. and larger (Table 4D).
pub fn timber(species: Species, grade: Grade, use_: TimberUse) -> Result<Values, String> {
    let v = row("Table 4D", &["species", "grade", "use"], &[species.key(), grade.key(), use_.key()], &OUTS).ok_or_else(|| {
        format!("Table 4D has no {} {} {} (timbers are Select Structural, No.1, No.2, and Dense grades for DF-L and Southern Pine)", species.label(), grade.name(), use_.label())
    })?;
    let sg = row("Table 4A", &["species"], &[species.key()], &["G"])
        .or_else(|| row("Table 4B", &["species"], &[species.key()], &["G"]))
        .map(|v| v[0])
        .unwrap_or(0.42);
    Ok(from_row(&v, sg))
}

/// Wet service factor of a timber property (Table 4D); 1.0 for Southern
/// Pine, whose timber values hold wet or dry.
pub fn timber_cm(species: Species, property: &str) -> f64 {
    if species == Species::SouthernPine {
        return 1.0;
    }
    row("Table 4D", &["property"], &[property], &["CM"]).map(|v| v[0]).unwrap_or(1.0)
}

/// Beams and stringers deeper than 12 in.: CF = (12/d)^(1/9) on Fb.
pub fn timber_size_factor(d_in: f64) -> f64 {
    if d_in > 12.0 { (12.0 / d_in).powf(1.0 / 9.0) } else { 1.0 }
}

/// Reference design values, psi, dry service, 2 to 4 in. wide (Table 4A,
/// or 4B for Southern Pine). Never fails: a grade the species does not have
/// is read as its nearest grade (see [`Grade`]); use [`lumber`] where the
/// pick must be exact.
pub fn values(species: Species, grade: Grade) -> Values {
    let g = grade.nearest_for(species);
    lumber(&Stock::visual(species, g), "2-4")
        .or_else(|_| lumber(&Stock::visual(species, Grade::No2), "2-4"))
        .expect("the code library holds No.2 of every species")
}

/// Tension size factor CF (Table 4A, Select Structural to No.3).
pub fn tension_size_factor(nom: Nominal) -> f64 {
    let w = crate::joist::width_key(nom);
    size_factors(&Stock::visual(Species::DougFirLarch, Grade::No2), w, false).map(|f| f.ft).unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_4a_by_hand() {
        let v = values(Species::DougFirLarch, Grade::No2);
        assert_eq!((v.fb, v.ft, v.fv, v.fc_perp, v.fc, v.e, v.e_min), (900.0, 575.0, 180.0, 625.0, 1350.0, 1.6e6, 580_000.0));
        assert_eq!(v.g, 0.50);
        let s = lumber(&Stock::visual(Species::HemFir, Grade::Stud), "2-4").unwrap();
        assert_eq!((s.fb, s.fc, s.e), (675.0, 800.0, 1.2e6));
        // SPF No.1 and No.2 share a line.
        assert_eq!(values(Species::Spf, Grade::No1), values(Species::Spf, Grade::No2));
        // Utility is 2x4 only.
        assert!(lumber(&Stock::visual(Species::Spf, Grade::Utility), "6").is_err());
        // Stud 8 in. and wider takes No.3.
        let wide = lumber(&Stock::visual(Species::DougFirLarch, Grade::Stud), "8").unwrap();
        assert_eq!(wide.fb, 525.0);
    }

    #[test]
    fn size_factors_follow_table_4a() {
        let no2 = Stock::visual(Species::DougFirLarch, Grade::No2);
        let f = |w| size_factors(&no2, w, false).unwrap();
        assert_eq!((f("2-4").fb, f("2-4").ft, f("2-4").fc), (1.5, 1.5, 1.15));
        assert_eq!((f("6").fb, f("6").ft, f("6").fc), (1.3, 1.3, 1.1));
        assert_eq!((f("8").fb, f("8").ft, f("8").fc), (1.2, 1.2, 1.05));
        assert_eq!((f("10").fb, f("10").ft), (1.1, 1.1));
        assert_eq!((f("12").fb, f("12").ft, f("12").fc), (1.0, 1.0, 1.0));
        let stud = size_factors(&Stock::visual(Species::Spf, Grade::Stud), "2-4", false).unwrap();
        assert_eq!((stud.fb, stud.ft, stud.fc), (1.1, 1.1, 1.05));
        assert_eq!(tension_size_factor(Nominal::N2x10), 1.1);
    }

    #[test]
    fn southern_pine_is_by_width() {
        let sp = Stock::visual(Species::SouthernPine, Grade::No2);
        let w10 = lumber(&sp, "10").unwrap();
        assert_eq!((w10.fb, w10.ft, w10.fc, w10.e, w10.e_min), (800.0, 475.0, 1300.0, 1.4e6, 510_000.0));
        assert_eq!(w10.g, 0.55);
        let f = size_factors(&sp, "10", false).unwrap();
        assert_eq!((f.fb, f.ft, f.fc), (1.0, 1.0, 1.0));
        assert_eq!(size_factors(&sp, "10", true).unwrap().fb, 1.1);
        let dense = lumber(&Stock::visual(Species::SouthernPine, Grade::DenseSelectStructural), "2-4").unwrap();
        assert_eq!(dense.fb, 2700.0);
        assert!(lumber(&Stock::visual(Species::DougFirLarch, Grade::No2Dense), "2-4").is_err());
    }

    #[test]
    fn msr_takes_species_shear_and_bearing() {
        let s = Stock { species: Species::SouthernPine, grading: Grading::Msr, grade: Grade::No2, msr: "2400f-2.0E" };
        let v = lumber(&s, "10").unwrap();
        assert_eq!((v.fb, v.ft, v.fc, v.e, v.e_min), (2400.0, 1925.0, 1975.0, 2.0e6, 1_020_000.0));
        assert_eq!((v.fv, v.fc_perp, v.g), (175.0, 565.0, 0.55));
        assert_eq!(size_factors(&s, "10", false).unwrap().fb, 1.0);
        assert!(msr_grades().contains(&"1650f-1.5E"));
    }

    #[test]
    fn timbers_by_use() {
        let bs = timber(Species::DougFirLarch, Grade::No1, TimberUse::BeamsStringers).unwrap();
        let pt = timber(Species::DougFirLarch, Grade::No1, TimberUse::PostsTimbers).unwrap();
        assert_eq!((bs.fb, bs.fc, pt.fb, pt.fc), (1350.0, 925.0, 1200.0, 1000.0));
        assert_eq!(TimberUse::of_nominal(6.0, 10.0), TimberUse::BeamsStringers);
        assert_eq!(TimberUse::of_nominal(6.0, 8.0), TimberUse::PostsTimbers);
        let sp = timber(Species::SouthernPine, Grade::No2, TimberUse::PostsTimbers).unwrap();
        assert_eq!((sp.fb, sp.fc_perp, sp.e), (850.0, 375.0, 1.2e6));
        assert_eq!(timber_cm(Species::SouthernPine, "Fc"), 1.0);
        assert_eq!(timber_cm(Species::HemFir, "Fc"), 0.91);
        assert!(timber(Species::HemFir, Grade::Stud, TimberUse::PostsTimbers).is_err());
    }
}
