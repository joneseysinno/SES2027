//! Verify the picked thing (ADR 0180). The 3D window is where an engineer
//! says a member or an assembly is right; its analysis sheets start from
//! there, and the size they settle on is what every drawing shows.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{use_action, use_api, use_principal};
use suite_draft::client;
use suite_draft::dto::{DrawnThingDto, ResizeThing, SizedDto, VerifiedDto, VerifyRequest};
use suite_draft::scan::PieceSizes;

/// What a sheet says of the thing, in a line.
pub fn says(c: &SizedDto) -> String {
    if let Some(why) = &c.not_ready {
        return why.clone();
    }
    let size = c.size.as_deref().unwrap_or("no size yet");
    let used = c.ratio.map(|r| format!(", {:.0}% used", r * 100.0)).unwrap_or_default();
    let works = if c.passes == Some(true) { "" } else { " · does not work" };
    let old = if c.stale { " · out of date" } else { "" };
    format!("{size}{used}{works}{old}")
}

/// Whether the panel already says `note` in one of its sheets' own lines.
fn shown(note: &str, v: Option<&VerifiedDto>) -> bool {
    v.is_some_and(|v| v.sheets.iter().any(|s| note.starts_with(&format!("\"{}\"", s.title))))
}

#[component]
pub fn VerifyPanel(project: String, thing: DrawnThingDto, revision: u64, on_changed: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let engineer = use_principal().can_run_analysis();
    let mut said = use_signal(Vec::<String>::new);
    let mut offered = use_signal(|| None::<(String, PieceSizes)>);
    let pid = project.parse::<NodeRef>().ok();
    let verify = {
        let (api, id) = (api.clone(), thing.id.clone());
        move |on: bool| {
            let Some(pid) = pid else { return };
            let (api, id) = (api.clone(), id.clone());
            action.run(async move {
                let d = client::verify_thing(&api, pid, &id, &VerifyRequest { revision, on }).await?;
                said.set(d.notes);
                offered.set(None);
                on_changed.call(());
                Ok(())
            });
        }
    };
    let ask = {
        let api = api.clone();
        move |id: String| {
            let Some(pid) = pid else { return };
            let api = api.clone();
            action.run(async move {
                let s = client::thing_sizes(&api, pid, &id).await?;
                offered.set(Some((id, s)));
                Ok(())
            });
        }
    };
    let resize = move |id: String, size: Option<String>| {
        let Some(pid) = pid else { return };
        let api = api.clone();
        action.run(async move {
            client::resize_thing(&api, pid, &id, &ResizeThing { size }).await?;
            offered.set(Some((id.clone(), client::thing_sizes(&api, pid, &id).await?)));
            on_changed.call(());
            Ok(())
        });
    };
    let v = thing.verified.clone();
    let again = v.as_ref().and_then(|v| v.again.clone());
    rsx! {
        div { class: "dw3-part",
            div { class: "dw3-head",
                strong { if v.is_some() { "Verified" } else { "Not verified" } }
                if let Some(v) = &v {
                    span { class: "dw3-note", "by {v.by}" }
                }
            }
            if let Some(why) = &again {
                div { class: "dw3-flag", "{why}" }
            }
            if engineer {
                div { class: "dw3-pick",
                    if v.is_none() || again.is_some() {
                        button { class: "dw-chip", disabled: action.busy(),
                            title: "It is right as drawn: put it in its system, start or link its analysis sheet, and draw it at the size that sheet settles on",
                            onclick: { let verify = verify.clone(); move |_| verify(true) },
                            if v.is_some() { "Verify again" } else { "Verify" }
                        }
                    }
                    if v.is_some() {
                        button { class: "dw-chip", disabled: action.busy(),
                            title: "It keeps its sheets, but no drawing takes its size from them",
                            onclick: { let verify = verify.clone(); move |_| verify(false) },
                            "Take it back"
                        }
                    }
                }
            } else if v.is_none() {
                div { class: "dw3-note", "An engineer verifies it here; then its sheet sizes it." }
            }
            for (k, s) in v.iter().flat_map(|v| v.sheets.clone()).enumerate() {
                {
                    let target = s.opening.clone().unwrap_or_else(|| thing.id.clone());
                    let open = offered().filter(|(id, _)| *id == target).map(|(_, s)| s);
                    let (ask, resize) = (ask.clone(), resize.clone());
                    rsx! {
                        div { key: "{k}", title: "{s.title}",
                            div { "{s.title}" }
                            div { class: if s.not_ready.is_some() || s.passes != Some(true) || s.stale { "dw3-flag" } else { "dw3-note" }, {says(&s)} }
                            if engineer && s.not_ready.is_none() && open.is_none() {
                                button { class: "dw-chip", disabled: action.busy(),
                                    onclick: { let target = target.clone(); move |_| ask(target.clone()) },
                                    "Change size"
                                }
                            }
                        }
                        if let Some(o) = open {
                            div { class: "dw3-note",
                                if o.pieces > 1 { "This sheet sizes {o.pieces} members: all of them change. " }
                                if o.follows == Some(true) { "It takes the lightest that works until you pick one." }
                            }
                            div { class: "dw3-pick",
                                if o.follows == Some(false) {
                                    button { class: "dw-chip", disabled: action.busy(),
                                        onclick: { let (resize, target) = (resize.clone(), target.clone()); move |_| resize(target.clone(), None) },
                                        "Lightest that works"
                                    }
                                }
                                for c in o.sizes.iter().filter(|c| c.works || c.size == o.now) {
                                    button { key: "{c.size}", class: if c.size == o.now { "dw-chip on" } else { "dw-chip" }, disabled: action.busy(),
                                        title: "{c.governs} governs, {c.ratio:.2}",
                                        onclick: { let (resize, target, size) = (resize.clone(), target.clone(), c.size.clone()); move |_| resize(target.clone(), Some(size.clone())) },
                                        "{c.size}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            for (k, n) in said().iter().filter(|n| !shown(n, v.as_ref())).enumerate() {
                div { key: "n{k}", class: "dw3-note", "{n}" }
            }
            {action.error()}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_with_no_loads_says_so_before_any_size() {
        let mut c = SizedDto {
            sheet: NodeRef::new(1, 1),
            title: "Beam B1".into(),
            size: Some("(2) 2x10".into()),
            ratio: Some(0.874),
            passes: Some(true),
            stale: false,
            not_ready: None,
            opening: None,
            section_in: None,
            plan_in: None,
            thick_in: None,
        };
        assert_eq!(says(&c), "(2) 2x10, 87% used");
        (c.passes, c.stale) = (Some(false), true);
        assert_eq!(says(&c), "(2) 2x10, 87% used · does not work · out of date");
        c.not_ready = Some("has no loads yet".into());
        assert_eq!(says(&c), "has no loads yet");
    }
}
