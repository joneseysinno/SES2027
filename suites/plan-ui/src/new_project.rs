//! Start a project from a template: pick the template, fill in the Project
//! Master columns, pick a start date and who leads each department. One
//! click opens the project, staffs it and lays out every task with dates.

use dioxus::prelude::*;
use serde::Deserialize;
use ses_ports::{NodeRef, ProjectBasics, Role};
use ses_ui::{
    Badge, Button, Commands, EngineerInput, Field, Fields, KeyValue, Page, Pod, RequireRole,
    TextArea, TextInput, Tone, project_path, today, use_action, use_api, use_get, use_get_when,
    use_principal,
};
use suite_plan::client;
use suite_plan::dto::{Lead, NewPlannedProject, TemplateDto};
use suite_plan::schedule::{fmt_date, parse_date, schedule_template, template_span};

use crate::widgets::{DeptPill, PersonPicker, short_date};

/// The part of a project-suite contact this page needs. Written out here
/// (like `ses_ui::use_projects`) because a suite may not depend on another.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct ClientLite {
    id: NodeRef,
    name: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    contact_person: String,
    #[serde(default)]
    role: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    city: String,
    #[serde(default)]
    state: String,
}

impl ClientLite {
    fn label(&self) -> String {
        let person = self.contact_person.trim();
        let mut s = if person.is_empty() || person.eq_ignore_ascii_case(self.name.trim()) {
            self.name.clone()
        } else {
            format!("{} ({person})", self.name)
        };
        if !self.code.is_empty() {
            s.push_str(&format!(" · {}", self.code));
        }
        s
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct NextCode {
    code: String,
}

#[component]
pub fn NewPlannedProjectPage() -> Element {
    rsx! { NewProject { initial: None } }
}

#[component]
pub fn NewFromTemplatePage(template: ReadSignal<String>) -> Element {
    rsx! { NewProject { key: "{template}", initial: template().parse::<NodeRef>().ok() } }
}

#[component]
fn NewProject(initial: Option<NodeRef>) -> Element {
    let me = use_principal();
    rsx! {
        RequireRole { allowed: me.can_create_projects(), message: "Only admins and engineers start projects.",
            NewProjectForm { initial }
        }
    }
}

#[component]
fn NewProjectForm(initial: Option<NodeRef>) -> Element {
    let api = use_api();
    let me = use_principal();
    let action = use_action();
    let nav = navigator();

    let templates = use_get::<Vec<TemplateDto>>(|| client::templates(false));
    let clients = use_get::<Vec<ClientLite>>(|| "/api/project/clients".to_string());

    let mut picked_template =
        use_signal(move || initial.map(|i| i.to_string()).unwrap_or_default());
    let mut picked_client = use_signal(String::new);
    let new_client = use_signal(String::new);
    let mut prefix = use_signal(String::new);
    let mut code = use_signal(String::new);
    let mut code_touched = use_signal(|| false);
    let name = use_signal(String::new);
    let mut category = use_signal(String::new);
    let mut address = use_signal(String::new);
    let mut city = use_signal(String::new);
    let mut state = use_signal(String::new);
    let description = use_signal(String::new);
    let mut start = use_signal(today);
    // (department, person) chosen as leads.
    let mut leads = use_signal(Vec::<(String, Option<NodeRef>)>::new);

    let template = move || -> Option<TemplateDto> {
        let id = picked_template().parse::<NodeRef>().ok()?;
        match &*templates.read() {
            Some(Ok(list)) => list.iter().find(|t| t.id == id).cloned(),
            _ => None,
        }
    };
    let contact = move || -> Option<ClientLite> {
        let id = picked_client().parse::<NodeRef>().ok()?;
        match &*clients.read() {
            Some(Ok(list)) => list.iter().find(|c| c.id == id).cloned(),
            _ => None,
        }
    };

    // A template brings its project type and its departments.
    let mut last_template = use_signal(String::new);
    use_effect(move || {
        let Some(t) = template() else { return };
        if *last_template.peek() == t.id.to_string() {
            return;
        }
        last_template.set(t.id.to_string());
        if !t.body.category.is_empty() {
            category.set(t.body.category.clone());
        }
        let old = leads.peek().clone();
        let me_engineer = me.has(Role::Engineer);
        leads.set(
            t.body
                .departments()
                .into_iter()
                .map(|d| {
                    let keep = old.iter().find(|(x, _)| *x == d).and_then(|(_, p)| *p);
                    let default = (d == "Engineering" && me_engineer).then_some(me.person);
                    (d, keep.or(default))
                })
                .collect(),
        );
    });
    // A contact brings its client code.
    use_effect(move || {
        if let Some(c) = contact().filter(|c| !c.code.is_empty()) {
            prefix.set(c.code.clone());
        }
    });
    let next = use_get_when::<NextCode>(move || {
        let p: String = prefix()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        (!p.is_empty()).then(|| format!("/api/project/next-code/{p}"))
    });
    use_effect(move || {
        if let Some(Ok(Some(n))) = &*next.read()
            && !code_touched()
        {
            code.set(n.code.clone());
        }
    });

    let submit = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let typed = new_client().trim().to_string();
            let picked = picked_client().parse::<NodeRef>().ok();
            if typed.is_empty() && picked.is_none() {
                return action.fail("Pick a contact or type a new client's name.");
            }
            if code().trim().is_empty() {
                return action.fail("Give the project a code, or a client code to number it from.");
            }
            if name().trim().is_empty() {
                return action.fail("Give the project a title.");
            }
            let template_id = picked_template().parse::<NodeRef>().ok();
            let chosen: Vec<Lead> = leads()
                .into_iter()
                .filter_map(|(department, person)| person.map(|person| Lead { department, person }))
                .collect();
            let mut basics = ProjectBasics {
                code: code(),
                name: name(),
                description: description(),
                client: picked,
                category: category(),
                address: address(),
                city: city(),
                state: state(),
            };
            let start_date = start();
            let pfx = prefix();
            action.run(async move {
                if !typed.is_empty() {
                    #[derive(Deserialize)]
                    struct Made {
                        id: NodeRef,
                    }
                    let made: Made = api
                        .post(
                            "/api/project/clients",
                            &serde_json::json!({ "name": typed, "code": pfx }),
                        )
                        .await?;
                    basics.client = Some(made.id);
                }
                let plan = client::create_project(
                    &api,
                    &NewPlannedProject {
                        project: basics,
                        template: template_id,
                        start: Some(start_date),
                        leads: chosen,
                    },
                )
                .await?;
                nav.push(project_path(&plan.project.id.to_string(), "plan"));
                Ok(())
            });
        }
    };

