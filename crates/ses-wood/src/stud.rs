//! Stud wall to NDS (ASD): the typical stud, and the king and trimmer studs
//! beside every opening, under the wall's own weight, the loads on its top
//! plate, and wind or earthquake on its face.
//!
//! What it assumes, so an engineer can see it at a glance:
//! - pinned top and bottom (Ke = 1.0), so ℓe is the height;
//! - sheathing braces the weak axis and the compression edge (CL = 1);
//!   without it the weak axis buckles between blocks and CL is worked out;
//! - three or more sheathed studs at 24 in or less share load (Cr, NDS
//!   4.3.9); a king pack shares it from three studs up;
//! - the wall's weight is taken whole at the section checked;
//! - kings carry all the wind that an opening gathers, trimmers none.
//!
//! Every one of those is an input or one of the engineer's own values
//! ([`own`], ADR 0138). Load combinations are ASCE 7 ASD of the project's
//! edition, each with the load duration factor of its shortest load.

pub mod own;

use serde::{Deserialize, Serialize};
use ses_calc::loads::{CaseAmount, TypedLoad, in_unit};
use ses_check::{Check, CodeRef, Step, asce, awc, ibc};

pub use crate::column::Fastening;
use crate::joist::NDS;
use crate::lumber::{Grade, Grading, Species, Stock, lumber, size_factors, width_class};
use crate::own::{Temperature, own_note, own_step};
use crate::section::{Nominal, SawnSection};
use crate::stock::{StockFrom, WoodStock};
use own::OwnValues;

/// Most kings or trimmers Auto tries on one side of an opening.
pub const MOST_STUDS: usize = 8;

/// The plate the studs stand on and carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plate {
    /// The studs' species.
    #[default]
    Same,
    Spf,
    HemFir,
    DougFir,
    SouthernPine,
}

impl Plate {
    pub fn species(self, stud: Species) -> Species {
        match self {
            Plate::Same => stud,
            Plate::Spf => Species::Spf,
            Plate::HemFir => Species::HemFir,
            Plate::DougFir => Species::DougFirLarch,
            Plate::SouthernPine => Species::SouthernPine,
        }
    }
}

/// The part of the wall the wind sheet is read for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindZone {
    /// Zone 5, near a corner: safe for the whole wall.
    #[default]
    Corner,
    /// Zone 4, away from the corners.
    Field,
}

/// Components and cladding wind on a wall as the wind sheet gives it, psf at
/// strength level: at 10 ft² and at 500 ft², straight between them on the
/// logarithm of the area (ASCE 7 Fig. 30.3-1).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WindLine {
    /// The block of the building it is for.
    pub block: String,
    pub p10: f64,
    pub p500: f64,
}

/// In place of a block's id: the block with the most wind, for a wall that
/// nobody has put on one (ADR 0213).
pub const WORST_BLOCK: &str = "worst";

/// The least components and cladding wind, psf (ASCE 7 30.2.2).
const LEAST_WIND_PSF: f64 = 16.0;

impl WindLine {
    /// How far an area is from 10 to 500 ft², on its logarithm.
    pub fn along(area_ft2: f64) -> f64 {
        ((area_ft2 / 10.0).ln() / 50f64.ln()).clamp(0.0, 1.0)
    }

    pub fn at(&self, area_ft2: f64) -> f64 {
        (self.p10 - (self.p10 - self.p500) * Self::along(area_ft2)).max(LEAST_WIND_PSF)
    }
}

/// Effective wind area of a stud or pack that holds `width_ft` of wall: the
/// width need not be less than a third of the height (ASCE 7 26.2).
pub fn wind_area(height_ft: f64, width_ft: f64) -> f64 {
    height_ft * width_ft.max(height_ft / 3.0)
}

/// A window or door in the wall. Kings and trimmers are on each side of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Opening {
    pub label: String,
    /// Rough opening between trimmers, ft.
    pub width_ft: f64,
    /// Bottom of the header above the bottom plate: the trimmer's height, ft.
    pub head_ft: f64,
    /// Full-height studs on each side. 0: as many as are needed.
    pub kings: f64,
    /// Studs under each end of the header. 0: as many as are needed.
    pub trimmers: f64,
    /// Wind on the kings where their larger area has a lower pressure, psf.
    /// `None`: the wall's.
    pub wind_psf: Option<f64>,
    /// Header reaction on this side from loads the wall's own do not have
    /// (a girder truss or beam on the header), lb.
    pub dead_lb: f64,
    pub live_lb: f64,
    pub snow_lb: f64,
    pub roof_live_lb: f64,
}

impl Default for Opening {
    fn default() -> Self {
        Self {
            label: String::new(),
            width_ft: 3.0,
            head_ft: 6.83,
            kings: 0.0,
            trimmers: 0.0,
            wind_psf: None,
            dead_lb: 0.0,
            live_lb: 0.0,
            snow_lb: 0.0,
            roof_live_lb: 0.0,
        }
    }
}

/// What the sheet checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StudInput {
    /// Stud height between plates, ft. A drafting model feeds it from the
    /// stud's height.
    pub height_ft: f64,
    pub spacing_in: f64,
    pub nominal: Nominal,
    /// The species and grade are the project's, or this
    /// sheet's own (ADR 0218).
    #[serde(default = "StockFrom::sheet")]
    pub wood_from: StockFrom,
    pub species: Species,
    pub grading: Grading,
    pub grade: Grade,
    /// MSR grade when `grading` is MSR.
    pub msr: String,
    pub plate: Plate,
    /// Pressures over a tributary width of floor or roof.
    pub areas: Vec<TypedLoad>,
    /// Line loads on the top plate, plf.
    pub lines: Vec<TypedLoad>,
    /// Weight of the wall itself, psf of its face.
    pub wall_psf: f64,
    /// Out-of-plane wind on the wall face, components and cladding,
    /// strength level, psf. ASD uses 0.6 of it.
    pub wind_psf: f64,
    /// Block of the project's building whose wind sheet gives the wind, by
    /// its id, or [`WORST_BLOCK`]. Empty: `wind_psf` is used.
    pub wind_block: String,
    pub wind_zone: WindZone,
    /// What the wind sheet gives for them; the method fills it in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wind_line: Option<WindLine>,
    /// SDS for the wall's own out-of-plane earthquake force and the vertical
    /// earthquake. Blank: missing, and a wall with weight does not pass. Zero: the
    /// engineer leaves the earthquake out.
    pub sds: Option<f64>,
    /// Seismic importance factor Ie.
    pub ie: f64,
    /// Sheathing on the wall braces the weak axis and the compression edge.
    pub sheathed: bool,
    /// Without sheathing: between blocks, ft. Zero: the full height.
    pub weak_unbraced_ft: f64,
    /// Wind deflection limit, as L/n (IBC Table 1604.3).
    pub defl_limit: f64,
    pub wet: bool,
    pub incised: bool,
    pub temperature: Temperature,
    pub openings: Vec<Opening>,
    /// The sheet picks the size: the lightest stud and spacing that work. Off once an engineer picks one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub follow: bool,
    /// ASCE 7 edition of the load combinations (`asce-7-22`): the project's.
    pub asce7: String,
    /// The engineer's own reference values and factors (ADR 0138).
    #[serde(skip_serializing_if = "OwnValues::is_blank")]
    pub own: OwnValues,
}

