//! Portfolio Home: permission-aware summary dashboards the user can show or hide.

use dioxus::prelude::*;
use rust_decimal::Decimal;
use ses_ports::client::{ApiClient, ApiError};
use ses_ports::Principal;
use ses_ports::auth::{Prefs, prefs_key};
use ses_ports::NodeRef;
use ses_ui::{
    Badge, Button, ClickableRow, Commands, Doc, DocSpec, EmptyState, Page, Pod, ProjectLabel, Row,
    Stat, Stats, Stored, Table, Tone, fmt_money, hours_minutes, project_path, show, use_doc,
    use_get_when,
};
use suite_analysis::dto::CalculatorInfo;
use suite_invoice::dto::{InvoiceStatus, InvoiceSummary};
use suite_project::dto::{ProjectDto, ProjectStatus, TimeEntryDto, TimeStatus};

use crate::settings;

/// Stable ids for Home dashboards. Prefs store these, not display labels.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Dash {
    id: &'static str,
    label: &'static str,
}

const PROJECTS: Dash = Dash {
    id: "projects",
    label: "Projects",
};
const MY_TIME: Dash = Dash {
    id: "my_time",
    label: "My time",
};
const APPROVALS: Dash = Dash {
    id: "approvals",
    label: "Approvals",
};
const ANALYSIS: Dash = Dash {
    id: "analysis",
    label: "Analysis",
};
const INVOICES: Dash = Dash {
    id: "invoices",
    label: "Invoices",
};

fn available(me: &Principal) -> Vec<Dash> {
    let mut out = vec![PROJECTS, MY_TIME];
    if me.can_create_projects() {
        out.push(APPROVALS);
    }
    out.push(ANALYSIS);
    if me.can_view_billing() {
        out.push(INVOICES);
    }
    out
}

fn is_hidden(hidden: &[String], id: &str) -> bool {
    hidden.iter().any(|h| h == id)
}

#[component]
pub fn Home() -> Element {
    let me = use_context::<Principal>();
    let api = use_context::<ApiClient>();
    let available = available(&me);

    // Which dashboards are hidden is the person's prefs node on the server
    // (ADR 0036), loaded and saved through the shared document store.
    let server_url = api.base_url();
    let person = me.person;
    let prefs = use_doc(Some(prefs_key(person)), move || prefs_spec(server_url, person));
    let mut hidden = use_signal(Vec::<String>::new);
    use_effect(move || {
        if let Some(p) = prefs.and_then(|d| d.get()) {
            hidden.set(p.hidden_home_dashboards);
        }
    });
    let mut customizing = use_signal(|| false);

    let can_approvals = me.can_create_projects();
    let can_invoices = me.can_view_billing();

    let projects = use_get_when::<Vec<ProjectDto>>(move || {
        if !is_hidden(&hidden(), PROJECTS.id) {
            Some(suite_project::client::projects())
        } else {
            None
        }
    });
    let my_time = use_get_when::<Vec<TimeEntryDto>>(move || {
        if !is_hidden(&hidden(), MY_TIME.id) {
            Some(suite_project::client::my_time())
        } else {
            None
        }
    });
    let pending = use_get_when::<Vec<TimeEntryDto>>(move || {
        if can_approvals && !is_hidden(&hidden(), APPROVALS.id) {
            Some(suite_project::client::pending_time())
        } else {
            None
        }
    });
    let calculators = use_get_when::<Vec<CalculatorInfo>>(move || {
        if !is_hidden(&hidden(), ANALYSIS.id) {
            Some(suite_analysis::client::calculators())
        } else {
            None
        }
    });
    let invoices = use_get_when::<Vec<InvoiceSummary>>(move || {
        if can_invoices && !is_hidden(&hidden(), INVOICES.id) {
            Some(suite_invoice::client::invoices())
        } else {
            None
        }
    });

    let visible: Vec<Dash> = available
        .iter()
        .copied()
        .filter(|d| !is_hidden(&hidden(), d.id))
        .collect();

    rsx! {
        Page {
            title: format!("{}, your portfolio", me.name),
            subtitle: "Summaries of the work you can see. Customize which ones stay on this page."
                .to_string(),
            commands: rsx! {
                Commands {
                    Button {
                        icon: if customizing() { "check" } else { "overview" },
                        onclick: move |_| customizing.toggle(),
                        if customizing() { "Done" } else { "Customize" }
                    }
                }
            },
            if customizing() {
                Pod { title: "Visible summaries".to_string(),
                    note: "Only areas you have access to appear here.".to_string(),
                    div { class: "home-customize",
                        for dash in available.iter().copied() {
                            CustomizeToggle {
                                key: "{dash.id}",
                                id: dash.id,
                                label: dash.label,
                                hidden,
                                prefs,
                            }
                        }
                    }
                }
            }
            if visible.is_empty() {
                EmptyState {
                    message: "No summaries selected. Use Customize to show some.".to_string()
                }
            } else {
                Row {
                    if visible.iter().any(|d| d.id == PROJECTS.id) {
                        ProjectsDash { data: projects }
                    }
                    if visible.iter().any(|d| d.id == MY_TIME.id) {
                        MyTimeDash { data: my_time }
                    }
                    if visible.iter().any(|d| d.id == APPROVALS.id) {
                        ApprovalsDash { data: pending }
                    }
                    if visible.iter().any(|d| d.id == ANALYSIS.id) {
                        AnalysisDash { data: calculators }
                    }
                    if visible.iter().any(|d| d.id == INVOICES.id) {
                        InvoicesDash { data: invoices }
                    }
                }
            }
        }
    }
}

