//! The building's sheets (ADR 0018): the project's one building tree,
//! solved from its relationships and drawn as the office's sheet set
//! (A-4 elevations, S-1 and S-2 framing plans, a typical section), all 2D.
//! Editing happens in the node editor, in its own window.

use dioxus::document;
use dioxus::prelude::*;
use ses_criteria::parts::Structure;
use ses_ports::NodeRef;
use ses_ui::{
    Badge, Banner, Button, DocSpec, SaveState, Stored, Tone, WindowRequest, share_pick, use_doc,
    use_shared_pick, use_windows,
};
use suite_draft::client;
use suite_draft::dto::{SaveTree, TreeDto};
use suite_draft::tree::rickert::rickert;
use suite_draft::tree::sheet::sheet_set;
use suite_draft::tree::svg::page_svg;
use suite_draft::tree::{Solved, Tree, frame_building};

pub(crate) fn spec(project: NodeRef) -> DocSpec<TreeDto> {
    DocSpec::new(
        move |api| async move { Ok(stored(client::get_tree(&api, project).await?)) },
        move |api, d: TreeDto, rev| async move {
            let body = SaveTree {
                revision: rev as u32,
                tree: d.tree,
                view: Some(d.view),
            };
            Ok(stored(client::save_tree(&api, project, &body).await?))
        },
    )
}

pub(crate) fn stored(d: TreeDto) -> Stored<TreeDto> {
    Stored {
        revision: d.revision as u64,
        doc: d,
    }
}

/// The building of a tree document, or `None` when the criteria have none.
pub(crate) fn structure_of(d: &TreeDto) -> Option<Structure> {
    d.building
        .clone()
        .and_then(|b| serde_json::from_value(b).ok())
}

/// The channel windows share picks on.
pub(crate) fn pick_channel(project: NodeRef) -> String {
    format!("draft/tree/{project}")
}

