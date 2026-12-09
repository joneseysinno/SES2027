//! Invoice-suite records as they were stored before ADR 0036 (JSON), kept
//! only so `ses-server migrate` can convert them. References the old records
//! held as fields either already had an edge (rate's project, invoice's
//! project, line's time entry) or get one here (who set a rate, who last
//! changed the schedule, who drew up an invoice, who recorded a payment).
//! Delete this module once every database has migrated.

use serde::{Deserialize, Serialize};
use ses_ports::migrate::{Converted, Converter};
use ses_ports::{NodeRef, spaces};

use super::service::{ClassRec, Stored};
use super::store::{InvoiceBody, LineBody, PaymentBody, RateBody, ScheduleBody, edge, refs};

#[derive(Serialize, Deserialize, Clone)]
struct RateJson {
    project: NodeRef,
    cents: i64,
    set_by: NodeRef,
    created_at: i64,
    #[serde(default)]
    class: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct ScheduleJson {
    #[serde(default)]
    classes: Vec<ClassRec>,
    #[serde(default)]
    updated_by: Option<NodeRef>,
    #[serde(default)]
    updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone)]
struct InvoiceJson {
    project: NodeRef,
    project_code: String,
    project_name: String,
    client_name: String,
    client_email: String,
    status: Stored,
    number: Option<String>,
    issue_date: Option<String>,
    due_date: Option<String>,
    terms_days: u32,
    notes: String,
    rate_cents: i64,
    total_cents: i64,
    created_by: NodeRef,
    created_at: i64,
    void_reason: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
struct LineJson {
    entry: NodeRef,
    date: String,
    person_name: String,
    description: String,
    minutes: u32,
    rate_cents: i64,
    amount_cents: i64,
}

#[derive(Serialize, Deserialize, Clone)]
struct PaymentJson {
    amount_cents: i64,
    date: String,
    method: String,
    reference: String,
    recorded_by: NodeRef,
    created_at: i64,
}

pub fn converters() -> Vec<Converter> {
    vec![
        Converter { space: spaces::RATE, convert: rate },
        Converter { space: spaces::RATE_SCHEDULE, convert: schedule },
        Converter { space: spaces::INVOICE, convert: invoice },
        Converter { space: spaces::INVOICE_LINE, convert: line },
        Converter { space: spaces::PAYMENT, convert: payment },
    ]
}

fn parse<J: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<J, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

fn rate(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    // `project` is already the `invoice.rate` edge.
    let old: RateJson = parse(bytes)?;
    let out = Converter::check::<RateJson, RateBody>(
        bytes,
        |j| RateBody { cents: j.cents, created_at: j.created_at, class: j.class },
        |b| RateJson {
            project: old.project,
            cents: b.cents,
            set_by: old.set_by,
            created_at: b.created_at,
            class: b.class.clone(),
        },
    )?;
    Ok(out.with_link(edge(refs::SET_BY, "rate", node, "person", old.set_by)))
}

fn schedule(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    let old: ScheduleJson = parse(bytes)?;
    let out = Converter::check::<ScheduleJson, ScheduleBody>(
        bytes,
        |j| ScheduleBody { classes: j.classes, updated_at: j.updated_at },
        |b| ScheduleJson {
            classes: b.classes.clone(),
            updated_by: old.updated_by,
            updated_at: b.updated_at,
        },
    )?;
    Ok(match old.updated_by {
        Some(person) => out.with_link(edge(refs::UPDATED_BY, "schedule", node, "person", person)),
        None => out,
    })
}

fn invoice(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    // `project` is already the `invoice.bills` edge.
    let old: InvoiceJson = parse(bytes)?;
    let out = Converter::check::<InvoiceJson, InvoiceBody>(
        bytes,
        |j| InvoiceBody {
            project_code: j.project_code,
            project_name: j.project_name,
            client_name: j.client_name,
            client_email: j.client_email,
            status: j.status,
            number: j.number,
            issue_date: j.issue_date,
            due_date: j.due_date,
            terms_days: j.terms_days,
            notes: j.notes,
            rate_cents: j.rate_cents,
            total_cents: j.total_cents,
            created_at: j.created_at,
            void_reason: j.void_reason,
        },
        |b| InvoiceJson {
            project: old.project,
            project_code: b.project_code.clone(),
            project_name: b.project_name.clone(),
            client_name: b.client_name.clone(),
            client_email: b.client_email.clone(),
            status: b.status,
            number: b.number.clone(),
            issue_date: b.issue_date.clone(),
            due_date: b.due_date.clone(),
            terms_days: b.terms_days,
            notes: b.notes.clone(),
            rate_cents: b.rate_cents,
            total_cents: b.total_cents,
            created_by: old.created_by,
            created_at: b.created_at,
            void_reason: b.void_reason.clone(),
        },
    )?;
    Ok(out.with_link(edge(refs::CREATED_BY, "invoice", node, "person", old.created_by)))
}

fn line(_: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    // `entry` is already the `invoice.draws` edge.
    let old: LineJson = parse(bytes)?;
    Converter::check::<LineJson, LineBody>(
        bytes,
        |j| LineBody {
            date: j.date,
            person_name: j.person_name,
            description: j.description,
            minutes: j.minutes,
            rate_cents: j.rate_cents,
            amount_cents: j.amount_cents,
        },
        |b| LineJson {
            entry: old.entry,
            date: b.date.clone(),
            person_name: b.person_name.clone(),
            description: b.description.clone(),
            minutes: b.minutes,
            rate_cents: b.rate_cents,
            amount_cents: b.amount_cents,
        },
    )
}

fn payment(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    let old: PaymentJson = parse(bytes)?;
    let out = Converter::check::<PaymentJson, PaymentBody>(
        bytes,
        |j| PaymentBody {
            amount_cents: j.amount_cents,
            date: j.date,
            method: j.method,
            reference: j.reference,
            created_at: j.created_at,
        },
        |b| PaymentJson {
            amount_cents: b.amount_cents,
            date: b.date.clone(),
            method: b.method.clone(),
            reference: b.reference.clone(),
            recorded_by: old.recorded_by,
            created_at: b.created_at,
        },
    )?;
    Ok(out.with_link(edge(refs::RECORDED_BY, "payment", node, "person", old.recorded_by)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_ports::spaces;

    fn n(space: ses_ports::SpaceDecl, id: u128) -> NodeRef {
        NodeRef::new(space.id, id)
    }

    #[test]
    fn invoice_converts_and_links_its_creator() {
        let me = n(spaces::PERSON, 3);
        let json = serde_json::json!({
            "project": n(spaces::PROJECT, 1), "project_code": "P-1", "project_name": "Barn",
            "client_name": "Ann", "client_email": "a@x", "status": "Issued",
            "number": "INV-2027-0001", "issue_date": "2027-01-02", "due_date": "2027-02-01",
            "terms_days": 30, "notes": "", "rate_cents": 12500, "total_cents": 25000,
            "created_by": me, "created_at": 5, "void_reason": null
        });
        let out = invoice(n(spaces::INVOICE, 9), json.to_string().as_bytes()).unwrap();
        assert_eq!(out.links.len(), 1);
        assert_eq!(out.links[0].kind, refs::CREATED_BY);
        assert_eq!(out.tags.len(), 2);
    }

    #[test]
    fn schedule_without_editor_makes_no_link() {
        let json = serde_json::json!({ "classes": [{ "name": "Design", "cents": 15000 }, { "name": "QC" }] });
        let out = schedule(n(spaces::RATE_SCHEDULE, 1), json.to_string().as_bytes()).unwrap();
        assert!(out.links.is_empty());
    }

    #[test]
    fn rate_without_class_still_converts() {
        let json = serde_json::json!({
            "project": n(spaces::PROJECT, 1), "cents": 9000, "set_by": n(spaces::PERSON, 2), "created_at": 1
        });
        let out = rate(n(spaces::RATE, 4), json.to_string().as_bytes()).unwrap();
        assert_eq!(out.links.len(), 1);
    }
}