impl Default for StudInput {
    /// A 9 ft exterior wall under 20 ft of roof.
    fn default() -> Self {
        let mut roof = TypedLoad::entered("Roof");
        roof.width_ft = 20.0;
        roof.cases = vec![CaseAmount::new("dead", 15.0, "psf"), CaseAmount::new("snow", 30.0, "psf"), CaseAmount::new("roof_live", 20.0, "psf")];
        Self {
            height_ft: 9.0,
            spacing_in: 16.0,
            nominal: Nominal::N2x6,
            wood_from: StockFrom::Project,
            species: Species::DougFirLarch,
            grading: Grading::Visual,
            grade: Grade::No2,
            msr: "2100f-1.8E".into(),
            plate: Plate::Same,
            areas: vec![roof],
            lines: Vec::new(),
            wall_psf: 12.0,
            wind_psf: 25.0,
            wind_block: String::new(),
            wind_zone: WindZone::Corner,
            wind_line: None,
            sds: None,
            ie: 1.0,
            sheathed: true,
            weak_unbraced_ft: 0.0,
            defl_limit: 240.0,
            wet: false,
            incised: false,
            temperature: Temperature::To100,
            openings: Vec::new(),
            follow: false,
            asce7: crate::combos::DEFAULT_ASCE7.into(),
            own: OwnValues::default(),
        }
    }
}

/// A size and spacing the sizing table can put on the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StudPick {
    pub nominal: Nominal,
    pub spacing_in: f64,
}

impl StudInput {
    pub fn stock(&self) -> Stock<'_> {
        Stock { species: self.species, grading: self.grading, grade: self.grade, msr: &self.msr }
    }

    /// The wind sheet's line, where this wall follows it.
    pub fn followed(&self) -> Option<&WindLine> {
        self.wind_line.as_ref().filter(|_| !self.wind_block.is_empty())
    }

    /// Wind on a stud or pack that holds `width_ft` of a wall `height_ft`
    /// tall, strength level, psf.
    pub fn wind_on(&self, height_ft: f64, width_ft: f64) -> f64 {
        self.followed().map_or(self.wind_psf, |w| w.at(wind_area(height_ft, width_ft)))
    }

    /// Wind on the typical stud.
    pub fn stud_wind(&self) -> f64 {
        self.wind_on(self.height_ft, self.spacing_in / 12.0)
    }

    pub fn pick(&self) -> StudPick {
        StudPick { nominal: self.nominal, spacing_in: self.spacing_in }
    }

    /// The sheet with its project's lumber, unless the lumber is its own.
    pub fn with_stock(&self, w: &WoodStock) -> Self {
        let mut i = self.clone();
        if i.wood_from.follows() {
            i.species = w.species;
            i.grading = Grading::Visual;
            i.grade = w.grade;
        }
        i
    }

    pub fn with_pick(&self, p: &StudPick) -> Self {
        Self { nominal: p.nominal, spacing_in: p.spacing_in, ..self.clone() }
    }

    fn load_cd(&self, duration: &str) -> Result<f64, String> {
        let own = match duration {
            "permanent" => self.own.cd_dead,
            "ten_years" => self.own.cd_live,
            "two_months" => self.own.cd_snow,
            "seven_days" => self.own.cd_roof_live,
            _ => self.own.cd_wind,
        };
        match own {
            Some(cd) if cd > 0.0 => Ok(cd),
            Some(_) => Err("A load duration factor must be greater than zero".into()),
            None => look("Table 2.3.2", &[duration], "CD"),
        }
    }
}

/// The dressed stud.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudSection {
    pub label: String,
    pub b: f64,
    pub d: f64,
    pub area: f64,
    pub s: f64,
    pub i: f64,
}

/// Reference values and every factor that does not change by combination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudFactors {
    pub fc: f64,
    pub fb: f64,
    pub fv: f64,
    pub e: f64,
    pub e_min: f64,
    /// Of the plate, before any factor.
    pub fc_perp: f64,
    pub source: String,
    pub cm_fc: f64,
    pub cm_fb: f64,
    pub cm_fv: f64,
    pub cm_e: f64,
    pub cm_perp: f64,
    pub ct: f64,
    pub ct_e: f64,
    pub ci: f64,
    pub ci_e: f64,
    pub cf_fc: f64,
    pub cf_fb: f64,
    pub cr: f64,
    pub cb: f64,
    pub c: f64,
    pub ke: f64,
    pub other_fc: f64,
    pub other_fb: f64,
    /// Part of the components and cladding wind that deflection takes.
    pub defl_share: f64,
    /// Set by the engineer: CL and CP for every combination.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cl: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp: Option<f64>,
}

impl StudFactors {
    pub fn e_adj(&self) -> f64 {
        self.e * self.cm_e * self.ct_e * self.ci_e
    }

    pub fn e_min_adj(&self) -> f64 {
        self.e_min * self.cm_e * self.ct_e * self.ci_e
    }

    pub fn fc_star(&self, cd: f64) -> f64 {
        self.fc * cd * self.cm_fc * self.ct * self.cf_fc * self.ci * self.other_fc
    }

    /// Fb with every factor but CL and Cr.
    pub fn fb_star(&self, cd: f64) -> f64 {
        self.fb * cd * self.cm_fb * self.ct * self.cf_fb * self.ci * self.other_fb
    }

    pub fn fv_adj(&self, cd: f64) -> f64 {
        self.fv * cd * self.cm_fv * self.ct * self.ci
    }

    pub fn fc_perp_adj(&self) -> f64 {
        self.fc_perp * self.cm_perp * self.ct * self.cb
    }
}

/// How one piece stands: its length, what braces it and what follows.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stance {
    pub height_ft: f64,
    /// Slenderness about each axis; 0 where the wall braces it.
    pub slender_strong: f64,
    pub slender_weak: f64,
    /// FcE about the axis that buckles, and about the strong axis.
    pub fce: f64,
    pub fce1: f64,
    /// Bending slenderness RB; 0 where the compression edge is braced.
    pub rb: f64,
}

impl Stance {
    pub fn slender(&self) -> f64 {
        self.slender_strong.max(self.slender_weak)
    }
}

pub fn stance(i: &StudInput, sec: &StudSection, f: &StudFactors, height_ft: f64, braced: bool) -> Stance {
    let strong = f.ke * height_ft * 12.0 / sec.d;
    let lu_weak = if i.weak_unbraced_ft > 0.0 { i.weak_unbraced_ft.min(height_ft) } else { height_ft } * 12.0;
    let weak = if braced { 0.0 } else { f.ke * lu_weak / sec.b };
    let fe = |s: f64| 0.822 * f.e_min_adj() / (s * s);
    let slender = strong.max(weak);
    // NDS Table 3.3.3, any loading.
    let r = lu_weak / sec.d;
    let le = if r < 7.0 { 2.06 * lu_weak } else if r <= 14.3 { 1.63 * lu_weak + 3.0 * sec.d } else { 1.84 * lu_weak };
    let rb = if braced { 0.0 } else { (le * sec.d / (sec.b * sec.b)).sqrt() };
    Stance { height_ft, slender_strong: strong, slender_weak: weak, fce: fe(slender), fce1: fe(strong), rb }
}

/// Loads on one piece: axial by case (D, L, S, Lr), lb, and the wind and
/// earthquake on its length at strength level, plf.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct PieceLoads {
    pub axial: [f64; 4],
    pub wind_plf: f64,
    pub seismic_plf: f64,
}

/// One ASD load combination on one piece.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudCombo {
    pub name: String,
    pub cd: f64,
    /// Axial load on the piece, lb.
    pub p_lb: f64,
    /// Load on its length, plf (ASD), and the moment it makes, in·lb.
    pub w_plf: f64,
    pub m_in_lb: f64,
    /// fc, Fc* and Fc′, psi.
    pub fc: f64,
    pub fc_star: f64,
    pub cp: f64,
    pub fc_adj: f64,
    /// fb and Fb′, psi (zero without a side load).
    pub fb: f64,
    pub cl: f64,
    pub fb_adj: f64,
    pub fv: f64,
    pub fv_adj: f64,
    /// fc/Fc′ without a side load; NDS Eq. 3.9-3 with it.
    pub ratio: f64,
}

