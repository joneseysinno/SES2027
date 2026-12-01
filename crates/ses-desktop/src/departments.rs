//! Which departments a project has, and which one a path belongs to.
//!
//! Suites contribute their own departments through
//! `SuiteMeta::project_sections`. Drafting and Accounting have no suite yet,
//! so the desktop declares them here and shows a placeholder page.

use dioxus::prelude::*;
use ses_ports::{Principal, ProjectSection, Role};
use ses_ui::{Banner, Page, Pod, Tone};

use crate::routes::suites;

/// Icon bar order. A section id not listed here goes last.
const ORDER: [&str; 6] = [
    "overview",
    "plan",
    "engineering",
    "drafting",
    "accounting",
    "billing",
];

/// Departments without a suite of their own, for people who work in them.
fn local_sections(me: &Principal) -> Vec<ProjectSection> {
    let mut out = Vec::new();
    if me.has_any(&[Role::Admin, Role::Engineer, Role::Drafter]) {
        out.push(ProjectSection::new(
            "drafting", "Drafting", "drafting", "drafting",
        ));
    }
    if me.has_any(&[Role::Admin, Role::Accountant]) {
        out.push(ProjectSection::new(
            "accounting",
            "Accounting",
            "accounting",
            "accounting",
        ));
    }
    out
}

/// Every department this person sees on a project, in icon bar order.
pub fn departments(me: &Principal) -> Vec<ProjectSection> {
    let mut all: Vec<ProjectSection> = suites()
        .iter()
        .flat_map(|s| s.project_sections(me))
        .collect();
    all.extend(local_sections(me));
    all.sort_by_key(|s| ORDER.iter().position(|o| *o == s.id).unwrap_or(ORDER.len()));
    all
}

/// For a desktop path inside a project, the project id and the department id.
/// `None` for every path that is not about one project.
pub fn project_context(path: &str) -> Option<(String, String)> {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let rest = path.strip_prefix("/projects/")?;
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let id = parts.next()?.to_string();
    let section = match parts.next() {
        None | Some("tasks" | "team" | "time" | "activity") => "overview".to_string(),
        Some(other) => other.to_string(),
    };
    Some((id, section))
}

#[component]
pub fn DraftingPage(id: ReadSignal<String>) -> Element {
    placeholder(
        id,
        "Drafting",
        "Drawings, markups and revisions for this project will live here.",
    )
}

#[component]
pub fn AccountingPage(id: ReadSignal<String>) -> Element {
    placeholder(
        id,
        "Accounting",
        "Costs, payables and project accounting will live here.",
    )
}

fn placeholder(id: ReadSignal<String>, title: &str, blurb: &str) -> Element {
    let _ = id;
    rsx! {
        Page { title: title.to_string(), subtitle: "Coming soon".to_string(),
            Pod {
                Banner { tone: Tone::Info, message: blurb.to_string() }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ses_ports::NodeRef;

    use super::*;

    fn person(roles: &[Role]) -> Principal {
        Principal {
            person: NodeRef::new(1, 1),
            name: "n".into(),
            email: "e@x.co".into(),
            roles: roles.to_vec(),
        }
    }

    fn ids(me: &Principal) -> Vec<String> {
        departments(me).into_iter().map(|s| s.id).collect()
    }

    #[test]
    fn paths_map_to_a_project_and_department() {
        let ctx = |p| project_context(p);
        assert_eq!(ctx("/"), None);
        assert_eq!(ctx("/projects"), None);
        assert_eq!(ctx("/invoices/abc"), None);
        assert_eq!(ctx("/projects/p1"), Some(("p1".into(), "overview".into())));
        assert_eq!(ctx("/projects/p1/"), Some(("p1".into(), "overview".into())));
        assert_eq!(
            ctx("/projects/p1/tasks"),
            Some(("p1".into(), "overview".into()))
        );
        assert_eq!(
            ctx("/projects/p1/activity"),
            Some(("p1".into(), "overview".into()))
        );
        assert_eq!(
            ctx("/projects/p1/engineering/runs/r9"),
            Some(("p1".into(), "engineering".into()))
        );
        assert_eq!(ctx("/projects/p1/plan"), Some(("p1".into(), "plan".into())));
        assert_eq!(
            ctx("/projects/p1/billing/invoices/i2"),
            Some(("p1".into(), "billing".into()))
        );
    }

    #[test]
    fn departments_follow_roles_in_icon_bar_order() {
        assert_eq!(
            ids(&person(&[Role::Admin])),
            [
                "overview",
                "plan",
                "engineering",
                "drafting",
                "accounting",
                "billing"
            ]
        );
        assert_eq!(
            ids(&person(&[Role::Engineer])),
            ["overview", "plan", "engineering", "drafting"]
        );
        assert_eq!(
            ids(&person(&[Role::Drafter])),
            ["overview", "plan", "engineering", "drafting"]
        );
        assert_eq!(
            ids(&person(&[Role::Accountant])),
            ["overview", "plan", "engineering", "accounting", "billing"]
        );
        assert_eq!(
            ids(&person(&[Role::Billing])),
            ["overview", "plan", "engineering", "billing"]
        );
    }

    #[test]
    fn section_paths() {
        let s = ProjectSection::new("billing", "Billing", "billing", "billing");
        assert_eq!(s.path("p1"), "/projects/p1/billing");
        let o = ProjectSection::new("overview", "Overview", "overview", "");
        assert_eq!(o.path("p1"), "/projects/p1");
    }
}
