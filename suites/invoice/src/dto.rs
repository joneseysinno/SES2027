//! Wire types for the invoice suite. Money is `Decimal` (sent as a string) so
//! no amount ever passes through a float.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvoiceStatus {
    Draft,
    Issued,
    Partial,
    Paid,
    Void,
}

impl InvoiceStatus {
    pub fn label(self) -> &'static str {
        match self {
            InvoiceStatus::Draft => "Draft",
            InvoiceStatus::Issued => "Issued",
            InvoiceStatus::Partial => "Partly paid",
            InvoiceStatus::Paid => "Paid",
            InvoiceStatus::Void => "Void",
        }
    }
}

/// `(id, label)` for each way a payment can arrive.
pub const PAYMENT_METHODS: &[(&str, &str)] = &[
    ("check", "Check"),
    ("ach", "ACH / bank transfer"),
    ("wire", "Wire"),
    ("card", "Card"),
    ("cash", "Cash"),
    ("other", "Other"),
];

pub const DEFAULT_TERMS_DAYS: u32 = 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateDto {
    pub project: NodeRef,
    /// Dollars per hour.
    pub hourly_rate: Decimal,
    pub set_at: i64,
    pub set_by: NodeRef,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SetRate {
    pub hourly_rate: Decimal,
    /// The type of work this rate is for; empty sets the project's default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub class: String,
}

/// Types of work a firm bills at different rates. Every card in a plan has
/// one (by default its department), and every timed entry carries it.
pub const STANDARD_RATE_CLASSES: &[&str] =
    &["Office", "Engineering", "Drafting", "Construction Support"];

/// One type of work and its office rate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateClass {
    pub name: String,
    /// The office's standard rate; empty means "use the project's default".
    #[serde(default)]
    pub hourly_rate: Option<Decimal>,
}

/// The office's standard rates by type of work.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateSchedule {
    pub classes: Vec<RateClass>,
    #[serde(default)]
    pub updated_at: i64,
    /// How many times the schedule has been saved (graph version). Send it
    /// back as `?version=` so a save on top of someone else's is refused.
    #[serde(default)]
    pub version: u64,
}

/// How a project prices each type of work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRateLine {
    pub class: String,
    /// The office's standard rate.
    pub office: Option<Decimal>,
    /// This project's own rate, set to override the office's.
    pub project: Option<Decimal>,
    /// What an invoice will charge: the project's rate, else the office's,
    /// else the project default.
    pub effective: Option<Decimal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRates {
    pub project: NodeRef,
    /// The rate for time with no type of work, or whose type has no rate.
    pub default: Option<Decimal>,
    pub classes: Vec<ProjectRateLine>,
}

/// Rate a project's time from one place: its own class rate, then the
/// office's, then its default. Pure so it is easy to test and reuse. Time
/// tagged with a type of work's old name is priced at its new name's rate.
pub fn resolve_rate(rates: &ProjectRates, class: &str) -> Option<Decimal> {
    let class = class.trim();
    if !class.is_empty()
        && let Some(line) = rates
            .classes
            .iter()
            .find(|l| ses_ports::same_work(&l.class, class))
        && let Some(r) = line.project.or(line.office)
    {
        return Some(r);
    }
    rates.default
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewInvoice {
    pub project: NodeRef,
    /// Only bill work dated on or before this day (`YYYY-MM-DD`).
    #[serde(default)]
    pub through: Option<String>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IssueInvoice {
    /// Defaults to today (UTC).
    #[serde(default)]
    pub issue_date: Option<String>,
    /// Days until due. Defaults to 30.
    #[serde(default)]
    pub terms_days: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoidInvoice {
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceSummary {
    pub id: NodeRef,
    /// `None` while the invoice is a draft.
    pub number: Option<String>,
    pub project: NodeRef,
    pub project_code: String,
    pub project_name: String,
    pub client_name: String,
    pub status: InvoiceStatus,
    pub issue_date: Option<String>,
    pub due_date: Option<String>,
    pub total: Decimal,
    pub paid: Decimal,
    pub balance: Decimal,
    /// Issued or partly paid, with a balance, and past its due date.
    pub overdue: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineDto {
    pub id: NodeRef,
    pub entry: NodeRef,
    pub date: String,
    pub person_name: String,
    pub description: String,
    pub minutes: u32,
    pub rate: Decimal,
    pub amount: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentDto {
    pub id: NodeRef,
    pub amount: Decimal,
    pub date: String,
    pub method: String,
    pub reference: String,
    pub recorded_by: NodeRef,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewPayment {
    pub amount: Decimal,
    /// `YYYY-MM-DD`.
    pub date: String,
    pub method: String,
    #[serde(default)]
    pub reference: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceDetail {
    pub summary: InvoiceSummary,
    pub client_email: String,
    pub notes: String,
    pub terms_days: u32,
    pub void_reason: Option<String>,
    pub lines: Vec<LineDto>,
    pub payments: Vec<PaymentDto>,
    /// The caller may issue, discard, void, and reverse payments.
    pub can_manage: bool,
    /// The caller may record payments.
    pub can_pay: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn decimals_travel_as_strings() {
        let json = serde_json::to_string(&SetRate {
            hourly_rate: dec!(125.50),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(json, r#"{"hourly_rate":"125.50"}"#);
        let back: SetRate = serde_json::from_str(&json).unwrap();
        assert_eq!(back.hourly_rate, dec!(125.5));
    }
}