/// One line of the check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudItem {
    pub name: String,
    pub demand: f64,
    pub capacity: f64,
    pub unit: String,
    pub ratio: f64,
    /// The combination, or the opening, that governs.
    #[serde(default)]
    pub combo: String,
}

/// The studs on each side of one opening.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpeningCheck {
    pub label: String,
    pub width_ft: f64,
    pub head_ft: f64,
    pub kings: usize,
    pub trimmers: usize,
    /// The count was worked out, not typed.
    pub kings_auto: bool,
    pub trimmers_auto: bool,
    /// Width of wall whose wind comes to the kings, and whose top load.
    pub king_wind_ft: f64,
    pub king_top_ft: f64,
    pub wind_psf: f64,
    /// Repetitive factor of the king pack.
    pub king_cr: f64,
    /// On one king.
    pub king_loads: PieceLoads,
    pub king: StudCombo,
    /// fv/Fv′, deflection and its limit, bearing stress and its limit.
    pub king_shear: f64,
    pub king_defl_in: f64,
    pub king_defl_limit_in: f64,
    pub king_bearing: f64,
    pub king_ratio: f64,
    pub king_governs: String,
    /// Length of wall on the header, and its end reaction by case, lb.
    pub header_ft: f64,
    pub reaction: [f64; 4],
    pub trimmer_slender: f64,
    /// On one trimmer.
    pub trimmer: StudCombo,
    pub trimmer_bearing: f64,
    pub trimmer_ratio: f64,
    pub trimmer_governs: String,
}

/// A row of the sizing table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudOption {
    pub label: String,
    pub pick: StudPick,
    /// Section area for each foot of wall, in².
    pub area_per_ft: f64,
    pub ratio: f64,
    pub governs: String,
    pub max_height_ft: f64,
    pub passes: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudCheck {
    pub section: StudSection,
    pub factors: StudFactors,
    pub stance: Stance,
    /// Loads on the top plate, plf: D, L, S, Lr, without the wall's weight.
    pub top_plf: [f64; 4],
    /// The wind sheet's line the check used, where it follows one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind_line: Option<WindLine>,
    /// Earthquake on the face, strength level, psf.
    pub seismic_psf: f64,
    /// On the typical stud.
    pub loads: PieceLoads,
    pub combos: Vec<StudCombo>,
    pub items: Vec<StudItem>,
    pub openings: Vec<OpeningCheck>,
    pub steps: Vec<Step>,
    pub ratio: f64,
    pub passes: bool,
    /// A site value the check needs and does not have. It never passes then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
    /// The tallest typical stud of this size, spacing and load that passes,
    /// ft, to the nearest 1/8 in. Openings do not count. Drafting can show
    /// it beside the wall.
    pub max_height_ft: f64,
    pub notes: Vec<String>,
}

fn look(loc: &str, keys: &[&str], out: &str) -> Result<f64, String> {
    ses_codes::catalog()
        .edition(NDS)
        .and_then(|e| e.provision(loc))
        .and_then(|p| p.lookups.iter().find_map(|l| l.value(keys, out)))
        .ok_or_else(|| format!("{NDS} {loc} has no {out} for {}", keys.join(" ")))
}

/// NDS eq. 3.7-1.
pub fn column_stability(fce: f64, fc_star: f64, c: f64) -> f64 {
    crate::column::cp(fce, fc_star, c, 1.0)
}

/// NDS Eq. 3.3-6.
fn beam_stability(rb: f64, e_min_adj: f64, fb_star: f64) -> f64 {
    if rb <= 0.0 || fb_star <= 0.0 {
        return 1.0;
    }
    let r = 1.20 * e_min_adj / (rb * rb) / fb_star;
    let a = (1.0 + r) / 1.9;
    (a - (a * a - r / 0.95).max(0.0).sqrt()).clamp(0.0, 1.0)
}

/// The stud as built and the factors that do not change by combination.
pub fn section_and_factors(i: &StudInput) -> Result<(StudSection, StudFactors), String> {
    let own = i.own_now();
    let dressed = SawnSection::from_nominal(i.nominal);
    let width = width_class(dressed.d);
    let stock = i.stock();
    let v = lumber(&stock, width)?;
    let cf = size_factors(&stock, width, false)?;
    let plate = i.plate.species(i.species);
    let b = own.b_in.unwrap_or(dressed.b);
    let d = own.d_in.unwrap_or(dressed.d);
    let (ct, ct_e) = i.temperature.ct(i.wet)?;
    let ci = |p: &str| if i.incised { look("4.3.8", &[p], "Ci") } else { Ok(1.0) };
    let cm = |p: &str| if i.wet { look("Table 4A", &[p], "CM") } else { Ok(1.0) };
    let fc = own.fc.unwrap_or(v.fc);
    let fb = own.fb.unwrap_or(v.fb);
    let cf_fc = own.cf_fc.unwrap_or(cf.fc);
    let cf_fb = own.cf_fb.unwrap_or(cf.fb);
    // Table 4A's 750 and 1150 psi rules, on the values in use.
    let cm_fc = if fc * cf_fc <= 750.0 { 1.0 } else { cm("Fc")? };
    let cm_fb = if fb * cf_fb <= 1150.0 { 1.0 } else { cm("Fb")? };
    let repetitive = i.sheathed && i.spacing_in <= 24.0;
    let source = match (i.grading, i.species) {
        (Grading::Msr, _) => "Supplement Table 4C (MSR)",
        (_, Species::SouthernPine) => "Supplement Table 4B",
        _ => "Supplement Table 4A",
    };
    let f = StudFactors {
        fc,
        fb,
        fv: own.fv.unwrap_or(v.fv),
        e: own.e.unwrap_or(v.e),
        e_min: own.e_min.unwrap_or(v.e_min),
        fc_perp: own.fc_perp.unwrap_or(crate::lumber::values(plate, Grade::No2).fc_perp),
        source: source.into(),
        cm_fc: own.cm_fc.unwrap_or(cm_fc),
        cm_fb: own.cm_fb.unwrap_or(cm_fb),
        cm_fv: own.cm_fv.unwrap_or(cm("Fv")?),
        cm_e: own.cm_e.unwrap_or(cm("Emin")?),
        cm_perp: own.cm_perp.unwrap_or(cm("Fc_perp")?),
        ct: own.ct.unwrap_or(ct),
        ct_e: own.ct_e.unwrap_or(ct_e),
        ci: own.ci.unwrap_or(ci("Fc")?),
        ci_e: own.ci_e.unwrap_or(ci("Emin")?),
        cf_fc,
        cf_fb,
        cr: own.cr.unwrap_or(look("4.3.9", &[if repetitive { "repetitive" } else { "other" }], "Cr")?),
        cb: own.cb.unwrap_or(1.0),
        c: own.c.unwrap_or(0.8),
        ke: own.ke.unwrap_or(1.0),
        other_fc: own.other_fc.unwrap_or(1.0),
        other_fb: own.other_fb.unwrap_or(1.0),
        defl_share: own.defl_share.unwrap_or(0.42),
        cl: own.cl,
        cp: own.cp,
    };
    let positive = [b, d, f.fc, f.fb, f.fv, f.e, f.e_min, f.fc_perp, f.cm_fc, f.cm_fb, f.cm_fv, f.cm_e, f.cm_perp, f.ct, f.ct_e, f.ci, f.ci_e, f.cf_fc, f.cf_fb, f.cr, f.cb, f.c, f.ke, f.other_fc, f.other_fb, f.defl_share, f.cl.unwrap_or(1.0), f.cp.unwrap_or(1.0)];
    if positive.iter().any(|x| !(x.is_finite() && *x > 0.0)) {
        return Err("A size, design value or factor of your own must be greater than zero".into());
    }
    let sec = StudSection {
        label: format!("{} @ {} in {}", i.nominal.label(), trim(i.spacing_in), stock.label()),
        b,
        d,
        area: b * d,
        s: b * d * d / 6.0,
        i: b * d * d * d / 12.0,
    };
    Ok((sec, f))
}

