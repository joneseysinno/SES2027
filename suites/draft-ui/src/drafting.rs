//! A project's Drafting department: its assemblies, and the one being
//! looked at as field view + ledger + sections.

use dioxus::document;
use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    Badge, Banner, Button, Commands, Doc, DocSpec, EmptyState, Page, Pod, SaveState, Stat, Stats,
    Stored, Tone, show, use_action, use_api, use_doc, use_get,
};
use suite_draft::client;
use suite_draft::dto::{
    AssemblyDto, AssemblySummary, NewAssembly, RelationsDto, SaveAssembly, StarterDto, ViewDto,
};
use suite_draft::relate::{Relations, Severity};
use suite_draft::view::joint_keys;

use crate::ledger::{Ledger, Picked, PickedDetail};
use crate::sections::Sections;
use crate::{CSS, FIELD_CANVAS, FIELD_JS};

/// The Drafting department: the building's sheets (drawn from its one
/// relational node tree, edited in the node editor window) and the field
/// assemblies (fabricated pieces as distance fields).
#[component]
pub fn ProjectDraftingPage(id: ReadSignal<String>) -> Element {
    let mut mode = use_signal(|| 0u8);
    let modes = [
        (0u8, "Sheets"),
        (3, "Read drawings (PDF)"),
        (1, "Field assemblies"),
        (2, "Drafting window (preview)"),
    ];
    rsx! {
        style { {crate::BUILDING_CSS} }
        div { class: "dw-mode",
            for (m, label) in modes {
                button { key: "{m}", class: if mode() == m { "dw-chip on" } else { "dw-chip" }, onclick: move |_| mode.set(m), "{label}" }
            }
        }
        match mode() {
            0 => rsx! { crate::building::BuildingSheets { project: id() } },
            1 => rsx! { FieldAssemblies { id } },
            3 => rsx! { crate::scan::ScanDrawings { project: id() } },
            _ => rsx! { crate::window::DraftWindow { project: id() } },
        }
    }
}

#[component]
fn FieldAssemblies(id: ReadSignal<String>) -> Element {
    let mut version = use_signal(|| 0u32);
    let list = use_get::<Vec<AssemblySummary>>(move || {
        let _ = version();
        client::assemblies(id())
    });
    let mut open = use_signal(|| None::<NodeRef>);

    let body = show(list, |assemblies| {
        if assemblies.is_empty() {
            return rsx! {
                StartAssembly { project: id(), on_created: move |a: AssemblyDto| {
                    open.set(Some(a.summary.id));
                    version += 1;
                } }
            };
        }
        let current = open()
            .filter(|o| assemblies.iter().any(|a| a.id == *o))
            .unwrap_or(assemblies[0].id);
        let choices = assemblies.clone();
        rsx! {
            div { key: "{current}",
                if choices.len() > 1 {
                    div { class: "chips", style: "margin-bottom: 10px",
                        for a in choices {
                            button { key: "{a.id}",
                                class: if a.id == current { "chip active" } else { "chip" },
                                onclick: move |_| open.set(Some(a.id)),
                                "{a.name}"
                            }
                        }
                    }
                }
                AssemblyScreen { id: current, on_saved: move |_| version += 1 }
            }
        }
    });
    rsx! {
        style { {CSS} }
        {body}
    }
}

/// No assemblies yet: start one from a starter.
#[component]
fn StartAssembly(project: String, on_created: EventHandler<AssemblyDto>) -> Element {
    let starters = use_get::<Vec<StarterDto>>(|| "/api/draft/starters".to_string());
    let api = use_api();
    let action = use_action();
    let pid: Option<NodeRef> = project.parse().ok();
    rsx! {
        Page { title: "Drafting".to_string(), subtitle: "Fields first: parts are signed distance fields; joints, welds and clearances are found from them".to_string(),
            Pod { title: "Start an assembly".to_string(),
                note: "An assembly is a set of parts, each stored as a field. The view, the joints and the sections are all worked out from those fields.".to_string(),
                {action.error()}
                {show(starters, |list| rsx! {
                    if list.is_empty() {
                        EmptyState { message: "No starters ship with this build.".to_string() }
                    }
                    Commands {
                        for s in list.iter().cloned() {
                            Button { key: "{s.key}", primary: true, busy: action.busy(),
                                onclick: {
                                    let api = api.clone();
                                    move |_| {
                                        let api = api.clone();
                                        let key = s.key.clone();
                                        action.run(async move {
                                            let Some(pid) = pid else { return Ok(()) };
                                            let a = client::create(&api, pid, &NewAssembly { starter: Some(key), ..Default::default() }).await?;
                                            on_created.call(a);
                                            Ok(())
                                        });
                                    }
                                },
                                "Start from {s.name} ({s.parts} parts, {s.beads} welds)"
                            }
                        }
                    }
                })}
            }
        }
    }
}

