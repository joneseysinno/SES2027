//! Loading data from the server.

use dioxus::prelude::*;
use serde::de::DeserializeOwned;
use ses_ports::auth::PersonDto;
use ses_ports::client::ApiError;
use ses_ports::{NodeRef, ProjectSummary};

use crate::use_api;

/// Fetch `path` and decode it as `T`. The closure runs inside the resource, so
/// any signal it reads (a route id, a picked value) refetches when it changes:
///
/// ```ignore
/// let runs = use_get::<Vec<RunDto>>(move || format!("/api/analysis/projects/{}/runs", id()));
/// ```
pub fn use_get<T>(path: impl Fn() -> String + 'static) -> Resource<Result<T, ApiError>>
where
    T: DeserializeOwned + 'static,
{
    let api = use_api();
    use_resource(move || {
        let api = api.clone();
        let path = path();
        async move { api.get::<T>(&path).await }
    })
}

/// Like [`use_get`], but the closure may answer `None` ("nothing picked yet"),
/// which skips the request and yields `Ok(None)`.
pub fn use_get_when<T>(
    path: impl Fn() -> Option<String> + 'static,
) -> Resource<Result<Option<T>, ApiError>>
where
    T: DeserializeOwned + 'static,
{
    let api = use_api();
    use_resource(move || {
        let api = api.clone();
        let path = path();
        async move {
            match path {
                Some(path) => api.get::<T>(&path).await.map(Some),
                None => Ok(None),
            }
        }
    })
}

/// Every project the signed-in person can see, in the shape every suite may
/// rely on.
///
/// Same path as `suite_project::client::projects`. This crate cannot depend
/// on a suite (the suite UI crates depend on it), so the path is written out.
pub fn use_projects() -> Resource<Result<Vec<ProjectSummary>, ApiError>> {
    use_get(|| "/api/project/projects".to_string())
}

/// Everyone in the directory. The shell loads it once for the whole app.
pub type Directory = Resource<Result<Vec<PersonDto>, ApiError>>;

/// Load the directory and share it with everything below. The shell calls
/// this once after sign-in.
pub fn provide_directory() -> Directory {
    let directory = use_get::<Vec<PersonDto>>(|| "/api/people".to_string());
    use_context_provider(|| directory)
}

/// The shared directory; use [`person_name`] or [`PersonName`] to label a
/// `NodeRef`. Call [`crate::reload`] on it after changing people.
pub fn use_directory() -> Directory {
    use_context::<Directory>()
}

/// A readable name for a person reference, or a placeholder if unknown.
pub fn person_name(directory: &Directory, id: &NodeRef) -> String {
    match &*directory.read() {
        Some(Ok(people)) => people
            .iter()
            .find(|p| p.id == *id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "(unknown)".to_string()),
        _ => "…".to_string(),
    }
}

/// A person's name from the shared directory.
#[component]
pub fn PersonName(id: NodeRef) -> Element {
    let directory = use_directory();
    rsx! { "{person_name(&directory, &id)}" }
}