const IDS: [&str; 4] = ["dead", "live", "snow", "roof_live"];
pub const CASES: [&str; 4] = ["D", "L", "S", "Lr"];

/// Loads on the top plate by case, plf (D, L, S, Lr), without the wall's
/// own weight.
pub fn top_loads(i: &StudInput) -> [f64; 4] {
    let mut out = [0.0; 4];
    for t in i.areas.iter().chain(&i.lines) {
        for (k, id) in IDS.iter().enumerate() {
            if let Some(c) = t.amount(id) {
                out[k] += in_unit(c.value, &c.unit, "plf", t.width_ft, 0.0);
            }
        }
    }
    out
}

/// Out-of-plane earthquake on a structural wall, strength level, psf
/// (ASCE 7 12.11.1). Zero without SDS.
pub fn seismic_psf(i: &StudInput) -> f64 {
    let sds = i.sds.unwrap_or(0.0);
    if sds > 0.0 { (0.4 * sds * i.ie).max(0.1) * i.wall_psf } else { 0.0 }
}

/// The typical stud's loads: its spacing's share of the top load, the wall's
/// weight and the pressure on the face.
pub fn stud_loads(i: &StudInput, top: &[f64; 4], height_ft: f64) -> PieceLoads {
    let s = i.spacing_in / 12.0;
    let mut axial = top.map(|w| w * s);
    axial[0] += i.wall_psf * height_ft * s;
    PieceLoads { axial, wind_plf: i.wind_on(height_ft, s) * s, seismic_plf: seismic_psf(i) * s }
}

/// An ASD combination and the duration factor it is checked with.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: String,
    /// Factors on D (with the vertical earthquake in it), L, S, Lr, W, E.
    pub k: [f64; 6],
    pub cd: f64,
}

/// The ASD combinations of the project's edition. The vertical earthquake
/// 0.2 SDS D goes with D.
pub fn rows(i: &StudInput) -> Result<Vec<Row>, String> {
    crate::combos::asd(&i.asce7, true)?
        .into_iter()
        .map(|c| {
            let mut k = c.k;
            k[0] += c.ev * 0.2 * i.sds.unwrap_or(0.0);
            Ok(Row { name: c.name, k, cd: i.load_cd(c.duration)? })
        })
        .collect()
}

/// One piece under every combination that has a load it carries. `cr` is the
/// repetitive factor of the pack or the wall.
pub fn combos_at(rows: &[Row], sec: &StudSection, f: &StudFactors, st: &Stance, l: &PieceLoads, cr: f64) -> Vec<StudCombo> {
    let has = [true, l.axial[1] != 0.0, l.axial[2] != 0.0, l.axial[3] != 0.0, l.wind_plf != 0.0, l.seismic_plf != 0.0];
    rows.iter()
        .filter(|r| (0..6).all(|j| r.k[j] == 0.0 || has[j]))
        .map(|r| {
            let p: f64 = (0..4).map(|j| r.k[j] * l.axial[j]).sum();
            let w = (r.k[4] * l.wind_plf).abs() + (r.k[5] * l.seismic_plf).abs();
            let h = st.height_ft;
            let m = w * h * h / 8.0 * 12.0;
            let fc_star = f.fc_star(r.cd);
            let cp = f.cp.unwrap_or_else(|| column_stability(st.fce, fc_star, f.c));
            let fc_adj = fc_star * cp;
            let fc = p.max(0.0) / sec.area;
            let fb_star = f.fb_star(r.cd) * cr;
            let cl = f.cl.unwrap_or_else(|| beam_stability(st.rb, f.e_min_adj(), fb_star));
            let fb_adj = fb_star * cl;
            let fb = m / sec.s;
            let ratio = if m <= 0.0 {
                fc / fc_adj
            } else if fc >= st.fce1 {
                f64::INFINITY
            } else {
                (fc / fc_adj).powi(2) + fb / (fb_adj * (1.0 - fc / st.fce1))
            };
            StudCombo {
                name: r.name.clone(),
                cd: r.cd,
                p_lb: p,
                w_plf: w,
                m_in_lb: m,
                fc,
                fc_star,
                cp,
                fc_adj,
                fb,
                cl,
                fb_adj,
                fv: 1.5 * (w * h / 2.0) / sec.area,
                fv_adj: f.fv_adj(r.cd),
                ratio,
            }
        })
        .collect()
}

/// Midheight deflection under the part of the wind deflection takes, in.
pub fn deflection(sec: &StudSection, f: &StudFactors, height_ft: f64, wind_plf: f64) -> f64 {
    let w = f.defl_share * wind_plf / 12.0;
    5.0 * w * (height_ft * 12.0).powi(4) / (384.0 * f.e_adj() * sec.i)
}

fn worst<'a>(combos: &'a [StudCombo], pick: impl Fn(&StudCombo) -> bool) -> Option<&'a StudCombo> {
    combos.iter().filter(|c| pick(c)).max_by(|a, b| a.ratio.total_cmp(&b.ratio))
}

fn shear_of(combos: &[StudCombo]) -> Option<&StudCombo> {
    combos.iter().filter(|c| c.fv > 0.0).max_by(|a, b| (a.fv / a.fv_adj).total_cmp(&(b.fv / b.fv_adj)))
}

fn heaviest(combos: &[StudCombo]) -> Option<&StudCombo> {
    combos.iter().max_by(|a, b| a.p_lb.total_cmp(&b.p_lb))
}

/// The check one piece governs by: ratio and name.
fn top_of(parts: &[(&str, f64)]) -> (f64, String) {
    parts.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(n, r)| (*r, n.to_string())).unwrap_or((0.0, String::new()))
}