/// Prefs load and save through `/api/me/prefs`. The node's version is kept
/// out of the draft so it never looks like an edit. The first load for a
/// person with no prefs node yet moves what an older version kept in
/// `settings.json` on this machine onto the node, once.
pub(crate) fn prefs_spec(server_url: String, person: NodeRef) -> DocSpec<Prefs> {
    const PATH: &str = "/api/me/prefs";
    fn bare(mut p: Prefs) -> Stored<Prefs> {
        let revision = p.version;
        p.version = 0;
        Stored { doc: p, revision }
    }
    DocSpec::new(
        move |api: ApiClient| {
            let server_url = server_url.clone();
            async move {
                let current: Prefs = api.get(PATH).await?;
                if current.version == 0 {
                    if let Some(hidden) = settings::legacy_hidden_home_dashboards(&server_url, person)
                    {
                        let body = Prefs {
                            hidden_home_dashboards: hidden,
                            ..Prefs::default()
                        };
                        let path = format!("{PATH}?{}", ses_ports::ExpectVersion::query(0));
                        return Ok(bare(api.put(&path, &body).await?));
                    }
                }
                Ok(bare(current))
            }
        },
        |api: ApiClient, p: Prefs, version| async move {
            let path = format!("{PATH}?{}", ses_ports::ExpectVersion::query(version));
            Ok(bare(api.put(&path, &p).await?))
        },
    )
}

#[component]
fn CustomizeToggle(
    id: &'static str,
    label: &'static str,
    mut hidden: Signal<Vec<String>>,
    prefs: Option<Doc<Prefs>>,
) -> Element {
    let checked = !is_hidden(&hidden(), id);
    let id_owned = id.to_string();
    rsx! {
        label { class: "inline-check",
            input {
                r#type: "checkbox",
                checked,
                onchange: move |e| {
                    let mut next = hidden();
                    if e.checked() {
                        next.retain(|h| h != &id_owned);
                    } else if !next.iter().any(|h| h == &id_owned) {
                        next.push(id_owned.clone());
                    }
                    if let Some(doc) = prefs {
                        let saved = next.clone();
                        doc.edit(move |p| p.hidden_home_dashboards = saved);
                    }
                    hidden.set(next);
                },
            }
            "{label}"
        }
    }
}

