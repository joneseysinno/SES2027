use dioxus::document;
use dioxus::prelude::*;

use super::live::bump_generation;
use super::stage::{PageSlot, StageTabs, page_is_open, register};

/// One screen inside a stage: a fixed header, optional notices, then a
/// scrolling body of pods.
///
/// Pass `title` for the usual heading, or `leading` when the left side needs
/// an input or other control. Optional `center` sits between leading and the
/// right-hand `status`.
///
/// `commands` are the page's own actions: a dock along its bottom, as under
/// the 3D window, and the command wheel offers the same ones (ADR 0229).
/// Give each button an `icon`. A choice of what the page shows (a filter)
/// goes in `status`.
///
/// When `on_commit` is set, leaving the page (focus moves outside) runs it.
/// Moving between fields inside the page does not. Pass `generation` so the
/// page can bump it on commit; workbenches also bump it on each model write.
///
/// Inside a stage the page registers its tab label: `title`, or "Inputs"
/// when the heading is a custom `leading` control. The stage uses that label
/// on the right-hand tab when the pages do not fit side by side.
#[component]
pub fn Page(
    #[props(default)] title: Option<String>,
    #[props(default)] subtitle: Option<String>,
    #[props(default)] leading: Option<Element>,
    #[props(default)] center: Option<Element>,
    #[props(default)] status: Option<Element>,
    #[props(default)] commands: Option<Element>,
    #[props(default)] notices: Option<Element>,
    /// Called when focus leaves this page for something outside it.
    #[props(default)]
    on_commit: Option<EventHandler<()>>,
    /// Optional generation counter bumped on commit (and by the workbench on writes).
    #[props(default)]
    generation: Option<Signal<u64>>,
    children: Element,
) -> Element {
    let page_num = use_hook(uuid_ish);
    let page_id = format!("p{page_num}");
    let tabs = try_use_context::<StageTabs>();
    let tab_label = title.clone().unwrap_or_else(|| "Inputs".to_string());
    use_effect(use_reactive!(|tab_label| {
        let Some(mut tabs) = tabs else {
            return;
        };
        let changed = match tabs.pages.peek().iter().find(|p| p.id == page_num) {
            Some(slot) => slot.label != tab_label,
            None => true,
        };
        if !changed {
            return;
        }
        // Sorted by creation number, whatever order the effects run in.
        tabs.pages.with_mut(|pages| {
            register(
                pages,
                PageSlot {
                    id: page_num,
                    label: tab_label.clone(),
                },
            )
        });
    }));
    use_drop(move || {
        let Some(mut tabs) = tabs else {
            return;
        };
        // The chosen tab is a label, so it outlives a remount: leave it.
        tabs.pages
            .with_mut(|pages| pages.retain(|p| p.id != page_num));
    });
    let (class, index) = match tabs {
        None => ("page", None),
        Some(tabs) => {
            let pages = tabs.pages.read();
            let chosen = tabs.chosen.read();
            if pages.is_empty() {
                ("page", None)
            } else if page_is_open(&pages, chosen.as_deref(), page_num) {
                (
                    "page is-active",
                    pages.iter().position(|p| p.id == page_num),
                )
            } else {
                (
                    "page is-inactive",
                    pages.iter().position(|p| p.id == page_num),
                )
            }
        }
    };
    let index_attr = index.map(|i| i.to_string()).unwrap_or_default();

    let on_focus_out = {
        let page_id = page_id.clone();
        move |_| {
            let Some(commit) = on_commit else {
                return;
            };
            let page_id = page_id.clone();
            let generation = generation;
            spawn(async move {
                let script = format!(
                    r#"
                    await new Promise((r) => setTimeout(r, 0));
                    const el = document.activeElement;
                    const page = el && el.closest('[data-page-id="{page_id}"]');
                    dioxus.send(page !== null);
                    "#
                );
                let mut eval = document::eval(&script);
                // If eval fails on desktop, treat as left-page so commits still run.
                let inside = eval.recv::<bool>().await.unwrap_or(false);
                if inside {
                    return;
                }
                if let Some(g) = generation {
                    bump_generation(g);
                }
                commit.call(());
            });
        }
    };

    rsx! {
        div {
            class: "{class}",
            "data-page-id": "{page_id}",
            "data-index": "{index_attr}",
            onfocusout: on_focus_out,
            div { class: "page-header",
                div { class: "page-leading",
                    if let Some(leading) = leading {
                        {leading}
                    } else if let Some(title) = title {
                        div { class: "page-title",
                            h1 { "{title}" }
                            if let Some(sub) = subtitle {
                                div { class: "sub", "{sub}" }
                            }
                        }
                    }
                }
                if let Some(center) = center {
                    div { class: "page-center", {center} }
                }
                if let Some(status) = status {
                    div { class: "page-meta", {status} }
                }
            }
            if let Some(notices) = notices {
                div { class: "page-notices", {notices} }
            }
            div { class: "page-body", {children} }
            if let Some(commands) = commands {
                div { class: "page-dock", role: "toolbar", "aria-label": "Commands", {commands} }
            }
        }
    }
}

/// Cheap unique id without pulling in uuid. Enough to find this page in the DOM.
fn uuid_ish() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