/// The king and trimmer studs beside `o`: the counts typed, or the fewest
/// that pass.
pub fn check_opening(i: &StudInput, sec: &StudSection, f: &StudFactors, table: &[Row], top: &[f64; 4], o: &Opening, name: &str) -> Result<OpeningCheck, String> {
    if !(o.width_ft.is_finite() && o.width_ft > 0.0) {
        return Err(format!("{name}: the opening must be wider than zero"));
    }
    if !(o.head_ft.is_finite() && o.head_ft > 0.0 && o.head_ft <= i.height_ft) {
        return Err(format!("{name}: the header must sit between the bottom plate and the top of the wall ({} ft)", trim(i.height_ft)));
    }
    let counts = |typed: f64| if typed >= 1.0 { let n = (typed.round() as usize).min(MOST_STUDS); n..=n } else { 1..=MOST_STUDS };
    let perp = f.fc_perp_adj();

    // Trimmers hold up the header: half the wall over it, header bearing in.
    let braced = i.sheathed;
    let trim_st = stance(i, sec, f, o.head_ft, braced);
    let extra = [o.dead_lb, o.live_lb, o.snow_lb, o.roof_live_lb];
    let trimmer = |n: usize| -> Option<(f64, [f64; 4], StudCombo, f64, f64, String)> {
        let header_ft = o.width_ft + 2.0 * n as f64 * sec.b / 12.0;
        let mut r = [0.0; 4];
        for k in 0..4 {
            r[k] = top[k] * header_ft / 2.0 + extra[k];
        }
        r[0] += i.wall_psf * (i.height_ft - o.head_ft) * header_ft / 2.0;
        let l = PieceLoads { axial: r.map(|p| p / n as f64), ..Default::default() };
        let combos = combos_at(table, sec, f, &trim_st, &l, 1.0);
        let c = worst(&combos, |_| true)?.clone();
        let bearing = heaviest(&combos)?.p_lb / sec.area;
        let (ratio, governs) = top_of(&[("compression", c.ratio), ("bearing on the plate", bearing / perp), ("slenderness", trim_st.slender() / 50.0)]);
        Some((header_ft, r, c, bearing, ratio, governs))
    };
    let mut nt = 1;
    let mut t = None;
    for n in counts(o.trimmers) {
        nt = n;
        t = trimmer(n);
        if t.as_ref().is_some_and(|t| t.4 <= 1.0) {
            break;
        }
    }
    let (header_ft, reaction, trimmer, trimmer_bearing, trimmer_ratio, trimmer_governs) = t.ok_or("no load combinations")?;

    // Kings span plate to plate and take all the wind the opening gathers.
    let king_st = stance(i, sec, f, i.height_ft, braced);
    let limit = i.height_ft * 12.0 / i.defl_limit;
    let s = i.spacing_in / 12.0;
    let king = |n: usize| -> Option<(OpeningCheck, f64)> {
        let packs = n as f64 * sec.b / 12.0;
        let top_ft = packs + s / 2.0;
        let wind_ft = header_ft / 2.0 + top_ft;
        let wind_psf = o.wind_psf.unwrap_or_else(|| i.wind_on(i.height_ft, wind_ft));
        let mut axial = top.map(|w| w * top_ft / n as f64);
        axial[0] += i.wall_psf * i.height_ft * top_ft / n as f64;
        let l = PieceLoads { axial, wind_plf: wind_psf * wind_ft / n as f64, seismic_plf: seismic_psf(i) * wind_ft / n as f64 };
        // NDS 4.3.9: three or more members in contact, joined to share load.
        let cr = i.own.cr_king.unwrap_or(if n >= 3 { look("4.3.9", &["repetitive"], "Cr").ok()? } else { 1.0 });
        let combos = combos_at(table, sec, f, &king_st, &l, cr);
        let c = worst(&combos, |_| true)?.clone();
        let shear = shear_of(&combos).map_or(0.0, |c| c.fv / c.fv_adj);
        let bearing = heaviest(&combos)?.p_lb / sec.area;
        let defl = deflection(sec, f, i.height_ft, l.wind_plf);
        let (ratio, governs) = top_of(&[
            ("compression and bending", c.ratio),
            ("deflection", defl / limit),
            ("shear", shear),
            ("bearing on the plate", bearing / perp),
            ("slenderness", king_st.slender() / 50.0),
        ]);
        Some((
            OpeningCheck {
                label: name.into(),
                width_ft: o.width_ft,
                head_ft: o.head_ft,
                kings: n,
                trimmers: nt,
                kings_auto: o.kings < 1.0,
                trimmers_auto: o.trimmers < 1.0,
                king_wind_ft: wind_ft,
                king_top_ft: top_ft,
                wind_psf,
                king_cr: cr,
                king_loads: l,
                king: c,
                king_shear: shear,
                king_defl_in: defl,
                king_defl_limit_in: limit,
                king_bearing: bearing,
                king_ratio: ratio,
                king_governs: governs,
                header_ft,
                reaction,
                trimmer_slender: trim_st.slender(),
                trimmer: trimmer.clone(),
                trimmer_bearing,
                trimmer_ratio,
                trimmer_governs: trimmer_governs.clone(),
            },
            ratio,
        ))
    };
    let mut best = None;
    for n in counts(o.kings) {
        best = king(n);
        if best.as_ref().is_some_and(|b| b.1 <= 1.0) {
            break;
        }
    }
    best.map(|b| b.0).ok_or_else(|| "no load combinations".to_string())
}

/// Every opening, named for its label or its place in the list.
pub fn check_openings(i: &StudInput) -> Result<Vec<OpeningCheck>, String> {
    let (sec, f) = section_and_factors(i)?;
    let (table, top) = (rows(i)?, top_loads(i));
    i.openings
        .iter()
        .enumerate()
        .map(|(k, o)| {
            let name = if o.label.trim().is_empty() { format!("opening {}", k + 1) } else { o.label.trim().to_string() };
            check_opening(i, &sec, &f, &table, &top, o, &name)
        })
        .collect()
}

/// The typical stud's worst ratio at another height.
fn worst_at(i: &StudInput, sec: &StudSection, f: &StudFactors, table: &[Row], top: &[f64; 4], h: f64) -> f64 {
    let st = stance(i, sec, f, h, i.sheathed);
    let l = stud_loads(i, top, h);
    let combos = combos_at(table, sec, f, &st, &l, f.cr);
    let mut r = st.slender() / 50.0;
    for c in &combos {
        r = r.max(c.ratio).max(c.fv / c.fv_adj).max(c.p_lb / sec.area / f.fc_perp_adj());
    }
    r.max(deflection(sec, f, h, l.wind_plf) / (h * 12.0 / i.defl_limit))
}

fn tallest(i: &StudInput, sec: &StudSection, f: &StudFactors, table: &[Row], top: &[f64; 4]) -> f64 {
    let ok = |h: f64| worst_at(i, sec, f, table, top, h) <= 1.0;
    let (mut lo, mut hi) = (0.0_f64, 60.0_f64);
    if ok(hi) {
        lo = hi;
    }
    while (hi - lo) * 12.0 > 0.125 {
        let mid = (lo + hi) / 2.0;
        if ok(mid) { lo = mid } else { hi = mid }
    }
    (lo * 96.0).floor() / 96.0
}