#[component]
fn ProjectsDash(data: Resource<Result<Option<Vec<ProjectDto>>, ApiError>>) -> Element {
    rsx! {
        Pod {
            title: "Projects".to_string(),
            commands: rsx! {
                Link { to: "/projects", "Open projects" }
            },
            {show(data, |list| {
                let Some(list) = list else {
                    return rsx! {};
                };
                let active = list.iter().filter(|p| p.status == ProjectStatus::Active).count();
                let closed = list.len().saturating_sub(active);
                let preview: Vec<_> = list.iter().take(6).cloned().collect();
                rsx! {
                    Stats {
                        Stat { label: "Active".to_string(), value: active.to_string() }
                        Stat { label: "Closed".to_string(), value: closed.to_string() }
                        Stat { label: "Visible".to_string(), value: list.len().to_string() }
                    }
                    if preview.is_empty() {
                        EmptyState { message: "No projects yet.".to_string() }
                    } else {
                        Table {
                            empty: false,
                            empty_message: String::new(),
                            head: rsx! {
                                tr { th { "Code" } th { "Name" } th { "Client" } th { "Status" } }
                            },
                            body: rsx! {
                                for p in preview.iter() {
                                    ClickableRow {
                                        key: "{p.id}",
                                        to: project_path(&p.id.to_string(), ""),
                                        td { class: "mono", "{p.code}" }
                                        td { "{p.name}" }
                                        td { "{p.client_name}" }
                                        td {
                                            Badge {
                                                text: p.status.label().to_string(),
                                                tone: if p.status == ProjectStatus::Active {
                                                    Tone::Ok
                                                } else {
                                                    Tone::Neutral
                                                },
                                            }
                                        }
                                    }
                                }
                            },
                        }
                    }
                }
            })}
        }
    }
}

#[component]
fn MyTimeDash(data: Resource<Result<Option<Vec<TimeEntryDto>>, ApiError>>) -> Element {
    rsx! {
        Pod {
            title: "My time".to_string(),
            commands: rsx! {
                Link { to: "/time", "Open my time" }
            },
            {show(data, |list| {
                let Some(list) = list else {
                    return rsx! {};
                };
                let draft = list.iter().filter(|e| e.status == TimeStatus::Draft).count();
                let submitted = list.iter().filter(|e| e.status == TimeStatus::Submitted).count();
                let rejected = list.iter().filter(|e| e.status == TimeStatus::Rejected).count();
                let minutes: u32 = list.iter().map(|e| e.minutes).sum();
                let preview: Vec<_> = list.iter().take(5).cloned().collect();
                rsx! {
                    Stats {
                        Stat { label: "Logged".to_string(), value: hours_minutes(minutes) }
                        Stat { label: "Draft".to_string(), value: draft.to_string() }
                        Stat { label: "Submitted".to_string(), value: submitted.to_string() }
                        Stat { label: "Rejected".to_string(), value: rejected.to_string() }
                    }
                    if preview.is_empty() {
                        EmptyState { message: "No time entries yet.".to_string() }
                    } else {
                        Table {
                            empty: false,
                            empty_message: String::new(),
                            head: rsx! {
                                tr { th { "Date" } th { "Project" } th { "Hours" } th { "Status" } }
                            },
                            body: rsx! {
                                for e in preview.iter() {
                                    tr { key: "{e.id}",
                                        td { "{e.date}" }
                                        td {
                                            ProjectLabel {
                                                code: e.project_code.clone(),
                                                name: e.project_name.clone(),
                                            }
                                        }
                                        td { class: "num", "{hours_minutes(e.minutes)}" }
                                        td {
                                            Badge {
                                                text: e.status.label().to_string(),
                                                tone: time_tone(e.status),
                                            }
                                        }
                                    }
                                }
                            },
                        }
                    }
                }
            })}
        }
    }
}

fn time_tone(status: TimeStatus) -> Tone {
    match status {
        TimeStatus::Draft => Tone::Neutral,
        TimeStatus::Submitted => Tone::Info,
        TimeStatus::Approved => Tone::Ok,
        TimeStatus::Rejected => Tone::Bad,
    }
}

#[component]
fn ApprovalsDash(data: Resource<Result<Option<Vec<TimeEntryDto>>, ApiError>>) -> Element {
    rsx! {
        Pod {
            title: "Approvals".to_string(),
            commands: rsx! {
                Link { to: "/time/approvals", "Open approvals" }
            },
            {show(data, |list| {
                let Some(list) = list else {
                    return rsx! {};
                };
                let minutes: u32 = list.iter().map(|e| e.minutes).sum();
                let preview: Vec<_> = list.iter().take(5).cloned().collect();
                rsx! {
                    Stats {
                        Stat { label: "Pending".to_string(), value: list.len().to_string() }
                        Stat { label: "Hours".to_string(), value: hours_minutes(minutes) }
                    }
                    if preview.is_empty() {
                        EmptyState { message: "Nothing waiting for approval.".to_string() }
                    } else {
                        Table {
                            empty: false,
                            empty_message: String::new(),
                            head: rsx! {
                                tr { th { "Date" } th { "Project" } th { "Task" } th { "Hours" } }
                            },
                            body: rsx! {
                                for e in preview.iter() {
                                    tr { key: "{e.id}",
                                        td { "{e.date}" }
                                        td { class: "mono", "{e.project_code}" }
                                        td { "{e.task_name}" }
                                        td { class: "num", "{hours_minutes(e.minutes)}" }
                                    }
                                }
                            },
                        }
                    }
                }
            })}
        }
    }
}