/// An assembly as a shared document: edits are server commands
/// ([`ses_ui::Doc::command`]) that answer with the new assembly, run in
/// order, and are retried at the newer revision if someone else saved first.
pub(crate) fn assembly_spec(id: NodeRef) -> DocSpec<AssemblyDto> {
    DocSpec::new(
        move |api| async move { Ok(stored(client::get(&api, id).await?)) },
        move |api, a: AssemblyDto, rev| async move {
            let body = SaveAssembly {
                revision: rev as u32,
                assembly: a.assembly,
            };
            Ok(stored(client::save(&api, id, &body).await?))
        },
    )
}

pub(crate) fn stored(a: AssemblyDto) -> Stored<AssemblyDto> {
    Stored {
        revision: a.summary.revision as u64,
        doc: a,
    }
}

#[component]
fn AssemblyScreen(id: NodeRef, on_saved: EventHandler<()>) -> Element {
    let doc = use_doc(Some(suite_draft::keys::assembly(id)), move || {
        assembly_spec(id)
    });
    let Some(doc) = doc else { return rsx! {} };
    // The list's counts follow each new revision.
    let revision = doc.revision();
    let mut seen = use_signal(|| None::<u64>);
    use_effect(use_reactive!(|revision| {
        let before = *seen.peek();
        seen.set(Some(revision));
        if before.is_some() && before != Some(revision) {
            on_saved.call(());
        }
    }));
    match (doc.get(), doc.status()) {
        (Some(asm), _) => rsx! { Workspace { asm, doc } },
        (None, SaveState::Failed(message)) => rsx! { Banner { tone: Tone::Bad, message } },
        (None, _) => rsx! { div { class: "loading", "Loading the assembly…" } },
    }
}

