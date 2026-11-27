//! The address book: every client, vendor and consultant, with a form to add
//! or edit one and a page per contact that lists its projects.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    Badge, Button, ClickableRow, Commands, ConfirmButton, Field, Fields, Page, Pod, Stat, Stats,
    Table, Tone, files, reload, show, use_action, use_api, use_get, use_principal,
};

use crate::projects::NewProjectForm;
use crate::sheet;
use suite_project::client;
use suite_project::contacts::{self, ContactField, ContactFields, ContactRole};
use suite_project::dto::*;

/// May this person add, change and import contacts?
pub(crate) fn can_edit_contacts(me: &ses_ports::Principal) -> bool {
    me.can_create_projects() || me.can_view_billing()
}

pub(crate) fn role_tone(role: ContactRole) -> Tone {
    match role {
        ContactRole::Client => Tone::Info,
        ContactRole::Vendor => Tone::Warn,
        ContactRole::Consultant => Tone::Ok,
        ContactRole::Other => Tone::Neutral,
    }
}

/// Does `c` match every word of the search box?
fn matches(c: &ClientDto, query: &str) -> bool {
    let hay = [
        &c.info.name,
        &c.info.contact_person,
        &c.info.code,
        &c.info.email,
        &c.info.email2,
        &c.info.phone,
        &c.info.cell,
        &c.info.city,
        &c.info.state,
        &c.info.notes,
    ]
    .iter()
    .map(|s| s.to_lowercase())
    .collect::<Vec<_>>()
    .join(" ");
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| hay.contains(word))
}

/// `Wagstaff Crane Service` -> `WCS`; one word -> its first four letters.
pub(crate) fn suggest_code(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .filter(|w| {
            !matches!(
                w.to_ascii_lowercase().as_str(),
                "llc" | "inc" | "co" | "the" | "and" | "of" | "corp" | "ltd"
            )
        })
        .collect();
    let code = match words.len() {
        0 => String::new(),
        1 => words[0].chars().take(4).collect(),
        _ => words
            .iter()
            .take(4)
            .filter_map(|w| w.chars().next())
            .collect(),
    };
    contacts::tidy_code(&code)
}

#[component]
pub fn ContactsPage() -> Element {
    let me = use_principal();
    let editable = can_edit_contacts(&me);
    let nav = navigator();
    let list = use_get::<Vec<ClientDto>>(client::clients);
    let mut query = use_signal(String::new);
    let mut role = use_signal(|| None::<ContactRole>);
    let mut adding = use_signal(|| false);
    let export = use_action();

    rsx! {
        Page {
            title: "Contacts",
            subtitle: "Clients, vendors and consultants. A project's client comes from here.".to_string(),
            commands: rsx! {
                Commands {
                    if editable {
                        Button { primary: true, onclick: move |_| adding.toggle(),
                            if adding() { "Cancel" } else { "New contact" }
                        }
                        Button { onclick: move |_| { nav.push("/contacts/import"); },
                            "Import from Excel"
                        }
                    }
                    Button { ghost: true, busy: export.busy(),
                        onclick: move |_| {
                            if let Some(Ok(all)) = &*list.read() {
                                let csv = sheet::contacts_csv(all.iter().map(|c| &c.info));
                                if let Err(e) = files::save_and_open("SES Contacts", "contacts.csv", csv.as_bytes()) {
                                    export.fail(e);
                                }
                            }
                        },
                        "Export CSV"
                    }
                }
            },
            notices: rsx! { {export.error()} },
            if adding() {
                Pod { title: "New contact",
                    ContactForm {
                        initial: ContactFields::default(),
                        on_saved: move |c: ClientDto| {
                            adding.set(false);
                            reload(list);
                            nav.push(format!("/contacts/{}", c.id));
                        },
                    }
                }
            }
            {show(list, |all| {
                let q = query();
                let picked = role();
                let shown: Vec<&ClientDto> = all
                    .iter()
                    .filter(|c| picked.is_none_or(|r| c.info.role == r))
                    .filter(|c| q.trim().is_empty() || matches(c, &q))
                    .collect();
                let no_email = all.iter().filter(|c| c.info.email.is_empty()).count();
                let count = |r: ContactRole| all.iter().filter(|c| c.info.role == r).count();
                rsx! {
                    Stats {
                        Stat { label: "Contacts", value: all.len().to_string() }
                        Stat { label: "Clients", value: count(ContactRole::Client).to_string() }
                        Stat { label: "Vendors", value: count(ContactRole::Vendor).to_string() }
                        Stat { label: "No email yet", value: no_email.to_string() }
                    }
                    Pod {
                        div { class: "contact-filters",
                            input { class: "search", r#type: "search",
                                placeholder: "Search name, person, code, email, phone, city…",
                                value: "{query}", oninput: move |e| query.set(e.value()) }
                            div { class: "chips",
                                button { class: if picked.is_none() { "chip active" } else { "chip" },
                                    onclick: move |_| role.set(None), "All" }
                                for r in ContactRole::ALL {
                                    button { key: "{r.id()}",
                                        class: if picked == Some(r) { "chip active" } else { "chip" },
                                        onclick: move |_| role.set(Some(r)),
                                        "{r.label()}"
                                    }
                                }
                            }
                        }
                        Table {
                            empty: shown.is_empty(),
                            empty_message: if all.is_empty() {
                                "No contacts yet. Add one, or import your contact list from Excel.".to_string()
                            } else {
                                "No contact matches that search.".to_string()
                            },
                            head: rsx! {
                                tr {
                                    th { "Name" } th { "Contact" } th { "Code" } th { "Phone" }
                                    th { "Email" } th { "City" } th { "Projects" }
                                }
                            },
                            body: rsx! {
                                for c in shown.iter() {
                                    ClickableRow { key: "{c.id}", to: format!("/contacts/{}", c.id),
                                        td {
                                            "{c.info.name} "
                                            if c.info.role != ContactRole::Client {
                                                Badge { text: c.info.role.label(), tone: role_tone(c.info.role) }
                                            }
                                        }
                                        td { "{c.info.contact_person}" }
                                        td { class: "mono", "{c.info.code}" }
                                        td { class: "nowrap", "{phone_of(&c.info)}" }
                                        td { "{c.info.email}" }
                                        td { "{place_of(&c.info)}" }
                                        td { class: "num", "{c.projects}" }
                                    }
                                }
                            },
                            total: if shown.len() != all.len() {
                                Some(format!("Showing {} of {}", shown.len(), all.len()))
                            } else {
                                None
                            },
                        }
                    }
                }
            })}
        }
    }
}

