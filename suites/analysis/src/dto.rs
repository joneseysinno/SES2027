//! Wire types for the analysis suite.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_criteria::{DesignCriteria, DesignCriteriaResult, SeismicSnapshot};
use ses_ports::{NodeRef, SystemFunction};

/// A method the server can run. Grouping and which screen opens it are
/// decided by the analysis UI, not sent from here.
pub use ses_calc::MethodInfo as CalculatorInfo;
pub use ses_calc::{Governing, MethodVersion};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewRun {
    pub calculator: String,
    /// A short label for the run, such as "Pad A, 3rd pick".
    #[serde(default)]
    pub title: String,
    /// When omitted, the server fills the calculator's blank sheet.
    #[serde(default)]
    pub input: Option<Value>,
    /// Expressions kept with `input`, by input path.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub exprs: std::collections::BTreeMap<String, String>,
    /// The run this is a copy of: its links to project values are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<NodeRef>,
}

/// One of the project's systems, with each thing in it and the checks of
/// that thing that are about this system (ADR 0144).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemDto {
    pub function: SystemFunction,
    pub name: String,
    pub about: String,
    pub things: Vec<SystemThingDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemThingDto {
    pub thing: NodeRef,
    pub name: String,
    pub kind: String,
    /// Empty when nothing checks it for this system yet.
    pub checks: Vec<SystemCheckDto>,
    /// It has no check, and is a wood wall whose shear wall sheet can be
    /// started from the list (ADR 0147).
    #[serde(default)]
    pub can_start: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemCheckDto {
    pub id: NodeRef,
    pub title: String,
    pub method_name: String,
    pub passes: Option<bool>,
    pub stale: bool,
    /// Why its result means nothing yet (a shear wall sheet with no loads
    /// passes, and is no answer).
    #[serde(default)]
    pub not_ready: Option<String>,
}

/// The sheets a press of "Start the missing checks" made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartedChecksDto {
    pub sheets: Vec<NodeRef>,
}

/// Title and inputs for an in-place update of an existing run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveRun {
    #[serde(default)]
    pub title: String,
    pub input: Value,
    /// Expressions typed into number inputs, by input path.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub exprs: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunDto {
    pub id: NodeRef,
    pub project: NodeRef,
    pub calculator: String,
    pub calculator_name: String,
    /// Major version of the method that produced `result` (the whole
    /// version is `method_version`).
    pub version: u32,
    #[serde(default)]
    pub method_version: Option<MethodVersion>,
    /// The method's major version moved on: the run must be upgraded
    /// (`/api/calc/nodes/{id}/upgrade`) before it can be edited.
    #[serde(default)]
    pub needs_upgrade: bool,
    pub title: String,
    pub input: Value,
    /// Expressions typed into number inputs, by input path.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub exprs: std::collections::BTreeMap<String, String>,
    /// What the server computed. Always the server's number, never the client's.
    pub result: Value,
    pub author: NodeRef,
    /// Milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Milliseconds since the Unix epoch of the last in-place save, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
    /// Criteria revision stamped when the run was saved, if any.
    #[serde(default)]
    pub criteria_revision: u32,
    /// The criteria changed after this run was saved: its result may be out
    /// of date. Open and save it to recompute.
    #[serde(default)]
    pub stale: bool,
    /// Governing demand/capacity ratios, the same shape for every method.
    #[serde(default)]
    pub governing: Vec<Governing>,
    #[serde(default)]
    pub passes: Option<bool>,
    /// Issued runs are frozen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issued_at: Option<i64>,
    /// The inputs are the member's own, not the example's (ADR 0166).
    #[serde(default)]
    pub own: bool,
    /// How many times this run has been saved (the graph's version of the
    /// run node). Send it back as `?version=` so a save on top of someone
    /// else's is refused.
    #[serde(default)]
    pub revision: u64,
    /// Inputs the method can read from shared criteria values, and what
    /// each is linked to.
    #[serde(default)]
    pub links: Vec<ses_calc_store::dto::LinkDto>,
}

impl From<ses_calc_store::dto::CalcNodeDto> for RunDto {
    fn from(n: ses_calc_store::dto::CalcNodeDto) -> Self {
        RunDto {
            criteria_revision: n.criteria_revision(),
            id: n.id,
            project: n.project,
            calculator: n.method,
            calculator_name: n.method_name,
            version: n.method_version.major as u32,
            method_version: Some(n.method_version),
            needs_upgrade: n.needs_upgrade,
            title: n.title,
            input: n.input,
            exprs: n.exprs,
            result: n.result,
            author: n.author,
            created_at: n.created_at,
            updated_at: n.updated_at,
            stale: n.stale,
            governing: n.governing,
            passes: n.passes,
            issued_at: n.issued_at,
            own: n.own,
            revision: n.revision,
            links: n.links,
        }
    }
}

impl From<ses_calc_store::dto::HistoryEntryDto> for HistoryEntryDto {
    fn from(h: ses_calc_store::dto::HistoryEntryDto) -> Self {
        HistoryEntryDto { id: h.id, title: h.title, saved_at: h.saved_at, input: h.input }
    }
}

