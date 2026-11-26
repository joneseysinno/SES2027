use dioxus::prelude::*;
use ses_ports::auth::PersonDto;
use ses_ports::NodeRef;
use ses_ui::{act, person_name, use_api, Badge};

use crate::dto::*;

const BASE: &str = "/api/project";

type Directory = Resource<Result<Vec<PersonDto>, ses_ui::ApiError>>;

#[component]
pub(super) fn MembersCard(
    detail: ProjectDetail,
    directory: Directory,
    error: Signal<Option<String>>,
    on_change: EventHandler<()>,
) -> Element {
    let api = use_api();
    let mut pick = use_signal(String::new);
    let mut as_manager = use_signal(|| false);
    let project = detail.project.id;
    let can_manage = detail.can_manage;
    let member_ids: Vec<NodeRef> = detail.members.iter().map(|m| m.person).collect();

    let add = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let Ok(person) = pick().parse::<NodeRef>() else {
                return;
            };
            let manager = as_manager();
            act(error, async move {
                let _: Vec<MemberDto> = api
                    .post(
                        &format!("{BASE}/projects/{project}/members"),
                        &NewMember { person, manager },
                    )
                    .await?;
                pick.set(String::new());
                on_change.call(());
                Ok(())
            });
        }
    };

    rsx! {
        div { class: "card",
            h2 { "Team" }
            table {
                tbody {
                    for m in detail.members.iter() {
                        {
                            let person = m.person;
                            rsx! {
                                tr { key: "{m.person}",
                                    td { "{person_name(&directory, &m.person)}" }
                                    td { if m.manager { Badge { text: "Manager", tone: "info" } } }
                                    td { class: "right",
                                        if can_manage {
                                            button { class: "btn small danger",
                                                onclick: {
                                                    let api = api.clone();
                                                    move |_| {
                                                        let api = api.clone();
                                                        act(error, async move {
                                                            api.delete(&format!("{BASE}/projects/{project}/members/{person}")).await?;
                                                            on_change.call(());
                                                            Ok(())
                                                        });
                                                    }
                                                },
                                                "Remove"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if can_manage {
                div { class: "actions", style: "margin-top:10px",
                    select { value: "{pick}", onchange: move |e| pick.set(e.value()),
                        option { value: "", "Add a person…" }
                        if let Some(Ok(people)) = &*directory.read() {
                            for p in people.iter().filter(|p| p.active && !member_ids.contains(&p.id)) {
                                option { key: "{p.id}", value: "{p.id}", "{p.name}" }
                            }
                        }
                    }
                    label { class: "inline-check", style: "margin:0",
                        input { r#type: "checkbox", checked: as_manager(), onchange: move |e| as_manager.set(e.checked()) }
                        "Manager"
                    }
                    button { class: "btn", onclick: add, "Add" }
                }
            }
        }
    }
}
