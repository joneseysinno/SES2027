//! Light or dark (ADR 0229). The person's choice is part of their prefs on
//! the server, so it is the same on every computer they sign in to. This
//! puts it on the page as `data-look`; `ses.css` has the colors, and the 3D
//! windows hear `ses-look`.

use dioxus::document;
use dioxus::prelude::*;
use ses_ports::Principal;
use ses_ports::auth::{Look, Prefs, prefs_key};
use ses_ports::client::ApiClient;
use ses_ui::{Choice, ChoiceEntry, Doc, Pod, use_doc};

use crate::home::prefs_spec;
use crate::title_bar::Bar;

/// What this computer showed last is kept in the page's own storage, so the
/// sign-in page and the first moment after it are in the right colors.
const LOOK_JS: &str = r#"
window.sesLook = window.sesLook || (function () {
  const root = document.documentElement, bright = matchMedia("(prefers-color-scheme: light)");
  let want = "dark";
  try { want = localStorage.getItem("ses-look") || want; } catch (_) {}
  const put = function () {
    const now = want === "system" ? (bright.matches ? "light" : "dark") : want;
    if (root.dataset.look === now) return;
    root.dataset.look = now;
    window.dispatchEvent(new CustomEvent("ses-look"));
  };
  bright.addEventListener("change", put);
  put();
  return function (look) {
    want = look;
    try { localStorage.setItem("ses-look", look); } catch (_) {}
    put();
  };
})();
"#;

/// As this computer last was. For the root of a window, before anyone is
/// signed in.
pub fn as_last_time() {
    use_hook(|| {
        document::eval(LOOK_JS);
    });
}

/// The signed-in person's prefs, shared by every screen that reads them.
pub fn use_prefs() -> Option<Doc<Prefs>> {
    let me = use_context::<Principal>();
    let server = use_context::<ApiClient>().base_url();
    use_doc(Some(prefs_key(me.person)), move || prefs_spec(server, me.person))
}

/// Follows the person's choice, and gives the title bar its button. Draws
/// nothing. One in each window.
#[component]
pub fn FollowLook() -> Element {
    let prefs = use_prefs();
    use_effect(move || {
        if let Some(p) = prefs.and_then(|d| d.get()) {
            document::eval(&format!("{LOOK_JS}window.sesLook('{}');", p.look.id()));
        }
    });
    let flip = use_callback(move |()| {
        spawn(async move {
            // "Same as this computer" shows one or the other: go to the one
            // that is not showing.
            let mut shown = document::eval("dioxus.send(document.documentElement.dataset.look || 'dark');");
            let shown = shown.recv::<String>().await.unwrap_or_default();
            let to = if Look::of(&shown) == Look::Light { Look::Dark } else { Look::Light };
            if let Some(doc) = prefs {
                doc.edit(move |p| p.look = to);
            }
        });
    });
    let bar = try_use_context::<Bar>();
    use_hook(move || {
        if let Some(mut bar) = bar {
            bar.flip.set(Some(flip));
        }
    });
    use_drop(move || {
        if let Some(mut bar) = bar {
            bar.flip.set(None);
        }
    });
    rsx! {}
}

/// The three ways, on the Account page.
#[component]
pub fn LookPod() -> Element {
    let prefs = use_prefs();
    let now = prefs.and_then(|d| d.get()).map(|p| p.look).unwrap_or_default();
    let choices = Look::ALL.map(|l| Choice::new(l.id(), l.label())).to_vec();
    rsx! {
        Pod { title: "Look", style: "max-width:460px".to_string(),
            ChoiceEntry { label: "Colors", choice: now.id(), choices,
                on_choice: move |id: String| {
                    if let Some(doc) = prefs {
                        doc.edit(move |p| p.look = Look::of(&id));
                    }
                }
            }
        }
    }
}