/// One prior save of a sheet (run or criteria).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntryDto {
    pub id: NodeRef,
    pub title: String,
    /// Milliseconds since the Unix epoch when this snapshot was current.
    pub saved_at: i64,
    /// Inputs (or criteria JSON) to restore into the open sheet.
    pub input: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveCriteria {
    /// Revision the editor loaded; must match the stored revision.
    pub expected_revision: u32,
    pub criteria: DesignCriteria,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CriteriaDto {
    pub project: NodeRef,
    pub criteria: DesignCriteria,
    pub sheet: DesignCriteriaResult,
    /// Prior criteria revisions, newest first.
    #[serde(default)]
    pub history: Vec<HistoryEntryDto>,
}

/// One value of the project: a graph node any sheet can link to. A design
/// criteria value, or a result another sheet gives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CriteriaValueDto {
    /// The value node (link target).
    pub id: NodeRef,
    /// Stable key inside the project (`material/fc`, `surface/<id>/snow`,
    /// `roof_trusses/left/dead`). `ses_calc::exprs::full_name` of it is the
    /// name an expression on any sheet may use.
    pub key: String,
    pub label: String,
    /// What it belongs to ("Garage: main wind force resisting system").
    #[serde(default)]
    pub group: String,
    /// The sheet that works it out, and its title. None: the design criteria.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calc: Option<NodeRef>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub calc_title: String,
    /// Quantity concept it denotes (`concrete.fc`), if typed.
    #[serde(default)]
    pub concept: Option<String>,
    /// The concept's name (`Concrete compressive strength`).
    #[serde(default)]
    pub concept_name: Option<String>,
    /// Edition symbols for the concept (`ACI 318-19 f′c`).
    #[serde(default)]
    pub symbols: Vec<String>,
    pub value: f64,
    pub unit: String,
    /// Where the value came from (`entered`, `office default`, `ASCE 7-22 §7.3`).
    pub source: String,
    /// Provisions it cites through `value.cites` (`ASCE 7-22 Eq. 7.3-1`).
    #[serde(default)]
    pub cites: Vec<String>,
    /// Graph version; moves when the value changes.
    pub version: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeismicLookupRequest {
    pub address: String,
    pub risk_category: String,
    pub site_class: String,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
    #[serde(default)]
    pub matched_address: Option<String>,
    /// The adopted ASCE 7 edition's key (`asce-7-16`); blank asks for 7-22.
    #[serde(default)]
    pub edition: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeismicLookupResponse {
    pub address: String,
    pub matched_address: String,
    pub latitude: f64,
    pub longitude: f64,
    pub risk_category: String,
    pub site_class: String,
    pub seismic: SeismicSnapshot,
}

/// Fetch site data for a project from its coordinates (or its address).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteFillRequest {
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
}

/// "Where is this criteria input used?" (ADR 0062).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UsedByQuery {
    /// JSON pointer of the input in the criteria record
    /// (`/snow/ground_snow_psf`).
    #[serde(default)]
    pub field: Option<String>,
    /// For a dropdown: its option ids, comma separated. Empty: a number.
    #[serde(default)]
    pub choices: Option<String>,
    /// A building criterion id: its pick node is read too.
    #[serde(default)]
    pub pick: Option<String>,
}

/// The project's last site-data fill, evaluated for an exposure category
/// (the screen passes the one being edited; Kzt's K1 depends on it).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SiteDataQuery {
    #[serde(default)]
    pub exposure: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteDataDto {
    /// None until the first fill.
    pub sheet: Option<ses_criteria::SiteDataSheet>,
}

/// Shown wherever a result appears.
pub const REVIEW_NOTICE: &str = "Design aid only. A licensed engineer must review and take responsibility for any result before it is relied on.";

/// The code library's verify screen (`/codes` routes). Built in `ses-codes`
/// from the database; see `ses_codes::browse`.
pub use ses_codes::browse::{
    BundleSummary, EditionSummary, FlaggedItem, FormulaView, GoldenView, ItemView,
    LibrarySummary, LookupView, OutlineRow, PortView, Related, RowView,
};
pub use ses_codes::checks::{CheckInput, CheckRec, Target as CheckTarget};

/// The audit textbook: a method's commentary with its verification marks
/// (ADR 0069); see `ses_book`.
pub use ses_book::{BookSummary, BookView, CheckView as BookCheck, MarkInput, MarkView, TopicView};

pub use ses_book::audit::{ONE_IN, ProvenView, SheetAudit, SheetCheck, SheetCheckInput};
pub use ses_book::{AUDITORS, CheckState};

/// Mark a calculator proven, or take it back with a reason.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ProvenInput {
    pub on: bool,
    #[serde(default)]
    pub note: String,
}

/// A sheet picked for an audit check that still needs one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PickedSheet {
    pub project: NodeRef,
    /// The run, or the project for a criteria sheet.
    pub sheet: NodeRef,
    pub method: String,
    pub method_name: String,
    pub title: String,
    /// The reader wrote it: someone else must check it.
    pub own: bool,
    /// An engineer did not agree with the numbers as they are.
    pub disputed: bool,
}

/// An engineer's own view of results, shared by the office (ADR 0132).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultViewDto {
    pub id: NodeRef,
    pub version: u64,
    /// Who made it.
    pub by: String,
    pub slice: ses_report::Slice,
}

/// What the office starts new projects with, and who last set it (ADR 0222).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OfficeDefaultsDto {
    pub defaults: ses_criteria::OfficeDefaults,
    /// Empty, with `version` 0: the office has set nothing, and these are
    /// what SES ships with.
    pub by: String,
    pub updated_at: i64,
    pub version: u64,
}
