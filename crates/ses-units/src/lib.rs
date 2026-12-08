//! Exact lengths for SES drafting, in both unit systems.
//!
//! A [`Length`] is a whole number of quanta, and one quantum is 1/640 mm.
//! Because the inch is defined as exactly 25.4 mm, that one quantum measures
//! both systems without fractions: 1 mm = 640, 1 in = 16 256 and
//! 1/128 in = 127. Sums of chained relationships are therefore exact, a
//! 1/16" never prints as 0.0624999", and two faces either coincide or not.
//!
//! Switching units only changes what is printed ([`format`]); what is
//! typed ([`parse`]) may be in either system whatever is displayed. The step
//! ladders ([`ladder`]) give the grid its levels and the readouts their
//! honest precision. See ADR 0023 and `docs/architecture/units.md`.
//!
//! No GPU and no UI here: the server, the calculators and the drafting
//! window all use this crate.

pub mod format;
pub mod ladder;
pub mod length;
pub mod parse;
pub mod slope;
pub mod tolerance;

pub use format::{Format, Precision, Style, exact};
pub use ladder::System;
pub use length::Length;
pub use parse::{ParseError, parse};
pub use slope::Slope;
pub use tolerance::Tolerance;
