use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    ApiError, Button, ClickableRow, Commands, EngineerInput, Field, Fields, Page, Pod, Table,
    TextArea, TextInput, project_path, reload, show, use_action, use_api, use_get, use_get_when,
    use_principal,
};

use crate::status_badge;
use suite_project::client;
use suite_project::dto::*;

#[component]
pub fn ProjectsPage() -> Element {
    let me = use_principal();
    let nav = navigator();
    let mut show_form = use_signal(|| false);
    let projects = use_get::<Vec<ProjectDto>>(client::projects);

    rsx! {
        Page {
            title: "Projects",
            subtitle: "Everything you can see, newest work first".to_string(),
            commands: rsx! {
                if me.can_create_projects() {
                    Commands {
                        Button { primary: true, icon: if show_form() { "close" } else { "plus" }, onclick: move |_| show_form.toggle(),
                            if show_form() { "Cancel" } else { "New project" }
                        }
                    }
                }
            },
            if show_form() {
                NewProjectForm { on_created: move |id: NodeRef| {
                    show_form.set(false);
                    reload(projects);
                    nav.push(project_path(&id.to_string(), ""));
                } }
            }
            Pod {
                {show(projects, |list| rsx! {
                    Table {
                        empty: list.is_empty(),
                        empty_message: "No projects yet.".to_string(),
                        head: rsx! {
                            tr { th { "Code" } th { "Name" } th { "Client" } th { "Type" } th { "Where" } th { "Status" } }
                        },
                        body: rsx! {
                            for p in list.iter() {
                                ClickableRow { key: "{p.id}", to: project_path(&p.id.to_string(), ""),
                                    td { class: "mono", "{p.code}" }
                                    td { "{p.name}" }
                                    td { "{p.client_name}" }
                                    td { "{p.site.category}" }
                                    td { "{p.site.one_line()}" }
                                    td { {status_badge(p.status)} }
                                }
                            }
                        },
                    }
                })}
            }
        }
    }
}

