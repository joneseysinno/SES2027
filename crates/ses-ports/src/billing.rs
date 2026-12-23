use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

use crate::error::SesResult;
use crate::node::NodeRef;

/// One approved, billable, not-yet-drawn time entry as invoicing sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BillableLine {
    pub entry: NodeRef,
    pub person: NodeRef,
    pub task: NodeRef,
    pub project: NodeRef,
    /// Work date as `YYYY-MM-DD`.
    pub date: String,
    pub minutes: u32,
    pub note: String,
    /// Which rate bills it; empty means the project's default rate.
    #[serde(default)]
    pub rate_class: String,
    /// The step inside the task, if the time was recorded against one.
    #[serde(default)]
    pub item_label: String,
}

/// Dollars for `minutes` of work at `rate` dollars an hour, rounded half up
/// to the cent from exact minutes, never from rounded hours. Invoices and
/// the amount beside a running timer both use it, so they agree.
pub fn line_amount(minutes: u32, rate: Decimal) -> Decimal {
    (Decimal::from(minutes) * rate / Decimal::from(60))
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// Links a time entry to the invoice line that bills it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draw {
    pub entry: NodeRef,
    pub line: NodeRef,
}

/// How invoicing asks the project suite for hours without naming its types.
pub trait BillableTime: Send + Sync {
    /// Approved, billable, undrawn entries for the project.
    fn approved_unbilled(&self, project: NodeRef) -> SesResult<Vec<BillableLine>>;
    /// Lock each entry against edits and remember the line that bills it.
    /// Fails without changing anything if any entry is not approved and free.
    fn mark_drawn(&self, draws: &[Draw]) -> SesResult<()>;
    /// Clear the lock, returning the entries to the unbilled pool.
    fn release(&self, entries: &[NodeRef]) -> SesResult<()>;
}

/// How any suite tells a project's colleagues what just happened.
pub trait ActivityLog: Send + Sync {
    fn record(&self, project: NodeRef, actor: NodeRef, summary: &str) -> SesResult<()>;
}
