use dioxus::prelude::*;
use ses_ports::Principal;
use ses_ports::auth::SetPassword;
use ses_ui::{Banner, Button, Commands, Page, Pod, TextInput, Tone, use_action, use_api};

#[component]
pub fn AccountPage() -> Element {
    let api = use_api();
    let me = use_context::<Principal>();
    let action = use_action();
    let mut done = use_signal(|| false);
    let mut first = use_signal(String::new);
    let mut second = use_signal(String::new);

    let person = me.person;
    let change = move |event: FormEvent| {
        event.prevent_default();
        done.set(false);
        if first() != second() {
            return action.fail("The two passwords do not match.");
        }
        let api = api.clone();
        let password = first();
        action.run(async move {
            api.post_unit(
                &format!("/api/people/{person}/password"),
                &SetPassword { password },
            )
            .await?;
            first.set(String::new());
            second.set(String::new());
            done.set(true);
            Ok(())
        });
    };

    rsx! {
        Page {
            title: "Account",
            subtitle: format!("{} · {}", me.name, me.email),
            notices: rsx! { {action.error()} },
            crate::look::LookPod {}
            Pod { title: "Change password", style: "max-width:460px".to_string(),
                if done() {
                    Banner { tone: Tone::Ok, message: "Password changed. Your other sign-ins were ended." }
                }
                form { onsubmit: change,
                    TextInput { label: "New password (at least 10 characters)", value: first, kind: "password", autocomplete: "new-password" }
                    TextInput { label: "Repeat it", value: second, kind: "password", autocomplete: "new-password" }
                    Commands {
                        Button { primary: true, r#type: "submit".to_string(), busy: action.busy(), "Change password" }
                    }
                }
            }
        }
    }
}
