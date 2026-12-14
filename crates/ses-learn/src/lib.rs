//! A small learner that gets better as a person corrects a reader
//! (ADR 0059).
//!
//! A reader (any reader: drawings, documents, photos) proposes a label
//! for each thing it sees, with how sure it is. A person then says
//! "right", "wrong, it is this", or "not there". Every such answer is a
//! lesson. This crate turns the lessons into a second opinion on the next
//! proposals:
//!
//! * **Tallies** ([`model`]): for each answer label, how its numbers spread
//!   (mean and spread) and how often each word came with it. Kept once for
//!   everything and once per group (an office, a source), so "this office
//!   draws its partitions on a 12 in grid" is learnt without teaching every
//!   other office the same habit.
//! * **Nearest past case** ([`model`]): plain brute force over the lessons.
//!   At thousands of lessons this is instant, needs no index, and every
//!   answer can name the case it looked like.
//! * **Rules as priors** ([`rules`]): what the relationships already say
//!   ("this kind must sit in one of those"), so a proposal that breaks them
//!   loses confidence before any lesson exists.
//! * **Least sure first** ([`order`]): the order to ask a person in, so
//!   each check teaches the most.
//! * **Group style** ([`style`]): text heights, pen weights, sheet sizes and
//!   layer names measured from what was read, so what is written back looks
//!   like the group's own drawings.
//!
//! Nothing here is stored. The lessons live on the graph as the person's
//! own answers; a [`Model`] is rebuilt from them whenever it is needed, so
//! it can never drift from the truth, and the same lessons always give the
//! same model (inputs are sorted, sums run in a fixed order).
//!
//! The crate knows no domain: labels, numbers and words are whatever the
//! caller names them. A test keeps domain words out.

pub mod case;
pub mod model;
pub mod order;
pub mod rules;
pub mod style;

pub use case::{Case, Example};
pub use model::{Model, Neighbor, Settings, Suggestion};
pub use order::{Doubt, review_order};
pub use rules::{Rule, RuleKind};
pub use style::{GroupStyle, StyleTally, likeness};

/// The port: something that learns from answered cases and gives a second
/// opinion on new ones. [`Model`] is the small built-in learner; a bigger
/// one (an embedding index, a GPU model) can stand behind the same port
/// later without the callers changing.
pub trait Learner {
    /// A second opinion on one case.
    fn suggest(&self, case: &Case) -> Suggestion;
    /// How many answered cases it learnt from.
    fn lessons(&self) -> usize;
}

impl Learner for Model {
    fn suggest(&self, case: &Case) -> Suggestion {
        Model::suggest(self, case)
    }
    fn lessons(&self) -> usize {
        self.len()
    }
}

#[cfg(test)]
mod tests;