    let chosen = template();
    let preview = chosen.as_ref().and_then(|t| {
        let s = parse_date(&start())?;
        let dates = schedule_template(&t.body, s).ok()?;
        let end = dates.values().map(|(_, d)| *d).max()?;
        Some(fmt_date(end))
    });
    let known_codes = move || -> Vec<String> {
        let mut c: Vec<String> = match &*clients.read() {
            Some(Ok(list)) => list
                .iter()
                .map(|c| c.code.clone())
                .filter(|c| !c.is_empty())
                .collect(),
            _ => Vec::new(),
        };
        c.sort();
        c.dedup();
        c
    };

    rsx! {
        Page {
            title: "New planned project",
            subtitle: "Open the job, staff it, and lay out every task from a template".to_string(),
            status: rsx! {
                if let Some(t) = &chosen {
                    Badge { text: format!("{} tasks will be created", t.body.tasks.len()), tone: Tone::Info }
                }
            },
            commands: rsx! {
                Commands {
                    Button { primary: true, icon: "check", busy: action.busy(), onclick: submit,
                        if chosen.is_some() { "Create project and plan" } else { "Create project" }
                    }
                }
            },
            notices: rsx! { {action.error()} },
            Pod { title: "1. Template",
                Fields {
                    Field { label: "Start from",
                        select { value: "{picked_template}", onchange: move |e| picked_template.set(e.value()),
                            option { value: "", selected: picked_template().is_empty(), "No template (empty plan)" }
                            if let Some(Ok(list)) = &*templates.read() {
                                for t in list.iter() {
                                    option { key: "{t.id}", value: "{t.id}", selected: picked_template() == t.id.to_string(), "{t.body.name}" }
                                }
                            }
                        }
                    }
                    Field { label: "Job starts", style: "max-width:200px",
                        EngineerInput { compact: true, kind: "date", text: start(), on_text: move |t: String| start.set(t) }
                    }
                }
                if let Some(t) = chosen.clone() {
                    KeyValue { rows: vec![
                        ("Phases".to_string(), t.body.phases.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(" → ")),
                        ("Tasks".to_string(), format!("{} tasks, about {} working days", t.body.tasks.len(), template_span(&t.body))),
                        ("Finishes about".to_string(), preview.clone().map(|d| short_date(&d)).unwrap_or_default()),
                    ] }
                }
            }
            Pod { title: "2. Project",
                Fields {
                    Field { label: "Client",
                        select { value: "{picked_client}", onchange: move |e| picked_client.set(e.value()),
                            option { value: "", selected: picked_client().is_empty(), "Select a contact…" }
                            if let Some(Ok(list)) = &*clients.read() {
                                for c in list.iter().filter(|c| c.role.is_empty() || c.role == "client") {
                                    option { key: "{c.id}", value: "{c.id}", selected: picked_client() == c.id.to_string(), "{c.label()}" }
                                }
                            }
                        }
                    }
                    TextInput { label: "…or a new client", value: new_client, placeholder: "Client name" }
                }
                Fields {
                    Field { label: "Client code", style: "max-width:140px",
                        EngineerInput { compact: true, text: prefix(), placeholder: "INDH", list: "plan-client-codes",
                            on_text: move |t: String| prefix.set(t.to_ascii_uppercase()) }
                        datalist { id: "plan-client-codes",
                            for c in known_codes() { option { key: "{c}", value: "{c}" } }
                        }
                    }
                    Field { label: "Project code", style: "max-width:160px",
                        EngineerInput { compact: true, class: "mono", text: code(), placeholder: "WCS251",
                            on_text: move |t: String| { code_touched.set(true); code.set(t); } }
                    }
                    TextInput { label: "Project title", value: name, placeholder: "Bailey Residence" }
                }
                Fields {
                    Field { label: "Project type", style: "max-width:200px",
                        EngineerInput { compact: true, text: category(), placeholder: "house", on_text: move |t: String| category.set(t) }
                    }
                    TextInput { label: "Project address", value: address, placeholder: "1038 E. Majestic Lane" }
                    TextInput { label: "City / county", value: city, placeholder: "Erda" }
                    Field { label: "State", style: "max-width:90px",
                        EngineerInput { compact: true, text: state(), placeholder: "UT", on_text: move |t: String| state.set(t.to_ascii_uppercase()) }
                    }
                }
                if let Some(c) = contact().filter(|c| !c.address.is_empty() || !c.city.is_empty()) {
                    div { class: "hint",
                        "Building at the client's address? "
                        Button { small: true, onclick: move |_| {
                                address.set(c.address.clone());
                                city.set(c.city.clone());
                                state.set(c.state.clone());
                            },
                            "Use it"
                        }
                    }
                }
                TextArea { label: "Description", value: description }
            }
            if !leads().is_empty() {
                Pod { title: "3. Department leads",
                    note: "Each department's tasks start out assigned to its lead, who joins the project team. Leave one empty to assign later.".to_string(),
                    table {
                        tbody {
                            for (i, (dept, person)) in leads().into_iter().enumerate() {
                                {
                                    let count = chosen.as_ref().map(|t| t.body.tasks.iter().filter(|x| x.department == dept).count()).unwrap_or(0);
                                    let hours: u32 = chosen.as_ref().map(|t| t.body.tasks.iter().filter(|x| x.department == dept).map(|x| x.hours).sum()).unwrap_or(0);
                                    rsx! {
                                        tr { key: "{dept}",
                                            td { style: "width:240px", DeptPill { name: dept.clone() } }
                                            td { class: "muted nowrap", "{count} tasks" if hours > 0 { " · {hours} h" } }
                                            td { style: "max-width:320px",
                                                PersonPicker { value: person, department: dept.clone(), none_label: "No lead yet",
                                                    on_pick: move |p| leads.with_mut(|l| l[i].1 = p) }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
