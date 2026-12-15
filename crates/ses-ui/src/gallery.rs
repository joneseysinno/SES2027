//! A living style guide: every shared component in its common states. The
//! desktop mounts it at `/dev/ui` (linked from the sidebar in debug builds),
//! so a CSS change can be checked on one page.

use dioxus::prelude::*;

use crate::*;

#[component]
pub fn UiGallery() -> Element {
    let mut text = use_signal(|| "Sample".to_string());
    let number = use_signal(|| "125.50".to_string());
    let date = use_signal(today);
    let checked = use_signal(|| true);
    let mut eng = use_signal(|| Some(12.5_f64));
    let mut load = use_signal(|| Some(180.0_f64));
    let mut exposure = use_signal(|| "C".to_string());
    let tones = [Tone::Neutral, Tone::Ok, Tone::Info, Tone::Warn, Tone::Bad];

    rsx! {
        Suite {
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Pages",
                        RibbonLink { to: "/dev/ui", label: "Gallery", active: true }
                        RibbonLink { to: "/account", label: "Account", active: false }
                    }
                    RibbonGroup { label: "Other",
                        RibbonLink { to: "/people", label: "People", active: false }
                    }
                    RibbonMenu {
                        label: "Gravity".to_string(),
                        icon: "gravity".to_string(),
                        active: true,
                        RibbonMenuItem { label: "Wood beam / header".to_string(), active: true, onclick: |_| {} }
                        RibbonMenuItem { label: "Concrete beam".to_string(), onclick: |_| {} }
                    }
                }
            },
            Stage {
                Page {
                    leading: rsx! {
                        crate::EngineerInput {
                            compact: true,
                            class: "page-header-title",
                            text: text(),
                            placeholder: "Page title",
                            on_text: move |t: String| text.set(t),
                        }
                    },
                    center: rsx! {
                        div { class: "ratio-chip",
                            span { class: "label", "Moment" }
                            span { class: "value", "72%" }
                        }
                        div { class: "ratio-chip bad",
                            span { class: "label", "Shear" }
                            span { class: "value", "108%" }
                        }
                    },
                    commands: rsx! {
                        Commands {
                            Button { "Duplicate" }
                            Button { danger: true, "Delete" }
                            span { class: "save-status", "Saved" }
                        }
                    },
                    notices: rsx! {
                        for tone in tones {
                            if tone != Tone::Neutral {
                                Banner { key: "{tone:?}", tone, message: format!("A {tone:?} banner") }
                            }
                        }
                    },
                    Row {
                        Pod { title: "Badges and buttons", note: "Tones come from the Tone enum.",
                            Commands {
                                for tone in tones {
                                    Badge { key: "{tone:?}", text: format!("{tone:?}"), tone }
                                }
                            }
                            Commands {
                                Button { small: true, "Small" }
                                Button { danger: true, "Danger" }
                                Button { disabled: true, "Disabled" }
                                ConfirmButton { label: "Discard", confirm_label: "Yes, discard", prompt: "Sure?", danger: true, small: true, on_confirm: |_| {} }
                                InputButton { label: "Reject…", confirm_label: "Reject", placeholder: "Reason", danger: true, small: true, on_submit: |_| {} }
                            }
                        }
                        Pod { title: "Fields",
                            Fields {
                                TextInput { label: "Text", value: text }
                                NumberField { label: "Number", value: number }
                                TextInput { label: "Date", value: date, kind: "date" }
                            }
                            Checkbox { label: "Checkbox", checked }
                            EngineerInput {
                                label: "Stem height",
                                unit: "ft",
                                value: eng(),
                                summary: "Height of the stem from the top of footing to the top of wall. Try 10'+6\".",
                                restrictions: "Must be a finite number greater than zero.",
                                refs: vec![Citation::new("ACI 318-19", "13.3", "Wall design")],
                                on_value: move |v| eng.set(v),
                            }
                            EngineerInput {
                                label: "Line load",
                                unit: "plf",
                                value: load(),
                                summary: "Try 12ft*15psf — length times pressure evaluates to plf.",
                                restrictions: "Finite number in plf.",
                                on_value: move |v| load.set(v),
                            }
                            EngineerInput {
                                label: "Exposure category",
                                choice: Some(exposure()),
                                choices: vec![
                                    Choice::new("B", "B").about("Urban, suburban and wooded terrain."),
                                    Choice::new("C", "C").about("Open terrain with scattered obstructions."),
                                    Choice::new("D", "D").about("Flat, unobstructed areas and water."),
                                ],
                                summary: "A dropdown is an EngineerInput too: what each option means is in the info part.",
                                on_choice: move |v: String| exposure.set(v),
                            }
                            EngineerOutput {
                                label: "Maximum moment",
                                unit: "lb-ft/ft",
                                value: 1840.0,
                                summary: "Service maximum span moment from the designed wall.",
                            }
                        }
                    }
                    Stats {
                        Stat { label: "Total", value: fmt_money(rust_decimal::Decimal::new(123_450, 2)) }
                        Stat { label: "Hours", value: hours_minutes(90) }
                        Stat { label: "Small value", value: "2026-11-26 / 2026-12-26", small: true }
                    }
                    Row {
                        Pod { title: "Key and value",
                            KeyValue { rows: vec![("Contact area".into(), "36.0 sf".into()), ("Total load".into(), "60.0 kips".into())] }
                        }
                        Pod { title: "Table",
                            Table {
                                head: rsx! { tr { th { "Project" } th { class: "num", "Hours" } } },
                                body: rsx! {
                                    tr {
                                        td { ProjectLabel { code: "2027-014", name: "Crane pad, Plant 3" } }
                                        td { class: "num", "1:30" }
                                    }
                                },
                                total: "Total 1:30 h".to_string(),
                            }
                            EmptyState { message: "An empty list looks like this." }
                        }
                    }
                }
                Page {
                    title: "Results",
                    subtitle: "Header stays put; the body scrolls",
                    center: rsx! {
                        div { class: "view-tabs",
                            button { class: "on", "One-page summary" }
                            button { "Detail summary" }
                            button { "Detail results" }
                        }
                    },
                    commands: rsx! {
                        Commands { Button { primary: true, "Print PDF" } }
                    },
                    Pod { title: "Result",
                        EmptyState { message: "A second page in the stage." }
                    }
                    for i in 1..=8 {
                        Pod { key: "{i}", title: "Pod {i}",
                            p { class: "muted", "Scroll the page body; the header stays fixed." }
                        }
                    }
                }
            }
        }
    }
}
