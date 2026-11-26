//! A living style guide: every shared component in its common states. The
//! desktop mounts it at `/dev/ui` (linked from the sidebar in debug builds),
//! so a CSS change can be checked on one page.

use dioxus::prelude::*;

use crate::*;

#[component]
pub fn UiGallery() -> Element {
    let text = use_signal(|| "Sample".to_string());
    let number = use_signal(|| "125.50".to_string());
    let date = use_signal(today);
    let checked = use_signal(|| true);
    let tones = [Tone::Neutral, Tone::Ok, Tone::Info, Tone::Warn, Tone::Bad];

    rsx! {
        PageHeader { title: "UI gallery", subtitle: "Every shared ses-ui component",
            button { class: "btn", "Button" }
            button { class: "btn primary", "Primary" }
        }
        for tone in tones {
            if tone != Tone::Neutral {
                Banner { key: "{tone:?}", tone, message: format!("A {tone:?} banner") }
            }
        }
        div { class: "cols",
            Card { title: "Badges and buttons", note: "Tones come from the Tone enum.",
                div { class: "actions",
                    for tone in tones {
                        Badge { key: "{tone:?}", text: format!("{tone:?}"), tone }
                    }
                }
                div { class: "actions", style: "margin-top:12px",
                    button { class: "btn small", "Small" }
                    button { class: "btn danger", "Danger" }
                    button { class: "btn", disabled: true, "Disabled" }
                    ConfirmButton { label: "Discard", confirm_label: "Yes, discard", prompt: "Sure?", danger: true, small: true, on_confirm: |_| {} }
                    InputButton { label: "Reject…", confirm_label: "Reject", placeholder: "Reason", danger: true, small: true, on_submit: |_| {} }
                }
            }
            Card { title: "Fields",
                div { class: "form-row",
                    TextInput { label: "Text", value: text }
                    NumberField { label: "Number", value: number }
                    TextInput { label: "Date", value: date, kind: "date" }
                }
                Checkbox { label: "Checkbox", checked }
            }
        }
        Stats {
            Stat { label: "Total", value: fmt_money(rust_decimal::Decimal::new(123_450, 2)) }
            Stat { label: "Hours", value: hours_minutes(90) }
            Stat { label: "Small value", value: "2026-11-26 / 2026-12-26", small: true }
        }
        div { class: "cols",
            Card { title: "Key and value",
                KeyValue { rows: vec![("Contact area".into(), "36.0 sf".into()), ("Total load".into(), "60.0 kips".into())] }
            }
            Card { title: "Table",
                table {
                    thead { tr { th { "Project" } th { class: "num", "Hours" } } }
                    tbody {
                        tr { td { ProjectLabel { code: "2027-014", name: "Crane pad, Plant 3" } } td { class: "num", "1:30" } }
                    }
                }
                TotalLine { text: "Total 1:30 h" }
                EmptyState { message: "An empty list looks like this." }
            }
        }
    }
}
