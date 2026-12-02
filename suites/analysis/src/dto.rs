//! Wire types for the analysis suite.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_criteria::{DesignCriteria, DesignCriteriaResult, SeismicSnapshot};
use ses_ports::NodeRef;

pub use crate::calc::CalculatorInfo;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewRun {
    pub calculator: String,
    /// A short label for the run, such as "Pad A, 3rd pick".
    #[serde(default)]
    pub title: String,
    /// When omitted, the server fills the calculator's blank sheet.
    #[serde(default)]
    pub input: Option<Value>,
}

/// Title and inputs for an in-place update of an existing run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveRun {
    #[serde(default)]
    pub title: String,
    pub input: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunDto {
    pub id: NodeRef,
    pub project: NodeRef,
    pub calculator: String,
    pub calculator_name: String,
    /// The calculator version that produced `result`.
    pub version: u32,
    pub title: String,
    pub input: Value,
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
    /// How many times this run has been saved (the graph's version of the
    /// run node). Send it back as `?version=` so a save on top of someone
    /// else's is refused.
    #[serde(default)]
    pub revision: u64,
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

/// Shown wherever a result appears.
pub const REVIEW_NOTICE: &str = "Design aid only. A licensed engineer must review and take responsibility for any result before it is relied on.";
