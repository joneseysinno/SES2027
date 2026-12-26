//! The project suite's ribbons. The desktop wraps each group of routes in one
//! of these and passes the router's outlet as `children`.

use dioxus::prelude::*;
use ses_ui::{
    Ribbon, RibbonGroup, RibbonLink, Stage, Suite, is_active_path, project_path, use_principal, use_route_path,
};

/// An icon down the left edge: where it goes, what it says, its picture.
type Entry = (String, &'static str, &'static str);

/// Links for `entries`. `all` is every entry in the whole ribbon, so the
/// longest match wins even when entries sit in different groups.
fn links(path: &str, entries: &[Entry], all: &[String]) -> Element {
    rsx! {
        for (to, label, icon) in entries.iter() {
            RibbonLink {
                key: "{to}",
                to: to.clone(),
                label: label.to_string(),
                icon: *icon,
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
        ("/projects".to_string(), "Projects", "folder"),
        ("/time".to_string(), "My time", "clock"),
    ];
    if me.can_create_projects() {
        entries.push(("/time/approvals".to_string(), "Approvals", "check"));
    }
    let mut contacts: Vec<Entry> = vec![("/contacts".to_string(), "Contacts", "contact")];
    if crate::contacts::can_edit_contacts(&me) {
        contacts.push(("/contacts/import".to_string(), "Import", "import"));
    }
    let mut all_entries = entries.clone();
    all_entries.extend(contacts.iter().cloned());
    let all: Vec<String> = all_entries.iter().map(|(to, _, _)| to.clone()).collect();

    rsx! {
        Suite { rail: true,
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

/// One project's overview pages, as icons down the left edge. They are in the
/// project tree too, which slides over from the menu button.
#[component]
pub fn OverviewFrame(project: ReadSignal<String>, children: Element) -> Element {
    let path = use_route_path();
    let entries: Vec<Entry> = [
        ("", "Summary", "overview"),
        ("tasks", "Tasks", "tasks"),
        ("team", "Team", "people"),
        ("time", "Time", "clock"),
        ("activity", "Activity", "activity"),
    ]
    .map(|(page, label, icon)| (project_path(&project(), page), label, icon))
    .to_vec();
    let all: Vec<String> = entries.iter().map(|(to, _, _)| to.clone()).collect();
    rsx! {
        Suite { rail: true,
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Overview", {links(&path, &entries, &all)} }
                }
            },
            Stage { {children} }
        }
    }
}
