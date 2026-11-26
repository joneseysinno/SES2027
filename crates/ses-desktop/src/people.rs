use dioxus::prelude::*;
use ses_ports::auth::{NewPerson, PersonDto, SetPassword, UpdatePerson};
use ses_ports::{NodeRef, Principal, Role};
use ses_ui::{act, reload, show, show_error, use_api, Badge, PageHeader};

#[component]
pub fn PeoplePage() -> Element {
    let api = use_api();
    let me = use_context::<Principal>();
    let error = use_signal(|| None::<String>);
    let mut adding = use_signal(|| false);

    if !me.is_admin() {
        return rsx! { div { class: "banner error", "Only administrators can manage people." } };
    }

    let people = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<PersonDto>>("/api/people").await }
        })
    };

    rsx! {
        PageHeader { title: "People", subtitle: "Who can sign in, and what they can do",
            button { class: "btn primary", onclick: move |_| adding.toggle(),
                if adding() { "Cancel" } else { "Add person" }
            }
        }
        {show_error(error)}
        if adding() {
            NewPersonForm { error, on_created: move |_| { adding.set(false); reload(people); } }
        }
        div { class: "card",
            {show(people, |list| rsx! {
                table {
                    thead { tr { th { "Name" } th { "Email" } th { "Roles" } th { "Status" } th { "" } } }
                    tbody {
                        for p in list.iter() {
                            PersonRow { key: "{p.id}", person: p.clone(), is_me: p.id == me.person, error, on_change: move |_| reload(people) }
                        }
                    }
                }
            })}
        }
    }
}

#[component]
fn PersonRow(person: PersonDto, is_me: bool, error: Signal<Option<String>>, on_change: EventHandler<()>) -> Element {
    let api = use_api();
    let id = person.id;
    let mut resetting = use_signal(|| false);
    let mut password = use_signal(String::new);

    let toggle_role = {
        let api = api.clone();
        let current = person.roles.clone();
        move |role: Role, on: bool| {
            let api = api.clone();
            let mut roles = current.clone();
            roles.retain(|r| *r != role);
            if on {
                roles.push(role);
            }
            act(error, async move {
                let _: PersonDto = patch(&api, id, &UpdatePerson { roles: Some(roles), ..Default::default() }).await?;
                on_change.call(());
                Ok(())
            });
        }
    };

    let set_active = {
        let api = api.clone();
        let active = person.active;
        move |_| {
            let api = api.clone();
            act(error, async move {
                let _: PersonDto = patch(&api, id, &UpdatePerson { active: Some(!active), ..Default::default() }).await?;
                on_change.call(());
                Ok(())
            });
        }
    };

    let save_password = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let pw = password();
            act(error, async move {
                api.post_unit(&format!("/api/people/{id}/password"), &SetPassword { password: pw }).await?;
                resetting.set(false);
                password.set(String::new());
                Ok(())
            });
        }
    };

    rsx! {
        tr {
            td { "{person.name}" if is_me { " " Badge { text: "you" } } }
            td { "{person.email}" }
            td {
                div { class: "actions",
                    for role in Role::ALL {
                        label { key: "{role.label()}", class: "inline-check", style: "margin:0",
                            input {
                                r#type: "checkbox",
                                checked: person.roles.contains(&role),
                                onchange: {
                                    let toggle_role = toggle_role.clone();
                                    move |e: FormEvent| toggle_role(role, e.checked())
                                },
                            }
                            "{role.label()}"
                        }
                    }
                }
            }
            td { Badge { text: if person.active { "Active" } else { "Inactive" }, tone: if person.active { "ok" } else { "bad" } } }
            td { class: "right",
                if resetting() {
                    div { class: "actions",
                        input { r#type: "password", value: "{password}", placeholder: "New password", oninput: move |e| password.set(e.value()) }
                        button { class: "btn small primary", onclick: save_password, "Save" }
                        button { class: "btn small", onclick: move |_| resetting.set(false), "Cancel" }
                    }
                } else {
                    div { class: "actions",
                        button { class: "btn small", onclick: move |_| resetting.set(true), "Set password" }
                        if !is_me {
                            button { class: "btn small", onclick: set_active, if person.active { "Deactivate" } else { "Reactivate" } }
                        }
                    }
                }
            }
        }
    }
}

async fn patch(api: &ses_ports::client::ApiClient, id: NodeRef, body: &UpdatePerson) -> Result<PersonDto, ses_ports::client::ApiError> {
    api.patch(&format!("/api/people/{id}"), body).await
}

#[component]
fn NewPersonForm(error: Signal<Option<String>>, on_created: EventHandler<()>) -> Element {
    let api = use_api();
    let mut name = use_signal(String::new);
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut roles = use_signal(|| vec![Role::Drafter]);

    let submit = move |event: FormEvent| {
        event.prevent_default();
        let api = api.clone();
        let body = NewPerson { name: name(), email: email(), password: password(), roles: roles() };
        act(error, async move {
            let _: PersonDto = api.post("/api/people", &body).await?;
            on_created.call(());
            Ok(())
        });
    };

    rsx! {
        form { class: "card", onsubmit: submit,
            h2 { "Add a person" }
            div { class: "form-row",
                label { class: "field", span { "Name" } input { value: "{name}", oninput: move |e| name.set(e.value()) } }
                label { class: "field", span { "Email" } input { r#type: "email", value: "{email}", oninput: move |e| email.set(e.value()) } }
                label { class: "field", span { "First password" } input { r#type: "password", value: "{password}", oninput: move |e| password.set(e.value()) } }
            }
            div { class: "actions", style: "margin-bottom:12px",
                for role in Role::ALL {
                    label { key: "{role.label()}", class: "inline-check", style: "margin:0",
                        input {
                            r#type: "checkbox",
                            checked: roles().contains(&role),
                            onchange: move |e| {
                                let mut next = roles();
                                next.retain(|r| *r != role);
                                if e.checked() { next.push(role); }
                                roles.set(next);
                            },
                        }
                        "{role.label()}"
                    }
                }
            }
            button { class: "btn primary", r#type: "submit", "Create account" }
        }
    }
}
