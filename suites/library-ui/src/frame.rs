//! The icons down the left edge of the library's pages. The desktop wraps the
//! routes in this and passes the router's outlet as `children`.

use dioxus::prelude::*;
use ses_ui::{Ribbon, RibbonGroup, RibbonLink, Suite, project_path, use_project_scope, use_route_path};

/// This project's files, when inside one, and the office library.
#[component]
pub fn FilesFrame(children: Element) -> Element {
    let scope = use_project_scope();
    let path = use_route_path();
    rsx! {
        Suite { rail: true,
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Files",
                        if let Some(id) = scope {
                            RibbonLink { to: project_path(&id(), "files"), label: "This project's files", icon: "files", active: !path.ends_with("/submittal") }
                            RibbonLink { to: project_path(&id(), "files/submittal"), label: "Submittal", icon: "print", active: path.ends_with("/submittal") }
                        }
                        RibbonLink { to: "/library", label: "Office library", icon: "book", active: path.starts_with("/library") }
                    }
                }
            },
            ses_ui::Stage { {children} }
        }
    }
}