pub fn check_stud(i: &StudInput) -> Result<StudCheck, String> {
    for (v, what) in [(i.height_ft, "A stud height"), (i.spacing_in, "Stud spacing"), (i.defl_limit, "The deflection limit")] {
        if !(v.is_finite() && v > 0.0) {
            return Err(format!("{what} must be greater than zero"));
        }
    }
    if !i.wind_block.is_empty() && i.wind_line.is_none() {
        return Err("The wind comes from the wind sheet, and it is not read yet. Pick the block again, or clear it to type the wind.".into());
    }
    let (sec, f) = section_and_factors(i)?;
    let (table, top) = (rows(i)?, top_loads(i));
    let st = stance(i, &sec, &f, i.height_ft, i.sheathed);
    let loads = stud_loads(i, &top, i.height_ft);
    let combos = combos_at(&table, &sec, &f, &st, &loads, f.cr);
    let openings = check_openings(i)?;

    let item = |name: &str, demand: f64, capacity: f64, unit: &str, combo: &str| StudItem {
        name: name.into(),
        demand,
        capacity,
        unit: unit.into(),
        ratio: if demand > 0.0 { demand / capacity } else { 0.0 },
        combo: combo.into(),
    };
    let axial = worst(&combos, |c| c.m_in_lb == 0.0);
    let bend = worst(&combos, |c| c.m_in_lb > 0.0);
    let shear = shear_of(&combos);
    let heavy = heaviest(&combos);
    let limit = i.height_ft * 12.0 / i.defl_limit;
    let defl = deflection(&sec, &f, i.height_ft, loads.wind_plf);
    let mut items = vec![
        item("Slenderness ℓe/d", st.slender(), 50.0, "", if st.slender_weak > st.slender_strong { "weak axis" } else { "strong axis" }),
        axial.map_or_else(|| item("Compression", 0.0, 1.0, "psi", "none"), |c| item("Compression", c.fc, c.fc_adj, "psi", &c.name)),
        bend.map_or_else(|| item("Compression and bending", 0.0, 1.0, "", "no side load"), |c| item("Compression and bending", c.ratio, 1.0, "", &c.name)),
        shear.map_or_else(|| item("Shear", 0.0, 1.0, "psi", "no side load"), |c| item("Shear", c.fv, c.fv_adj, "psi", &c.name)),
        heavy.map_or_else(|| item("Bearing on the plate", 0.0, 1.0, "psi", "none"), |c| item("Bearing on the plate", c.p_lb.max(0.0) / sec.area, f.fc_perp_adj(), "psi", &c.name)),
        item("Wind deflection", defl, limit, "in", &format!("L/{}", trim(i.defl_limit))),
    ];
    let of = |ratio: fn(&OpeningCheck) -> f64| openings.iter().max_by(|a, b| ratio(a).total_cmp(&ratio(b)));
    items.push(of(|o| o.king_ratio).map_or_else(
        || item("King studs", 0.0, 1.0, "", "no openings"),
        |o| item("King studs", o.king_ratio, 1.0, "", &format!("({}) each side of {}, {}", o.kings, o.label, o.king_governs)),
    ));
    items.push(of(|o| o.trimmer_ratio).map_or_else(
        || item("Trimmer studs", 0.0, 1.0, "", "no openings"),
        |o| item("Trimmer studs", o.trimmer_ratio, 1.0, "", &format!("({}) each side of {}, {}", o.trimmers, o.label, o.trimmer_governs)),
    ));
    let ratio = items.iter().map(|x| x.ratio).fold(0.0, f64::max);

    let own = own::replaced(i);
    let mut steps = steps(&Shown { i, sec: &sec, f: &f, st: &st, top: &top, loads: &loads, axial, bend, shear, heavy, defl, limit }, &openings);
    if !own.is_empty() {
        // After the section: everything below uses them.
        let (title, formula, subst, result) = own_step(&own, &i.own.why);
        steps.insert(1, Step { n: String::new(), title, refs: vec![], formula, subst, result, check: None, note: String::new() });
    }
    for (k, s) in steps.iter_mut().enumerate() {
        s.n = (k + 1).to_string();
    }

    let missing = (i.sds.is_none() && i.wall_psf > 0.0).then(|| crate::own::missing("SDS", "the earthquake on the wall is not in these checks"));
    let mut notes: Vec<String> = missing.iter().cloned().collect();
    notes.push(if i.sheathed {
        "Sheathing braces the weak axis and the compression edge (CL = 1). Until it is nailed on, the wall does not have this strength.".to_string()
    } else {
        "No sheathing: the weak axis buckles between blocks, CL is worked out, and Cr = 1.".to_string()
    });
    if i.stud_wind() == 0.0 {
        notes.push("No wind on the face. An exterior wall needs its components and cladding pressure.".into());
    }
    if i.wall_psf > 0.0 && i.sds == Some(0.0) {
        notes.push("SDS is zero, so the wall's own earthquake force out of plane is not checked. It can govern a wall with heavy veneer.".into());
    }
    if i.height_ft > 10.0 {
        notes.push("Taller than the 10 ft that the IRC's stud table covers for bearing walls: the wall stands on this calculation, so put the stud size, grade and spacing on the plans.".into());
    }
    if !openings.is_empty() {
        notes.push("Kings carry all the wind an opening gathers, as a uniform load over their height; trimmers carry none. Their nailing to each other, the header's side reaction and any uplift strap are connection checks.".into());
    }
    if i.temperature == Temperature::To100 && i.own.ct.is_none() {
        notes.push("Ct = 1.0: sustained temperatures up to 100 °F.".into());
    }
    notes.extend(crate::own::left_out_notes(&i.left_out(), &sec.label));
    if !own.is_empty() {
        notes.push(own_note(&own, &i.own.why));
    }

    let max_height_ft = tallest(i, &sec, &f, &table, &top);
    Ok(StudCheck {
        section: sec,
        factors: f,
        stance: st,
        top_plf: top,
        wind_line: i.followed().cloned(),
        seismic_psf: seismic_psf(i),
        loads,
        combos,
        items,
        openings,
        steps,
        ratio,
        passes: ratio <= 1.0 && missing.is_none(),
        missing,
        max_height_ft,
        notes,
    })
}

/// What the steps print, gathered once.
struct Shown<'a> {
    i: &'a StudInput,
    sec: &'a StudSection,
    f: &'a StudFactors,
    st: &'a Stance,
    top: &'a [f64; 4],
    loads: &'a PieceLoads,
    axial: Option<&'a StudCombo>,
    bend: Option<&'a StudCombo>,
    shear: Option<&'a StudCombo>,
    heavy: Option<&'a StudCombo>,
    defl: f64,
    limit: f64,
}

fn chk(ratio: f64, text: String) -> Option<Check> {
    Some(Check { ok: ratio <= 1.0, text, ratio: Some(ratio) })
}

