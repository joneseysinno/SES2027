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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetRate {
    pub hourly_rate: Decimal,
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

/// `1234.5` -> `$1,234.50`; negatives read `-$12.00`.
pub fn fmt_money(amount: Decimal) -> String {
    let rounded = amount.round_dp(2);
    let negative = rounded.is_sign_negative() && !rounded.is_zero();
    let text = format!("{:.2}", rounded.abs());
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}${grouped}.{cents}", if negative { "-" } else { "" })
}

/// `90` -> `1:30`.
pub fn fmt_hours(minutes: u32) -> String {
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn money_formats_with_grouping() {
        assert_eq!(fmt_money(dec!(0)), "$0.00");
        assert_eq!(fmt_money(dec!(5)), "$5.00");
        assert_eq!(fmt_money(dec!(999.5)), "$999.50");
        assert_eq!(fmt_money(dec!(1234.567)), "$1,234.57");
        assert_eq!(fmt_money(dec!(1000000)), "$1,000,000.00");
        assert_eq!(fmt_money(dec!(-12)), "-$12.00");
        assert_eq!(fmt_money(dec!(-0.001)), "$0.00");
    }

    #[test]
    fn decimals_travel_as_strings() {
        let json = serde_json::to_string(&SetRate { hourly_rate: dec!(125.50) }).unwrap();
        assert_eq!(json, r#"{"hourly_rate":"125.50"}"#);
        let back: SetRate = serde_json::from_str(&json).unwrap();
        assert_eq!(back.hourly_rate, dec!(125.5));
    }
}
