//! From a calculation to the page it takes its numbers from, and back
//! (ADR 0227).

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Badge, Banner, Button, Commands, Page, Table, Tone, project_path, reload, show, use_action, use_api, use_get};
use suite_library::client;
use suite_library::dto::*;
use suite_library::filetype;

/// A page that a calculation names, such as `?code=C-C-2026&page=77`. Goes on
/// to the sheet, or says what is missing.
#[component]
pub fn CitedPage(id: ReadSignal<String>, code: ReadSignal<String>, page: ReadSignal<String>, sheet: ReadSignal<String>) -> Element {
    let found = use_get::<CitedDto>(move || client::cited(id(), &code(), &page(), &sheet()));
    use_effect(move || {
        if let Some(Ok(CitedDto { file: Some(file), page, .. })) = &*found.read()
            && file.edition.media == filetype::PDF
        {
            // Back goes to the calculation, not here.
            navigator().replace(crate::sheet::path(&id.peek(), file.filing, (*page).max(1)));
        }
    });
    let api = use_api();
    let action = use_action();
    let copy = use_callback(move |doc: NodeRef| {
        let api = api.clone();
        action.run(async move {
            let Ok(project) = id.peek().parse::<NodeRef>() else { return Ok(()) };
            client::copy_to_project(&api, project, &CopyTo { docs: vec![doc], ..Default::default() }).await?;
            reload(found);
            Ok(())
        });
    });
    let files = project_path(&id(), "files");
    rsx! {
        Page { title: if page().is_empty() { code() } else { format!("{}, page {}", code(), page()) },
            {action.error()}
            {show(found, move |at| rsx! {
                if let Some(file) = &at.file {
                    if file.edition.media != filetype::PDF {
                        Banner { tone: Tone::Info, message: format!("{} is on this project as {}, which SES cannot show by page. Open it from Files.", file.doc.title, file.edition.filename) }
                    }
                } else if let Some(file) = &at.other {
                    Banner { tone: Tone::Warn, message: format!("The calculation takes its numbers from {}. This project is at {} of {}. Open the earlier edition from its details under Files, and check the numbers against the new one.", code(), file.edition.label(), file.doc.title) }
                } else if let Some(doc) = at.library.clone() {
                    Banner { tone: Tone::Info, message: format!("The library has it as {}. Copy it to this project to open the page.", doc.title) }
                    div { class: "page-dock",
                        Commands {
                            Button { primary: true, icon: "copy", busy: action.busy(), onclick: move |_| copy.call(doc.id), "Copy to this project" }
                        }
                    }
                } else {
                    Banner { tone: Tone::Info, message: format!("SES does not have {} yet. Add the PDF to this project's files, or to the library. SES knows it by the edition name, the title or the file name.", code()) }
                }
                p { Link { to: files.clone(), "This project's files" } }
            })}
        }
    }
}

/// The calculations that take numbers from a document: a project's file, or
/// with `office` on every project.
#[component]
pub(crate) fn Uses(path: String, now: String, #[props(default)] office: bool, changed: u64) -> Element {
    let mut asked = use_signal(|| (path.clone(), changed));
    use_effect(use_reactive!(|(path, changed)| asked.set((path, changed))));
    let uses = use_get::<Vec<UseDto>>(move || asked().0);
    show(uses, move |all| {
        if all.is_empty() {
            return rsx! {};
        }
        let old = all.iter().filter(|u| u.other).count();
        rsx! {
            h3 { "Calculations that use its numbers" }
            if old > 0 {
                Banner { tone: Tone::Warn, message: format!("{} from an edition other than {now}. Check each one against the pages of {now}.", if old == 1 { "1 calculation has numbers".to_string() } else { format!("{old} calculations have numbers") }) }
            }
            Table {
                head: rsx! { tr { th { "Calculation" } if office { th { "Project" } } th { "Pages" } th {} } },
                body: rsx! {
                    for one in all.iter().cloned() {
                        tr { key: "{one.sheet}",
                            td { Link { to: project_path(&one.project.to_string(), &format!("engineering/runs/{}", one.sheet)), "{one.title}" } }
                            if office { td { "{one.project_name}" } }
                            td {
                                for (n, cite) in one.cites.iter().enumerate() {
                                    if n > 0 { ", " }
                                    Link { to: project_path(&one.project.to_string(), &format!("files/cited?code={}&page={}&sheet={}", cite.code, cite.page, one.sheet)), "{cite.label()}" }
                                }
                            }
                            td {
                                if one.other { Badge { text: "Check".to_string(), tone: Tone::Warn } " " }
                                if one.issued { Badge { text: "Issued".to_string(), tone: Tone::Info } }
                            }
                        }
                    }
                }
            }
        }
    })
}