fn steps(x: &Shown<'_>, openings: &[OpeningCheck]) -> Vec<Step> {
    let Shown { i, sec, f, st, top, loads, .. } = *x;
    let mut out = Vec::new();
    let mut step = |title: String, refs: Vec<CodeRef>, formula: &str, subst: String, result: String, check: Option<Check>, note: &str| {
        out.push(Step { n: String::new(), title, refs, formula: formula.into(), subst, result, check, note: note.into() });
    };
    let by_case = |v: &[f64; 4], unit: &str| CASES.iter().zip(v).filter(|(_, x)| **x != 0.0).map(|(c, x)| format!("{c} {} {unit}", n1(*x))).collect::<Vec<_>>().join(", ");
    let s12 = i.spacing_in / 12.0;

    step(
        "Section".into(),
        vec![awc("Table 1B", "Section properties of standard dressed lumber"), awc("Table 4A", "Reference design values")],
        "A = b·d;  S = b·d²/6;  I = b·d³/12",
        format!("b = {:.3} in, d = {:.3} in", sec.b, sec.d),
        format!("A = {:.2} in², S = {:.3} in³, I = {:.2} in⁴", sec.area, sec.s, sec.i),
        None,
        &format!("{}. {}: Fc {}, Fb {}, Fv {}, E {}, Emin {} psi.", sec.label, f.source, n0(f.fc), n0(f.fb), n0(f.fv), n0(f.e), n0(f.e_min)),
    );
    step(
        "Load on one stud".into(),
        vec![asce("2.4.1", "Load combinations, allowable stress design")],
        "P = (w_top + wall psf × height for D) × s, each case unfactored",
        format!("s = {} in = {:.3} ft;  top plate: {};  wall {} psf × {} ft", trim(i.spacing_in), s12, by_case(top, "plf"), trim(i.wall_psf), trim(i.height_ft)),
        by_case(&loads.axial, "lb"),
        None,
        "The wall's weight is taken whole at the section checked, which is a little heavy at midheight.",
    );
    if let Some(w) = i.followed() {
        let (wide, area) = (s12.max(i.height_ft / 3.0), wind_area(i.height_ft, s12));
        step(
            "Wind pressure on one stud".into(),
            vec![asce("26.2", "Effective wind area"), asce("Fig. 30.3-1", "External pressure coefficients, walls"), asce("30.2.2", "Minimum design wind pressures")],
            "Ae = h × max(s, h/3);  t = ln(Ae/10)/ln(50);  p = p10 − (p10 − p500)·t ≥ 16 psf",
            format!("Ae = {} ft × {wide:.3} ft;  p = {:.2} psf − ({:.2} psf − {:.2} psf) × {:.4}", trim(i.height_ft), w.p10, w.p10, w.p500, WindLine::along(area)),
            format!("Ae = {area:.1} ft²;  p = {:.2} psf", i.stud_wind()),
            None,
            &format!("From the wind sheet, {}, {}: p10 and p500 are its pressures at 10 and 500 ft², internal pressure in.", w.block, if i.wind_zone == WindZone::Corner { "zone 5 (corners)" } else { "zone 4 (field)" }),
        );
    }
    if loads.wind_plf > 0.0 || loads.seismic_plf > 0.0 {
        let fp = seismic_psf(i);
        let mut subst = format!("w_W = {} psf × {:.3} ft", trim(i.stud_wind()), s12);
        let mut result = format!("w_W = {:.1} plf", loads.wind_plf);
        if fp > 0.0 {
            subst += &format!(";  Fp = max(0.4 × {} × {}, 0.1) × {} psf = {fp:.2} psf;  w_E = Fp·s", trim3(i.sds.unwrap_or(0.0)), trim(i.ie), trim(i.wall_psf));
            result += &format!(", w_E = {:.1} plf", loads.seismic_plf);
        }
        step(
            "Wind and earthquake on one stud".into(),
            vec![asce("30", "Wind loads: components and cladding"), asce("12.11.1", "Design for out-of-plane forces")],
            "w = p·s, strength level;  Fp = 0.4·SDS·Ie·wp ≥ 0.1·wp",
            subst,
            result,
            None,
            "ASD combinations take 0.6W or 0.45W, and 0.7E or 0.525E.",
        );
    }
    let weak = if st.slender_weak > 0.0 { format!("weak: ℓe2/b = {:.1}", st.slender_weak) } else { "weak: braced by sheathing".to_string() };
    step(
        "Slenderness".into(),
        vec![awc("3.7.1", "Column stability factor"), awc("3.7.1.4", "Slenderness limit"), awc("Table G1", "Buckling length coefficients")],
        "ℓe = Ke·ℓu;  slenderness = ℓe/d ≤ 50",
        format!("ℓe = {:.2} × {} ft = {:.1} in;  strong: ℓe1/d = {:.1} in / {:.3} in = {:.1};  {weak}", f.ke, trim(i.height_ft), f.ke * i.height_ft * 12.0, f.ke * i.height_ft * 12.0, sec.d, st.slender_strong),
        format!("ℓe/d = {:.1}", st.slender()),
        chk(st.slender() / 50.0, format!("{:.1} ≤ 50", st.slender())),
        "The sheathing holds the narrow face, so the stud can only buckle through the thickness of the wall.",
    );
    step(
        "Euler buckling stress".into(),
        vec![awc("Eq. 3.7-1", "Column stability factor")],
        "Emin′ = Emin·CM·Ct·Ci;  FcE = 0.822·Emin′/(ℓe/d)²",
        format!("Emin′ = {} psi × {:.2} × {:.2} × {:.2};  FcE = 0.822 × {} psi / {:.2}²", n0(f.e_min), f.cm_e, f.ct_e, f.ci_e, n0(f.e_min_adj()), st.slender()),
        format!("Emin′ = {} psi, FcE = {} psi", n0(f.e_min_adj()), n0(st.fce)),
        None,
        "",
    );
    let cp_note = f.cp.map_or(String::new(), |c| format!(";  CP = {c} set by the engineer"));
    let other = |v: f64| if v == 1.0 { String::new() } else { format!(" × {v:.2}") };
    let stability = |c: &StudCombo| {
        format!(
            "Fc* = {} psi × {:.2} × {:.2} × {:.2} × {:.2} × {:.2}{};  FcE/Fc* = {:.3};  c = {}{cp_note}",
            n0(f.fc), c.cd, f.cm_fc, f.ct, f.cf_fc, f.ci, other(f.other_fc), st.fce / c.fc_star, f.c
        )
    };
    let cp_refs = || vec![awc("Table 2.3.2", "Load duration factor"), awc("4.3", "Adjustment of reference design values"), awc("Eq. 3.7-1", "Column stability factor")];
    const CP: &str = "Fc* = Fc·CD·CM·Ct·CF·Ci;  CP = (1 + FcE/Fc*)/2c − √(((1 + FcE/Fc*)/2c)² − (FcE/Fc*)/c)";
    if let Some(c) = x.axial {
        step(
            format!("Column stability factor, {}", c.name),
            cp_refs(),
            CP,
            stability(c),
            format!("Fc* = {} psi, CP = {:.3}, Fc′ = Fc*·CP = {} psi", n0(c.fc_star), c.cp, n0(c.fc_adj)),
            None,
            "CP falls from 1 (a short stud crushes) toward 0 (a long one buckles).",
        );
        step(
            format!("Compression, {}", c.name),
            vec![awc("3.6", "Compression members: general"), awc("3.7.1", "Column stability factor")],
            "fc = P/A ≤ Fc′",
            format!("fc = {} lb / {:.2} in²", n0(c.p_lb), sec.area),
            format!("fc = {} psi ≤ Fc′ = {} psi", n0(c.fc), n0(c.fc_adj)),
            chk(c.ratio, format!("fc/Fc′ = {:.2}", c.ratio)),
            "",
        );
    }
    if let Some(c) = x.bend {
        step(
            format!("Column stability factor with side load, {}", c.name),
            cp_refs(),
            CP,
            stability(c),
            format!("Fc* = {} psi, CP = {:.3}, Fc′ = Fc*·CP = {} psi", n0(c.fc_star), c.cp, n0(c.fc_adj)),
            None,
            "A gust lasts minutes, so CD is higher than with snow or floor load alone.",
        );
        step(
            format!("Moment and bending stress, {}", c.name),
            vec![awc("4.3", "Adjustment of reference design values"), awc("4.3.9", "Repetitive member factor"), awc("3.3.3", "Beam stability factor")],
            "M = w·h²/8;  fb = M/S;  Fb′ = Fb·CD·CM·Ct·CF·Ci·Cr·CL",
            format!(
                "M = {:.2} plf × {}² ft² / 8;  fb = {} in·lb / {:.3} in³;  Fb′ = {} psi × {:.2} × {:.2} × {:.2} × {:.2} × {:.2}{} × {:.2} × {:.3}",
                c.w_plf, trim(i.height_ft), n0(c.m_in_lb), sec.s, n0(f.fb), c.cd, f.cm_fb, f.ct, f.cf_fb, f.ci, other(f.other_fb), f.cr, c.cl
            ),
            format!("M = {} in·lb, fb = {} psi, Fb′ = {} psi", n0(c.m_in_lb), n0(c.fb), n0(c.fb_adj)),
            None,
            "w is the ASD part of the wind or earthquake on one stud.",
        );
        step(
            format!("Compression and bending, {}", c.name),
            vec![awc("3.9.2", "Bending and axial compression"), awc("Eq. 3.9-3", "Bending and axial compression")],
            "(fc/Fc′)² + fb/[Fb′·(1 − fc/FcE1)] ≤ 1.0",
            format!("fc = {} lb / {:.2} in² = {:.1} psi;  FcE1 = {} psi", n0(c.p_lb), sec.area, c.fc, n0(st.fce1)),
            format!("({:.1}/{:.0})² + {:.0}/[{:.0} × (1 − {:.1}/{:.0})] = {:.3}", c.fc, c.fc_adj, c.fb, c.fb_adj, c.fc, st.fce1, c.ratio),
            chk(c.ratio, format!("interaction = {:.2}", c.ratio)),
            "The axial load magnifies the bending: as fc nears FcE1 the bracket goes to zero.",
        );
    }
    if let Some(c) = x.shear {
        step(
            format!("Shear, {}", c.name),
            vec![awc("3.4.2", "Shear design"), awc("Eq. 3.4-2", "Shear stress in a rectangular member")],
            "V = w·h/2;  fv = 3V/(2A) ≤ Fv′ = Fv·CD·CM·Ct·Ci",
            format!("V = {:.2} plf × {} ft / 2;  Fv′ = {} psi × {:.2} × {:.2} × {:.2} × {:.2}", c.w_plf, trim(i.height_ft), n0(f.fv), c.cd, f.cm_fv, f.ct, f.ci),
            format!("V = {:.0} lb, fv = {:.1} psi ≤ Fv′ = {:.0} psi", c.w_plf * i.height_ft / 2.0, c.fv, c.fv_adj),
            chk(c.fv / c.fv_adj, format!("fv/Fv′ = {:.2}", c.fv / c.fv_adj)),
            "",
        );
    }
    if let Some(c) = x.heavy {
        let q = c.p_lb.max(0.0) / sec.area;
        step(
            format!("Bearing on the plate, {}", c.name),
            vec![awc("3.10.2", "Bearing perpendicular to grain"), awc("3.10.4", "Bearing area factor")],
            "fc⊥ = P/A ≤ Fc⊥′ = Fc⊥·CM·Ct·Cb",
            format!("fc⊥ = {} lb / {:.2} in²;  Fc⊥′ = {} psi × {:.2} × {:.2} × {:.3}", n0(c.p_lb), sec.area, n0(f.fc_perp), f.cm_perp, f.ct, f.cb),
            format!("fc⊥ = {:.0} psi ≤ Fc⊥′ = {:.0} psi", q, f.fc_perp_adj()),
            chk(q / f.fc_perp_adj(), format!("fc⊥/Fc⊥′ = {:.2}", q / f.fc_perp_adj())),
            "The plate is loaded across its grain, where wood is weakest. CD does not apply.",
        );
    }
    if loads.wind_plf > 0.0 {
        step(
            "Wind deflection".into(),
            vec![ibc("Table 1604.3", "Deflection limits"), awc("3.5", "Bending members: deflection")],
            "Δ = 5·w·h⁴/(384·E′·I) ≤ h/n;  w = 0.42·w_W",
            format!("w = {} × {:.1} plf;  h = {} ft;  E′ = {} psi;  h/n = {:.1} in / {}", trim(f.defl_share), loads.wind_plf, trim(i.height_ft), n0(f.e_adj()), i.height_ft * 12.0, trim(i.defl_limit)),
            format!("w = {:.1} plf, Δ = {:.3} in, h/n = {:.3} in", f.defl_share * loads.wind_plf, x.defl, x.limit),
            chk(x.defl / x.limit, format!("Δ = {:.3} in ≤ {:.3} in", x.defl, x.limit)),
            "IBC Table 1604.3 lets deflection take 0.42 of the components and cladding wind.",
        );
    }
    for o in openings {
        let n = o.kings;
        let c = &o.king;
        step(
            format!("King stud loads, {}", o.label),
            vec![asce("2.4.1", "Load combinations, allowable stress design")],
            "B = header/2 + kings + s/2;  one king: w = p·B/n;  P = top load on (kings + s/2)/n",
            format!(
                "B = {:.3} ft / 2 + {n} × {:.3} in + {:.3} ft / 2;  w_W = {} psf × {:.3} ft / {n};  M = {:.2} plf × {}² ft² / 8",
                o.header_ft, sec.b, s12, trim(o.wind_psf), o.king_wind_ft, c.w_plf, trim(i.height_ft)
            ),
            format!("B = {:.3} ft, w_W = {:.1} plf, P = {} lb, M = {} in·lb ({})", o.king_wind_ft, o.king_loads.wind_plf, n0(c.p_lb), n0(c.m_in_lb), c.name),
            None,
            &format!("The kings hold half the opening's wind and half a stud space. Taken uniform over the height, it gives the same moment below the header as the header's own side reaction does.{}", if i.followed().is_some() && o.wind_psf == i.wind_on(i.height_ft, o.king_wind_ft) { format!(" Their pressure is the wind sheet's at {:.0} ft².", wind_area(i.height_ft, o.king_wind_ft)) } else { String::new() }),
        );
        step(
            format!("King studs, {}", o.label),
            vec![awc("Eq. 3.9-3", "Bending and axial compression"), awc("4.3.9", "Repetitive member factor"), ibc("Table 1604.3", "Deflection limits")],
            "(fc/Fc′)² + fb/[Fb′·(1 − fc/FcE1)] ≤ 1.0;  Δ ≤ h/n",
            format!(
                "Cr = {:.2};  fc = {} lb / {:.2} in² = {:.1} psi;  fb = {} in·lb / {:.3} in³ = {} psi;  Fb′ = {} psi;  Δ = {:.3} in, limit {:.3} in;  shear {:.0}%, bearing {:.0}%",
                o.king_cr, n0(c.p_lb), sec.area, c.fc, n0(c.m_in_lb), sec.s, n0(c.fb), n0(c.fb_adj), o.king_defl_in, o.king_defl_limit_in, o.king_shear * 100.0, o.king_bearing / f.fc_perp_adj() * 100.0
            ),
            format!("({n}) king{} each side: interaction {:.2}, deflection {:.2}", if n == 1 { "" } else { "s" }, c.ratio, o.king_defl_in / o.king_defl_limit_in),
            chk(o.king_ratio, format!("{} governs at {:.2}", o.king_governs, o.king_ratio)),
            if o.kings_auto { "The fewest that pass." } else { "The number typed." },
        );
        let m = o.trimmers;
        let t = &o.trimmer;
        step(
            format!("Trimmer studs, {}", o.label),
            vec![awc("3.7.1", "Column stability factor"), awc("3.10.2", "Bearing perpendicular to grain")],
            "R = (top load + wall over the header) × header/2 + loads typed;  one trimmer: fc = R/(m·A) ≤ Fc′ and ≤ Fc⊥′ on the plate",
            format!(
                "header = {} ft + 2 × {m} × {:.3} in = {:.3} ft;  R: {};  fc = {} lb / {:.2} in²;  ℓe/d = {:.1};  CP = {:.3};  Fc′ = {} psi;  Fc⊥′ = {} psi",
                trim(o.width_ft), sec.b, o.header_ft, by_case(&o.reaction, "lb"), n0(t.p_lb), sec.area, o.trimmer_slender, t.cp, n0(t.fc_adj), n0(f.fc_perp_adj())
            ),
            format!("({m}) trimmer{} each side: fc = {:.0} psi, compression {:.2}, bearing {:.2} ({})", if m == 1 { "" } else { "s" }, t.fc, t.ratio, o.trimmer_bearing / f.fc_perp_adj(), t.name),
            chk(o.trimmer_ratio, format!("{} governs at {:.2}", o.trimmer_governs, o.trimmer_ratio)),
            if o.trimmers_auto { "The fewest that pass as studs. A header narrower than the stud may need more to bear on: use the jack studs of its beam sheet where that is more." } else { "The number typed. The header must bear on all of them." },
        );
    }
    out
}

