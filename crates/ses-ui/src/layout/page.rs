use dioxus::document;
use dioxus::prelude::*;

use super::live::bump_generation;

/// One screen inside a stage: a fixed header, optional notices, then a
/// scrolling body of pods.
///
/// Pass `title` for the usual heading, or `leading` when the left side needs
/// an input or other control. Optional `center` sits between leading and the
/// right-hand `status` / `commands`.
///
/// When `on_commit` is set, leaving the page (focus moves outside) runs it.
/// Moving between fields inside the page does not. Pass `generation` so the
/// page can bump it on commit; workbenches also bump it on each model write.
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
    let has_meta = status.is_some() || commands.is_some();
    let page_id = use_hook(|| format!("p{}", uuid_ish()));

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
            class: "page",
            "data-page-id": "{page_id}",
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
                if has_meta {
                    div { class: "page-meta",
                        if let Some(status) = status {
                            {status}
                        }
                        if let Some(commands) = commands {
                            {commands}
                        }
                    }
                }
            }
            if let Some(notices) = notices {
                div { class: "page-notices", {notices} }
            }
            div { class: "page-body", {children} }
        }
    }
}

/// Cheap unique id without pulling in uuid. Enough to find this page in the DOM.
fn uuid_ish() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
