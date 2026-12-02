//! Golden tests: recorded inputs and the outcome they must keep producing.
//!
//! Each method crate keeps `goldens/<method id>/<case>.json`:
//!
//! ```json
//! { "method": "retaining_wall", "version": "3.0.0",
//!   "input": { ... }, "bound": { "criteria": { ... } },
//!   "outcome": { "result": { ... }, "governing": [ ... ] } }
//! ```
//!
//! and one test that calls [`check`] with its cases. The rule a reviewer
//! enforces: a patch or minor version must pass the existing goldens
//! unchanged. A major version regenerates them
//! (`SES_GOLDEN_UPDATE=1 cargo test -p <crate>`), and the diff of the
//! golden files is the readable record of what the new version changes.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::method::{Inputs, Method};
use crate::outcome::Outcome;
use crate::version::MethodVersion;

/// Numbers may differ by this much (relative, or absolute near zero) and
/// still match: floating point summed in another order is not a change.
pub const TOLERANCE: f64 = 1e-9;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Golden {
    pub method: String,
    pub version: MethodVersion,
    pub input: Value,
    #[serde(default)]
    pub bound: BTreeMap<String, Value>,
    pub outcome: Outcome,
}

/// One case to keep: a name and its inputs.
pub struct Case {
    pub name: &'static str,
    pub input: Value,
    pub bound: BTreeMap<String, Value>,
}

impl Case {
    pub fn new(name: &'static str, input: Value) -> Self {
        Self {
            name,
            input,
            bound: BTreeMap::new(),
        }
    }

    pub fn bind(mut self, port: &str, value: Value) -> Self {
        self.bound.insert(port.to_string(), value);
        self
    }
}

fn updating() -> bool {
    std::env::var("SES_GOLDEN_UPDATE").is_ok_and(|v| v == "1")
}

fn path_for(dir: &Path, method: &dyn Method, case: &str) -> PathBuf {
    dir.join(method.id()).join(format!("{case}.json"))
}

/// Evaluate every case and compare with its recorded golden. With
/// `SES_GOLDEN_UPDATE=1`, write the goldens instead (new cases and changed
/// ones). Returns a readable list of every difference.
pub fn check(method: &dyn Method, dir: &Path, cases: Vec<Case>) -> Result<(), String> {
    let mut problems = String::new();
    for case in cases {
        let path = path_for(dir, method, case.name);
        let outcome = match method.evaluate(Inputs::new(&case.input, &case.bound)) {
            Ok(o) => o,
            Err(e) => {
                let _ = writeln!(problems, "{}: evaluation failed: {e}", case.name);
                continue;
            }
        };
        let fresh = Golden {
            method: method.id().to_string(),
            version: method.version(),
            input: case.input,
            bound: case.bound,
            outcome,
        };
        if updating() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let text = serde_json::to_string_pretty(&fresh).map_err(|e| e.to_string())?;
            std::fs::write(&path, text + "\n").map_err(|e| e.to_string())?;
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            let _ = writeln!(
                problems,
                "{}: no golden at {} (record it with SES_GOLDEN_UPDATE=1)",
                case.name,
                path.display()
            );
            continue;
        };
        let stored: Golden = match serde_json::from_str(&text) {
            Ok(g) => g,
            Err(e) => {
                let _ = writeln!(problems, "{}: unreadable golden: {e}", case.name);
                continue;
            }
        };
        if canonical_input_differs(&stored, &fresh) {
            let _ = writeln!(
                problems,
                "{}: the case's inputs changed; re-record with SES_GOLDEN_UPDATE=1",
                case.name
            );
            continue;
        }
        let expected = serde_json::to_value(&stored.outcome).map_err(|e| e.to_string())?;
        let actual = serde_json::to_value(&fresh.outcome).map_err(|e| e.to_string())?;
        let mut diffs = Vec::new();
        diff("", &expected, &actual, &mut diffs);
        if !diffs.is_empty() {
            let hint = if fresh.version.major > stored.version.major {
                "major version bump: review, then re-record with SES_GOLDEN_UPDATE=1"
            } else {
                "a minor or patch version must not change results"
            };
            let _ = writeln!(
                problems,
                "{} ({} recorded at {}, now {}): {} difference(s), {hint}",
                case.name,
                method.id(),
                stored.version,
                fresh.version,
                diffs.len()
            );
            for d in diffs.iter().take(12) {
                let _ = writeln!(problems, "    {d}");
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

fn canonical_input_differs(a: &Golden, b: &Golden) -> bool {
    crate::canonical(&a.input) != crate::canonical(&b.input)
        || a.bound.len() != b.bound.len()
        || a.bound
            .iter()
            .zip(b.bound.iter())
            .any(|((ka, va), (kb, vb))| ka != kb || crate::canonical(va) != crate::canonical(vb))
}

fn close(a: f64, b: f64) -> bool {
    let scale = a.abs().max(b.abs()).max(1.0);
    (a - b).abs() <= TOLERANCE * scale
}

/// Paths where `actual` differs from `expected`.
pub fn diff(path: &str, expected: &Value, actual: &Value, out: &mut Vec<String>) {
    match (expected, actual) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or(0.0), b.as_f64().unwrap_or(0.0));
            if !close(a, b) {
                out.push(format!("{path}: {a} -> {b}"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                let p = format!("{path}/{k}");
                match (a.get(k), b.get(k)) {
                    (Some(x), Some(y)) => diff(&p, x, y, out),
                    (Some(_), None) => out.push(format!("{p}: removed")),
                    (None, Some(_)) => out.push(format!("{p}: added")),
                    (None, None) => {}
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                out.push(format!("{path}: {} items -> {}", a.len(), b.len()));
            }
            for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                diff(&format!("{path}/{i}"), x, y, out);
            }
        }
        (a, b) if a == b => {}
        (a, b) => out.push(format!("{path}: {} -> {}", short(a), short(b))),
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 60 {
        format!("{}…", s.chars().take(60).collect::<String>())
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn diff_ignores_float_noise_but_not_changes() {
        let mut out = Vec::new();
        diff("", &json!({"a": 1.0, "b": [1, 2]}), &json!({"a": 1.0 + 1e-13, "b": [1, 2]}), &mut out);
        assert!(out.is_empty());
        diff("", &json!({"a": 1.0, "b": [1, 2]}), &json!({"a": 1.01, "b": [1], "c": true}), &mut out);
        assert_eq!(out.len(), 3, "{out:?}");
    }
}
