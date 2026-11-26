//! Wire types for the analysis suite.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_ports::NodeRef;

pub use ses_calc::CalculatorInfo;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewRun {
    pub calculator: String,
    /// A short label for the run, such as "Pad A, 3rd pick".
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
}

/// Shown wherever a result appears.
pub const REVIEW_NOTICE: &str = "Design aid only. A licensed engineer must review and take responsibility for any result before it is relied on.";
