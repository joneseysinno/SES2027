//! The invoice suite: hourly rates per project, invoices drawn from approved
//! time, payments, and a PDF.
//!
//! It never names the project crate. Hours arrive through the `BillableTime`
//! port, project and client details through `ProjectLookup`, names through
//! `PersonDirectory`, and the feed through `ActivityLog`.

pub mod dto;
mod meta;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;

pub use meta::InvoiceSuite;

/// Relationship kinds this suite writes.
/// Document keys for the shared save path (see `suite_analysis::keys`).
pub mod keys {
    pub fn rate_schedule() -> String {
        "invoice/rate-schedule".to_string()
    }
}

pub mod kinds {
    /// rate (role `rate`) - project (role `project`).
    pub const RATE: &str = "invoice.rate";
    /// invoice (role `invoice`) - project (role `project`).
    pub const BILLS: &str = "invoice.bills";
    /// invoice (role `invoice`) - line (role `line`).
    pub const LINE: &str = "invoice.line";
    /// line (role `line`) - time entry (role `entry`).
    pub const DRAWS: &str = "invoice.draws";
    /// payment (role `payment`) - invoice (role `invoice`).
    pub const SETTLES: &str = "invoice.settles";
}