/// Start a project. The client comes from Contacts; its client code (WCS,
/// INDH ...) gives the next project number the way Project Master does.
/// `client` fixes the client (from a contact's page).
#[component]
pub(crate) fn NewProjectForm(
    #[props(default)] client: Option<NodeRef>,
    on_created: EventHandler<NodeRef>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let mut code = use_signal(String::new);
    let mut code_touched = use_signal(|| false);
    let mut prefix = use_signal(String::new);
    let name = use_signal(String::new);
    let description = use_signal(String::new);
    let category = use_signal(String::new);
    let mut address = use_signal(String::new);
    let mut city = use_signal(String::new);
    let mut state = use_signal(String::new);
    let fixed = client;
    let mut picked = use_signal(move || fixed.map(|c| c.to_string()).unwrap_or_default());
    let new_client = use_signal(String::new);
    let clients = use_get::<Vec<ClientDto>>(client::clients);

    // The picked contact, once the list has loaded.
    let contact = move || -> Option<ClientDto> {
        let id = picked().parse::<NodeRef>().ok()?;
        match &*clients.read() {
            Some(Ok(list)) => list.iter().find(|c| c.id == id).cloned(),
            _ => None,
        }
    };

    // Picking a contact sets the code prefix from its client code.
    use_effect(move || {
        if let Some(c) = contact().filter(|c| !c.info.code.is_empty()) {
            prefix.set(c.info.code.clone());
        }
    });

    // Every client code in use, for the prefix suggestions (INDH, MISC ...).
    let known_codes = move || -> Vec<String> {
        let mut codes: Vec<String> = match &*clients.read() {
            Some(Ok(list)) => list
                .iter()
                .map(|c| c.info.code.clone())
                .filter(|c| !c.is_empty())
                .collect(),
            _ => Vec::new(),
        };
        codes.sort();
        codes.dedup();
        codes
    };

    let next = use_get_when::<NextCode>(move || {
        let p: String = prefix()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        (!p.is_empty()).then(|| client::next_code(&p))
    });
    use_effect(move || {
        if let Some(Ok(Some(n))) = &*next.read()
            && !code_touched()
        {
            code.set(n.code.clone());
        }
    });

    let submit = move |_| {
        let api = api.clone();
        let (code, name, description) = (code(), name(), description());
        let site = ProjectSite {
            category: category(),
            address: address(),
            city: city(),
            state: state(),
        };
        let (picked, typed, prefix) = (picked(), new_client(), prefix());
        if typed.trim().is_empty() && picked.parse::<NodeRef>().is_err() {
            return action.fail("Pick a contact or type a new client's name.");
        }
        if code.trim().is_empty() {
            return action.fail("Give the project a code, or a client code to number it from.");
        }
        action.run(async move {
            let client_id = if !typed.trim().is_empty() {
                let created = client::create_client(
                    &api,
                    &NewClient {
                        name: typed.trim().to_string(),
                        code: prefix,
                        ..Default::default()
                    },
                )
                .await?;
                created.id
            } else {
                picked.parse::<NodeRef>().map_err(|_| ApiError {
                    status: 0,
                    message: "Pick a contact.".into(),
                })?
            };
            let project = client::create_project(
                &api,
                &NewProject {
                    code,
                    name,
                    description,
                    client: client_id,
                    site,
                },
            )
            .await?;
            on_created.call(project.id);
            Ok(())
        });
    };

    let chosen = contact();
    rsx! {
        Pod { title: "New project",
            {action.error()}
            if fixed.is_none() {
                Fields {
                    Field { label: "Client",
                        select { value: "{picked}", onchange: move |e| picked.set(e.value()),
                            option { value: "", selected: picked().is_empty(), "Select a contact…" }
                            if let Some(Ok(list)) = &*clients.read() {
                                for c in list.iter().filter(|c| c.info.role == ContactRole::Client) {
                                    option { key: "{c.id}", value: "{c.id}", selected: picked() == c.id.to_string(),
                                        if c.info.code.is_empty() {
                                            "{c.display_name()}"
                                        } else {
                                            "{c.display_name()} · {c.info.code}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    TextInput { label: "…or a new client", value: new_client, placeholder: "Client name" }
                }
            }
            Fields {
                Field { label: "Client code", style: "max-width:140px",
                    EngineerInput { compact: true, text: prefix(), placeholder: "INDH", list: "client-codes",
                        on_text: move |t: String| prefix.set(t.to_ascii_uppercase()) }
                    datalist { id: "client-codes",
                        for c in known_codes() {
                            option { key: "{c}", value: "{c}" }
                        }
                    }
                }
                Field { label: "Project code", style: "max-width:160px",
                    EngineerInput { compact: true, class: "mono", text: code(), placeholder: "WCS251",
                        on_text: move |t: String| { code_touched.set(true); code.set(t); } }
                }
                TextInput { label: "Project title", value: name, placeholder: "Bailey Residence" }
            }
            if !code_touched() && !code().is_empty() {
                div { class: "hint", "Next free number for {prefix}. Type over it to use another code." }
            }
            Fields {
                Field { label: "Project type", style: "max-width:200px",
                    EngineerInput { compact: true, text: category(), list: "project-types", placeholder: "house",
                        on_text: { let mut category = category; move |t: String| category.set(t) } }
                    datalist { id: "project-types",
                        for t in PROJECT_CATEGORIES.iter() {
                            option { key: "{t}", value: "{t}" }
                        }
                    }
                }
                TextInput { label: "Project address", value: address, placeholder: "1038 E. Majestic Lane" }
                TextInput { label: "City / county", value: city, placeholder: "Erda" }
                Field { label: "State", style: "max-width:90px",
                    EngineerInput { compact: true, text: state(), placeholder: "UT",
                        on_text: move |t: String| state.set(t.to_ascii_uppercase()) }
                }
            }
            if let Some(info) = chosen.map(|c| c.info).filter(|i| !i.address.is_empty() || !i.city.is_empty()) {
                div { class: "hint",
                    "Building at the client's own address? "
                    Button { small: true, ghost: true,
                        onclick: {
                            let info = info.clone();
                            move |_| {
                                address.set(info.address.clone());
                                city.set(info.city.clone());
                                state.set(info.state.clone());
                            }
                        },
                        if info.address.is_empty() {
                            "Use {crate::contacts::place_of(&info)}"
                        } else {
                            "Use {info.address}, {crate::contacts::place_of(&info)}"
                        }
                    }
                }
            }
            TextArea { label: "Description", value: description }
            Commands {
                Button { primary: true, busy: action.busy(), onclick: submit, "Create project" }
            }
        }
    }
}
