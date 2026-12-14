//! Printed analysis documents, one look for all of them.
//!
//! * [`doc`]: the calculation report builder every sheet prints through.
//! * [`audit`]: the audit sheet for review by several reviewers.
//! * [`verify`]: an independent re-evaluation of each step's printed
//!   arithmetic, shown on the audit sheet.
//! * [`math`]: worked steps typeset like a hand calculation.
//! * [`svg`]: a method's sketch as SVG for paper.
//! * [`style`]: the stylesheet.
//!
//! Pure strings, no UI: a desktop, web or server build prints the same page.

pub mod audit;
pub mod doc;
pub mod math;
pub mod style;
pub mod svg;
pub mod verify;

pub use audit::{Audit, audit_html};
pub use doc::{Meta, Report, num};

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
