//! Pictures of drawings, and another set laid over this one (ADR 0178).

use std::rc::Rc;

use dioxus::html::FileData;
use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{ApiError, Button, EngineerInput, use_action, use_api};
use suite_draft::client;
use suite_draft::scan::overlay::OverlayDto;
use suite_draft::scan::{PICTURE_PLANS, PictureAbout, is_picture_name, storey_of};

/// What the file pickers take.
pub const ACCEPT: &str = ".pdf,.jpg,.jpeg,.png";

pub const CSS: &str = r#"
.pic { border: 1px solid var(--line, #d0d5dc); border-radius: 6px; padding: 8px 10px; margin-bottom: 8px; background: var(--panel, #fff); }
.pic-page { position: relative; display: inline-block; max-width: 100%; cursor: crosshair; user-select: none; border: 1px solid var(--line, #d0d5dc); }
.pic-page img { display: block; max-width: 100%; max-height: 62vh; pointer-events: none; }
.pic-box { position: absolute; border: 2px solid #1a73e8; background: rgba(26,115,232,.10); pointer-events: none; }
.pic-tools { display: flex; flex-wrap: wrap; gap: 10px; align-items: end; margin: 6px 0; font-size: 12px; }
.sc-over { display: grid; grid-template-columns: minmax(0, 1fr) 300px; gap: 8px; }
.sc-over ol { font-size: 12px; margin: 0; padding-left: 24px; max-height: calc(var(--view-h, 100vh) - 190px); overflow-y: auto; }
@media (max-width: 900px) { .sc-over { grid-template-columns: 1fr; } }
"#;

/// A file as picked: its name and what is in it.
pub type Picked = (String, Rc<Vec<u8>>);

/// Read the files, the PDFs apart from the pictures, which a person says
/// something about first.
pub async fn sorted(files: Vec<FileData>) -> Result<(Vec<Picked>, Vec<Picked>), ApiError> {
    let mut out = (Vec::new(), Vec::new());
    for file in files {
        let name = file.name();
        let bytes = file.read_bytes().await.map_err(|e| ApiError { status: 0, message: format!("Could not read {name}: {e}") })?;
        let to = if is_picture_name(&name) { &mut out.1 } else { &mut out.0 };
        to.push((name, Rc::new(bytes.to_vec())));
    }
    Ok(out)
}

/// The picture squared up, with a box to drag round the building and the
/// few things a picture cannot say. `known`: the set's widest plan gives the
/// width when none is typed.
#[component]
pub fn PictureSetup(picture: Picked, known: bool, busy: bool, go: String, on_read: EventHandler<PictureAbout>, on_cancel: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let (name, bytes) = picture;
    let from_name = storey_of(&name.replace(['_', '-'], " ")).filter(|k| usize::from(*k) < PICTURE_PLANS.len());
    let mut about = use_signal(|| PictureAbout { plan: from_name.or(Some(1)), ..Default::default() });
    let mut src = use_signal(|| None::<String>);
    let show = use_callback(move |turns: u8| {
        let (api, bytes) = (api.clone(), bytes.clone());
        action.run(async move {
            let got = client::squared_picture(&api, bytes.to_vec(), turns).await?;
            about.with_mut(|a| (a.turns, a.frame) = (turns, None));
            src.set(Some(got));
            Ok(())
        });
    });
    use_hook(|| show.call(0));

    // WebView loses mouse moves, so the drag listens on the window.
    let start = move |e: MouseEvent| {
        e.prevent_default();
        let c = e.client_coordinates();
        spawn(async move {
            let js = format!(
                r#"const el = document.getElementById('pic-page');
if (!el) {{ dioxus.send([9, 0, 0]); return; }}
const pt = (x, y) => {{ const r = el.getBoundingClientRect(); const f = (v) => Math.min(1, Math.max(0, v)); return [f((x - r.left) / r.width), f((y - r.top) / r.height)]; }};
dioxus.send([2].concat(pt({}, {})));
const mv = (e) => {{ e.preventDefault(); dioxus.send([0].concat(pt(e.clientX, e.clientY))); }};
let done;
const fin = new Promise((r) => {{ done = r; }});
const up = (e) => {{ window.removeEventListener('mousemove', mv, true); window.removeEventListener('mouseup', up, true); dioxus.send([1].concat(pt(e.clientX, e.clientY))); setTimeout(done, 2000); }};
window.addEventListener('mousemove', mv, true);
window.addEventListener('mouseup', up, true);
await fin;"#,
                c.x, c.y
            );
            let mut ev = document::eval(&js);
            let mut from = None::<[f64; 2]>;
            while let Ok(msg) = ev.recv::<Vec<f64>>().await {
                let at = |i: usize| msg.get(i).copied().unwrap_or(0.0);
                match (at(0) as i64, from) {
                    (2, _) => from = Some([at(1), at(2)]),
                    (0 | 1, Some(a)) => {
                        let b = [a[0].min(at(1)), a[1].min(at(2)), a[0].max(at(1)), a[1].max(at(2))];
                        // A click is not a box; it leaves the one drawn.
                        if b[2] - b[0] > 0.02 && b[3] - b[1] > 0.02 {
                            about.with_mut(|a| a.frame = Some(b));
                        }
                        if at(0) == 1.0 {
                            break;
                        }
                    }
                    _ => break,
                }
            }
        });
    };
    let a = about();
    let turns = a.turns;
    let ready = a.frame.is_some() && (known || a.size_ft[0].is_some()) && !busy;
    let left = match (a.frame, a.size_ft[0], known) {
        (None, ..) => "Drag a box round the building's outside walls. Leave out dimensions, schedules and the title block.",
        (_, None, false) => "Type how wide the building is across the picture, outside to outside.",
        (_, None, true) => "With no width typed, the building is taken to be as wide as this set's widest plan.",
        _ => "Ready to read.",
    };
    rsx! {
        style { {CSS} }
        div { class: "pic",
            strong { "{name}" }
            p { class: "muted", "{left}" }
            if let Some(s) = src() {
                div { id: "pic-page", class: "pic-page", onmousedown: start,
                    img { src: "{s}", alt: "The picture, squared up" }
                    if let Some([x0, y0, x1, y1]) = a.frame {
                        div { class: "pic-box", style: "left:{x0 * 100.0:.3}%;top:{y0 * 100.0:.3}%;width:{(x1 - x0) * 100.0:.3}%;height:{(y1 - y0) * 100.0:.3}%" }
                    }
                }
            }
            div { class: "pic-tools",
                EngineerInput { label: "Building width", unit: "ft", optional: true, value: a.size_ft[0],
                    on_value: move |v| about.with_mut(|a| a.size_ft[0] = v) }
                EngineerInput { label: "Building depth, if known", unit: "ft", optional: true, value: a.size_ft[1],
                    on_value: move |v| about.with_mut(|a| a.size_ft[1] = v) }
                label { "Which plan "
                    select {
                        onchange: move |e| about.with_mut(|a| a.plan = e.value().parse().ok()),
                        for (k, t) in PICTURE_PLANS.iter().enumerate() {
                            option { value: "{k}", selected: a.plan == Some(k as u8), {t.to_lowercase()} }
                        }
                    }
                }
                label { title: "For pen or pencil lines that waver, and walls drawn as one line.",
                    input { r#type: "checkbox", checked: a.sketch, onchange: move |e| about.with_mut(|a| a.sketch = e.checked()) }
                    " Drawn by hand"
                }
                Button { small: true, disabled: action.busy(), onclick: move |_| show.call((turns + 1) % 4), "Turn" }
                Button { small: true, disabled: !ready, onclick: move |_| on_read.call(*about.peek()), "{go}" }
                Button { small: true, disabled: busy, onclick: move |_| on_cancel.call(()), "Cancel" }
                if action.busy() { span { class: "muted", "Squaring up the picture..." } }
            }
            {action.error()}
        }
    }
}

/// Pick the architect's sheets; see them over this set, and what differs.
#[component]
pub fn OverlayPanel(id: NodeRef) -> Element {
    let api = use_api();
    let action = use_action();
    let mut picture = use_signal(|| None::<Picked>);
    let mut found = use_signal(|| None::<(String, OverlayDto)>);
    let mut at = use_signal(|| 0usize);
    let compare = move |api: ses_ui::ApiClient, (name, bytes): Picked, about: PictureAbout| async move {
        let dto = client::overlay_scan(&api, id, &name, bytes.to_vec(), about).await?;
        at.set(0);
        found.set(Some((name, dto)));
        picture.set(None);
        Ok::<(), ApiError>(())
    };
    let api_p = api.clone();
    let compare_picture = use_callback(move |(p, about): (Picked, PictureAbout)| action.run(compare(api_p.clone(), p, about)));
    let pick = move |files: Vec<FileData>| {
        let api = api.clone();
        action.run(async move {
            let (pdfs, pictures) = sorted(files.into_iter().take(1).collect()).await?;
            found.set(None);
            picture.set(pictures.into_iter().next());
            match pdfs.into_iter().next() {
                Some(p) => compare(api, p, PictureAbout::default()).await,
                None => Ok(()),
            }
        });
    };
    rsx! {
        style { {CSS} }
        p { class: "muted",
            "Lay the architect's final sheets, a PDF or a picture, over this set. The plans are lined up by their walls, and what is not in the same place on both is listed. Nothing in the set changes."
        }
        div { class: "sc-tabs",
            input { r#type: "file", accept: ACCEPT, onchange: move |e| pick(e.files()) }
            if action.busy() { span { class: "muted", "Comparing..." } }
        }
        {action.error()}
        if let Some(p) = picture() {
            PictureSetup { key: "{p.0}", picture: p.clone(), known: true, busy: action.busy(), go: "Compare",
                on_read: move |about| compare_picture.call((p.clone(), about)),
                on_cancel: move |_| picture.set(None)
            }
        } else if let Some((name, dto)) = found() {
            div { class: "sc-tabs",
                for (k, p) in dto.plans.iter().enumerate() {
                    button { key: "{k}", class: if k == at() { "dw-chip on" } else { "dw-chip" }, onclick: move |_| at.set(k),
                        "{p.title}: {p.mismatches.len()} to look at"
                    }
                }
            }
            for n in dto.notes.iter() {
                p { class: "muted", "{n}" }
            }
            if let Some(p) = dto.plans.get(at()) {
                p {
                    "Grey: this set ({p.sheet}). Blue: {name}, {p.their_title}. {p.agree} agree."
                    if p.unsure > 0 { " {p.unsure} other lines on the picture may be walls this set does not have; look at the blue with no grey under it." }
                }
                div { class: "sc-over",
                    div { class: "sc-sheet", dangerous_inner_html: "{p.svg}" }
                    ol {
                        for (k, m) in p.mismatches.iter().enumerate() {
                            li { key: "{k}", "{m.what}" }
                        }
                        if p.mismatches.is_empty() { p { "Nothing differs." } }
                    }
                }
            }
        }
    }
}
