use serde::{Deserialize, Serialize};

use crate::refs::CodeRef;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub ok: bool,
    pub text: String,
    /// Demand / capacity where that is meaningful.
    pub ratio: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub n: String,
    pub title: String,
    pub refs: Vec<CodeRef>,
    pub formula: String,
    pub subst: String,
    pub result: String,
    pub check: Option<Check>,
    pub note: String,
}