pub(crate) fn phone_of(c: &ContactFields) -> String {
    if c.phone.is_empty() {
        c.cell.clone()
    } else {
        c.phone.clone()
    }
}

pub(crate) fn place_of(c: &ContactFields) -> String {
    match (c.city.is_empty(), c.state.is_empty()) {
        (false, false) => format!("{}, {}", c.city, c.state),
        (false, true) => c.city.clone(),
        (true, false) => c.state.clone(),
        (true, true) => String::new(),
    }
}

/// One contact: edit it, see its projects, start a new one for it.
#[component]
pub fn ContactPage(id: ReadSignal<String>) -> Element {
    let me = use_principal();
    let editable = can_edit_contacts(&me);
    let api = use_api();
    let nav = navigator();
    let action = use_action();
    let contact = use_get::<ClientDto>(move || client::contact(id()));
    let projects = use_get::<Vec<ProjectDto>>(client::projects);
    let mut starting = use_signal(|| false);

    rsx! {
        {show(contact, |c| {
            let c = c.clone();
            let cid = c.id;
            let api = api.clone();
            rsx! {
                Page {
                    title: c.info.name.clone(),
                    subtitle: if c.info.contact_person.is_empty() {
                        None
                    } else {
                        Some(format!("Contact: {}", c.info.contact_person))
                    },
                    status: rsx! { Badge { text: c.info.role.label(), tone: role_tone(c.info.role) } },
                    commands: rsx! {
                        Commands {
                            if me.can_create_projects() {
                                Button { primary: true, onclick: move |_| starting.toggle(),
                                    if starting() { "Cancel" } else { "Start a project" }
                                }
                            }
                            Button { ghost: true, onclick: move |_| { nav.push("/contacts"); }, "All contacts" }
                        }
                    },
                    notices: rsx! { {action.error()} },
                    if starting() {
                        NewProjectForm {
                            client: Some(cid),
                            on_created: move |pid: NodeRef| {
                                nav.push(ses_ui::project_path(&pid.to_string(), ""));
                            },
                        }
                    }
                    Pod { title: "Projects",
                        {show(projects, |all| {
                            let mine: Vec<&ProjectDto> = all.iter().filter(|p| p.client == cid).collect();
                            rsx! {
                                Table {
                                    empty: mine.is_empty(),
                                    empty_message: "No projects for this contact yet.".to_string(),
                                    head: rsx! { tr { th { "Code" } th { "Name" } th { "Type" } th { "Where" } th { "Status" } } },
                                    body: rsx! {
                                        for p in mine {
                                            ClickableRow { key: "{p.id}", to: ses_ui::project_path(&p.id.to_string(), ""),
                                                td { class: "mono", "{p.code}" }
                                                td { "{p.name}" }
                                                td { "{p.site.category}" }
                                                td { "{p.site.one_line()}" }
                                                td { {crate::status_badge(p.status)} }
                                            }
                                        }
                                    },
                                }
                            }
                        })}
                    }
                    if editable {
                        Pod { title: "Details",
                            ContactForm {
                                key: "{cid}",
                                id: Some(cid),
                                initial: c.info.clone(),
                                on_saved: move |_| reload(contact),
                            }
                            if c.projects == 0 {
                                Commands {
                                    ConfirmButton {
                                        label: "Remove contact",
                                        confirm_label: "Remove",
                                        prompt: "Remove this contact for good?".to_string(),
                                        danger: true,
                                        small: true,
                                        busy: action.busy(),
                                        on_confirm: move |_| {
                                            let api = api.clone();
                                            action.run(async move {
                                                client::delete_client(&api, cid).await?;
                                                nav.push("/contacts");
                                                Ok(())
                                            });
                                        },
                                    }
                                }
                            }
                        }
                    } else {
                        Pod { title: "Details",
                            ses_ui::KeyValue { rows: ContactField::ALL
                                .iter()
                                .map(|f| (f.label().to_string(), f.get(&c.info)))
                                .filter(|(_, v)| !v.is_empty())
                                .collect::<Vec<_>>() }
                        }
                    }
                }
            }
        })}
    }
}

