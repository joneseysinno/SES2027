//! The project suite's ribbons. The desktop wraps each group of routes in one
//! of these and passes the router's outlet as `children`.

use dioxus::prelude::*;
use ses_ui::{
    Ribbon, RibbonGroup, RibbonLink, Stage, Suite, is_active_path, use_principal, use_route_path,
};

/// A ribbon entry: where it goes, what it says.
type Entry = (String, &'static str);

/// Links for `entries`. `all` is every entry in the whole ribbon, so the
/// longest match wins even when entries sit in different groups.
fn links(path: &str, entries: &[Entry], all: &[String]) -> Element {
    rsx! {
        for (to, label) in entries.iter() {
            RibbonLink {
                key: "{to}",
                to: to.clone(),
                label: label.to_string(),
                active: is_active_path(path, to, all),
            }
        }
    }
}

/// Projects, Contacts, My time, and Approvals for people who manage projects.
#[component]
pub fn ProjectsFrame(children: Element) -> Element {
    let me = use_principal();
    let path = use_route_path();

    let mut entries: Vec<Entry> = vec![
        ("/projects".to_string(), "Projects"),
        ("/time".to_string(), "My time"),
    ];
    if me.can_create_projects() {
        entries.push(("/time/approvals".to_string(), "Approvals"));
    }
    let mut contacts: Vec<Entry> = vec![("/contacts".to_string(), "Contacts")];
    if crate::contacts::can_edit_contacts(&me) {
        contacts.push(("/contacts/import".to_string(), "Import"));
    }
    let mut all_entries = entries.clone();
    all_entries.extend(contacts.iter().cloned());
    let all: Vec<String> = all_entries.iter().map(|(to, _)| to.clone()).collect();

    rsx! {
        Suite {
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Projects",
                        {links(&path, &entries[..1], &all)}
                    }
                    RibbonGroup { label: "Contacts",
                        {links(&path, &contacts, &all)}
                    }
                    RibbonGroup { label: "Time",
                        {links(&path, &entries[1..], &all)}
                    }
                }
            },
            Stage { {children} }
        }
    }
}

/// One project's overview pages. Summary, Tasks, Team, Time and Activity
/// are in the project tree, which is the navigation inside a project; the
/// top bar is kept for commands (aj 2026-12-17), so it holds no links.
#[component]
pub fn OverviewFrame(project: ReadSignal<String>, children: Element) -> Element {
    let _ = project;
    rsx! {
        Suite {
            Stage { {children} }
        }
    }
}
