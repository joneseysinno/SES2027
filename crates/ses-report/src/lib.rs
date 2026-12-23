//! Printed analysis documents, one look for all of them.
//!
//! * [`audit`]: the electronic audit: what a computer can check of a sheet
//!   (ADR 0148).
//! * [`doc`]: the calculation report builder every sheet prints through.
//! * [`slice`]: a sheet's result graph and the slices of it people read:
//!   one page, detailed, audit, and views they make (ADR 0132).
//! * [`textbook`]: the audit textbook: the commentary, derivations and
//!   sources behind the method, the sheet's numbers as worked examples,
//!   and a box for each point a reader verifies (ADR 0069).
//! * [`verify`]: an independent re-evaluation of each step's printed
//!   arithmetic, shown in the audit textbook.
//! * [`math`]: worked steps typeset like a hand calculation.
//! * [`svg`]: a method's sketch as SVG for paper.
//! * [`options`]: the members ticked on a sizing table, each in full.
//! * [`style`]: the stylesheet.
//!
//! Pure strings, no UI: a desktop, web or server build prints the same page.

pub mod audit;
pub mod criteria;
pub mod doc;
pub mod math;
pub mod options;
pub mod slice;
pub mod style;
pub mod svg;
pub mod textbook;
pub mod verify;

pub use slice::{ResultGraph, Sheet, Slice};
pub use textbook::{Textbook, textbook_html};
pub use options::{OptionSheet, options_table};
pub use doc::{Meta, Report, num, worst_each};

/// HTML-escape text.
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A ratio as a percentage, "—" when unbounded.
pub fn pct(r: f64) -> String {
    if r.is_finite() && r.abs() < 1e98 {
        format!("{:.0}%", r * 100.0)
    } else {
        "—".into()
    }
}