/// One text box bound to one field of the form's contact.
#[component]
fn ContactInput(
    form: Signal<ContactFields>,
    field: ContactField,
    placeholder: Option<String>,
    #[props(default = "text".to_string())] kind: String,
    style: Option<String>,
) -> Element {
    let mut form = form;
    let value = field.get(&form.read());
    rsx! {
        Field { label: field.label().to_string(), style,
            input { r#type: "{kind}", value: "{value}", placeholder,
                oninput: move |e| field.set(&mut form.write(), &e.value()) }
        }
    }
}

/// Add (`id: None`) or edit a contact.
#[component]
pub fn ContactForm(
    initial: ContactFields,
    #[props(default)] id: Option<NodeRef>,
    on_saved: EventHandler<ClientDto>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let mut form = use_signal(|| initial.clone());
    let mut saved = use_signal(|| false);

    let current = form();
    let suggestion = suggest_code(&current.name);
    let offer_code = current.code.is_empty() && !suggestion.is_empty();

    let submit = move |_| {
        let api = api.clone();
        let body = form();
        if body.name.trim().is_empty() {
            return action.fail("A contact needs a name.");
        }
        action.run(async move {
            let out = match id {
                Some(id) => client::update_client(&api, id, &body).await?,
                None => client::create_client(&api, &body).await?,
            };
            // Show what the server tidied (phone format, code case ...).
            form.set(out.info.clone());
            saved.set(true);
            on_saved.call(out);
            Ok(())
        });
    };

    rsx! {
        {action.error()}
        if saved() && id.is_some() {
            ses_ui::Banner { tone: Tone::Ok, message: "Saved." }
        }
        Fields {
            ContactInput { form, field: ContactField::Name, placeholder: "Business, or the person's name" }
            ContactInput { form, field: ContactField::ContactPerson, placeholder: "Who you talk to" }
            Field { label: "Type",
                select {
                    value: "{current.role.id()}",
                    onchange: move |e| {
                        if let Some(r) = ContactRole::ALL.into_iter().find(|r| r.id() == e.value()) {
                            form.write().role = r;
                        }
                    },
                    for r in ContactRole::ALL {
                        option { key: "{r.id()}", value: "{r.id()}", selected: r == current.role, "{r.label()}" }
                    }
                }
            }
            ContactInput { form, field: ContactField::Code, placeholder: "WCS", style: "max-width:130px" }
        }
        if offer_code {
            div { class: "hint",
                "Client code starts this contact's project numbers ({suggestion}101, {suggestion}102 …). "
                Button { small: true, ghost: true,
                    onclick: move |_| {
                        let code = suggest_code(&form.peek().name);
                        form.write().code = code;
                    },
                    "Use {suggestion}"
                }
                " Homeowners usually share a code such as INDH."
            }
        }
        Fields {
            ContactInput { form, field: ContactField::Phone, placeholder: "801-555-1234", kind: "tel" }
            ContactInput { form, field: ContactField::Cell, kind: "tel" }
            ContactInput { form, field: ContactField::Email, kind: "email" }
            ContactInput { form, field: ContactField::Email2, kind: "email" }
        }
        Fields {
            ContactInput { form, field: ContactField::Address }
            ContactInput { form, field: ContactField::City }
            ContactInput { form, field: ContactField::State, style: "max-width:90px" }
            ContactInput { form, field: ContactField::Zip, style: "max-width:110px" }
        }
        Field { label: "Notes",
            textarea { value: "{current.notes}", oninput: move |e| form.write().notes = e.value() }
        }
        Commands {
            Button { primary: true, busy: action.busy(), onclick: submit,
                if id.is_some() { "Save changes" } else { "Add contact" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::suggest_code;

    #[test]
    fn suggests_codes_like_project_master() {
        assert_eq!(suggest_code("Wagstaff Crane Service"), "WCS");
        assert_eq!(suggest_code("J&B Construction"), "JBC");
        assert_eq!(suggest_code("Heritage Homes, LLC"), "HH");
        assert_eq!(suggest_code("Kr8tions Inc"), "KR8T");
        assert_eq!(suggest_code(""), "");
    }
}