/// Every common stud and spacing for this height, load and lumber, the least
/// wood first within what passes.
pub fn size_options(i: &StudInput) -> Vec<StudOption> {
    let mut out: Vec<StudOption> = Vec::new();
    for nominal in [Nominal::N2x4, Nominal::N2x6, Nominal::N2x8] {
        for spacing_in in [24.0, 19.2, 16.0, 12.0] {
            let pick = StudPick { nominal, spacing_in };
            let Ok(r) = check_stud(&i.with_pick(&pick)) else { continue };
            let gov = r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio));
            out.push(StudOption {
                label: r.section.label.clone(),
                pick,
                area_per_ft: r.section.area * 12.0 / spacing_in,
                ratio: r.ratio,
                governs: gov.map(|g| g.name.clone()).unwrap_or_default(),
                max_height_ft: r.max_height_ft,
                passes: r.passes,
            });
        }
    }
    out
}

/// The least wood that passes at the sheet's own depth, else at any depth.
pub fn optimize(i: &StudInput) -> Option<StudOption> {
    let all = size_options(i);
    let least = |same: bool| all.iter().filter(|o| o.passes && (!same || o.pick.nominal == i.nominal)).min_by(|a, b| a.area_per_ft.total_cmp(&b.area_per_ft)).cloned();
    least(true).or_else(|| least(false))
}

fn trim(x: f64) -> String {
    trimmed(format!("{x:.2}"))
}

fn trim3(x: f64) -> String {
    trimmed(format!("{x:.3}"))
}

fn trimmed(s: String) -> String {
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn n0(x: f64) -> String {
    let s = format!("{:.0}", x.abs());
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if x < -0.5 { format!("-{out}") } else { out }
}

fn n1(x: f64) -> String {
    if x.abs() < 100.0 { trimmed(format!("{x:.1}")) } else { n0(x) }
}

#[cfg(test)]
mod tests;