/// The project's sheets, and the way into the node editor.
#[component]
pub fn BuildingSheets(project: String) -> Element {
    let Ok(pid) = project.parse::<NodeRef>() else {
        return rsx! { Banner { tone: Tone::Bad, message: "This project id is not valid.".to_string() } };
    };
    let doc = use_doc(Some(suite_draft::keys::tree(pid)), move || spec(pid));
    let windows = use_windows();
    let mut page_no = use_signal(|| 1usize);
    let mut sample = use_signal(|| false);
    let mut inline_editor = use_signal(|| false);
    // Drawing first; the sheets are a print-out of the same tree.
    let mut sheets = use_signal(|| false);
    let channel = pick_channel(pid);
    let mut picked = use_shared_pick(channel.clone());

    // Clicks on the sheet name the node under the pointer.
    {
        let channel = channel.clone();
        use_hook(move || {
            let js = r#"
                const host = () => document.getElementById('ses-sheet-host');
                document.addEventListener('click', (e) => {
                    const h = host();
                    if (!h || !h.contains(e.target)) return;
                    const g = e.target.closest('[data-node]');
                    dioxus.send(g ? g.getAttribute('data-node') : '');
                });
                await new Promise(() => {});
            "#;
            let mut ev = document::eval(js);
            spawn(async move {
                while let Ok(node) = ev.recv::<String>().await {
                    share_pick(&channel, &node);
                    picked.set(node);
                }
            });
        });
    }

    let Some(doc) = doc else { return rsx! {} };
    let dto = match (doc.get(), doc.status()) {
        (Some(d), _) => d,
        (None, SaveState::Failed(message)) => return rsx! { Banner { tone: Tone::Bad, message } },
        (None, _) => return rsx! { div { class: "loading", "Loading the building…" } },
    };
    let can = dto.can_edit;
    // The building from the criteria; or, to look around, the Rickert
    // sample (never saved).
    let (s, tree, is_sample): (Structure, Tree, bool) = match (structure_of(&dto), sample()) {
        (_, true) => {
            let (s, t) = rickert();
            (s, t, true)
        }
        (Some(s), false) => (s, dto.tree.clone(), false),
        (None, false) => {
            return rsx! {
                style { {crate::BUILDING_CSS} }
                div { class: "bd-empty",
                    h3 { "No building yet" }
                    p { "The building's assemblies (foundation, floors, walls, roofs, beams, posts) are drawn on the criteria's geometry screen. Once they are there, frame them here and the sheets follow." }
                    Button { ghost: true, onclick: move |_| sample.set(true), "Look at the Rickert sample (not saved)" }
                }
            };
        }
    };
    let solved = tree.solve(&s);
    let pages = sheet_set(&tree, &solved, "Project");
    let n = page_no().min(pages.len().saturating_sub(1));
    let page = pages.get(n).cloned();
    let pick = picked();
    let svg = page
        .as_ref()
        .map(|p| {
            page_svg(
                p,
                if pick.is_empty() {
                    None
                } else {
                    Some(pick.as_str())
                },
            )
        })
        .unwrap_or_default();

    let open_editor = {
        let windows = windows.clone();
        move |_| match &windows {
            Some(w) => {
                let body: std::rc::Rc<dyn Fn() -> Element> = std::rc::Rc::new(
                    move || rsx! { crate::node_editor::NodeEditorWindow { project: pid } },
                );
                w.open(WindowRequest {
                    title: "SES node editor".into(),
                    width: 1400.0,
                    height: 900.0,
                    body,
                });
            }
            None => inline_editor.toggle(),
        }
    };
    let frame = move |_| {
        if let Some(s) = doc.peek().as_ref().and_then(structure_of) {
            let (t, _) = frame_building(&s);
            doc.edit(|d| d.tree = t);
        }
    };
    let save_svg = {
        let svg = svg.clone();
        let name = page
            .as_ref()
            .map(|p| format!("{}.svg", p.number))
            .unwrap_or_else(|| "sheet.svg".into());
        move |_| {
            let _ = ses_ui::files::save_and_open("SES Sheets", &name, svg.as_bytes());
        }
    };
    let flags = solved.flags.len();
    rsx! {
        style { {crate::BUILDING_CSS} }
        div { class: "bd-head",
            if is_sample {
                Badge { tone: Tone::Info, text: "Rickert sample, not saved".to_string() }
                Button { small: true, ghost: true, onclick: move |_| sample.set(false), "Back to this project" }
            } else {
                {doc.status_bar()}
            }
            span { class: "muted", "{tree.nodes.len()} framing nodes, {tree.links.len()} relationships" }
            if flags > 0 {
                Badge { tone: Tone::Warn, text: format!("{flags} to place") }
            }
            if let Some(h) = height(&solved) {
                Badge { tone: Tone::Info, text: format!("Ridge {} above grade (from the members)", suite_draft::expr::ft_in(h * 12.0)) }
            }
            span { class: "bd-grow" }
            if !is_sample && can && tree.nodes.is_empty() {
                Button { small: true, onclick: frame, "Frame the building with the office templates" }
            }
            if !is_sample {
                Button { small: true, onclick: open_editor, if windows.is_some() { "Open node editor" } else { "Node editor" } }
            }
            if !is_sample {
                ses_graph_ui::OpenGraphButton { project: pid }
            }
            if !is_sample {
                button { class: if sheets() { "dw-chip" } else { "dw-chip on" }, onclick: move |_| sheets.set(false), "Draw" }
                button { class: if sheets() { "dw-chip on" } else { "dw-chip" }, onclick: move |_| sheets.set(true), "Sheets" }
            }
            if sheets() || is_sample {
                Button { small: true, ghost: true, onclick: save_svg, "Save SVG" }
            }
        }
        if inline_editor() && !is_sample {
            crate::node_editor::NodeEditor { project: pid }
        }
        if !is_sample && !sheets() {
            crate::draw_view::DrawView { project: pid }
        } else {
        div { class: "bd-tabs",
            for (i, p) in pages.iter().enumerate() {
                button { key: "{p.number}", class: if i == n { "dw-chip on" } else { "dw-chip" }, onclick: move |_| page_no.set(i), "{p.number} {p.title}" }
            }
        }
        div { id: "ses-sheet-host", class: "bd-sheet", dangerous_inner_html: "{svg}" }
        if !pick.is_empty() {
            PickedLine { tree: tree.clone(), solved: SolvedView(solved.clone()), node: pick.clone(), building: s.clone() }
        }
        }
    }
}

fn height(r: &Solved) -> Option<f64> {
    r.members
        .values()
        .filter(|m| m.kind.sloped())
        .map(|m| m.z1)
        .fold(None, |a, z| Some(a.map_or(z, |a: f64| a.max(z))))
}

/// `Solved` for props (compared by members and flags).
#[derive(Clone)]
pub(crate) struct SolvedView(pub Solved);
impl PartialEq for SolvedView {
    fn eq(&self, o: &Self) -> bool {
        self.0.members == o.0.members && self.0.flags == o.0.flags && self.0.depths == o.0.depths
    }
}

#[component]
fn PickedLine(tree: Tree, solved: SolvedView, node: String, building: Structure) -> Element {
    let r = &solved.0;
    let label = tree.label_of(&node, &building).to_string();
    let what = match (tree.node(&node), r.members.get(&node)) {
        (Some(n), Some(m)) => format!(
            "{} {}: {} long, {} station{}, bottom {} top {}",
            n.kind.label(),
            n.spec,
            suite_draft::expr::ft_in((m.end - m.start) * 12.0),
            m.stations.len(),
            if m.stations.len() == 1 { "" } else { "s" },
            suite_draft::expr::ft_in(m.z0 * 12.0),
            suite_draft::expr::ft_in(m.z1 * 12.0)
        ),
        (Some(n), None) => format!("{} (not placed)", n.kind.label()),
        _ => "an assembly of the building (drawn on the criteria geometry screen)".to_string(),
    };
    let flags: Vec<String> = r.flags_for(&node).iter().map(|f| f.text.clone()).collect();
    rsx! {
        div { class: "bd-picked",
            b { "{label}" }
            span { " {what}" }
            for f in flags {
                div { class: "bd-flag", "{f}" }
            }
        }
    }
}
