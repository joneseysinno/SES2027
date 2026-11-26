use dioxus::prelude::*;
use ses_ports::client::ApiClient;
use ses_ports::{NavItem, Principal};
use ses_ui::use_action;

use crate::departments::project_context;
use crate::project_tree::ProjectTree;
use crate::routes::{Route, suites};
use crate::{AuthState, vault};

/// Sidebar plus the page area. Sidebar entries come from each suite's
/// `SuiteMeta::nav`, so a suite the person has no access to disappears. On a
/// project's pages the sidebar becomes that project's tree instead.
#[component]
pub fn Shell() -> Element {
    let me = use_context::<Principal>();
    let api = use_context::<ApiClient>();
    let mut auth = use_context::<Signal<AuthState>>();
    let action = use_action();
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
    let sidebar_class = if in_project.is_some() {
        "sidebar wide"
    } else {
        "sidebar"
    };

    rsx! {
        div { class: "app",
            div { class: "{sidebar_class}",
                div { class: "brand", "SES Suite" small { "Structural Engineering Services" } }
                if let Some((project, section)) = in_project {
                    ProjectTree { key: "{project}", project, section, path: current.clone() }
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
                div { class: "userbox",
                    div { class: "name", "{me.name}" }
                    div { class: "roles", "{roles}" }
                    button { class: "btn small ghost", disabled: action.busy(),
                        onclick: move |_| {
                            let api = api.clone();
                            action.run(async move {
                                api.logout().await;
                                vault::clear();
                                auth.set(AuthState::SignedOut { notice: None });
                                Ok(())
                            });
                        },
                        "Sign out"
                    }
                }
            }
            div { class: "main",
                {action.error()}
                Outlet::<Route> {}
            }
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
pub fn Home() -> Element {
    let me = use_context::<Principal>();
    let cards: Vec<(String, Vec<NavItem>)> = suites()
        .iter()
        .map(|s| (s.label().to_string(), s.nav(&me)))
        .filter(|(_, items)| !items.is_empty())
        .collect();
    rsx! {
        div { class: "page-header",
            div {
                h1 { "Welcome, {me.name}" }
                div { class: "sub", "Pick up where you left off." }
            }
        }
        div { class: "cols",
            for (label, items) in cards {
                div { key: "{label}", class: "card",
                    h2 { "{label}" }
                    for item in items {
                        div { key: "{item.path}", style: "margin-bottom:6px",
                            Link { to: item.path.clone(), "{item.label}" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn NotFound(segments: Vec<String>) -> Element {
    let path = segments.join("/");
    rsx! {
        div { class: "card",
            h2 { "That page does not exist" }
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
