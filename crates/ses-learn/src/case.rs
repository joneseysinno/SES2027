//! What the learner looks at: a case (one proposal, described) and an
//! example (a case a person answered).

use serde::{Deserialize, Serialize};

/// One proposal as the learner sees it. Names are the caller's: they show
/// up as written in the reasons, so name them for a person ("thickness,
/// in", "source scan").
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Case {
    /// Stable and unique (a node id). Sorting by it makes training
    /// deterministic, and a case never counts as its own nearest match.
    pub id: String,
    /// What to call it when it is the nearest past case ("W3 on A-101").
    pub name: String,
    /// The group it belongs to (an office's profile), if known.
    pub group: Option<String>,
    /// Measured numbers.
    pub numbers: Vec<(String, f64)>,
    /// Words that came with it (present or not; no counts).
    pub words: Vec<String>,
    /// The reader's label.
    pub guess: String,
    /// How sure the reader was, 0 to 1.
    pub guess_sure: f64,
    /// What it is tied to: (relation, the other end's current label).
    pub links: Vec<(String, String)>,
}

impl Case {
    pub fn number(&self, name: &str) -> Option<f64> {
        self.numbers.iter().find(|(n, _)| n == name).map(|(_, v)| *v).filter(|v| v.is_finite())
    }

    pub fn has(&self, word: &str) -> bool {
        self.words.iter().any(|w| w == word)
    }

    /// Numbers that are finite, sorted by name, one per name.
    pub(crate) fn clean_numbers(&self) -> Vec<(&str, f64)> {
        let mut v: Vec<(&str, f64)> = self.numbers.iter().filter(|(_, x)| x.is_finite()).map(|(n, x)| (n.as_str(), *x)).collect();
        v.sort_by(|a, b| a.0.cmp(b.0));
        v.dedup_by(|a, b| a.0 == b.0);
        v
    }

    /// Words sorted, once each.
    pub(crate) fn clean_words(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.words.iter().map(String::as_str).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

/// A case and what a person said it is. A rejection is just another label
/// (the caller picks its name).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Example {
    pub case: Case,
    pub answer: String,
}

impl Example {
    pub fn new(case: Case, answer: impl Into<String>) -> Self {
        Self { case, answer: answer.into() }
    }

    /// The person agreed with the reader.
    pub fn agreed(&self) -> bool {
        self.case.guess == self.answer
    }
}
