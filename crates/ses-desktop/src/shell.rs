use dioxus::prelude::*;
use ses_ports::client::ApiClient;
use ses_ports::{NavItem, Principal};
use ses_ui::{Button, MenuBar, Pod, use_action};

use crate::departments::project_context;
use crate::project_tree::ProjectTree;
use crate::routes::{Route, suites};
use crate::{AuthState, vault};
use suite_analysis_ui::{HistoryToggle, HistoryTree};

/// Sidebar plus the page area. Sidebar entries come from each suite's
/// `SuiteMeta::nav`, so a suite the person has no access to disappears. On a
/// project's pages the sidebar becomes that project's tree instead.
#[component]
pub fn Shell() -> Element {
    let me = use_context::<Principal>();
    let api = use_context::<ApiClient>();
    let mut auth = use_context::<Signal<AuthState>>();
    let action = use_action();
    let docs = ses_ui::use_doc_store();
    // On a narrow screen the sidebar is behind a button (ADR 0219).
    let menu = use_signal(|| false);
    let current = use_route::<Route>().to_string();

    let mut groups: Vec<(String, Vec<NavItem>)> = suites()
        .iter()
        .map(|s| (s.label().to_string(), s.nav(&me)))
        .filter(|(_, items)| !items.is_empty())
        .collect();
    let mut admin = vec![NavItem::new("Account", "/account")];
    if me.is_admin() {
        admin.insert(0, NavItem::new("People", "/people"));
    }
    if cfg!(debug_assertions) {
        admin.push(NavItem::new("UI gallery", "/dev/ui"));
        admin.push(NavItem::new("Component lab", "/dev/components"));
    }
    groups.push(("Administration".to_string(), admin));

    let all_paths: Vec<String> = groups
        .iter()
        .flat_map(|(_, items)| items.iter().map(|i| i.path.clone()))
        .collect();
    let roles = me
        .roles
        .iter()
        .map(|r| r.label())
        .collect::<Vec<_>>()
        .join(", ");

    // Inside a project the sidebar is that project's tree; everywhere else it
    // is the usual navigation list.
    let in_project = project_context(&current);
    // The corner timer guesses from the project page in front of the person.
    if let Some(project) = in_project.as_ref().and_then(|(p, _)| p.parse().ok()) {
        suite_plan_ui::now_on(project, &current);
    }
    let corner = use_context::<crate::corner::CornerSwitch>();
    let corner_shown = (corner.shown)();
    let sidebar_class = if in_project.is_some() {
        "sidebar wide"
    } else {
        "sidebar"
    };

    rsx! {
        div { class: if menu() { "app menu-open" } else { "app" },
            MenuBar { open: menu, path: current.clone(), title: "SES" }
            div { class: "{sidebar_class}",
                Link { to: Route::Home {}, class: "brand",
                    "SES" small { "Structural Engineering Services" }
                }
                if let Some((project, section)) = in_project.clone() {
                    div { class: "sidebar-tree-wrap",
                        ProjectTree { key: "{project}", project, section, path: current.clone() }
                        HistoryToggle {}
                    }
                } else {
                    div { class: "nav",
                        Link { to: Route::Home {}, class: if current == "/" { "active" } else { "" }, "Home" }
                        for (label, items) in groups.iter() {
                            div { key: "{label}", class: "nav-group", "{label}" }
                            for item in items.iter() {
                                Link {
                                    key: "{item.path}",
                                    to: item.path.clone(),
                                    class: if is_active(&current, &item.path, &all_paths) { "active" } else { "" },
                                    "{item.label}"
                                }
                            }
                        }
                    }
                }
                div { class: "spacer" }
                // Below the menu, which scrolls by itself so this is never cut off.
                suite_plan_ui::TimerBar {
                    on_open: move |project: ses_ports::NodeRef| { navigator().push(format!("/projects/{project}/plan")); }
                }
                div { class: "userbox",
                    div { class: "name", "{me.name}" }
                    div { class: "roles", "{roles}" }
                    Button { ghost: true, small: true, busy: action.busy(),
                        onclick: move |_| {
                            let api = api.clone();
                            let docs = docs.clone();
                            action.run(async move {
                                // Leaving tears down the open documents: store their edits first.
                                docs.flush_and_wait(crate::SAVE_BEFORE_LEAVING).await;
                                api.logout().await;
                                vault::clear();
                                auth.set(AuthState::SignedOut { notice: None });
                                Ok(())
                            });
                        },
                        "Sign out"
                    }
                    " "
                    Button { ghost: true, small: true,
                        onclick: move |_| corner.flip(),
                        if corner_shown { "Hide timer" } else { "Corner timer" }
                    }
                }
            }
            if in_project.is_some() {
                HistoryTree {}
            }
            div { class: "main",
                {action.error()}
                suite_library_ui::EditingBar {}
                Outlet::<Route> {}
            }
            ses_ui::Deck {}
        }
    }
}

/// A nav item is active for its own path and anything beneath it, unless a
/// longer nav item claims the current page.
fn is_active(current: &str, path: &str, all: &[String]) -> bool {
    let under = |base: &str| current == base || current.starts_with(&format!("{base}/"));
    under(path)
        && !all
            .iter()
            .any(|other| other.len() > path.len() && under(other))
}

#[component]
pub fn NotFound(segments: Vec<String>) -> Element {
    let path = segments.join("/");
    rsx! {
        Pod { title: "That page does not exist",
            div { class: "muted", "/{path}" }
            div { style: "margin-top:10px", Link { to: Route::Home {}, "Back to Home" } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_active;

    #[test]
    fn nested_nav_items_pick_the_longest_match() {
        let all = vec![
            "/projects".to_string(),
            "/time".to_string(),
            "/time/approvals".to_string(),
        ];
        assert!(is_active("/projects/abc", "/projects", &all));
        assert!(is_active("/time", "/time", &all));
        assert!(!is_active("/time/approvals", "/time", &all));
        assert!(is_active("/time/approvals", "/time/approvals", &all));
        assert!(!is_active("/timesheets", "/time", &all));
    }
}
