//! What a sheet gives the rest of the project.
//!
//! aj, 2026-12-24: "site and building values should be available to the
//! whole project ... or even calculated wind forces. these should be linked
//! so one change will change all downstream."
//!
//! A method lists the results other sheets design for ([`crate::Method::gives`]):
//! a truss's reactions, a wall line's force, a drag, a hold-down pull. The
//! store keeps each as a shared value of the project, beside the design
//! criteria, so a number box on any sheet can take it by name, and the sheet
//! that took it follows when it moves.

use serde_json::Value;
use ses_check::LoadCase;

/// One result, as other sheets may use it.
#[derive(Debug, Clone, PartialEq)]
pub struct Give {
    /// Stable within the sheet, parts joined by `/` (`left/dead`). It starts
    /// with a letter and is written into expressions, so it does not change
    /// once shipped.
    pub key: String,
    /// What it belongs to on the sheet ("Left bearing").
    pub group: String,
    /// "Snow reaction".
    pub label: String,
    pub value: f64,
    pub unit: &'static str,
}

/// The list a method fills.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gives(Vec<Give>);

impl Gives {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a result. One that is not a finite number is left out: a sheet
    /// that could not work it gives nothing.
    pub fn add(&mut self, key: impl AsRef<str>, group: impl Into<String>, label: impl Into<String>, value: f64, unit: &'static str) -> &mut Self {
        let key: String = part_path(key.as_ref());
        if value.is_finite() && !self.0.iter().any(|g| g.key == key) {
            // No negative zero, so a value that did not move is not rewritten.
            self.0.push(Give { key, group: group.into(), label: label.into(), value: value + 0.0, unit });
        }
        self
    }

    /// Add the number at `pointer` of `result`, when it is there.
    pub fn read(&mut self, result: &Value, pointer: &str, key: &str, group: &str, label: &str, unit: &'static str) -> &mut Self {
        if let Some(v) = result.pointer(pointer).and_then(Value::as_f64) {
            self.add(key, group, label, v, unit);
        }
        self
    }

    /// Add a reaction case by case from kept `CaseLoads` (`{"loads": [...]}`),
    /// down positive. Every case is given, zero too, so a sheet that took
    /// the snow part still has it when the snow goes.
    pub fn cases(&mut self, loads: &Value, key: &str, group: &str, unit: &'static str) -> &mut Self {
        let Some(loads) = loads.get("loads").and_then(Value::as_array) else { return self };
        for case in [LoadCase::Dead, LoadCase::Live, LoadCase::RoofLive, LoadCase::Snow, LoadCase::Wind, LoadCase::Seismic] {
            let id = serde_json::to_value(case).ok();
            let sum: f64 = loads
                .iter()
                .filter(|l| l.get("case") == id.as_ref())
                .filter_map(|l| l.get("axial").and_then(Value::as_f64))
                .sum();
            let id = id.as_ref().and_then(Value::as_str).unwrap_or_default().to_string();
            self.add(format!("{key}/{id}"), group, format!("{} reaction, unfactored, down positive", case_word(case)), sum, unit);
        }
        self
    }

    /// [`Self::cases`] of a row of numbers in a fixed order of cases.
    pub fn row(&mut self, row: &[(LoadCase, f64)], key: &str, group: &str, unit: &'static str) -> &mut Self {
        for (case, v) in row {
            let id = serde_json::to_value(case).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
            self.add(format!("{key}/{id}"), group, format!("{}, unfactored, down positive", case_word(*case)), *v, unit);
        }
        self
    }

    pub fn list(self) -> Vec<Give> {
        self.0
    }
}

/// "Roof live", and strength level where the case is one.
fn case_word(case: LoadCase) -> &'static str {
    match case {
        LoadCase::Dead => "Dead",
        LoadCase::Live => "Live",
        LoadCase::RoofLive => "Roof live",
        LoadCase::Snow => "Snow",
        LoadCase::Rain => "Rain",
        LoadCase::Wind => "Wind (1.0W)",
        LoadCase::Seismic => "Seismic (1.0E)",
        LoadCase::Earth => "Earth",
    }
}

/// `text` as one part of a key: `Line 1.5` is `line_1_5`.
pub fn part(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_end_matches('_').to_string()
}

fn part_path(key: &str) -> String {
    key.split('/').map(part).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_plain_and_unique() {
        let mut g = Gives::new();
        g.add("line/Grid 1.5/Wind N-S", "Grid 1.5", "Wind", 812.0, "lb")
            .add("line/grid 1.5/wind n-s", "again", "Wind", 1.0, "lb")
            .add("bad", "", "Not worked", f64::NAN, "lb");
        let g = g.list();
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].key.as_str(), g[0].value), ("line/grid_1_5/wind_n_s", 812.0));
    }

    #[test]
    fn a_reaction_gives_every_case() {
        let mut g = Gives::new();
        let loads = serde_json::json!({"loads": [{"case": "dead", "axial": 906.0}, {"case": "wind", "axial": -2090.0}]});
        g.cases(&loads, "left", "Left", "lb");
        let g = g.list();
        assert_eq!(g.iter().map(|g| (g.key.as_str(), g.value)).collect::<Vec<_>>()[..4], [
            ("left/dead", 906.0),
            ("left/live", 0.0),
            ("left/roof_live", 0.0),
            ("left/snow", 0.0),
        ]);
        assert_eq!(g[4].value, -2090.0);
    }
}
