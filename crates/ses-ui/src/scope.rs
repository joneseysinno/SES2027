//! Which project, if any, a screen is shown inside.
//!
//! The desktop wraps every `/projects/:id/...` route in a layout that calls
//! [`provide_project_scope`]. A screen written once can then ask
//! [`use_project_scope`] whether it is global or inside a project, instead of
//! existing twice.

use dioxus::prelude::*;

#[derive(Clone, Copy, PartialEq)]
struct ProjectScope(ReadSignal<String>);

/// Called by the shell's project layout. `id` follows the route, so screens
/// that read it inside a resource refetch when the person moves to another
/// project.
pub fn provide_project_scope(id: ReadSignal<String>) {
    use_context_provider(|| ProjectScope(id));
}

/// The project this screen is inside, or `None` on a global page. Read the
/// signal (`scope()`) inside closures so the value stays current.
pub fn use_project_scope() -> Option<ReadSignal<String>> {
    try_use_context::<ProjectScope>().map(|s| s.0)
}

/// `/projects/<id>/<in_project>` inside a project, else `global`.
pub fn scoped_path(scope: Option<ReadSignal<String>>, in_project: &str, global: &str) -> String {
    match scope {
        Some(id) => project_path(&id(), in_project),
        None => global.to_string(),
    }
}

/// `/projects/<id>` plus an optional suffix.
pub fn project_path(project: &str, suffix: &str) -> String {
    let suffix = suffix.trim_matches('/');
    if suffix.is_empty() {
        format!("/projects/{project}")
    } else {
        format!("/projects/{project}/{suffix}")
    }
}

/// The path the router is showing now, without any query or fragment. Reading
/// it subscribes the calling component, so ribbons follow navigation. It needs
/// no `Route` type, so suite crates can use it.
pub fn use_route_path() -> String {
    let full = router().full_route_string();
    full.split(['?', '#']).next().unwrap_or(&full).to_string()
}

/// Whether `item` is the ribbon or nav entry for `current`: its own path or
/// anything beneath it, unless a longer entry in `all` claims `current`.
pub fn is_active_path(current: &str, item: &str, all: &[String]) -> bool {
    let current = current.trim_end_matches('/');
    let under = |base: &str| {
        let base = base.trim_end_matches('/');
        current == base || current.starts_with(&format!("{base}/"))
    };
    under(item)
        && !all
            .iter()
            .any(|other| other.len() > item.len() && under(other))
}

#[cfg(test)]
mod tests {
    use super::{is_active_path, project_path};

    #[test]
    fn longest_ribbon_entry_wins() {
        let all = vec![
            "/projects/p1".to_string(),
            "/projects/p1/tasks".to_string(),
            "/projects/p1/team".to_string(),
        ];
        assert!(is_active_path("/projects/p1", "/projects/p1", &all));
        assert!(is_active_path("/projects/p1/", "/projects/p1", &all));
        assert!(!is_active_path("/projects/p1/tasks", "/projects/p1", &all));
        assert!(is_active_path(
            "/projects/p1/tasks",
            "/projects/p1/tasks",
            &all
        ));
        assert!(!is_active_path("/projects/p10", "/projects/p1", &all));
    }

    #[test]
    fn project_paths() {
        assert_eq!(project_path("p1", ""), "/projects/p1");
        assert_eq!(
            project_path("p1", "billing/rate"),
            "/projects/p1/billing/rate"
        );
        assert_eq!(project_path("p1", "/billing/"), "/projects/p1/billing");
    }
}
