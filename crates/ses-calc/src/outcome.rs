use serde::{Deserialize, Serialize};
use serde_json::Value;

/// JSON has no infinity: an unbounded ratio is stored as a very large
/// number (and NaN as zero) so that a stored outcome reads back.
pub fn finite(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else if v.is_nan() {
        0.0
    } else {
        1e99_f64.copysign(v)
    }
}

/// One governing demand / capacity: what the page header shows as a chip
/// and what QC reads, the same for every method.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Governing {
    pub label: String,
    /// Demand / capacity; 1.0 is exactly at capacity.
    pub ratio: f64,
    pub ok: bool,
}

impl Governing {
    pub fn new(label: impl Into<String>, ratio: f64, ok: bool) -> Self {
        Self {
            label: label.into(),
            ratio: finite(ratio),
            ok,
        }
    }

    /// Pass when `ratio <= 1.0`.
    pub fn ratio(label: impl Into<String>, ratio: f64) -> Self {
        Self::new(label, ratio, ratio <= 1.0)
    }
}

/// What a method returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    /// The method's own result, exactly as its screen and report read it.
    /// This is the stored evidence: kept even after the code that made it
    /// changes.
    pub result: Value,
    /// Governing ratios, worst first within each label.
    #[serde(default)]
    pub governing: Vec<Governing>,
    /// Overall pass/fail when the method has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passes: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl Outcome {
    pub fn new(result: Value) -> Self {
        Self {
            result,
            governing: Vec::new(),
            passes: None,
            warnings: Vec::new(),
        }
    }

    /// Serialize a typed result.
    pub fn of<T: Serialize>(result: &T) -> Result<Self, ses_check::CalcError> {
        serde_json::to_value(result)
            .map(Self::new)
            .map_err(|e| ses_check::CalcError::Invalid(e.to_string()))
    }

    pub fn governing(mut self, governing: Vec<Governing>) -> Self {
        self.governing = governing;
        self
    }

    pub fn passes(mut self, passes: bool) -> Self {
        self.passes = Some(passes);
        self
    }
}