#[component]
fn Workspace(asm: AssemblyDto, doc: Doc<AssemblyDto>) -> Element {
    let id = asm.summary.id;
    let mut revision = use_signal(|| asm.summary.revision);
    let rev = asm.summary.revision;
    use_effect(use_reactive!(|rev| {
        if *revision.peek() != rev {
            revision.set(rev);
        }
    }));
    // `?r=` changes with each revision so the views reload after an edit.
    let relations = use_get::<RelationsDto>(move || {
        format!("{}/relations?r={}", client::assembly(id), revision())
    });
    let view =
        use_get::<ViewDto>(move || format!("{}/view?r={}", client::assembly(id), revision()));
    let mut picked = use_signal(|| Picked::None);

    // Load the view's JS once and listen for clicks on solids.
    use_hook(move || {
        let listen = format!(
            "{FIELD_JS}\nwindow.sesDraft.onPick = function (m) {{ dioxus.send(m); }};\nawait new Promise(function () {{}});"
        );
        let mut ev = document::eval(&listen);
        spawn(async move {
            while let Ok(mark) = ev.recv::<String>().await {
                picked.set(Picked::Part(mark));
            }
        });
    });

    // Hand the cloud to the GPU whenever a new one arrives.
    use_effect(move || {
        if let Some(Ok(v)) = &*view.read()
            && let Ok(json) = serde_json::to_string(v)
        {
            document::eval(&format!(
                "window.sesDraft.setView('{FIELD_CANVAS}', {json});"
            ));
        }
    });

    // Focus the picked thing in the view.
    let rel: Option<Relations> = match &*relations.read() {
        Some(Ok(r)) => Some(r.relations.clone()),
        _ => None,
    };
    let focus = {
        let rel = rel.clone();
        let a = asm.assembly.clone();
        move || -> (Vec<String>, Vec<[f64; 3]>) { picked().focus(&a, rel.as_ref()) }
    };
    let (marks, patch) = focus();
    {
        let marks = marks.clone();
        let patch = patch.clone();
        use_effect(use_reactive!(|marks, patch| {
            let m = serde_json::to_string(&marks).unwrap_or_else(|_| "[]".into());
            let p = serde_json::to_string(&patch).unwrap_or_else(|_| "[]".into());
            document::eval(&format!(
                "window.sesDraft.highlight('{FIELD_CANVAS}', {m}, {p});"
            ));
        }));
    }

    let s = &asm.summary;
    let stats = rel.as_ref().map(|r| {
        let problems = r
            .findings
            .iter()
            .filter(|f| f.severity == Severity::Problem)
            .count();
        let warnings = r
            .findings
            .iter()
            .filter(|f| f.severity == Severity::Warn)
            .count();
        (r.contacts.len(), r.bores.len(), problems, warnings)
    });
    let millis = match &*relations.read() {
        Some(Ok(r)) => Some(r.millis),
        _ => None,
    };
    let points = match &*view.read() {
        Some(Ok(v)) => Some(v.solids.iter().map(|s| s.count).sum::<usize>()),
        _ => None,
    };
    let keys = rel.as_ref().map(joint_keys).unwrap_or_default();

    rsx! {
        Page {
            title: s.name.clone(),
            subtitle: format!("{} parts · {} welds · {} zones · {} · revision {}", s.parts, s.beads, s.zones, s.units, s.revision),
            commands: rsx! { {doc.status_bar()} },
            status: rsx! {
                if let Some((_, _, problems, warnings)) = stats {
                    if problems > 0 {
                        Badge { tone: Tone::Bad, text: format!("{problems} problem{}", if problems == 1 { "" } else { "s" }) }
                    }
                    if warnings > 0 {
                        Badge { tone: Tone::Warn, text: format!("{warnings} to check") }
                    }
                    if problems == 0 && warnings == 0 {
                        Badge { tone: Tone::Ok, text: "No findings".to_string() }
                    }
                }
            },
            if !asm.can_edit {
                Banner { tone: Tone::Info, message: "You can look but not change this assembly.".to_string() }
            }
            div { class: "draft-grid",
                div {
                    Pod { title: "Field view".to_string(),
                        note: "Every dot is a point pulled onto a part's surface from its distance field. Drag to turn, right-drag or shift-drag to pan, scroll to zoom, click a part to pick it.".to_string(),
                        commands: rsx! {
                            Button { small: true, ghost: true,
                                onclick: move |_| {
                                    picked.set(Picked::None);
                                    document::eval(&format!("window.sesDraft.reset('{FIELD_CANVAS}');"));
                                },
                                "Show all"
                            }
                        },
                        canvas { id: FIELD_CANVAS, class: "draft-field" }
                        div { class: "draft-hint",
                            match (&*view.read(), points) {
                                (None, _) => rsx! { "Sampling the fields…" },
                                (Some(Err(e)), _) => rsx! { "{e}" },
                                (_, Some(n)) => rsx! { "{n} points" },
                                _ => rsx! {},
                            }
                            if let Some(ms) = millis {
                                " · relations found in {ms} ms"
                            }
                        }
                    }
                    Sections { id, revision: s.revision, units: s.units.clone(), assembly: asm.assembly.clone(), focus: marks.clone() }
                }
                div {
                    if let Some((joints, bores, _, _)) = stats {
                        Pod {
                            Stats {
                                Stat { label: "Joints".to_string(), value: joints.to_string() }
                                Stat { label: "Bores".to_string(), value: bores.to_string() }
                                Stat { label: "Welds".to_string(), value: s.beads.to_string() }
                                Stat { label: "Parts".to_string(), value: s.parts.to_string() }
                            }
                        }
                    }
                    if picked() != Picked::None {
                        PickedDetail { asm: asm.clone(), relations: rel.clone(), keys: keys.clone(), picked, doc }
                    }
                    match &*relations.read() {
                        None => rsx! { Pod { div { class: "loading", "Finding joints, welds and bores from the fields…" } } },
                        Some(Err(e)) => rsx! { Banner { tone: Tone::Bad, message: e.to_string() } },
                        Some(Ok(r)) => rsx! { Ledger { asm: asm.assembly.clone(), relations: r.relations.clone(), keys: keys.clone(), picked } },
                    }
                }
            }
        }
    }
}
