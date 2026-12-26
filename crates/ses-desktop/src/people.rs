use dioxus::prelude::*;
use ses_ports::auth::{NewPerson, PersonDto, SetPassword, UpdatePerson};
use ses_ports::{NodeRef, Principal, Role};
use ses_ui::{
    Action, Badge, Button, Commands, Fields, InputButton, Page, Pod, RequireRole, Table,
    TextInput, Tone, reload, show, use_action, use_api, use_directory, use_get,
};

#[component]
pub fn PeoplePage() -> Element {
    let me = use_context::<Principal>();
    rsx! {
        RequireRole { allowed: me.is_admin(), message: "Only administrators can manage people.",
            PeopleList {}
        }
    }
}

#[component]
fn PeopleList() -> Element {
    let me = use_context::<Principal>();
    let action = use_action();
    let mut adding = use_signal(|| false);
    let people = use_get::<Vec<PersonDto>>(|| "/api/people".to_string());
    // The app-wide directory labels people on every other screen; refresh it
    // too when someone is added or changed here.
    let directory = use_directory();
    let refresh = move || {
        reload(people);
        reload(directory);
    };

    rsx! {
        Page {
            title: "People",
            subtitle: "Who can sign in, and what they can do".to_string(),
            commands: rsx! {
                Commands {
                    Button { primary: true, icon: if adding() { "close" } else { "plus" }, onclick: move |_| adding.toggle(),
                        if adding() { "Cancel" } else { "Add person" }
                    }
                }
            },
            notices: rsx! { {action.error()} },
            if adding() {
                NewPersonForm { action, on_created: move |_| { adding.set(false); refresh(); } }
            }
            Pod {
                {show(people, |list| rsx! {
                    Table {
                        empty: list.is_empty(),
                        empty_message: "No people yet.".to_string(),
                        head: rsx! {
                            tr { th { "Name" } th { "Email" } th { "Roles" } th { "Status" } th { "" } }
                        },
                        body: rsx! {
                            for p in list.iter() {
                                PersonRow { key: "{p.id}", person: p.clone(), is_me: p.id == me.person, action, on_change: move |_| refresh() }
                            }
                        },
                    }
                })}
            }
        }
    }
}

#[component]
fn PersonRow(
    person: PersonDto,
    is_me: bool,
    action: Action,
    on_change: EventHandler<()>,
) -> Element {
    let api = use_api();
    let id = person.id;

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
            action.run(async move {
                let _: PersonDto = patch(
                    &api,
                    id,
                    &UpdatePerson {
                        roles: Some(roles),
                        ..Default::default()
                    },
                )
                .await?;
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
            action.run(async move {
                let _: PersonDto = patch(
                    &api,
                    id,
                    &UpdatePerson {
                        active: Some(!active),
                        ..Default::default()
                    },
                )
                .await?;
                on_change.call(());
                Ok(())
            });
        }
    };

    let save_password = {
        let api = api.clone();
        move |password: String| {
            let api = api.clone();
            action.run(async move {
                api.post_unit(
                    &format!("/api/people/{id}/password"),
                    &SetPassword { password },
                )
                .await?;
                Ok(())
            });
        }
    };

    rsx! {
        tr {
            td { "{person.name}" if is_me { " " Badge { text: "you" } } }
            td { "{person.email}" }
            td {
                Commands {
                    for role in Role::ALL {
                        label { key: "{role.label()}", class: "inline-check",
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
            td {
                if person.active {
                    Badge { text: "Active", tone: Tone::Ok }
                } else {
                    Badge { text: "Inactive", tone: Tone::Bad }
                }
            }
            td { class: "right",
                Commands {
                    InputButton {
                        label: "Set password",
                        confirm_label: "Save",
                        placeholder: "New password",
                        input_type: "password",
                        small: true,
                        busy: action.busy(),
                        on_submit: save_password,
                    }
                    if !is_me {
                        Button { small: true, busy: action.busy(), onclick: set_active,
                            if person.active { "Deactivate" } else { "Reactivate" }
                        }
                    }
                }
            }
        }
    }
}

async fn patch(
    api: &ses_ports::client::ApiClient,
    id: NodeRef,
    body: &UpdatePerson,
) -> Result<PersonDto, ses_ports::client::ApiError> {
    api.patch(&format!("/api/people/{id}"), body).await
}

#[component]
fn NewPersonForm(action: Action, on_created: EventHandler<()>) -> Element {
    let api = use_api();
    let name = use_signal(String::new);
    let email = use_signal(String::new);
    let password = use_signal(String::new);
    let mut roles = use_signal(|| vec![Role::Drafter]);

    let submit = move |event: FormEvent| {
        event.prevent_default();
        let api = api.clone();
        let body = NewPerson {
            name: name(),
            email: email(),
            password: password(),
            roles: roles(),
        };
        action.run(async move {
            let _: PersonDto = api.post("/api/people", &body).await?;
            on_created.call(());
            Ok(())
        });
    };

    rsx! {
        form { onsubmit: submit,
            Pod { title: "Add a person",
                Fields {
                    TextInput { label: "Name", value: name }
                    TextInput { label: "Email", value: email, kind: "email" }
                    TextInput { label: "First password", value: password, kind: "password" }
                }
                Commands {
                    for role in Role::ALL {
                        label { key: "{role.label()}", class: "inline-check",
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
                Commands {
                    Button { primary: true, r#type: "submit".to_string(), busy: action.busy(), "Create account" }
                }
            }
        }
    }
}
