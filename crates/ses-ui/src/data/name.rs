use dioxus::prelude::*;
use ses_ports::NodeRef;

use super::{Directory, use_directory};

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
