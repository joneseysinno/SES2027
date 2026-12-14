//! Which proposals to ask a person about first.
//!
//! A person's check teaches the most where the learner is least sure: a
//! near tie between two labels, or a learner that disagrees with the
//! reader. Asking those first is "active learning" in its plainest form.

use serde::{Deserialize, Serialize};

use crate::model::Suggestion;

/// How unsure a suggestion is, 0 (sure) to 1 (a coin toss).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Doubt(pub f64);

impl Suggestion {
    /// One minus the gap between the best label and the next; a
    /// disagreement with the reader adds a quarter (capped at 1).
    pub fn doubt(&self) -> Doubt {
        let second = self.runner_up.as_ref().map(|(_, p)| *p).unwrap_or(0.0);
        let gap = (self.sure - second).clamp(0.0, 1.0);
        let mut d = 1.0 - gap;
        if !self.agrees {
            d += 0.25;
        }
        Doubt(d.min(1.0))
    }
}

/// Indices into `items`, least sure first; ties keep the given order.
pub fn review_order(items: &[Suggestion]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..items.len()).collect();
    idx.sort_by(|a, b| items[*b].doubt().0.total_cmp(&items[*a].doubt().0).then(a.cmp(b)));
    idx
}