#[component]
fn AnalysisDash(data: Resource<Result<Option<Vec<CalculatorInfo>>, ApiError>>) -> Element {
    rsx! {
        Pod {
            title: "Analysis".to_string(),
            commands: rsx! {
                Link { to: "/analysis", "Open analysis" }
            },
            {show(data, |list| {
                let Some(list) = list else {
                    return rsx! {};
                };
                let preview: Vec<_> = list.iter().take(6).cloned().collect();
                rsx! {
                    Stats {
                        Stat { label: "Calculators".to_string(), value: list.len().to_string() }
                    }
                    if preview.is_empty() {
                        EmptyState { message: "No calculators available.".to_string() }
                    } else {
                        Table {
                            empty: false,
                            empty_message: String::new(),
                            head: rsx! {
                                tr { th { "Name" } th { "Version" } }
                            },
                            body: rsx! {
                                for c in preview.iter() {
                                    ClickableRow {
                                        key: "{c.id}",
                                        to: format!("/analysis/{}", c.id),
                                        td { "{c.name}" }
                                        td { class: "num", "v{c.version}" }
                                    }
                                }
                            },
                        }
                    }
                }
            })}
        }
    }
}

#[component]
fn InvoicesDash(data: Resource<Result<Option<Vec<InvoiceSummary>>, ApiError>>) -> Element {
    rsx! {
        Pod {
            title: "Invoices".to_string(),
            commands: rsx! {
                Link { to: "/invoices", "Open invoices" }
            },
            {show(data, |list| {
                let Some(list) = list else {
                    return rsx! {};
                };
                let outstanding = list
                    .iter()
                    .filter(|i| matches!(i.status, InvoiceStatus::Issued | InvoiceStatus::Partial))
                    .fold(Decimal::ZERO, |acc, i| acc + i.balance);
                let overdue = list.iter().filter(|i| i.overdue).count();
                let drafts = list.iter().filter(|i| i.status == InvoiceStatus::Draft).count();
                let preview: Vec<_> = list.iter().take(5).cloned().collect();
                rsx! {
                    Stats {
                        Stat { label: "Outstanding".to_string(), value: fmt_money(outstanding) }
                        Stat { label: "Overdue".to_string(), value: overdue.to_string() }
                        Stat { label: "Drafts".to_string(), value: drafts.to_string() }
                    }
                    if preview.is_empty() {
                        EmptyState { message: "No invoices yet.".to_string() }
                    } else {
                        Table {
                            empty: false,
                            empty_message: String::new(),
                            head: rsx! {
                                tr { th { "Invoice" } th { "Client" } th { "Balance" } th { "Status" } }
                            },
                            body: rsx! {
                                for i in preview.iter() {
                                    ClickableRow {
                                        key: "{i.id}",
                                        to: format!("/invoices/{}", i.id),
                                        td {
                                            if let Some(number) = &i.number {
                                                span { class: "mono", "{number}" }
                                            } else {
                                                span { class: "muted", "Draft" }
                                            }
                                        }
                                        td { "{i.client_name}" }
                                        td { class: "num", "{fmt_money(i.balance)}" }
                                        td {
                                            Badge {
                                                text: i.status.label().to_string(),
                                                tone: invoice_tone(i.status, i.overdue),
                                            }
                                        }
                                    }
                                }
                            },
                        }
                    }
                }
            })}
        }
    }
}

fn invoice_tone(status: InvoiceStatus, overdue: bool) -> Tone {
    if overdue {
        return Tone::Bad;
    }
    match status {
        InvoiceStatus::Draft => Tone::Neutral,
        InvoiceStatus::Issued => Tone::Info,
        InvoiceStatus::Partial => Tone::Warn,
        InvoiceStatus::Paid => Tone::Ok,
        InvoiceStatus::Void => Tone::Bad,
    }
}
