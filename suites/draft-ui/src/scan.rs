//! Read drawings from a PDF and check what was found (ADR 0051).
//!
//! A drafter drops in a plan set, CAD export or scan. Each plan view comes
//! back as the drawing's own lines with the finds drawn over them: the
//! floor's outline, walls, openings, foundation walls, footings, pads. A
//! tick says the reader was right; a kind picked from the library says what
//! it really is (and ticks it); "Not structural" sets it aside. The finds
//! are drawn in the 3D model, and the structural sheets from that.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    Banner, Button, Commands, DocSpec, Pod, Stored, Tone, resume_here, use_action, use_api,
    use_doc, use_get, use_get_when,
};
use suite_draft::client;
use suite_draft::scan::{
    AddFind, FindDto, FindPick, FindShape, KindChoice, Roles, ScanDto, ScanReview, ScanSummary,
    OnSheet, ScanViewDto, PieceResize, PieceSizes, SheetPick, SheetPiece, SheetSvg, Status, is_layout,
};
use suite_draft::scan::{PictureAbout, SheetPicture, SplitFind, add, chips, assembly, fields, frame, notes, pieces, split};

pub(crate) mod hung;
pub(crate) mod overlay;
mod props;

pub(crate) const CSS: &str = r#"
.sc-head { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin-bottom: 4px; font-size: 12px; }
.sc-head .ses-status { font-size: 12px; }
.sc-grow { flex: 1; }
.sc-count { font-size: 12px; color: var(--muted, #667); }
.sc-tabs { display: flex; gap: 4px; align-items: center; overflow-x: auto; white-space: nowrap; padding-bottom: 4px; margin-bottom: 4px; }
.sc-tabs .dw-chip { font-size: 12px; padding: 2px 8px; }
.sc-notes { font-size: 12px; position: relative; }
.sc-notes summary { cursor: pointer; color: var(--muted, #667); padding: 2px 6px; }
.sc-notes-body { position: absolute; z-index: 20; right: 0; width: min(640px, 80vw); max-height: 50vh; overflow: auto; background: var(--panel, #fff); border: 1px solid var(--line, #d0d5dc); border-radius: 6px; padding: 6px 10px; box-shadow: 0 4px 16px rgba(0,0,0,.15); white-space: normal; }
.sc-notes-body p { margin: 4px 0; }
.sc-grid { display: grid; grid-template-columns: minmax(0, 1fr) 300px; gap: 8px; height: calc(var(--view-h, 100vh) - 190px); min-height: 460px; }
@media (max-width: 900px) { .sc-grid { grid-template-columns: 1fr; height: auto; } .sc-list { max-height: 50vh; } }
.sc-left { display: flex; flex-direction: column; min-height: 0; min-width: 0; }
.sc-draw { flex: 1; min-height: 0; border: 1px solid var(--line, #d0d5dc); border-radius: 6px; background: #fff; }
.sc-draw svg { width: 100%; height: 100%; display: block; user-select: none; }
.sc-find { cursor: pointer; }
.sc-find:hover { opacity: 0.8; }
.sc-tools { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; font-size: 12px; min-height: 28px; padding: 2px 0 4px; }
.sc-tools .ses-input { max-width: 170px; }
.sc-shape { flex-basis: 100%; color: var(--warn-ink, #8a5a00); }
.sc-list { font-size: 12px; overflow-y: auto; min-height: 0; border: 1px solid var(--line, #e6e9ee); border-radius: 6px; }
.sc-only { display: block; padding: 4px 6px; color: var(--muted, #667); position: sticky; top: 0; background: var(--panel, #fff); z-index: 1; border-bottom: 1px solid var(--line, #e6e9ee); }
.sc-row { display: grid; grid-template-columns: 18px 52px minmax(0, 1fr) 40px; gap: 4px; align-items: center; padding: 3px 4px; border-bottom: 1px solid var(--line, #e6e9ee); cursor: pointer; }
.sc-row.on { background: var(--info-tint, #e8f1fb); }
.sc-row.rejected { opacity: 0.5; }
.sc-row .ses-badge { font-size: 10px; padding: 0 4px; }
.sc-why { grid-column: 2 / -1; color: var(--muted, #667); font-size: 11px; }
.sc-row select { width: 100%; font-size: 11px; }
.sc-key { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; overflow: hidden; text-overflow: ellipsis; }
.sc-legend { display: flex; flex-wrap: wrap; gap: 8px; font-size: 11px; color: var(--muted, #667); margin-top: 4px; }
.sc-sheet { border: 1px solid var(--line, #d0d5dc); border-radius: 6px; background: #fff; overflow: auto; height: calc(var(--view-h, 100vh) - 190px); min-height: 460px; }
.sc-sheet svg { width: 100%; height: auto; display: block; }
.sc-sheet [data-node] { cursor: pointer; }
.sc-sheet [data-node]:hover path:not(.hit) { stroke: #2b6cb0; }
.sc-roles { grid-column: 2 / -1; display: flex; flex-wrap: wrap; gap: 8px; font-size: 11px; }
.sc-roles label { display: inline-flex; gap: 3px; align-items: center; cursor: pointer; }
.sc-vals { grid-column: 2 / -1; display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 4px; font-size: 11px; }
.sc-handle { cursor: grab; }
.sc-draw { position: relative; outline: none; }
.sc-draw:focus-visible { box-shadow: 0 0 0 2px var(--info-tint, #bcd4f5); }
.sc-left-count { position: absolute; top: 6px; right: 8px; font-size: 11px; color: var(--muted, #667); background: rgba(255,255,255,.85); padding: 1px 6px; border-radius: 8px; pointer-events: none; }
.sc-chip { cursor: pointer; }
.sc-chip .ok:hover rect, .sc-chip .no:hover rect { stroke-width: 0.25; }
.sc-chip.done { opacity: 0.8; }
.sc-props { padding: 6px 8px; display: flex; flex-direction: column; gap: 6px; border-bottom: 1px solid var(--line, #e6e9ee); }
.sc-props p { margin: 0; }
.sc-props-head { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
.sc-props-acts { display: flex; gap: 6px; }
.sc-prop { display: grid; grid-template-columns: minmax(0, 1fr) 62px; gap: 4px; align-items: center; }
.sc-src { font-size: 10px; text-align: center; border-radius: 8px; padding: 1px 4px; background: #eef1f5; color: #4a5361; }
.sc-src.typed { background: #e8f1fb; color: #1a56db; }
.sc-src.read { background: #e6f4ea; color: #2f855a; }
.sc-src.conflict, .sc-src.assumed { background: #fff4e0; color: #8a5a00; }
.sc-src.missing { background: #fdecea; color: #c53030; }
.sc-left-list { font-size: 12px; }
.sc-click { cursor: pointer; }
.sc-pad { padding: 4px 6px; margin: 0; }
.sc-note { padding: 4px 6px; border-bottom: 1px solid var(--line, #f0f2f5); }
.sc-note.rejected { opacity: 0.5; }
.sc-note-head { display: flex; gap: 4px; align-items: center; }
.sc-note-head .dw-chip { font-size: 11px; padding: 0 6px; }
.sc-note-head .dw-chip.ok { color: #2f855a; }
.sc-note-head .dw-chip.no { color: #c53030; }
.sc-note-vals { font-size: 11px; }
.sc-note-text { font-size: 11px; max-height: 3.2em; overflow: hidden; }
.sc-noteval { font-size: 12px; }
.sc-src.note { background: #f1e8fb; color: #6b3fa0; }
.sc-mini { display: grid; grid-template-columns: 56px minmax(0, 1fr) 36px; gap: 4px; padding: 2px 6px; cursor: pointer; border-bottom: 1px solid var(--line, #f0f2f5); }
.sc-mini:hover { background: var(--info-tint, #e8f1fb); }
.sc-handle.move { cursor: move; }
.sc-legend i { display: inline-block; width: 14px; height: 4px; margin-right: 4px; vertical-align: middle; }
.sc-palette { display: flex; flex-wrap: wrap; gap: 3px 10px; align-items: center; font-size: 12px; padding: 2px 0 4px; }
.sc-palette .grp { display: inline-flex; flex-wrap: wrap; gap: 3px; align-items: center; }
.sc-palette .grp > .muted { font-size: 11px; }
.sc-palette .dw-chip { font-size: 11px; padding: 1px 7px; }
.sc-doing { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; font-size: 12px; padding: 3px 8px; margin-bottom: 4px; background: var(--info-tint, #e8f1fb); border-radius: 6px; }
.sc-doing .ses-input { max-width: 150px; }
.sc-add { display: inline-flex; align-items: center; gap: 4px; cursor: pointer; }
.sc-add input { display: none; }
"#;

/// Colour of a find by what it is.
fn colour(kind: &str) -> &'static str {
    match kind {
        "floor/deck" => "#0f766e",
        "floor" | "roof" | "foundation" => "#2b6cb0",
        "support/stem-wall" => "#8b5a2b",
        "support/footing" => "#7b3fa0",
        k if k.starts_with("filler") || k.starts_with("void") => "#2f855a",
        k if k.starts_with("member") || k.starts_with("system") => "#c53030",
        _ => "#dd6b20",
    }
}

pub(crate) fn spec(id: NodeRef) -> DocSpec<ScanReview> {
    DocSpec::new(
        move |api| async move {
            let r = client::get_review(&api, id).await?;
            Ok(Stored {
                revision: r.revision,
                doc: r.review,
            })
        },
        move |api, d: ScanReview, rev| async move {
            let r = client::save_review(&api, id, rev, &d).await?;
            Ok(Stored {
                revision: r.revision,
                doc: r.review,
            })
        },
    )
}

/// The project's drawing sets, and the review of the one open.
#[component]
pub fn ScanDrawings(project: String) -> Element {
    let Ok(pid) = project.parse::<NodeRef>() else {
        return rsx! { Banner { tone: Tone::Bad, message: "This project id is not valid.".to_string() } };
    };
    let mut version = use_signal(|| 0u32);
    let mut pid_sig = use_signal(|| pid);
    if *pid_sig.peek() != pid {
        pid_sig.set(pid);
    }
    let list = use_get::<Vec<ScanSummary>>(move || {
        let _ = version();
        client::scans(pid_sig())
    });
    let mut open = use_signal(|| None::<NodeRef>);
    let api = use_api();
    let action = use_action();
    let mut name = use_signal(String::new);

    // One PDF or several (ADR 0064): the first starts the set, the rest
    // are read into it, so plans, elevations and a structural set in
    // separate files inform each other. Each is kept in the project's
    // files, tagged "drawing set" and the project's code. A picture waits
    // for a person to box the building and say how wide it is (ADR 0178).
    let mut waiting = use_signal(Vec::<overlay::Picked>::new);
    // The set the files picked together go into.
    let mut into = use_signal(|| None::<NodeRef>);
    let read = move |api: ses_ui::ApiClient, (fname, bytes): overlay::Picked, about: PictureAbout| async move {
        let had = *into.peek();
        match had {
            None => {
                let typed = name.peek().trim().to_string();
                let set = if typed.is_empty() { fname.rsplit_once('.').map_or(fname.as_str(), |(stem, _)| stem).to_string() } else { typed };
                let dto = client::create_scan_from(&api, *pid_sig.peek(), &set, &fname, bytes.to_vec(), about).await?;
                into.set(Some(dto.summary.id));
            }
            Some(i) => {
                client::add_pdf(&api, i, None, &fname, bytes.to_vec(), about).await?;
            }
        }
        Ok::<(), ses_ui::ApiError>(())
    };
    let show_set = move || {
        open.set(*into.peek());
        name.set(String::new());
        version += 1;
    };
    let api_f = api.clone();
    let read_files = use_callback(move |files: Vec<dioxus::html::FileData>| {
        if files.is_empty() {
            return;
        }
        let api = api_f.clone();
        let mut show_set = show_set;
        action.run(async move {
            let (pdfs, pictures) = overlay::sorted(files).await?;
            into.set(None);
            waiting.set(pictures);
            let any = !pdfs.is_empty();
            for f in pdfs {
                read(api.clone(), f, PictureAbout::default()).await?;
            }
            if any {
                show_set();
            }
            Ok(())
        });
    });
    let read_picture = use_callback(move |about: PictureAbout| {
        let Some(p) = waiting.peek().first().cloned() else { return };
        let api = api.clone();
        let mut show_set = show_set;
        action.run(async move {
            read(api, p, about).await?;
            waiting.with_mut(|w| w.remove(0));
            show_set();
            Ok(())
        });
    });
    let setup = waiting().first().cloned().map(|p| {
        rsx! {
            overlay::PictureSetup { key: "{p.0}", picture: p, known: into().is_some(), busy: action.busy(), go: "Read it",
                on_read: move |about| read_picture.call(about),
                on_cancel: move |_| waiting.with_mut(|w| { w.remove(0); })
            }
        }
    });

    let sets: Vec<ScanSummary> = match &*list.read() {
        Some(Ok(v)) => v.clone(),
        _ => Vec::new(),
    };
    let current = open()
        .filter(|o| sets.iter().any(|s| s.id == *o))
        .or_else(|| sets.first().map(|s| s.id));

    rsx! {
        style { {CSS} }
        style { {crate::learn::CSS} }
        if sets.is_empty() {
            Pod { collapsible: true, stack: true, title: "Read a drawing set",
                p { class: "muted",
                    "Drop in a plan set as a PDF, or several at once (plans, elevations, a structural set): a CAD export (exact lines and layers) or a scan (150 dpi or better; it is squared up and its lines traced). "
                    "A photo or a picture of a plan (JPG, PNG) works too, even one drawn by hand: get the whole sheet in with some table round it. "
                    "SES proposes each floor outline, wall, opening, foundation wall, footing and pad, and reads the levels, roof pitch and framing notes off the elevations and sections. Tick what it got right, pick the right kind where it did not. "
                    "An architect's set with no structural plans? Propose structure adds footings, joists, headers, the ridge beam and rafters to check the same way, and Structural sheets draws them. "
                    "Read here, a set is drawn in the 3D model once you press Done on it there."
                }
                Commands {
                    input { r#type: "file", accept: overlay::ACCEPT, multiple: true, onchange: move |e| read_files.call(e.files()) }
                    if action.busy() { span { class: "muted", "Reading the drawings..." } }
                }
                {action.error()}
            }
        }
        if !sets.is_empty() {
            div { class: "bd-tabs",
                for s in sets.clone() {
                    button { key: "{s.id}",
                        class: if Some(s.id) == current { "dw-chip on" } else { "dw-chip" },
                        onclick: move |_| open.set(Some(s.id)),
                        "{s.name} ({s.confirmed}/{s.finds} checked)"
                    }
                }
                label { class: "dw-chip sc-add", title: "Read another set, PDFs or pictures",
                    "+ Add a set"
                    input { r#type: "file", accept: overlay::ACCEPT, multiple: true, onchange: move |e| read_files.call(e.files()) }
                }
                if action.busy() { span { class: "muted", "Reading the drawings..." } }
                {action.error()}
            }
        }
        {setup}
        if let Some(id) = current.filter(|_| waiting.read().is_empty()) {
            ScanReviewScreen { key: "{id}", id, project: pid, on_changed: move |_| version += 1 }
        }
    }
}

/// One set: its views, the finds over each, and the checks.
#[component]
pub(crate) fn ScanReviewScreen(
    id: NodeRef,
    project: NodeRef,
    on_changed: EventHandler<()>,
    /// Over the 3D window, on the sheets hung in the model (ADR 0190).
    #[props(default)]
    hung: Option<hung::Hung>,
    /// The model was brought up to the checks; what was said of it.
    #[props(default)]
    on_model: EventHandler<Vec<String>>,
    /// Show what stands on this level (`None`: on any), or nothing.
    #[props(default)]
    on_stand: EventHandler<Option<Option<String>>>,
    #[props(default)]
    on_done: EventHandler<()>,
) -> Element {
    let mut refresh = use_signal(|| 0u32);
    let data = use_get::<ScanDto>(move || {
        let _ = refresh();
        client::scan(id)
    });
    let kinds = use_get::<Vec<KindChoice>>(|| format!("{}/scan-kinds", client::BASE));
    let doc = use_doc(Some(suite_draft::keys::scan(id)), move || spec(id));
    let mut view_at = use_signal(|| 0usize);
    let mut picked = use_signal(|| None::<NodeRef>);
    let mut piece = use_signal(|| 0usize);
    // Finds taken in by a dragged box, or picked with Shift (ADR 0081).
    let mut many = use_signal(Vec::<NodeRef>::new);
    let mut notes = use_signal(Vec::<String>::new);
    // The flat screen is for the sheets that go out: checking is done in
    // the model.
    let flat = hung.is_none();
    let mut sheets_on = use_signal(move || flat);
    let mut standing = use_signal(|| false);
    let mut putting = use_signal(|| false);
    let mut adding = use_signal(|| false);
    let mut set_open = use_signal(|| false);
    let roomy = hung.as_ref().is_some_and(|h| h.wide);
    let mut about_open = use_signal(move || roomy);
    // Which revision of the checks the model has.
    let mut in_model = use_signal(|| None::<u64>);
    let mut aim = use_signal(|| None::<Aim>);
    use_effect(move || {
        let Some(a) = aim() else { return };
        hung::look(a.canvas, &a.on, a.size, if a.wide { [74.0, 424.0] } else { [12.0, 12.0] });
        if *standing.peek() {
            hung::tip(a.canvas);
            on_stand.call(Some(a.level));
        }
    });
    // The panels open and shut with the room there is.
    let mut was_roomy = use_signal(move || roomy);
    if *was_roomy.peek() != roomy {
        was_roomy.set(roomy);
        about_open.set(roomy);
        set_open.set(false);
    }
    let mut overlay_on = use_signal(|| false);
    // The learner's second opinion (ADR 0059), filled by `LearnPanel`.
    let learned = use_signal(|| None::<suite_draft::learn::LearnedDto>);
    let mut reading = use_signal(|| false);
    // Adding what was missed and splitting what was read (ADR 0173): what
    // the pointer does, the mark the next one gets, what went wrong.
    let mut mode = use_signal(|| Mode::Check);
    let mut word = use_signal(String::new);
    let mut trouble = use_signal(|| None::<String>);
    // The original sheet behind the finds: which of the view's, or none.
    let mut under = use_signal(|| Some(0usize));
    let mut view_now = use_signal(|| None::<NodeRef>);
    let behind = use_get_when::<Vec<SheetPicture>>(move || view_now().filter(|_| under().is_some()).map(|v| client::view_sheets(id, v)));

    let Some(Ok(scan)) = &*data.read() else {
        return match &*data.read() {
            Some(Err(e)) if !flat => rsx! { hung::Waiting { message: e.to_string(), on_done } },
            None if !flat => rsx! { hung::Waiting { message: "Loading the drawings…", on_done } },
            Some(Err(e)) => rsx! { Banner { tone: Tone::Bad, message: e.to_string() } },
            _ => rsx! { p { class: "muted", "Loading the drawings..." } },
        };
    };
    let mut scan = scan.clone();
    let Some(doc) = doc else { return rsx! {} };
    let Some(review) = doc.get() else {
        return if flat { rsx! { p { class: "muted", "Loading the review..." } } } else { rsx! { hung::Waiting { message: "Loading the drawings…", on_done } } };
    };
    // What the notes say each find is built of (ADR 0082), with the notes
    // as accepted or discarded now: the server's answer is redone here so a
    // discard shows at once.
    for n in scan.notes.iter_mut() {
        if let Some(p) = review.notes.iter().find(|x| x.id == n.id) {
            n.status = p.status;
        }
    }
    let note_cover = {
        let storeys = frame::storeys(&scan.views, &review, &scan.facts);
        let kinds_now: std::collections::BTreeMap<NodeRef, String> = review.finds.iter().map(|p| (p.id, p.kind.clone())).collect();
        let shear: std::collections::BTreeMap<NodeRef, bool> = frame::wall_roles(&scan.views, &review, &scan.facts).into_iter().map(|(k, (r, _))| (k, r.shear)).collect();
        for f in scan.views.iter_mut().flat_map(|v| v.finds.iter_mut()) {
            let from: Vec<String> = f.props.iter().filter_map(|(k, _)| k.strip_suffix(".from").map(str::to_string)).collect();
            f.props.retain(|(k, _)| !k.ends_with(".from") && !from.contains(k));
        }
        let cover = notes::applies(&scan.views, &scan.notes, &kinds_now, &shear, &storeys);
        let vals = notes::values(&scan.views, &scan.notes, &cover);
        for f in scan.views.iter_mut().flat_map(|v| v.finds.iter_mut()) {
            if let Some(v) = vals.get(&f.id) {
                f.props.extend(v.iter().cloned());
            }
        }
        cover
    };
    let kinds: Vec<KindChoice> = match &*kinds.read() {
        Some(Ok(k)) => k.clone(),
        _ => Vec::new(),
    };
    let pick_of = |f: NodeRef| review.finds.iter().find(|p| p.id == f).cloned();
    let vi = view_at().min(scan.views.len().saturating_sub(1));
    let Some(mut view) = scan.views.get(vi).cloned() else {
        let message = "This set has no plan views.";
        return if flat { rsx! { p { class: "muted", "{message}" } } } else { rsx! { hung::Waiting { message, on_done } } };
    };
    if *view_now.peek() != Some(view.id) {
        view_now.set(Some(view.id));
    }
    let behind: Vec<SheetPicture> = match &*behind.read() {
        Some(Ok(Some(v))) => v.clone(),
        _ => Vec::new(),
    };
    // A plan reads as the structural plan of what its walls carry (ADR
    // 0060): the main floor plan is the second floor framing plan, the top
    // plan the roof framing plan. The proposed framing those walls hold up
    // is drawn on it, moved into the plan's own frame.
    let storeys = frame::storeys(&scan.views, &review, &scan.facts);
    let filled = assembly::filled(&scan.views, &review, &scan.facts);
    let members = assembly::marks(&view, &review, &filled);
    let here = if is_layout(&view.title) {
        None
    } else {
        storeys.iter().position(|s| s.title == view.title)
    };
    let lifted: Vec<NodeRef> = match (here, scan.views.iter().find(|v| is_layout(&v.title))) {
        (Some(k), Some(l)) => {
            let above: Vec<FindDto> = l
                .finds
                .iter()
                .filter(|f| f.prop("plan").and_then(|p| frame::carried_by(&storeys, p)) == Some(k))
                .cloned()
                .collect();
            let ids = above.iter().map(|f| f.id).collect();
            view.finds.extend(above);
            ids
        }
        _ => Vec::new(),
    };
    // Framing a person draws on this plan (ADR 0066): what its walls carry
    // (the floor above, or the roof on the top plan), and beams on its walls.
    let framing: Option<(String, String, bool)> = here.map(|k| {
        let top = k + 1 == storeys.len();
        let bay = if top {
            "roof".to_string()
        } else {
            format!("floor:{}", frame::floor_name(&storeys, k + 1))
        };
        (bay, format!("walls:{}", storeys[k].title), top)
    });
    let total = review.finds.len();
    let checked = review
        .finds
        .iter()
        .filter(|f| f.status == Status::Confirmed)
        .count();
    let unchecked = review
        .finds
        .iter()
        .filter(|f| f.status == Status::Unchecked)
        .count();
    let can_edit = scan.can_edit;

    let set_pick = move |f: NodeRef, change: Box<dyn FnOnce(&mut FindPick)>| {
        doc.edit(move |r: &mut ScanReview| {
            if let Some(p) = r.finds.iter_mut().find(|p| p.id == f) {
                change(p);
            }
        });
    };
    // Accept, discard or undo several at once, from the chips, the keys or
    // the panel (ADR 0081).
    let set_status = move |ids: Vec<NodeRef>, s: Status| {
        doc.edit(move |r: &mut ScanReview| {
            for p in r.finds.iter_mut().filter(|p| ids.contains(&p.id)) {
                p.status = s;
            }
        });
    };
    let view_ids: Vec<NodeRef> = view.finds.iter().map(|f| f.id).collect();
    let sure: Vec<(NodeRef, f64)> = view.finds.iter().map(|f| (f.id, f.confidence)).collect();
    // One more PDF into this set (ADR 0064), as a command on the review so
    // its revision moves with the set's.
    // A picture waits for its box and width first (ADR 0178).
    let mut waiting = use_signal(Vec::<overlay::Picked>::new);
    let send = use_callback(move |(items, picture): (Vec<(overlay::Picked, PictureAbout)>, bool)| {
        doc.flush();
        reading.set(true);
        // The command runs in the document store. These signals belong to
        // this screen, so the update comes back here (see `resume_here`).
        let done = resume_here(move |read: bool| {
            reading.set(false);
            // A picture that would not read stays, to box again.
            if read {
                waiting.with_mut(|w| w.remove(0));
            }
            refresh += 1;
        });
        doc.command(move |api, rev| {
            let items = items.clone();
            let done = done.clone();
            async move {
                let mut version = Some(rev);
                let mut out = Ok(());
                for ((fname, bytes), about) in items {
                    if let Err(e) = client::add_pdf(&api, id, version.take(), &fname, bytes.to_vec(), about).await {
                        out = Err(e);
                        break;
                    }
                }
                done.send(picture && out.is_ok());
                on_changed.call(());
                out?;
                let r = client::get_review(&api, id).await?;
                Ok(Stored {
                    revision: r.revision,
                    doc: r.review,
                })
            }
        });
    });
    let add_files = move |files: Vec<dioxus::html::FileData>| {
        spawn(async move {
            match overlay::sorted(files).await {
                Ok((pdfs, pictures)) => {
                    waiting.set(pictures);
                    if !pdfs.is_empty() {
                        send.call((pdfs.into_iter().map(|p| (p, PictureAbout::default())).collect(), false));
                    }
                }
                Err(e) => notes.set(vec![e.message]),
            }
        });
    };
    let check_sure = move |_| {
        let sure = sure.clone();
        doc.edit(move |r: &mut ScanReview| {
            for p in r.finds.iter_mut().filter(|p| p.status == Status::Unchecked) {
                if sure.iter().any(|(id, c)| *id == p.id && *c >= 0.8) {
                    p.status = Status::Confirmed;
                }
            }
        });
    };
    let check_view = move |_| {
        let ids = view_ids.clone();
        doc.edit(move |r: &mut ScanReview| {
            for p in r
                .finds
                .iter_mut()
                .filter(|p| p.status == Status::Unchecked && ids.contains(&p.id))
            {
                p.status = Status::Confirmed;
            }
        });
    };
    let repropose = move || {
        doc.flush();
        let done = resume_here(move |n: Vec<String>| {
            notes.set(n);
            refresh += 1;
        });
        doc.command(move |api, rev| {
            let done = done.clone();
            async move {
                let b = client::frame_scan(&api, id, rev).await?;
                done.send(b.notes.clone());
                on_changed.call(());
                Ok(Stored {
                    revision: b.review.revision,
                    doc: b.review.review,
                })
            }
        });
    };
    let propose = move |_| repropose();
    // Plans of one storey on more than one sheet (an architect's plan and
    // an engineer's framing plan): one drawing (ADR 0068).
    let apart = {
        let mut seen = std::collections::BTreeMap::new();
        for v in scan.views.iter().filter(|v| !is_layout(&v.title)) {
            if let Some(st) = suite_draft::scan::storey_of(&v.title) {
                *seen.entry(st).or_insert(0usize) += 1;
            }
        }
        seen.values().any(|n| *n > 1)
    };
    let combine = move |_| {
        doc.flush();
        let done = resume_here(move |n: Vec<String>| {
            notes.set(if n.is_empty() { vec!["Nothing to combine: no two plans of one storey of the same building.".to_string()] } else { n });
            view_at.set(0);
            refresh += 1;
        });
        doc.command(move |api, rev| {
            let done = done.clone();
            async move {
                let b = client::combine_scan(&api, id, rev).await?;
                done.send(b.notes.clone());
                on_changed.call(());
                Ok(Stored {
                    revision: b.review.revision,
                    doc: b.review.review,
                })
            }
        });
    };
    // A find's new shape: one box is a move; several are pieces (ADR 0058).
    let set_pieces = move |(f, ps): (NodeRef, Vec<[f64; 4]>)| {
        set_pick(
            f,
            Box::new(move |p: &mut FindPick| {
                p.set.retain(|(k, _)| k != "pieces");
                let b = pieces::bounds(&ps);
                p.moved = Some(FindShape::Rect {
                    x0: b[0],
                    y0: b[1],
                    x1: b[2],
                    y1: b[3],
                });
                if ps.len() > 1 {
                    p.set.push(("pieces".into(), pieces::format_pieces(&ps)));
                } else {
                    p.set.retain(|(k, _)| k != "pitches");
                }
                p.status = Status::Confirmed;
            }),
        );
    };

    // Each wall's roles as the proposal sees them: your ticks, else the
    // reader's guess.
    let roles_of = frame::wall_roles(&scan.views, &review, &scan.facts);
    let finds: Vec<(FindDto, FindPick)> = view
        .finds
        .iter()
        .filter_map(|f| pick_of(f.id).map(|p| (f.clone(), p)))
        .collect();
    // The same, where they are drawn on this plan (framing is kept in the
    // set's frame), for the tools that are drawn over them.
    let off = view.offset;
    let shift = move |s: &FindShape, sign: f64| {
        let q = |p: [f64; 2]| [p[0] + off[0] * sign, p[1] + off[1] * sign];
        match s {
            FindShape::Line { a, b, width } => FindShape::Line { a: q(*a), b: q(*b), width: *width },
            FindShape::Rect { x0, y0, x1, y1 } => {
                let ([x0, y0], [x1, y1]) = (q([*x0, *y0]), q([*x1, *y1]));
                FindShape::Rect { x0, y0, x1, y1 }
            }
        }
    };
    let drawn: Vec<(FindDto, FindPick)> = finds
        .iter()
        .cloned()
        .map(|(mut f, mut p)| {
            if lifted.contains(&f.id) {
                f.shape = shift(&f.shape, -1.0);
                p.moved = p.moved.map(|s| shift(&s, -1.0));
            }
            (f, p)
        })
        .collect();
    let plans = framing.as_ref().map(|(over, walls, _)| add::Plans { over: over.clone(), walls: walls.clone() }).unwrap_or_default();
    let words = |key: &str| fields::words_used(scan.views.iter().flat_map(|v| &v.finds), &review.finds, key);
    // One change to the set that is made on the server: add, split, join.
    // What it made is picked.
    let run = move |what: Change| {
        doc.flush();
        let done = resume_here(move |new_id: Option<NodeRef>| {
            if let Some(new_id) = new_id {
                many.set(Vec::new());
                piece.set(0);
                picked.set(Some(new_id));
            }
            refresh += 1;
            focus_plan();
        });
        doc.command(move |api, rev| {
            let what = what.clone();
            let done = done.clone();
            async move {
                let before: Vec<NodeRef> = doc.get().map(|r| r.finds.iter().map(|p| p.id).collect()).unwrap_or_default();
                let r = match &what {
                    Change::Add(a) => client::add_find(&api, id, rev, a).await?,
                    Change::Split(s) => client::split_find(&api, id, rev, s).await?,
                    Change::Join(f) => client::join_find(&api, id, rev, *f).await?,
                };
                done.send(r.review.finds.iter().find(|p| !before.contains(&p.id)).map(|p| p.id));
                Ok(Stored { revision: r.revision, doc: r.review })
            }
        });
    };
    let on_draw = {
        let (drawn, plans, lifted) = (drawn.clone(), plans.clone(), lifted.clone());
        let view_id = view.id;
        move |(a, b): ([f64; 2], [f64; 2])| {
            let made = match *mode.peek() {
                Mode::Check => return,
                Mode::Add(i) => {
                    // Framing already proposed is not a wall to put a window
                    // in, and is not on this view.
                    let own: Vec<(FindDto, FindPick)> = drawn.iter().filter(|(f, _)| !lifted.contains(&f.id)).cloned().collect();
                    add::make(&add::TOOLS[i], view_id, a, b, &word.peek(), &plans, &own).map(Change::Add)
                }
                Mode::Split => split::cut(&drawn, *picked.peek(), a, b).map(|(find, at, across_x)| {
                    let at = if lifted.contains(&find) { [at[0] + off[0], at[1] + off[1]] } else { at };
                    Change::Split(SplitFind { find, at, across_x })
                }),
            };
            match made {
                Ok(c) => {
                    trouble.set(None);
                    run(c);
                }
                Err(e) => trouble.set(Some(e)),
            }
        }
    };
    // A dragged joint of a split wall or floor brings its neighbour along.
    let finds_f = finds.clone();
    let reshape = use_callback(move |(f, shape): (NodeRef, FindShape)| {
        let also = split::follow(&finds_f, f, &shape);
        doc.edit(move |r: &mut ScanReview| {
            for (g, s) in std::iter::once((f, shape)).chain(also) {
                if let Some(p) = r.finds.iter_mut().find(|p| p.id == g) {
                    p.moved = Some(s);
                    p.status = Status::Confirmed;
                }
            }
        });
    });
    let learn_views: Vec<Vec<NodeRef>> = scan
        .views
        .iter()
        .map(|v| v.finds.iter().map(|f| f.id).collect())
        .collect();
    let sel: Option<(FindDto, FindPick)> =
        picked().and_then(|id| finds.iter().find(|(f, _)| f.id == id).cloned());
    // What the panel shows: the box's finds, else the one picked.
    let chosen: Vec<NodeRef> = if many().is_empty() { picked().into_iter().collect() } else { many() };
    let sel_all: Vec<(FindDto, FindPick)> = chosen.iter().filter_map(|id| finds.iter().find(|(f, _)| f.id == *id).cloned()).collect();
    // Tab's order: the learner's least sure first, then by how sure the
    // reader was.
    let order = chips::check_order(&view.finds, learned.read().as_ref().map(|l| l.order.as_slice()).unwrap_or(&[]));
    let picks_now = review.finds.clone();
    let left_list: Vec<(NodeRef, String, String, f64)> = order
        .iter()
        .filter_map(|id| finds.iter().find(|(f, p)| f.id == *id && p.status == Status::Unchecked))
        .map(|(f, p)| (f.id, f.key.clone(), p.kind.clone(), f.confidence))
        .collect();
    let view_finds = view.finds.clone();
    // Each note, as it stands, and how many finds it covers.
    let mut covered: std::collections::BTreeMap<NodeRef, Vec<NodeRef>> = std::collections::BTreeMap::new();
    for (f, list) in &note_cover {
        for (n, _) in list {
            covered.entry(*n).or_default().push(*f);
        }
    }
    let notes_rows: Vec<(notes::NoteDto, Status, usize)> = scan.notes.iter().map(|n| (n.clone(), n.status, covered.get(&n.id).map(Vec::len).unwrap_or(0))).collect();
    let view_ids_all: Vec<NodeRef> = view.finds.iter().map(|f| f.id).collect();
    let chosen_k = chosen.clone();
    let (order_n, picks_n) = (order.clone(), picks_now.clone());
    let next = use_callback(move |_: ()| {
        let now = *picked.peek();
        if let Some(n) = chips::next_to_check(&order_n, &picks_n, now) {
            many.set(Vec::new());
            piece.set(0);
            picked.set(Some(n));
        }
    });
    // Say what is in hand is right or not, and go on to the next to check.
    // `with`: a wall's doors and windows with it (aj).
    let judge = use_callback(move |(s, with): (Status, bool)| {
        if chosen_k.is_empty() {
            return;
        }
        let ids: Vec<NodeRef> = if with && s == Status::Confirmed {
            chosen_k.iter().flat_map(|w| chips::with_openings(*w, &view_finds)).collect()
        } else {
            chosen_k.clone()
        };
        set_status(ids, s);
        let mut after = picks_now.clone();
        for p in after.iter_mut().filter(|p| chosen_k.contains(&p.id)) {
            p.status = s;
        }
        let now = *picked.peek();
        if s != Status::Unchecked && let Some(n) = chips::next_to_check(&order, &after, now) {
            many.set(Vec::new());
            piece.set(0);
            picked.set(Some(n));
        }
    });
    let on_key = move |e: KeyboardEvent| {
        if !can_edit {
            return;
        }
        match e.key() {
            Key::Tab => {
                e.prevent_default();
                next.call(());
            }
            Key::Escape => {
                mode.set(Mode::Check);
                adding.set(false);
                trouble.set(None);
                many.set(Vec::new());
                picked.set(None);
            }
            Key::Character(c) => {
                let s = match c.to_ascii_lowercase().as_str() {
                    "a" => Status::Confirmed,
                    "d" => Status::Rejected,
                    "u" => Status::Unchecked,
                    _ => return,
                };
                e.prevent_default();
                judge.call((s, e.modifiers().shift()));
            }
            _ => {}
        }
    };
    let notes_now = notes();
    let note_count = notes_now.len()
        + view.notes.len()
        + usize::from(!scan.facts.levels.is_empty() || !scan.facts.notes.is_empty());

    // Over the 3D window the plan lies on its sheet, and the camera looks
    // square at it when it is turned to.
    let laid = hung.as_ref().map(|h| hung::lies(&view, &scan.views, &h.sheets));
    if let (Some(h), Some(on)) = (hung.as_ref().filter(|h| h.ready), laid) {
        let now = Aim { canvas: h.canvas, view: view.id, on, size: view.size, wide: h.wide, level: hung::level_of(&view, &h.sheets), again: aim.peek().as_ref().map_or(0, |a| a.again) };
        if aim.peek().as_ref() != Some(&now) {
            aim.set(Some(now));
        }
    }
    let learn = rsx! {
        crate::learn::LearnPanel { id, revision: doc.revision(), can_edit, learned,
            on_pick: move |f: NodeRef| {
                if let Some(i) = learn_views.iter().position(|ids| ids.contains(&f)) {
                    view_at.set(i);
                }
                sheets_on.set(false); overlay_on.set(false);
                picked.set(Some(f));
            },
        }
    };
    let setup = rsx! {
        if let Some(p) = waiting().first().cloned() {
            overlay::PictureSetup { key: "{p.0}", picture: p.clone(), known: true, busy: reading(), go: "Read it into this set",
                on_read: move |about| send.call((vec![(p.clone(), about)], true)),
                on_cancel: move |_| waiting.with_mut(|w| { w.remove(0); })
            }
        }
    };
    let sheet_behind = rsx! {
        if !behind.is_empty() || under().is_none() {
            div { class: "sc-palette",
                span { class: "grp",
                    span { class: "muted", "Original sheet behind" }
                    for (i, b) in behind.iter().enumerate() {
                        button { key: "{i}", class: if under() == Some(i) { "dw-chip on" } else { "dw-chip" }, onclick: move |_| under.set(Some(i)), "{b.name}" }
                    }
                    if under().is_some() {
                        button { class: "dw-chip", onclick: move |_| under.set(None), "Hide" }
                    } else {
                        button { class: "dw-chip", onclick: move |_| under.set(Some(0)), "Show" }
                    }
                }
            }
        }
    };
    let tools = rsx! {
        SelTools { sel: sel.clone(), piece: piece(), can_edit, facts_pitch: scan.facts.main_pitch(), view_id: view.id, framing: framing.clone(),
            on_add: move |a: AddFind| run(Change::Add(a)),
            on_split: move |c: SplitFind| run(Change::Split(c)),
            on_join: move |f: NodeRef| { picked.set(None); run(Change::Join(f)); },
            on_pieces: set_pieces,
            on_piece: move |i: usize| piece.set(i),
            on_pitches: move |(f, v): (NodeRef, String)| {
                set_pick(f, Box::new(move |p: &mut FindPick| {
                    p.set.retain(|(k, _)| k != "pitches");
                    if !v.trim_matches(';').is_empty() {
                        p.set.push(("pitches".into(), v));
                    }
                }));
            },
            on_reset: move |f: NodeRef| set_pick(f, Box::new(move |p: &mut FindPick| { p.moved = None; p.set.retain(|(k, _)| k != "pieces" && k != "pitches"); })),
            on_delete: move |f: NodeRef| { set_pick(f, Box::new(move |p: &mut FindPick| p.status = Status::Rejected)); picked.set(None); },
        }
    };
    let plan = rsx! {
        div { class: "sc-draw", tabindex: "0", onkeydown: on_key,
            span { class: "sc-left-count", "{left_list.len()} left to check here" }
            PlanPicture { view: view.clone(), review: review.clone(), members: members.clone(), picked: picked(), piece: piece(), can_edit, lifted: lifted.clone(), off: view.offset,
                many: many(),
                on_pick: move |f: NodeRef| { many.set(Vec::new()); if *picked.peek() != Some(f) { piece.set(0); } picked.set(Some(f)); },
                on_status: move |(ids, st): (Vec<NodeRef>, Status)| set_status(ids, st),
                on_box: move |ids: Vec<NodeRef>| { picked.set(ids.first().copied()); many.set(if ids.len() > 1 { ids } else { Vec::new() }); },
                on_piece: move |i: usize| piece.set(i),
                on_move: move |(f, shape): (NodeRef, FindShape)| {
                    picked.set(Some(f));
                    reshape.call((f, shape));
                },
                on_pieces: move |(f, ps): (NodeRef, Vec<[f64; 4]>)| {
                    if let [r] = ps[..] {
                        reshape.call((f, FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] }));
                    } else {
                        set_pieces((f, ps));
                    }
                },
                mode: mode(),
                under: under().and_then(|i| behind.get(i).or(behind.first()).cloned()),
                on_draw,
                hung: laid.map(|l| l.marks()), clear: standing(),
            }
        }
    };
    let panel = rsx! {
        props::PropsPanel { key: "{chosen.len()}-{chosen.first().map(|c| c.to_string()).unwrap_or_default()}", sel: sel_all.clone(), kinds: kinds.clone(), can_edit,
            roles: chosen.first().and_then(|c| roles_of.get(c).cloned()),
            learned: chosen.first().and_then(|c| learned.read().as_ref().and_then(|l| l.find(*c).cloned())),
            on_status: {
                let ids = chosen.clone();
                move |st: Status| set_status(ids.clone(), st)
            },
            on_kind: {
                let ids = chosen.clone();
                move |k: String| {
                    let ids = ids.clone();
                    doc.edit(move |r: &mut ScanReview| {
                        for p in r.finds.iter_mut().filter(|p| ids.contains(&p.id)) {
                            p.kind = k.clone();
                            p.status = Status::Confirmed;
                        }
                    });
                }
            },
            on_roles: {
                let f = chosen.first().copied();
                move |r: Option<Roles>| if let Some(f) = f { set_pick(f, Box::new(move |p: &mut FindPick| p.roles = r)) }
            },
            made: chosen.first().and_then(|c| filled.get(c)?.get(piece().min(filled[c].len() - 1)).cloned()),
            words: sel_all.first().and_then(|(_, p)| fields::words_for(&p.kind)).map(|w| words(w.key)).unwrap_or_default(),
            on_word: {
                let ids = chosen.clone();
                move |(k, t): (String, String)| {
                    let ids = ids.clone();
                    doc.edit(move |r: &mut ScanReview| {
                        for p in r.finds.iter_mut().filter(|p| ids.contains(&p.id)) {
                            p.set.retain(|(x, _)| *x != k);
                            if !t.trim().is_empty() {
                                p.set.push((k.clone(), t.trim().to_string()));
                                p.status = Status::Confirmed;
                            }
                        }
                    });
                }
            },
            on_value: {
                let ids = chosen.clone();
                move |(k, v): (String, Option<f64>)| {
                    let ids = ids.clone();
                    let redraw = k == "eave_ft" || k == "rake_ft";
                    doc.edit(move |r: &mut ScanReview| {
                        for p in r.finds.iter_mut().filter(|p| ids.contains(&p.id)) {
                            p.set.retain(|(x, _)| *x != k);
                            if let Some(v) = v {
                                p.set.push((k.clone(), format!("{v}")));
                            }
                        }
                    });
                    // The roof is redrawn with the new overhang.
                    if redraw {
                        repropose();
                    }
                }
            },
        }
        props::ToCheck { left: left_list.clone(),
            on_pick: move |id: NodeRef| { many.set(Vec::new()); piece.set(0); picked.set(Some(id)); },
        }
        props::NotesList { notes: notes_rows.clone(), read: scan.notes_read, can_edit,
            on_status: move |(n, st): (NodeRef, Status)| {
                doc.edit(move |r: &mut ScanReview| {
                    if let Some(p) = r.notes.iter_mut().find(|p| p.id == n) {
                        p.status = st;
                    }
                });
            },
            on_show: move |n: NodeRef| {
                let here: Vec<NodeRef> = covered.get(&n).map(|v| v.iter().copied().filter(|f| view_ids_all.contains(f)).collect()).unwrap_or_default();
                picked.set(here.first().copied());
                many.set(if here.len() > 1 { here } else { Vec::new() });
            },
        }
    };
    let about_set = rsx! {
        if !scan.files.is_empty() {
            p { {files_line(&scan)} }
            if let Some(message) = not_kept(&scan) {
                Banner { tone: Tone::Warn, message }
            }
        }
        if !scan.facts.levels.is_empty() || !scan.facts.notes.is_empty() {
            p { {facts_line(&scan)} }
        }
        for n in notes_now.clone() {
            p { "{n}" }
        }
        for n in view.notes.clone() {
            p { "{n}" }
        }
    };
    let palette = rsx! {
        Palette { mode: mode(),
            on_mode: move |m: Mode| { trouble.set(None); word.set(String::new()); mode.set(m); adding.set(false); focus_plan(); },
        }
    };
    let doing = rsx! {
        Doing { key: "{mode():?}", mode: mode(), word: word(), trouble: trouble(),
            words: match mode() { Mode::Add(i) => fields::words_for(add::TOOLS[i].kind).map(|w| words(w.key)).unwrap_or_default(), _ => Vec::new() },
            on_word: move |t: String| word.set(t),
            on_done: move |_| { trouble.set(None); mode.set(Mode::Check); focus_plan(); },
        }
    };
    if let Some(h) = hung {
        let project = h.project;
        // Put what was checked in the model: what was corrected is drawn
        // again, what is not there goes, what was added is drawn.
        let put = use_callback(move |leave: bool| {
            let then = move || {
                if leave {
                    on_done.call(());
                } else {
                    standing.set(true);
                    aim.with_mut(|a| if let Some(a) = a { a.again += 1 });
                }
            };
            let mut then = then;
            if !can_edit || (*in_model.peek() == Some(doc.revision()) && !doc.dirty()) {
                return then();
            }
            putting.set(true);
            doc.flush();
            let done = resume_here(move |r: Option<(u64, Vec<String>)>| {
                putting.set(false);
                let Some((rev, said)) = r else { return };
                in_model.set(Some(rev));
                on_model.call(said);
                then();
            });
            doc.command(move |api, _| {
                let done = done.clone();
                async move {
                    let go = async {
                        let d = client::drawn_model(&api, project).await?;
                        let d = client::propose_scan(&api, project, &suite_draft::dto::ProposeRequest { revision: d.revision, scan: id }).await?;
                        let r = client::get_review(&api, id).await?;
                        Ok((d.notes, r))
                    };
                    match go.await {
                        Ok((said, r)) => {
                            done.send(Some((r.revision, said)));
                            Ok(Stored { revision: r.revision, doc: r.review })
                        }
                        Err(e) => {
                            done.send(None);
                            Err(e)
                        }
                    }
                }
            });
        });
        let lay_flat = move || {
            if *standing.peek() {
                standing.set(false);
                on_stand.call(None);
                aim.with_mut(|a| if let Some(a) = a { a.again += 1 });
            }
        };
        let mut go_to = move |i: usize| {
            let mut lay_flat = lay_flat;
            lay_flat();
            view_at.set(i);
            many.set(Vec::new());
            picked.set(None);
            mode.set(Mode::Check);
            focus_plan();
        };
        let left_in = |v: &ScanViewDto| v.finds.iter().filter(|f| pick_of(f.id).is_some_and(|p| p.status == Status::Unchecked)).count();
        let views: Vec<(String, usize)> = scan.views.iter().map(|v| (hung::short(v), left_in(v))).collect();
        let who = match (&sel, chosen.len()) {
            (_, n) if n > 1 => Some(format!("{n} selected")),
            (Some((f, _)), _) => Some(f.key.clone()),
            _ => None,
        };
        let none = chosen.is_empty() || !can_edit;
        let plan_here = can_edit && !is_layout(&view.title);
        let ready = h.ready;
        let canvas = h.canvas;
        return rsx! {
            div { "data-check": "true",
                if ready {
                    div { id: "ck-paper", onmounted: move |_| { hung::follow_camera(canvas); focus_plan(); }, {plan} }
                }
                hung::SheetBar { title: views[vi].0.clone(), left: left_list.len(), at: vi, of: views.len(), standing: standing(), busy: putting(),
                    on_go: go_to,
                    on_stand: move |_| { let mut lay_flat = lay_flat; if *standing.peek() { lay_flat() } else { put.call(false) } },
                    on_done: move |_| put.call(true),
                }
                div { class: "ck-save", {doc.status_bar()} }
                if mode() != Mode::Check { {doing} }
                nav { class: "dk-rail l", "aria-label": "The set",
                    button { class: if set_open() { "on" } else { "" }, "aria-label": "This set", "aria-expanded": if set_open() { "true" } else { "false" },
                        onclick: move |_| { set_open.toggle(); if !roomy { about_open.set(false); } },
                        crate::docks::Icon { d: crate::commands::Tree::Sheets.icon() }
                        span { class: "tip", "This set" }
                    }
                }
                nav { class: "dk-rail r", "aria-label": "What is picked",
                    button { class: if about_open() { "on" } else { "" }, "aria-label": "What was read", "aria-expanded": if about_open() { "true" } else { "false" },
                        onclick: move |_| { about_open.toggle(); if !roomy { set_open.set(false); } },
                        crate::docks::Icon { d: crate::commands::Side::What.icon(None) }
                        span { class: "tip", "What was read" }
                    }
                }
                if set_open() {
                    crate::docks::Dock { left: true, title: scan.summary.name.clone(), on_close: move |_| set_open.set(false),
                        if h.sets.len() > 1 {
                            h4 { "Sets" }
                            for (sid, sname) in h.sets.iter().cloned() {
                                button { key: "{sid}", class: if sid == id { "dk-row on" } else { "dk-row" },
                                    onclick: move |_| { doc.flush(); navigator().push(crate::view::view_path(&project.to_string(), crate::view::DraftView::Check(sid))); },
                                    span { "{sname}" }
                                }
                            }
                        }
                        h4 { "Plans" }
                        for (i, (name, left)) in views.iter().cloned().enumerate() {
                            button { key: "v{i}", class: if i == vi { "dk-row on" } else { "dk-row" }, onclick: move |_| go_to(i),
                                span { "{name}" }
                                i { if left == 0 { "checked" } else { "{left} left" } }
                            }
                        }
                        if can_edit {
                            h4 { "This set" }
                            div { class: "ck-acts",
                                label { class: "sc-add", title: "Elevations, sections or another set of plans, as a PDF or a picture. What it shows joins this set; your checks stay.",
                                    if reading() { "Reading…" } else { "Add a PDF or picture" }
                                    input { r#type: "file", accept: overlay::ACCEPT, multiple: true, onchange: move |e| add_files(e.files()) }
                                }
                                button { onclick: check_sure, title: "Everything the reader is at least 80% sure of, on every plan", "All it is 80% sure of is right" }
                                button { onclick: check_view, "The rest of this plan is right" }
                                if apart {
                                    button { title: "Plans of one storey on more than one sheet become one", onclick: combine, "Combine plans of one storey" }
                                }
                                button { title: "Footings, joists, headers, beams and rafters the plans do not show, to check the same way", onclick: propose, "Propose structure" }
                                button { title: "What is on these plans now is drawn in the model first", onclick: move |_| { let mut lay_flat = lay_flat; lay_flat(); put.call(false); overlay_on.set(false); sheets_on.set(true); }, "Open the structural sheets" }
                                button { onclick: move |_| { doc.flush(); overlay_on.set(true); }, "Compare with the architect" }
                            }
                        }
                        {sheet_behind}
                        {learn}
                        h4 { "Notes" }
                        {about_set}
                    }
                }
                if about_open() {
                    crate::docks::Dock { left: false, title: "What was read".to_string(), on_close: move |_| about_open.set(false),
                        if !chosen.is_empty() { {tools} }
                        {panel}
                    }
                }
                div { class: "dk-dock", role: "toolbar", "aria-label": "Checking",
                    if let Some(w) = who {
                        div { class: "dk-who", b { "{w}" } button { "aria-label": "Let go of it", onclick: move |_| { many.set(Vec::new()); picked.set(None); focus_plan(); }, "✕" } }
                    }
                    hung::Do { name: "Right", icon: "M4 13l5 5L20 6", tip: "It is there, as drawn (A). With Shift, a wall's doors and windows too", off: none, onclick: move |_| { judge.call((Status::Confirmed, false)); focus_plan(); } }
                    hung::Do { name: "Not there", icon: "M5 5l14 14M19 5L5 19", tip: "It is not there, or not structural (D)", off: none, onclick: move |_| { judge.call((Status::Rejected, false)); focus_plan(); } }
                    hung::Do { name: "Next", icon: "M5 12h13M13 6l6 6-6 6", tip: "The next one to check, least sure first (Tab)", off: left_list.is_empty(), onclick: move |_| { next.call(()); focus_plan(); } }
                    hung::Do { name: "Add", icon: "M12 5v14M5 12h14", tip: "Draw what was missed", on: adding() || matches!(mode(), Mode::Add(_)), off: !plan_here, onclick: move |_| adding.toggle() }
                    hung::Do { name: "Split", icon: "M12 3v5M12 16v5M4 9h6v6H4zM14 9h6v6h-6z", tip: "Split a wall, beam, floor or bay where its height or span changes", on: mode() == Mode::Split, off: !plan_here,
                        onclick: move |_| { trouble.set(None); adding.set(false); let now = *mode.peek(); mode.set(if now == Mode::Split { Mode::Check } else { Mode::Split }); focus_plan(); } }
                }
                if adding() && plan_here {
                    div { class: "dk-sheet ck-add", role: "dialog", "aria-label": "Add what was missed", {palette} }
                }
                if !waiting.read().is_empty() {
                    div { class: "ck-flat", {setup} }
                } else if overlay_on() {
                    div { class: "ck-flat",
                        Button { small: true, onclick: move |_| overlay_on.set(false), "Back to checking" }
                        overlay::OverlayPanel { id }
                    }
                } else if sheets_on() && !putting() {
                    div { class: "ck-flat",
                        Button { small: true, onclick: move |_| sheets_on.set(false), "Back to checking" }
                        SheetsPanel { key: "{in_model():?}", id, project, can_edit, older: scan.built.is_some() }
                    }
                }
            }
        };
    }
    rsx! {
        div { class: "sc-head",
            span { class: "sc-count", "{checked} of {total} checked, {unchecked} to check" }
            {doc.status_bar()}
            span { class: "sc-grow" }
            if can_edit {
                label { class: "dw-chip sc-add", title: "Read one more PDF or picture into this set: elevations, sections or another set of plans. What it shows joins this set; your checks stay.",
                    if reading() { "Reading..." } else { "+ PDF or picture" }
                    input { r#type: "file", accept: overlay::ACCEPT, multiple: true, onchange: move |e| add_files(e.files()) }
                }
                Button { small: true, onclick: check_sure, "Tick 80% sure" }
                Button { small: true, onclick: check_view, "Tick rest of view" }
                if apart {
                    Button { small: true, onclick: combine, "Combine into one drawing" }
                }
                Button { small: true, onclick: propose, "Propose structure" }
            }
        }
        {learn}
        {setup}
        div { class: "sc-tabs",
            for (i, v) in scan.views.iter().enumerate() {
                button { key: "{v.id}",
                    class: if i == vi && !sheets_on() && !overlay_on() { "dw-chip on" } else { "dw-chip" },
                    onclick: move |_| { view_at.set(i); picked.set(None); sheets_on.set(false); overlay_on.set(false); },
                    {view_label(v, &storeys)}
                }
            }
            button {
                class: if sheets_on() { "dw-chip on" } else { "dw-chip" },
                onclick: move |_| { doc.flush(); overlay_on.set(false); sheets_on.set(true); },
                "Structural sheets"
            }
            button {
                class: if overlay_on() { "dw-chip on" } else { "dw-chip" },
                onclick: move |_| { doc.flush(); sheets_on.set(false); overlay_on.set(true); },
                "Compare with architect"
            }
            if note_count > 0 {
                details { class: "sc-notes",
                    summary { "Notes ({note_count})" }
                    div { class: "sc-notes-body",
                        {about_set}
                    }
                }
            }
        }
        if overlay_on() {
            overlay::OverlayPanel { id }
        } else if sheets_on() {
            SheetsPanel { key: "{refresh}-{checked}-{unchecked}", id, project, can_edit, older: scan.built.is_some() }
        } else {
            div { class: "sc-grid",
                div { class: "sc-left",
                    if can_edit && !is_layout(&view.title) {
                        {palette}
                        {doing}
                    }
                    {sheet_behind}
                    {tools}
                    {plan}
                    div { class: "sc-legend",
                        for (label, kind) in [("Outline", "floor"), ("Wall", "wall"), ("Foundation wall", "support/stem-wall"), ("Footing", "support/footing"), ("Opening", "void/opening"), ("Framing", "member/beam")] {
                            span { key: "{kind}", i { style: "background: {colour(kind)}" } "{label}" }
                        }
                        span { "Dashed: to check. Solid: accepted. Faint: discarded." }
                        if can_edit { span { "✓ or A accepts, ✕ or D discards, Shift+A takes a wall's doors and windows too, Tab goes to the next to check. Drag a box on an empty part to take in several. Drag a selected find's blue handles to move it; it snaps to the drawing. Click again to pick what lies under." } }
                    }
                }
                div { class: "sc-list",
                    {panel}
                }
            }
        }
    }
}

/// The PDFs the set was read from, in one line.
fn files_line(scan: &ScanDto) -> String {
    let each: Vec<String> = scan
        .files
        .iter()
        .map(|f| {
            format!(
                "{} ({} page{}{})",
                f.name,
                f.pages,
                if f.pages == 1 { "" } else { "s" },
                if f.doc.is_some() {
                    ", in the project's files"
                } else {
                    ", not kept"
                }
            )
        })
        .collect();
    format!("Read from {}.", each.join(", "))
}

/// The PDFs the project does not have, and what to do about it.
fn not_kept(scan: &ScanDto) -> Option<String> {
    let names: Vec<&str> = scan.files.iter().filter(|f| f.doc.is_none()).map(|f| f.name.as_str()).collect();
    (!names.is_empty()).then(|| {
        format!(
            "SES read this set, but the project's files do not have {}. The project's activity says why. Add it on the Files page so the original is not lost.",
            names.join(", ")
        )
    })
}

/// What the elevations and sections said, in one line.
fn facts_line(scan: &ScanDto) -> String {
    let f = &scan.facts;
    let ft = |v: f64| suite_draft::expr::ft_in(v * 12.0);
    let mut parts = Vec::new();
    let floors = f.floors();
    if !floors.is_empty() {
        parts.push(format!(
            "Finish floors {}",
            floors.iter().map(|v| ft(*v)).collect::<Vec<_>>().join(", ")
        ));
    }
    if let Some(t) = f.named(&["T.O. FOOTING", "T.O. FTG"]).first() {
        parts.push(format!("top of footing {}", ft(t.0)));
    }
    if let Some(p) = f.main_pitch() {
        parts.push(format!("main roof {p}:12"));
    }
    let mut seen: Vec<String> = f
        .roofs
        .iter()
        .map(|r| format!("{}:12 up to {}", r.pitch, ft(r.high)))
        .collect();
    seen.dedup();
    if !seen.is_empty() {
        parts.push(format!("roof slopes on the elevations {}", seen.join(", ")));
    }
    if !f.notes.is_empty() {
        parts.push(format!(
            "{} framing notes ({} reviewer markups)",
            f.notes.len(),
            f.notes.iter().filter(|n| n.markup).count()
        ));
    }
    format!(
        "Read off the elevations and sections: {}.",
        parts.join("; ")
    )
}

/// The structural sheets over the 3D window, from the set they came with.
#[component]
pub(crate) fn StructuralSheets(project: NodeRef, sets: Vec<ScanSummary>, can_edit: bool, on_changed: EventHandler<Vec<String>>, on_close: EventHandler<()>) -> Element {
    let mut open = use_signal(|| None::<NodeRef>);
    let set = open().and_then(|o| sets.iter().find(|s| s.id == o)).or(sets.last()).cloned();
    rsx! {
        div { class: "ck-flat", "data-pop": "sheets", role: "dialog", "aria-label": "Structural sheets",
            div { class: "sc-tabs",
                Button { small: true, onclick: move |_| on_close.call(()), "Back to the model" }
                if sets.len() > 1 {
                    for s in sets.iter().cloned() {
                        button { key: "{s.id}", class: if set.as_ref().is_some_and(|x| x.id == s.id) { "dw-chip on" } else { "dw-chip" }, onclick: move |_| open.set(Some(s.id)), "{s.name}" }
                    }
                }
            }
            if let Some(s) = set {
                SheetsPanel { key: "{s.id}", id: s.id, project, can_edit, older: s.built, on_changed }
            }
        }
    }
}

/// The structural sheets, drawn from the 3D model (ADR 0052, 0192).
/// Each plan shows what holds up its floor or roof; a click says why a piece
/// is there and hides it, and "Show more" offers everything else, the
/// architect's linework included (ADR 0171).
#[component]
fn SheetsPanel(
    id: NodeRef,
    project: NodeRef,
    can_edit: bool,
    /// They are still drawn from the copy an earlier version made.
    older: bool,
    /// The set was drawn in the model from here: what there is to know.
    #[props(default)]
    on_changed: EventHandler<Vec<String>>,
) -> Element {
    let api = use_api();
    let mut older = use_signal(move || older);
    let action = use_action();
    let mut said = use_signal(Vec::<String>::new);
    let mut more = use_signal(|| false);
    let mut picked = use_signal(|| None::<String>);
    // The sizes the picked piece can be, once asked for.
    let mut sizes = use_signal(|| None::<(String, PieceSizes)>);
    let mut sheets = use_get::<Vec<SheetSvg>>(move || client::sheets(id, more()));
    let mut at = use_signal(|| 0usize);
    // Draw what the set says in the model, as Done does.
    let draw = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            action.run(async move {
                let d = client::drawn_model(&api, project).await?;
                let d = client::propose_scan(&api, project, &suite_draft::dto::ProposeRequest { revision: d.revision, scan: id }).await?;
                older.set(false);
                said.set(d.notes.clone());
                sheets.restart();
                on_changed.call(d.notes);
                Ok(())
            });
        }
    };
    let list: Vec<SheetSvg> = match &*sheets.read() {
        Some(Ok(v)) => v.clone(),
        Some(Err(e)) => return rsx! {
            Banner { tone: Tone::Bad, message: e.to_string() }
            if can_edit { Button { small: true, primary: true, onclick: draw, disabled: action.busy(), "Draw this set in the 3D model" } }
            {action.error()}
        },
        None => return rsx! { p { class: "muted", "Drawing the sheets..." } },
    };
    if list.is_empty() {
        return rsx! { p { class: "muted", "Nothing drawn to show yet: check the walls and framing, then press Done." } };
    }
    let i = at().min(list.len() - 1);
    let sheet = list[i].clone();
    let svg = sheet.svg.clone();
    // A sheet of calculations for each beam mark; the schedule reads its
    // sizes from them (ADR 0158).
    let start = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            action.run(async move {
                said.set(client::start_member_checks(&api, id).await?);
                sheets.restart();
                Ok(())
            });
        }
    };
    let pick = {
        let (api, key) = (api.clone(), sheet.key.clone());
        move |piece: String, show: Option<bool>| {
            let (api, sheet) = (api.clone(), key.clone());
            action.run(async move {
                client::pick_on_sheet(&api, id, &SheetPick { sheet, piece, show }).await?;
                picked.set(None);
                sheets.restart();
                Ok(())
            });
        }
    };
    let ask_sizes = {
        let api = api.clone();
        move |piece: String| {
            let api = api.clone();
            action.run(async move {
                let s = client::piece_sizes(&api, id, &piece).await?;
                sizes.set(Some((piece, s)));
                Ok(())
            });
        }
    };
    let resize = {
        let api = api.clone();
        move |piece: String, size: Option<String>| {
            let api = api.clone();
            action.run(async move {
                client::resize_piece(&api, id, &PieceResize { piece: piece.clone(), size }).await?;
                let s = client::piece_sizes(&api, id, &piece).await?;
                sizes.set(Some((piece, s)));
                sheets.restart();
                Ok(())
            });
        }
    };
    let click = {
        let (pick, pieces) = (pick.clone(), sheet.pieces.clone());
        move |e: MouseEvent| {
            let c = e.client_coordinates();
            let (pick, pieces) = (pick.clone(), pieces.clone());
            spawn(async move {
                let js = format!("const g = document.elementFromPoint({}, {})?.closest('.sc-sheet [data-node]'); return g ? g.getAttribute('data-node') : '';", c.x, c.y);
                let Ok(node) = document::eval(&js).join::<String>().await else { return };
                let on = pieces.iter().find(|p| p.id == node).map(|p| p.on);
                match on {
                    // Faint: a click brings it onto the sheet.
                    None if !node.is_empty() && more() && can_edit => pick(node, Some(true)),
                    Some(OnSheet::Hidden) if more() && can_edit => pick(node, None),
                    Some(OnSheet::Rule | OnSheet::Shown) => picked.set(Some(node)),
                    _ => picked.set(None),
                }
            });
        }
    };
    let hidden: Vec<SheetPiece> = sheet.pieces.iter().filter(|p| p.on == OnSheet::Hidden).cloned().collect();
    let card = picked().and_then(|n| sheet.pieces.iter().find(|p| p.id == n && p.on != OnSheet::Hidden).cloned());
    let offered = card.as_ref().and_then(|c| sizes().filter(|(p, _)| *p == c.id));
    rsx! {
        div { class: "sc-tabs",
            for (k, s) in list.iter().enumerate() {
                button { key: "{s.number}", class: if k == i { "dw-chip on" } else { "dw-chip" }, onclick: move |_| { at.set(k); picked.set(None); }, "{s.number} {s.title}" }
            }
            span { class: "sc-count", if older() { "{list.len()} sheets, from an older copy" } else { "{list.len()} sheets, drawn from the 3D model" } }
            if can_edit && !sheet.key.is_empty() {
                button { class: if more() { "dw-chip on" } else { "dw-chip" }, onclick: move |_| more.toggle(), "Show more" }
            }
            if can_edit {
                Button { small: true, onclick: start, disabled: action.busy(), "Run member checks" }
            }
        }
        {action.error()}
        if older() {
            div { class: "sc-tools",
                span { "These are drawn from a copy an earlier version made, so what changes in the 3D model does not show here." }
                if can_edit { Button { small: true, primary: true, onclick: draw, disabled: action.busy(), if action.busy() { "Drawing…" } else { "Draw them from the 3D model" } } }
            }
        } else if sheet.missing > 0 {
            div { class: "sc-tools",
                span { "{sheet.missing} things read from this set are not in the 3D model (not drawn yet, or deleted there), so they are not on these sheets." }
                if can_edit { Button { small: true, primary: true, onclick: draw, disabled: action.busy(), if action.busy() { "Drawing…" } else { "Draw them in the 3D model" } } }
            }
        }
        for s in said() {
            p { class: "muted", "{s}" }
        }
        if more() {
            p { class: "muted", "Blue is not on the sheet. Click a wall, a door or something the architect drew, such as an island, to show it." }
        } else if !sheet.key.is_empty() {
            p { class: "muted", "Shown: what holds this up or braces it. Click a piece to see why it is there." }
        }
        if let Some(c) = card {
            div { class: "sc-tools",
                b { "{c.name}" }
                span { "{c.why}" }
                if !c.check.is_empty() {
                    span { "Analysis: {c.check}" }
                }
                if can_edit {
                    Button { small: true, disabled: action.busy(), onclick: {
                        let (pick, c) = (pick.clone(), c.clone());
                        // One a person showed goes back to not being there.
                        move |_| pick(c.id.clone(), if c.on == OnSheet::Shown { None } else { Some(false) })
                    }, "Hide on this sheet" }
                    if !c.check.is_empty() && offered.is_none() {
                        Button { small: true, disabled: action.busy(), onclick: {
                            let (ask, id) = (ask_sizes.clone(), c.id.clone());
                            move |_| ask(id.clone())
                        }, "Change size" }
                    }
                }
            }
        }
        if let Some((piece, s)) = offered {
            p { class: "muted",
                "Changes the analysis sheet \"{s.sheet}\""
                if s.pieces > 1 { ", so all {s.pieces} pieces it sizes change" }
                "."
                if s.follows == Some(true) { " It follows the lightest that works until you pick one." }
                if s.stale { " The drawing has moved since it ran: press Run member checks for the ratios as drawn." }
            }
            div { class: "sc-tools",
                if s.follows == Some(false) {
                    button { class: "dw-chip", disabled: action.busy(), onclick: {
                        let (resize, piece) = (resize.clone(), piece.clone());
                        move |_| resize(piece.clone(), None)
                    }, "Lightest that works" }
                }
                for o in s.sizes.iter().filter(|o| o.works || o.size == s.now) {
                    button { key: "{o.size}", class: if o.size == s.now { "dw-chip on" } else { "dw-chip" }, disabled: action.busy(), onclick: {
                        let (resize, piece, size) = (resize.clone(), piece.clone(), o.size.clone());
                        move |_| resize(piece.clone(), Some(size.clone()))
                    },
                        if o.works { "{o.size}: {o.ratio:.2} {o.governs.to_lowercase()}" } else { "{o.size}: {o.ratio:.2} {o.governs.to_lowercase()}, does not work" }
                    }
                }
                {
                    let fail = s.sizes.iter().filter(|o| !o.works && o.size != s.now).count();
                    rsx! { if fail > 0 { span { class: "muted", "Sizes tried that do not work: {fail}" } } }
                }
            }
        }
        if !hidden.is_empty() {
            div { class: "sc-tools",
                span { class: "muted", "Hidden on this sheet:" }
                for h in hidden {
                    button { key: "{h.id}", class: "dw-chip", disabled: !can_edit || action.busy(), title: "Put it back. {h.why}", onclick: {
                        let (pick, id) = (pick.clone(), h.id.clone());
                        move |_| pick(id.clone(), None)
                    }, "{h.name}" }
                }
            }
        }
        div { class: "sc-sheet", onclick: click, dangerous_inner_html: "{svg}" }
    }
}

fn view_label(v: &ScanViewDto, st: &[frame::FrameStorey]) -> String {
    if is_layout(&v.title) {
        return "All proposed structure".into();
    }
    let title = if v.title.is_empty() {
        format!("Plan on page {}", v.page)
    } else {
        v.title.clone()
    };
    // What this plan is, structurally: the framing its walls hold up.
    let carries = match st.iter().position(|s| s.title == v.title) {
        Some(k) if k + 1 < st.len() => {
            format!(" = {} framing", short_title(&frame::floor_name(st, k + 1)))
        }
        Some(_) => " = roof framing".to_string(),
        None => String::new(),
    };
    format!(
        "{} {}{}{}",
        v.sheet,
        short_title(&title),
        carries,
        if v.source == "scan" { " (scan)" } else { "" }
    )
}

/// "SECOND FLOOR PLAN (1760 S.F.)" -> "SECOND FLOOR".
fn short_title(t: &str) -> String {
    let t = t.split('(').next().unwrap_or(t).trim();
    t.trim_end_matches(" PLAN")
        .trim_end_matches(" Plan")
        .to_string()
}

/// What the 3D window's camera is square to.
#[derive(Clone, PartialEq)]
struct Aim {
    canvas: &'static str,
    view: NodeRef,
    on: hung::Lies,
    size: [f64; 2],
    wide: bool,
    level: Option<String>,
    /// Counts up to look again.
    again: u32,
}

/// One change made on the server, then read back.
#[derive(Debug, Clone, PartialEq)]
enum Change {
    Add(AddFind),
    Split(SplitFind),
    Join(NodeRef),
}

/// Everything that can be added to a plan, and the split tool (ADR 0173).
#[component]
fn Palette(mode: Mode, on_mode: EventHandler<Mode>) -> Element {
    let mut groups: Vec<(&str, Vec<(usize, &str)>)> = Vec::new();
    for (i, t) in add::TOOLS.iter().enumerate() {
        match groups.iter_mut().find(|g| g.0 == t.group) {
            Some(g) => g.1.push((i, t.label)),
            None => groups.push((t.group, vec![(i, t.label)])),
        }
    }
    let chip = |on: bool| if on { "dw-chip on" } else { "dw-chip" };
    rsx! {
        div { class: "sc-palette",
            b { "Add" }
            for (g, tools) in groups {
                span { key: "{g}", class: "grp",
                    span { class: "muted", "{g}" }
                    for (i, label) in tools {
                        button { key: "{i}", class: chip(mode == Mode::Add(i)), onclick: move |_| on_mode.call(if mode == Mode::Add(i) { Mode::Check } else { Mode::Add(i) }), "{label}" }
                    }
                }
            }
            button { class: chip(mode == Mode::Split), title: "Split a wall, beam, floor, roof or framing bay where its height or span changes. The pieces stay in line, each with its own heights.",
                onclick: move |_| on_mode.call(if mode == Mode::Split { Mode::Check } else { Mode::Split }), "✂ Split" }
        }
    }
}

/// The tool in hand: what to do, the mark the next one gets, what went wrong.
#[component]
fn Doing(mode: Mode, word: String, words: Vec<String>, trouble: Option<String>, on_word: EventHandler<String>, on_done: EventHandler<()>) -> Element {
    let (name, how, field) = match mode {
        Mode::Check => return rsx! {},
        Mode::Add(i) => (add::TOOLS[i].label, add::TOOLS[i].how(), fields::words_for(add::TOOLS[i].kind)),
        Mode::Split => ("Split", "Click a wall or a beam where it splits, or draw the cut across a floor, a roof or a framing bay. Where several lie on each other, select the one you mean first.", None),
    };
    rsx! {
        div { class: "sc-doing",
            b { "{name}" }
            span { "{how}" }
            if let Some(w) = field {
                ses_ui::EngineerInput { compact: true, text: word, placeholder: format!("{} (optional)", w.label), title: w.about.to_string(), list: "sc-words-new".to_string(), on_text: move |t: String| on_word.call(t), on_escape: move |_| on_done.call(()) }
                datalist { id: "sc-words-new", for w in words { option { key: "{w}", value: "{w}" } } }
            }
            if let Some(t) = trouble { span { class: "sc-shape", style: "flex-basis: auto", "{t}" } }
            span { class: "sc-grow" }
            Button { small: true, onclick: move |_| on_done.call(()), "Done (Esc)" }
        }
    }
}

/// Tools for the selected find, over the drawing: split an outline or a
/// roof bay into pieces, set each roof piece's pitch, see what its shape
/// means (re-entrant corners), put it back as read.
#[component]
#[allow(clippy::too_many_arguments)]
fn SelTools(
    sel: Option<(FindDto, FindPick)>,
    piece: usize,
    can_edit: bool,
    facts_pitch: Option<f64>,
    on_pieces: EventHandler<(NodeRef, Vec<[f64; 4]>)>,
    on_piece: EventHandler<usize>,
    on_pitches: EventHandler<(NodeRef, String)>,
    on_reset: EventHandler<NodeRef>,
    /// The plan view the selection is on (openings are added there).
    view_id: NodeRef,
    on_add: EventHandler<AddFind>,
    on_split: EventHandler<SplitFind>,
    /// Put a split piece back into the one beside it.
    on_join: EventHandler<NodeRef>,
    /// Take the selected find off the plan (it is marked "not there").
    on_delete: EventHandler<NodeRef>,
    /// On a plan: the plan its walls carry (`roof` on the top one, else
    /// `floor:<above>`), the plan for beams on its walls, and whether it
    /// is the top plan (rafters) or not (joists).
    framing: Option<(String, String, bool)>,
) -> Element {
    let Some((find, pick)) = sel else {
        return rsx! { div { class: "sc-tools muted", "Click a wall, opening, outline or framing bay to select it." } };
    };
    let id = find.id;
    let is_rect = matches!(find.shape, FindShape::Rect { .. });
    let ps = pieces::shape_pieces(&find, Some(&pick));
    let n = ps.len();
    let at = piece.min(n.saturating_sub(1));
    let roof = find.prop("pitch").is_some() || pick.kind == "roof" && assembly::fills(&find, &pick);
    let outline = matches!(pick.kind.as_str(), "floor" | "foundation" | "roof");
    let own = find
        .prop("pitch")
        .and_then(|v| v.parse::<f64>().ok())
        .or(facts_pitch);
    let mut pitches = pieces::pitches_of(Some(&pick));
    pitches.resize(n, None);
    let words = if outline {
        pieces::shape_words(&ps, 0.0)
    } else {
        Vec::new()
    };
    // A split piece goes back by joining, not by its shape as read.
    let family = split::family_of(&find, Some(&pick)).is_some();
    let joins = find.prop(split::SPLIT).is_some();
    let changed = !family && (pick.moved.is_some() || pick.value("pieces").is_some());
    let line_now = match pick.moved.clone().unwrap_or_else(|| find.shape.clone()) {
        FindShape::Line { a, b, .. } if pick.status != Status::Rejected && find.host.is_none() => Some((a, b)),
        _ => None,
    };
    // Openings a person adds: in the selected wall at its middle, 3 ft
    // wide, or in the selected floor's middle piece, 4 x 4 ft.
    let wall_line = match (
        pick.kind.as_str(),
        pick.moved.clone().unwrap_or_else(|| find.shape.clone()),
    ) {
        ("wall" | "support/stem-wall", FindShape::Line { a, b, width })
            if pick.status != Status::Rejected =>
        {
            Some((a, b, width))
        }
        _ => None,
    };
    let floor_at = (matches!(pick.kind.as_str(), "floor" | "foundation")
        && pick.status != Status::Rejected)
        .then(|| {
            let r = ps.get(at).copied().unwrap_or(ps[0]);
            [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]
        });
    let add_in_wall = move |kind: &'static str| {
        if let Some((a, b, width)) = wall_line {
            let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2))
                .sqrt()
                .max(1e-9);
            let (ux, uy) = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
            let half = 1.5_f64.min(len / 2.0 - 0.25).max(0.5);
            let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            on_add.call(AddFind {
                view: view_id,
                kind: kind.into(),
                host: Some(id),
                shape: FindShape::Line {
                    a: [m[0] - ux * half, m[1] - uy * half],
                    b: [m[0] + ux * half, m[1] + uy * half],
                    width,
                },
                plan: None,
                props: vec![],
            });
        }
    };
    let (find_s, pick_s) = (find.clone(), pick.clone());
    let split = move |across_x: bool| {
        let mut p = pieces::shape_pieces(&find_s, Some(&pick_s));
        pieces::split(&mut p, at, across_x);
        on_pieces.call((id, p));
        on_piece.call(at + 1);
    };
    let split_v = split.clone();
    let pitches_c = pitches.clone();
    let ps_join = ps.clone();
    rsx! {
        div { class: "sc-tools",
            b { "{sel_key(&find)}" }
            if is_rect && can_edit && (outline || roof) {
                span { class: "muted", if n > 1 { "Piece {at + 1} of {n}." } else { "One piece." } }
                Button { small: true, onclick: move |_| split(true), "Shape in two, left | right" }
                Button { small: true, onclick: move |_| split_v(false), "Shape in two, top / bottom" }
                if n > 1 {
                    Button { small: true, onclick: move |_| {
                        let mut p = ps_join.clone();
                        p.remove(at);
                        on_pieces.call((id, p));
                        on_piece.call(0);
                    }, "Remove this piece" }
                }
            }
            if roof && can_edit {
                ses_ui::EngineerInput { key: "{id}-{at}-pitch", label: format!("Pitch, piece {}", at + 1), unit: "in/12".to_string(), compact: true,
                    value: pitches.get(at).copied().flatten().or(own), live: false,
                    on_value: move |v: Option<f64>| {
                        let mut all = pitches_c.clone();
                        if let Some(slot) = all.get_mut(at) {
                            *slot = v;
                        }
                        on_pitches.call((id, pieces::format_pitches(&all)));
                    }
                }
            }
            if can_edit && wall_line.is_some() {
                Button { small: true, onclick: move |_| add_in_wall("filler/window"), "Add window" }
                Button { small: true, onclick: move |_| add_in_wall("filler/door"), "Add door" }
            }
            if can_edit && let Some(c) = floor_at {
                Button { small: true, onclick: move |_| on_add.call(AddFind { view: view_id, kind: "void/opening".into(), host: None, shape: FindShape::Rect { x0: c[0] - 2.0, y0: c[1] - 2.0, x1: c[0] + 2.0, y1: c[1] + 2.0 }, plan: None, props: vec![] }), "Add floor opening" }
                // A new wall across the middle of this piece, 2x6, to drag
                // to where it goes (its ends snap like any wall's).
                Button { small: true, onclick: move |_| on_add.call(AddFind { view: view_id, kind: "wall".into(), host: None, shape: FindShape::Line { a: [c[0] - 5.0, c[1]], b: [c[0] + 5.0, c[1]], width: 5.5 / 12.0 }, plan: None, props: vec![] }), "Add wall" }
            }
            // Framing over this piece of the plan, and a beam across it, to
            // drag into place (they go with the proposed structure).
            if can_edit && let Some(r) = floor_at.and(ps.get(at).copied()) && let Some((bay_plan, beam_plan, top)) = framing.clone() {
                for (kind, label) in if top { [("member/beam/rafter", "Add rafters"), ("member/truss", "Add roof trusses")] } else { [("member/beam/joist", "Add joists"), ("member/truss", "Add floor trusses")] } {
                    Button { small: true, onclick: {
                        let plan = bay_plan.clone();
                        move |_| on_add.call(AddFind { view: view_id, kind: kind.into(), host: None, shape: FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] }, plan: Some(plan.clone()), props: vec![] })
                    }, "{label}" }
                }
                Button { small: true, onclick: {
                    let plan = beam_plan.clone();
                    move |_| {
                        // Across the middle, the long way.
                        let (cx, cy) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
                        let (a, b) = if r[2] - r[0] >= r[3] - r[1] { ([r[0], cy], [r[2], cy]) } else { ([cx, r[1]], [cx, r[3]]) };
                        on_add.call(AddFind { view: view_id, kind: "member/beam".into(), host: None, shape: FindShape::Line { a, b, width: frame::BEAM_WIDTH_FT }, plan: Some(plan.clone()), props: vec![] })
                    }
                }, "Add beam" }
            }
            if can_edit && let Some((a, b, width)) = wall_line {
                // A copy of this wall 4 ft over, to drag into place.
                Button { small: true, onclick: move |_| {
                    let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(1e-9);
                    let (nx, ny) = (-(b[1] - a[1]) / len * 4.0, (b[0] - a[0]) / len * 4.0);
                    on_add.call(AddFind { view: view_id, kind: "wall".into(), host: None, shape: FindShape::Line { a: [a[0] + nx, a[1] + ny], b: [b[0] + nx, b[1] + ny], width }, plan: None, props: vec![] });
                }, "Add wall beside" }
            }
            // Split a wall or a beam at a typed distance from its first end.
            if can_edit && let Some((a, b)) = line_now {
                {
                    let runs_x = (a[1] - b[1]).abs() < 1e-6;
                    let from = if runs_x { "west" } else { "south" };
                    rsx! {
                        ses_ui::EngineerInput { key: "{id}-split", label: format!("Split, from its {from} end"), unit: "ft".to_string(), compact: true, value: None::<f64>, live: false, optional: true,
                            placeholder: format!("Split, ft from {from} end"),
                            on_value: move |v: Option<f64>| if let Some(v) = v {
                                let at = if runs_x { [a[0].min(b[0]) + v, a[1]] } else { [a[0], a[1].min(b[1]) + v] };
                                on_split.call(SplitFind { find: id, at, across_x: runs_x });
                            }
                        }
                    }
                }
            }
            if joins && can_edit {
                Button { small: true, onclick: move |_| on_join.call(id), "Join back" }
            }
            if can_edit && pick.status != Status::Rejected {
                Button { small: true, onclick: move |_| on_delete.call(id), "Delete" }
            }
            if changed && can_edit {
                Button { small: true, onclick: move |_| on_reset.call(id), "Back to as read" }
            }
            for w in words {
                span { class: "sc-shape", "{w}" }
            }
        }
    }
}

fn sel_key(f: &FindDto) -> String {
    format!("{}: {}", f.key, f.proposed)
}

/// Which handle is being dragged (ADR 0058).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grip {
    /// A line's end, 0 or 1: slides along the line.
    End(usize),
    /// A line's middle: moves the whole line.
    Line,
    /// A piece's side: 0 left, 1 bottom, 2 right, 3 top.
    Side(usize, usize),
    /// A piece's middle: moves the piece.
    Piece(usize),
}

/// The shape being dragged: a line, or a set of pieces.
#[derive(Debug, Clone, PartialEq)]
enum Geom {
    Line([f64; 2], [f64; 2], f64),
    Pieces(Vec<[f64; 4]>),
}

#[derive(Debug, Clone, PartialEq)]
struct Drag {
    id: NodeRef,
    grip: Grip,
    start: Geom,
    now: Geom,
    /// Where the pointer went down, plan ft.
    grab: Option<[f64; 2]>,
    snapped: bool,
}

/// Values a coordinate along `axis_x` (x when true) can snap to: drawing
/// lines across that axis, and the ends, faces and sides of other finds
/// (and of this find's other pieces), all within `band` the other way.
#[allow(clippy::too_many_arguments)]
fn snap_to(
    view: &ScanViewDto,
    others: &[(NodeRef, Geom)],
    me: NodeRef,
    mine: &[[f64; 4]],
    skip: Option<usize>,
    axis_x: bool,
    band: (f64, f64),
    want: f64,
    tol: f64,
) -> (f64, bool) {
    let mut best: Option<(f64, f64)> = None;
    let mut take = |c: f64| {
        let d = (c - want).abs();
        if d < tol && best.is_none_or(|b| d < b.1) {
            best = Some((c, d));
        }
    };
    let (lo, hi) = (band.0.min(band.1) - 1.5, band.0.max(band.1) + 1.5);
    let overlaps = |a: f64, b: f64| a.min(b) < hi && a.max(b) > lo;
    for l in &view.lines {
        let (ax, ay, bx, by) = (l[0] as f64, l[1] as f64, l[2] as f64, l[3] as f64);
        if axis_x && (ax - bx).abs() < 0.05 && overlaps(ay, by) {
            take(ax);
        } else if !axis_x && (ay - by).abs() < 0.05 && overlaps(ax, bx) {
            take(ay);
        }
    }
    let rect = |r: &[f64; 4], take: &mut dyn FnMut(f64)| {
        if axis_x && overlaps(r[1], r[3]) {
            take(r[0]);
            take(r[2]);
        } else if !axis_x && overlaps(r[0], r[2]) {
            take(r[1]);
            take(r[3]);
        }
    };
    for (i, r) in mine.iter().enumerate() {
        if Some(i) != skip {
            rect(r, &mut take);
        }
    }
    for (id, g) in others {
        if *id == me {
            continue;
        }
        match g {
            Geom::Line(a, b, w) => {
                let runs_x = (a[1] - b[1]).abs() < 1e-6;
                if runs_x == axis_x {
                    // In line: its ends, where it is near the band.
                    let at = if runs_x { a[1] } else { a[0] };
                    if overlaps(at - w / 2.0, at + w / 2.0) {
                        take(if axis_x { a[0] } else { a[1] });
                        take(if axis_x { b[0] } else { b[1] });
                    }
                } else {
                    // Across: its centerline and faces, if it reaches.
                    let (c, s0, s1) = if axis_x {
                        (a[0], a[1], b[1])
                    } else {
                        (a[1], a[0], b[0])
                    };
                    if overlaps(s0, s1) {
                        for v in [c, c - w / 2.0, c + w / 2.0] {
                            take(v);
                        }
                    }
                }
            }
            Geom::Pieces(ps) => {
                for r in ps {
                    rect(r, &mut take);
                }
            }
        }
    }
    match best {
        Some((c, _)) => (c, true),
        None => (want, false),
    }
}

/// The new shape for pointer `p` (plan ft) dragging `d`.
fn dragged(
    view: &ScanViewDto,
    others: &[(NodeRef, Geom)],
    d: &Drag,
    p: [f64; 2],
    tol: f64,
) -> (Geom, bool) {
    let snap =
        |mine: &[[f64; 4]], skip: Option<usize>, axis_x: bool, band: (f64, f64), want: f64| {
            snap_to(view, others, d.id, mine, skip, axis_x, band, want, tol)
        };
    match (&d.start, d.grip) {
        (Geom::Line(a, b, w), Grip::End(end)) => {
            let runs_x = (a[1] - b[1]).abs() < 1e-6;
            let at = if runs_x { a[1] } else { a[0] };
            let want = if runs_x { p[0] } else { p[1] };
            let (s, ok) = snap(&[], None, runs_x, (at - w / 2.0, at + w / 2.0), want);
            let q = if runs_x { [s, at] } else { [at, s] };
            let (mut a, mut b) = (*a, *b);
            if end == 0 {
                a = q
            } else {
                b = q
            }
            if ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() < 0.5 {
                return (d.now.clone(), d.snapped);
            }
            (Geom::Line(a, b, *w), ok)
        }
        (Geom::Line(a, b, w), Grip::Line) => {
            let g = d.grab.unwrap_or(p);
            let (dx, dy) = (p[0] - g[0], p[1] - g[1]);
            let runs_x = (a[1] - b[1]).abs() < 1e-6;
            let (a1, b1) = ([a[0] + dx, a[1] + dy], [b[0] + dx, b[1] + dy]);
            // Across the run: its line snaps; along: its first end snaps.
            let (at, ok1) = if runs_x {
                snap(&[], None, false, (a1[0], b1[0]), a1[1])
            } else {
                snap(&[], None, true, (a1[1], b1[1]), a1[0])
            };
            let (s, ok2) = if runs_x {
                snap(&[], None, true, (at - w / 2.0, at + w / 2.0), a1[0])
            } else {
                snap(&[], None, false, (at - w / 2.0, at + w / 2.0), a1[1])
            };
            let (ex, ey) = if runs_x {
                (s - a1[0], at - a1[1])
            } else {
                (at - a1[0], s - a1[1])
            };
            (
                Geom::Line([a1[0] + ex, a1[1] + ey], [b1[0] + ex, b1[1] + ey], *w),
                ok1 || ok2,
            )
        }
        (Geom::Pieces(ps), Grip::Side(i, side)) => {
            let Some(r) = ps.get(i).copied() else {
                return (d.now.clone(), false);
            };
            let axis_x = side % 2 == 0;
            let band = if axis_x { (r[1], r[3]) } else { (r[0], r[2]) };
            let (v, ok) = snap(ps, Some(i), axis_x, band, if axis_x { p[0] } else { p[1] });
            let mut r2 = r;
            r2[side] = v;
            if r2[2] - r2[0] < 0.5 || r2[3] - r2[1] < 0.5 {
                return (d.now.clone(), d.snapped);
            }
            let mut out = ps.clone();
            out[i] = r2;
            (Geom::Pieces(out), ok)
        }
        (Geom::Pieces(ps), Grip::Piece(i)) => {
            let Some(r) = ps.get(i).copied() else {
                return (d.now.clone(), false);
            };
            let g = d.grab.unwrap_or(p);
            let (dx, dy) = (p[0] - g[0], p[1] - g[1]);
            let r1 = [r[0] + dx, r[1] + dy, r[2] + dx, r[3] + dy];
            let (x0, okx) = snap(ps, Some(i), true, (r1[1], r1[3]), r1[0]);
            let ex = if okx {
                x0 - r1[0]
            } else {
                snap(ps, Some(i), true, (r1[1], r1[3]), r1[2]).0 - r1[2]
            };
            let (y0, oky) = snap(ps, Some(i), false, (r1[0], r1[2]), r1[1]);
            let ey = if oky {
                y0 - r1[1]
            } else {
                snap(ps, Some(i), false, (r1[0], r1[2]), r1[3]).0 - r1[3]
            };
            let mut out = ps.clone();
            out[i] = [r1[0] + ex, r1[1] + ey, r1[2] + ex, r1[3] + ey];
            (
                Geom::Pieces(out),
                okx || oky || ex.abs() > 1e-9 || ey.abs() > 1e-9,
            )
        }
        _ => (d.now.clone(), false),
    }
}

/// Follow the pointer from `client` until the button comes up, sending it in
/// the picture's own units: `[2, x, y]` where it went down, `[0, x, y]` as it
/// moves, `[1, x, y]` where it came up, `[9, 0, 0]` when there is no picture.
/// WebView loses mouse moves on an SVG's children, so this listens on the
/// window.
fn follow_pointer(client: (f64, f64)) -> String {
    format!(
        r#"const svg = document.getElementById('sc-plan');
if (!svg) {{ dioxus.send([9, 0, 0]); return; }}
const host = svg.closest('.sc-draw'); if (host) host.focus({{ preventScroll: true }});
const m = document.getElementById('sc-plan-in').getScreenCTM().inverse();
const pt = (x, y) => {{ const p = svg.createSVGPoint(); p.x = x; p.y = y; const q = p.matrixTransform(m); return [q.x, q.y]; }};
dioxus.send([2].concat(pt({cx}, {cy})));
const mv = (e) => {{ e.preventDefault(); dioxus.send([0].concat(pt(e.clientX, e.clientY))); }};
let done;
const fin = new Promise((r) => {{ done = r; }});
const up = (e) => {{ window.removeEventListener('pointermove', mv, true); window.removeEventListener('pointerup', up, true); window.removeEventListener('pointercancel', up, true); dioxus.send([1].concat(pt(e.clientX, e.clientY))); setTimeout(done, 2000); }};
window.addEventListener('pointermove', mv, true);
window.addEventListener('pointerup', up, true);
window.addEventListener('pointercancel', up, true);
await fin;"#,
        cx = client.0,
        cy = client.1
    )
}

/// Give the plan the keyboard again after a button took it, so A, D, Tab
/// and Esc go on working.
fn focus_plan() {
    document::eval("const h = document.querySelector('.sc-draw'); if (h) h.focus({ preventScroll: true });");
}

/// Members as one path, `y` turning plan feet to the picture's.
fn lines_of(marks: &[assembly::Mark], y: impl Fn(f64) -> f64) -> String {
    marks.iter().map(|(a, b)| format!("M{:.2} {:.2}L{:.2} {:.2}", a[0], y(a[1]), b[0], y(b[1]))).collect()
}

/// What the pointer does on the plan (ADR 0173).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    /// Pick, box and drag what is there.
    Check,
    /// Draw one of [`add::TOOLS`].
    Add(usize),
    Split,
}

/// The view's own lines, with the finds drawn over them (north up as
/// drawn). Click a find to select it; its handles drag.
#[component]
#[allow(clippy::too_many_arguments)]
fn PlanPicture(
    view: ScanViewDto,
    review: ScanReview,
    picked: Option<NodeRef>,
    piece: usize,
    can_edit: bool,
    /// Proposed framing drawn on this plan: kept in the set's frame, so
    /// drawn `off` back into the plan's own.
    lifted: Vec<NodeRef>,
    off: [f64; 2],
    /// The members of what a person added (ADR 0201), by find.
    members: BTreeMap<NodeRef, Vec<assembly::Mark>>,
    on_pick: EventHandler<NodeRef>,
    on_piece: EventHandler<usize>,
    on_move: EventHandler<(NodeRef, FindShape)>,
    on_pieces: EventHandler<(NodeRef, Vec<[f64; 4]>)>,
    /// Finds taken in by a dragged box (ADR 0081).
    many: Vec<NodeRef>,
    /// Accept, discard or undo from a chip.
    on_status: EventHandler<(Vec<NodeRef>, Status)>,
    /// What a box dragged on an empty part took in.
    on_box: EventHandler<Vec<NodeRef>>,
    mode: Mode,
    /// The original sheet, faint behind it all.
    under: Option<SheetPicture>,
    /// A drag (or a click: twice the same point) with a tool in hand, on
    /// the plan, snapped.
    on_draw: EventHandler<([f64; 2], [f64; 2])>,
    /// Over the 3D window (ADR 0190): where the plan's zero, a point 100 ft
    /// across and one 100 ft up are in the model. The window's camera then
    /// places the plan, and `clear` lets the model show through it.
    #[props(default)]
    hung: Option<[f64; 9]>,
    #[props(default)]
    clear: bool,
) -> Element {
    let members_of = members;
    let mut drawing = use_signal(|| None::<([f64; 2], [f64; 2])>);
    let mut drag = use_signal(|| None::<Drag>);
    // A wall under the pointer shows its openings' chips.
    let mut hover = use_signal(|| None::<NodeRef>);
    // A box being dragged on an empty part: its corners, plan ft.
    let mut boxing = use_signal(|| None::<[f64; 4]>);
    // Into the plan's frame (by -off) for lifted finds, and back.
    let lift = move |id: NodeRef, g: Geom, sign: f64| -> Geom {
        if !lifted.contains(&id) {
            return g;
        }
        let (dx, dy) = (-off[0] * sign, -off[1] * sign);
        match g {
            Geom::Line(a, b, w) => Geom::Line([a[0] + dx, a[1] + dy], [b[0] + dx, b[1] + dy], w),
            Geom::Pieces(ps) => Geom::Pieces(
                ps.into_iter()
                    .map(|r| [r[0] + dx, r[1] + dy, r[2] + dx, r[3] + dy])
                    .collect(),
            ),
        }
    };
    let lift_c = lift.clone();
    let [w, h] = view.size;
    let pad = 4.0;
    // Lines near the outline set the frame, so porches and posts show.
    let mut bb = [-pad, -pad, w + pad, h + pad];
    for f in &view.finds {
        let b = match lift(f.id, Geom::Pieces(vec![f.shape.bounds()]), 1.0) {
            Geom::Pieces(ps) => ps[0],
            _ => f.shape.bounds(),
        };
        bb = [
            bb[0].min(b[0] - 1.0),
            bb[1].min(b[1] - 1.0),
            bb[2].max(b[2] + 1.0),
            bb[3].max(b[3] + 1.0),
        ];
    }
    let (vw, vh) = (bb[2] - bb[0], bb[3] - bb[1]);
    let y = move |v: f64| bb[3] - v + bb[1];
    let mut d = String::with_capacity(view.lines.len() * 28);
    for l in &view.lines {
        let (ax, ay, bx, by) = (l[0] as f64, l[1] as f64, l[2] as f64, l[3] as f64);
        if ax < bb[0]
            || bx < bb[0]
            || ax > bb[2]
            || bx > bb[2]
            || ay < bb[1]
            || by < bb[1]
            || ay > bb[3]
            || by > bb[3]
        {
            continue;
        }
        d.push_str(&format!("M{:.2} {:.2}L{:.2} {:.2}", ax, y(ay), bx, y(by)));
    }
    let pick_of = |f: NodeRef| review.finds.iter().find(|p| p.id == f);
    let status = |f: NodeRef| {
        pick_of(f)
            .map(|p| (p.status, p.kind.clone()))
            .unwrap_or((Status::Unchecked, String::new()))
    };
    // Where each find is now: being dragged, moved or split by a person,
    // or as read.
    let dragging = drag();
    let geom_of = |f: &FindDto| -> Geom {
        if let Some(dr) = dragging.as_ref().filter(|dr| dr.id == f.id) {
            return dr.now.clone();
        }
        let g = match pick_of(f.id)
            .and_then(|p| p.moved.clone())
            .unwrap_or_else(|| f.shape.clone())
        {
            FindShape::Line { a, b, width } => Geom::Line(a, b, width),
            FindShape::Rect { .. } => Geom::Pieces(pieces::shape_pieces(f, pick_of(f.id))),
        };
        lift(f.id, g, 1.0)
    };
    let all: Vec<(NodeRef, Geom)> = view
        .finds
        .iter()
        .filter(|f| status(f.id).0 != Status::Rejected)
        .map(|f| (f.id, geom_of(f)))
        .collect();
    // Outlines under walls, walls under openings.
    let mut order: Vec<&FindDto> = view.finds.iter().collect();
    let rank = |f: &FindDto| match status(f.id).1.as_str() {
        k if chips::sort_of(k) == chips::Sort::Outline => 0,
        "support/footing" => 1,
        k if k.starts_with("void") || k.starts_with("filler") => 3,
        _ => 2,
    };
    order.sort_by_key(|f| rank(f));
    let font = (vw.max(vh) / 90.0).max(0.4);
    let r = (vw.max(vh) / 150.0).max(0.35);
    let tol = (vw.max(vh) / 60.0).clamp(0.3, 1.5);
    // Start a drag: the page follows the pointer (even off the picture)
    // and sends it here in the picture's own units until the button comes
    // up.
    let view_s = view.clone();
    let all_s = all.clone();
    let start = use_callback(
        move |(id, grip, from, client): (NodeRef, Grip, Geom, (f64, f64))| {
            let first = Drag {
                id,
                grip,
                start: from.clone(),
                now: from,
                grab: None,
                snapped: false,
            };
            drag.set(Some(first));
            let view = view_s.clone();
            let all = all_s.clone();
            let lift_c = lift_c.clone();
            spawn(async move {
                let js = follow_pointer(client);
                let mut ev = document::eval(&js);
                while let Ok(msg) = ev.recv::<Vec<f64>>().await {
                    let (kind, sx, sy) = (
                        msg.first().copied().unwrap_or(9.0) as i64,
                        msg.get(1).copied().unwrap_or(0.0),
                        msg.get(2).copied().unwrap_or(0.0),
                    );
                    let p = [sx, bb[3] + bb[1] - sy];
                    let Some(mut dr) = drag.peek().clone() else {
                        break;
                    };
                    match kind {
                        2 => {
                            dr.grab = Some(p);
                            drag.set(Some(dr));
                        }
                        0 | 1 => {
                            let (g, ok) = dragged(&view, &all, &dr, p, tol);
                            dr.now = g;
                            dr.snapped = ok;
                            if kind == 1 {
                                drag.set(None);
                                if dr.now != dr.start {
                                    match lift_c(dr.id, dr.now, -1.0) {
                                        Geom::Line(a, b, width) => {
                                            on_move.call((dr.id, FindShape::Line { a, b, width }))
                                        }
                                        Geom::Pieces(ps) => on_pieces.call((dr.id, ps)),
                                    }
                                }
                                break;
                            }
                            drag.set(Some(dr));
                        }
                        _ => {
                            drag.set(None);
                            break;
                        }
                    }
                }
            });
        },
    );
    let drag_note = dragging.as_ref().map(|dr| {
        let f = |v: f64| suite_draft::expr::ft_in(v * 12.0);
        let what = match (&dr.now, dr.grip) {
            (Geom::Line(a, b, _), _) => f(((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()),
            (Geom::Pieces(ps), Grip::Side(i, _) | Grip::Piece(i)) => ps
                .get(i)
                .map(|r| format!("{} x {}", f(r[2] - r[0]), f(r[3] - r[1])))
                .unwrap_or_default(),
            _ => String::new(),
        };
        format!("{what}{}", if dr.snapped { " (snapped)" } else { "" })
    });
    let handle_fill = "#fff";
    // Accept and discard chips beside each find (ADR 0081): walls off
    // their middle outside the building, outlines in their top-left
    // corner, openings only with their wall. Chips too close together fold
    // into a badge that selects them all.
    let bounds_of = |g: &Geom| match g {
        Geom::Line(a, b, w) => [a[0].min(b[0]) - w / 2.0, a[1].min(b[1]) - w / 2.0, a[0].max(b[0]) + w / 2.0, a[1].max(b[1]) + w / 2.0],
        Geom::Pieces(ps) => pieces::bounds(ps),
    };
    let shape_of = |g: &Geom| match g {
        Geom::Line(a, b, w) => FindShape::Line { a: *a, b: *b, width: *w },
        Geom::Pieces(ps) => {
            let b = pieces::bounds(ps);
            FindShape::Rect { x0: b[0], y0: b[1], x1: b[2], y1: b[3] }
        }
    };
    let inside = {
        let outs: Vec<[f64; 4]> = view.finds.iter().filter(|f| rank(f) == 0).map(|f| bounds_of(&geom_of(f))).collect();
        if outs.is_empty() {
            [w / 2.0, h / 2.0]
        } else {
            let b = pieces::bounds(&outs);
            [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
        }
    };
    let hovered = hover();
    let host_on = |f: &FindDto| f.host.is_some_and(|h| picked == Some(h) || hovered == Some(h) || many.contains(&h));
    let mut chip_list: Vec<(NodeRef, Status, String, [f64; 2])> = Vec::new();
    for f in &view.finds {
        let (st, kind) = status(f.id);
        let sort = chips::sort_of(&kind);
        if sort == chips::Sort::Opening && !(host_on(f) || picked == Some(f.id) || many.contains(&f.id)) {
            continue;
        }
        let at = chips::chip_at(&kind, &shape_of(&geom_of(f)), inside, font * 1.4);
        chip_list.push((f.id, st, kind, at));
    }
    // The picked and boxed ones always show their own chips.
    let (alone, rest): (Vec<_>, Vec<_>) = chip_list.into_iter().partition(|c| picked == Some(c.0) || many.contains(&c.0));
    let folded = chips::fold(&rest.iter().map(|c| c.3).collect::<Vec<_>>(), font * 2.4);
    let mut singles: Vec<(NodeRef, Status, String, [f64; 2])> = alone;
    let mut badges: Vec<(Vec<NodeRef>, usize, [f64; 2])> = Vec::new();
    for (g, at) in folded {
        if g.len() == 1 {
            singles.push(rest[g[0]].clone());
        } else {
            let open = g.iter().filter(|i| rest[**i].1 == Status::Unchecked).count();
            badges.push((g.iter().map(|i| rest[*i].0).collect(), open, at));
        }
    }
    let s = font;
    let finds_all = view.finds.clone();
    let boxed = boxing();
    // Drag a box on an empty part of the drawing: what lies wholly inside
    // is taken in. A click without a drag clears the selection.
    let all_b: Vec<(NodeRef, [f64; 4])> = all.iter().map(|(id, g)| (*id, bounds_of(g))).collect();
    let start_box = use_callback(move |client: (f64, f64)| {
        let all_b = all_b.clone();
        spawn(async move {
            let js = follow_pointer(client);
            let mut ev = document::eval(&js);
            let mut from = None::<[f64; 2]>;
            while let Ok(msg) = ev.recv::<Vec<f64>>().await {
                let kind = msg.first().copied().unwrap_or(9.0) as i64;
                let p = [msg.get(1).copied().unwrap_or(0.0), bb[3] + bb[1] - msg.get(2).copied().unwrap_or(0.0)];
                match kind {
                    2 => from = Some(p),
                    0 => {
                        if let Some(a) = from {
                            boxing.set(Some([a[0], a[1], p[0], p[1]]));
                        }
                    }
                    1 => {
                        boxing.set(None);
                        let Some(a) = from else { break };
                        let bx = [a[0], a[1], p[0], p[1]];
                        let tiny = (bx[2] - bx[0]).abs() < 0.3 && (bx[3] - bx[1]).abs() < 0.3;
                        let ids: Vec<NodeRef> = if tiny { Vec::new() } else { all_b.iter().filter(|(_, b)| chips::inside(bx, *b)).map(|(id, _)| *id).collect() };
                        on_box.call(ids);
                        break;
                    }
                    _ => {
                        boxing.set(None);
                        break;
                    }
                }
            }
        });
    });
    // Clicked again where it is already picked: what lies under it.
    let all_u: Vec<(NodeRef, [f64; 4])> = all.iter().map(|(id, g)| (*id, bounds_of(g))).collect();
    let pick_under = use_callback(move |(now, client): (NodeRef, (f64, f64))| {
        let all_u = all_u.clone();
        spawn(async move {
            let js = format!(
                r#"const svg = document.getElementById('sc-plan');
const p = svg.createSVGPoint(); p.x = {}; p.y = {};
const q = p.matrixTransform(document.getElementById('sc-plan-in').getScreenCTM().inverse());
return [q.x, q.y];"#,
                client.0, client.1
            );
            if let Ok(q) = document::eval(&js).join::<[f64; 2]>().await {
                on_pick.call(chips::next_under(&all_u, now, [q[0], bb[3] + bb[1] - q[1]], 0.3));
            }
        });
    });
    // A tool in hand: its ends snap like a dragged wall's do.
    let (view_d, all_d) = (view.clone(), all.clone());
    let start_draw = use_callback(move |client: (f64, f64)| {
        let (view, all) = (view_d.clone(), all_d.clone());
        spawn(async move {
            let nobody = NodeRef::new(0, 0);
            let snap = move |p: [f64; 2]| {
                let x = snap_to(&view, &all, nobody, &[], None, true, (p[1], p[1]), p[0], tol * 0.6).0;
                let y = snap_to(&view, &all, nobody, &[], None, false, (p[0], p[0]), p[1], tol * 0.6).0;
                [x, y]
            };
            let mut ev = document::eval(&follow_pointer(client));
            let mut from = None::<([f64; 2], [f64; 2])>;
            while let Ok(msg) = ev.recv::<Vec<f64>>().await {
                let kind = msg.first().copied().unwrap_or(9.0) as i64;
                let p = [msg.get(1).copied().unwrap_or(0.0), bb[3] + bb[1] - msg.get(2).copied().unwrap_or(0.0)];
                match (kind, from) {
                    (2, _) => {
                        from = Some((p, snap(p)));
                        drawing.set(Some((snap(p), snap(p))));
                    }
                    (0 | 1, Some((raw, a))) => {
                        // A click is one point, however the hand shook.
                        let b = if (p[0] - raw[0]).hypot(p[1] - raw[1]) < 0.3 { a } else { snap(p) };
                        if kind == 0 {
                            drawing.set(Some((a, b)));
                        } else {
                            drawing.set(None);
                            on_draw.call((a, b));
                            break;
                        }
                    }
                    _ => {
                        drawing.set(None);
                        break;
                    }
                }
            }
        });
    });
    let ghost = drawing();
    rsx! {
        svg { id: "sc-plan", view_box: hung.is_none().then(|| format!("{} {} {vw} {vh}", bb[0], bb[1])), xmlns: "http://www.w3.org/2000/svg", preserve_aspect_ratio: "xMidYMid meet",
            g { id: "sc-plan-in", "data-at": hung.map(|h| format!("{h:?}")), "data-flip": "{bb[3] + bb[1]}",
            // Over the window a box may start beside the paper too.
            if hung.is_some() {
                rect { x: "{bb[0] - 500.0}", y: "{bb[1] - 500.0}", width: "{vw + 1000.0}", height: "{vh + 1000.0}", fill: "#fff", fill_opacity: "0",
                    onpointerdown: move |e: PointerEvent| {
                        if e.trigger_button() == Some(dioxus::html::input_data::MouseButton::Primary) {
                            e.prevent_default();
                            let c = e.client_coordinates();
                            start_box.call((c.x, c.y));
                        }
                    },
                }
            }
            rect { x: "{bb[0]}", y: "{bb[1]}", width: "{vw}", height: "{vh}", fill: "#fff", fill_opacity: if clear { "0" } else { "1" },
                onpointerdown: move |e: PointerEvent| {
                    if e.trigger_button() == Some(dioxus::html::input_data::MouseButton::Primary) {
                        e.prevent_default();
                        let c = e.client_coordinates();
                        start_box.call((c.x, c.y));
                    }
                },
            }
            if let Some(u) = under {
                image { href: "{u.src}", x: "{u.at[0]}", y: "{y(u.at[3])}", width: "{u.at[2] - u.at[0]}", height: "{u.at[3] - u.at[1]}", preserve_aspect_ratio: "none", opacity: "0.35", pointer_events: "none" }
            }
            path { d: "{d}", stroke: "#9aa3ad", stroke_width: "0.06", fill: "none" }
            for f in order {
                {
                    let (st, kind) = status(f.id);
                    let c = colour(&kind);
                    let id = f.id;
                    let on = picked == Some(id) || many.contains(&id);
                    let opacity = match st { Status::Rejected => "0.15", Status::Confirmed => "0.85", Status::Unchecked => "0.6" };
                    let dash = if st == Status::Unchecked { "0.5 0.35" } else { "none" };
                    let handles = can_edit && picked == Some(id) && st != Status::Rejected;
                    let is_wall = chips::sort_of(&kind) == chips::Sort::Wall;
                    let g = geom_of(f);
                    match g.clone() {
                        Geom::Line(a, b, width) => {
                            let sw = width.max(0.25) + if on { 0.4 } else { 0.0 };
                            let (mx, my) = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
                            let g_end = g.clone();
                            let g_mid = g.clone();
                            rsx! {
                                g { key: "{id}", class: "sc-find",
                                    onclick: move |e: MouseEvent| {
                                        let c = e.client_coordinates();
                                        if picked == Some(id) { pick_under.call((id, (c.x, c.y))) } else { on_pick.call(id) }
                                    },
                                    onmouseenter: move |_| if is_wall { hover.set(Some(id)) },
                                    onmouseleave: move |_| if is_wall && *hover.peek() == Some(id) { hover.set(None) },
                                    oncontextmenu: move |e: MouseEvent| { e.prevent_default(); on_pick.call(id); },
                                    line { x1: "{a[0]}", y1: "{y(a[1])}", x2: "{b[0]}", y2: "{y(b[1])}", stroke: c, stroke_width: "{sw}", stroke_opacity: opacity, stroke_dasharray: dash }
                                    if let Some(own) = members_of.get(&id) { path { d: "{lines_of(own, y)}", stroke: "#fff", stroke_width: "0.12", fill: "none", pointer_events: "none" } }
                                    if on { text { x: "{mx}", y: "{y(my) - sw}", font_size: "{font}", fill: c, "{f.key}" } }
                                }
                                if handles {
                                    for (end, q) in [(0usize, a), (1usize, b)] {
                                        {
                                            let g0 = g_end.clone();
                                            rsx! {
                                                circle { key: "{id}-{end}", class: "sc-handle", cx: "{q[0]}", cy: "{y(q[1])}", r: "{r}", fill: handle_fill, stroke: "#1a56db", stroke_width: "{r / 3.0}",
                                                    onpointerdown: move |e: PointerEvent| {
                                                        e.stop_propagation();
                                                        e.prevent_default();
                                                        let c = e.client_coordinates();
                                                        start.call((id, Grip::End(end), g0.clone(), (c.x, c.y)));
                                                    },
                                                }
                                            }
                                        }
                                    }
                                    rect { class: "sc-handle move", x: "{mx - r}", y: "{y(my) - r}", width: "{2.0 * r}", height: "{2.0 * r}", fill: "#1a56db", stroke: "#fff", stroke_width: "{r / 4.0}",
                                        onpointerdown: move |e: PointerEvent| {
                                            e.stop_propagation();
                                            e.prevent_default();
                                            let c = e.client_coordinates();
                                            start.call((id, Grip::Line, g_mid.clone(), (c.x, c.y)));
                                        },
                                    }
                                }
                            }
                        }
                        Geom::Pieces(ps) => {
                            let outline = rank(f) == 0;
                            let fill = if outline { "none" } else { c };
                            let bx = pieces::bounds(&ps);
                            let many = ps.len() > 1;
                            // A joist, truss or rafter bay: every member as a
                            // single line at its spacing, as a framing plan
                            // draws it.
                            let spacing = f.prop("spacing_in").and_then(|v| v.parse::<f64>().ok());
                            let mut members = String::new();
                            if let Some(own) = members_of.get(&id) {
                                members = lines_of(own, y);
                            } else if let Some(sp) = spacing {
                                for q in &ps {
                                    for (a, e) in frame::member_lines(*q, f.prop("span") == Some("x"), sp) {
                                        members.push_str(&format!("M{:.2} {:.2}L{:.2} {:.2}", a[0], y(a[1]), e[0], y(e[1])));
                                    }
                                }
                            }
                            // Transparent fills (aj): the drawing shows through.
                            let body = if outline { "0" } else if spacing.is_some() { "0.03" } else { "0.08" };
                            rsx! {
                                g { key: "{id}", class: "sc-find",
                                    if !members.is_empty() {
                                        path { d: "{members}", stroke: c, stroke_width: "0.07", stroke_opacity: opacity, fill: "none", pointer_events: "none" }
                                    }
                                    for (i, q) in ps.iter().copied().enumerate() {
                                        rect { key: "{id}-p{i}", x: "{q[0]}", y: "{y(q[3])}", width: "{q[2] - q[0]}", height: "{q[3] - q[1]}",
                                            fill: fill, fill_opacity: if outline { if on && many && i == piece { "0.08" } else { "0" } } else { body }, stroke: c,
                                            stroke_width: if on { "0.35" } else { "0.18" }, stroke_opacity: opacity, stroke_dasharray: dash,
                                            pointer_events: if outline { "stroke" } else { "auto" },
                                            onclick: move |e: MouseEvent| {
                                                let c = e.client_coordinates();
                                                if picked == Some(id) && (!many || i == piece) {
                                                    pick_under.call((id, (c.x, c.y)));
                                                } else {
                                                    on_pick.call(id);
                                                    on_piece.call(i);
                                                }
                                            },
                                            oncontextmenu: move |e: MouseEvent| { e.prevent_default(); on_pick.call(id); on_piece.call(i); },
                                        }
                                    }
                                    if on { text { x: "{bx[0]}", y: "{y(bx[3]) - 0.3}", font_size: "{font}", fill: c, "{f.key}" } }
                                }
                                if handles {
                                    for (i, q) in ps.iter().copied().enumerate() {
                                        for side in 0..4usize {
                                            {
                                                let (hx, hy) = match side { 0 => (q[0], (q[1] + q[3]) / 2.0), 1 => ((q[0] + q[2]) / 2.0, q[1]), 2 => (q[2], (q[1] + q[3]) / 2.0), _ => ((q[0] + q[2]) / 2.0, q[3]) };
                                                let g0 = g.clone();
                                                rsx! {
                                                    circle { key: "{id}-{i}-{side}", class: "sc-handle", cx: "{hx}", cy: "{y(hy)}", r: "{r}", fill: handle_fill, stroke: "#1a56db", stroke_width: "{r / 3.0}",
                                                        onpointerdown: move |e: PointerEvent| {
                                                            e.stop_propagation();
                                                            e.prevent_default();
                                                            on_piece.call(i);
                                                            let c = e.client_coordinates();
                                                            start.call((id, Grip::Side(i, side), g0.clone(), (c.x, c.y)));
                                                        },
                                                    }
                                                }
                                            }
                                        }
                                        {
                                            let g0 = g.clone();
                                            let (cx, cy) = ((q[0] + q[2]) / 2.0, (q[1] + q[3]) / 2.0);
                                            rsx! {
                                                rect { key: "{id}-{i}-mv", class: "sc-handle move", x: "{cx - r}", y: "{y(cy) - r}", width: "{2.0 * r}", height: "{2.0 * r}", fill: "#1a56db", stroke: "#fff", stroke_width: "{r / 4.0}",
                                                    onpointerdown: move |e: PointerEvent| {
                                                        e.stop_propagation();
                                                        e.prevent_default();
                                                        on_piece.call(i);
                                                        let c = e.client_coordinates();
                                                        start.call((id, Grip::Piece(i), g0.clone(), (c.x, c.y)));
                                                    },
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if can_edit {
                for (id, st, kind, at) in singles {
                    {
                        let wall = chips::sort_of(&kind) == chips::Sort::Wall;
                        let finds_c = finds_all.clone();
                        let (cx, cy) = (at[0], y(at[1]));
                        match st {
                            Status::Unchecked => rsx! {
                                g { key: "c{id}", class: "sc-chip",
                                    g { class: "ok",
                                        onpointerdown: move |e: PointerEvent| e.stop_propagation(),
                                        onclick: move |e: MouseEvent| {
                                            e.stop_propagation();
                                            let ids = if wall && e.modifiers().shift() { chips::with_openings(id, &finds_c) } else { vec![id] };
                                            on_status.call((ids, Status::Confirmed));
                                        },
                                        rect { x: "{cx - 1.35 * s}", y: "{cy - 0.6 * s}", width: "{1.2 * s}", height: "{1.2 * s}", rx: "{0.25 * s}", fill: "#e6f4ea", stroke: "#2f855a", stroke_width: "{0.08 * s}" }
                                        text { x: "{cx - 0.75 * s}", y: "{cy}", font_size: "{0.95 * s}", fill: "#2f855a", text_anchor: "middle", dominant_baseline: "central", "✓" }
                                        title { if wall { "Accept (A). Shift: with its doors and windows." } else { "Accept (A)" } }
                                    }
                                    g { class: "no",
                                        onpointerdown: move |e: PointerEvent| e.stop_propagation(),
                                        onclick: move |e: MouseEvent| { e.stop_propagation(); on_status.call((vec![id], Status::Rejected)); },
                                        rect { x: "{cx + 0.15 * s}", y: "{cy - 0.6 * s}", width: "{1.2 * s}", height: "{1.2 * s}", rx: "{0.25 * s}", fill: "#fdecea", stroke: "#c53030", stroke_width: "{0.08 * s}" }
                                        text { x: "{cx + 0.75 * s}", y: "{cy}", font_size: "{0.95 * s}", fill: "#c53030", text_anchor: "middle", dominant_baseline: "central", "✕" }
                                        title { "Discard (D): not there, or not structural" }
                                    }
                                }
                            },
                            Status::Confirmed => rsx! {
                                g { key: "c{id}", class: "sc-chip done",
                                    onpointerdown: move |e: PointerEvent| e.stop_propagation(),
                                    onclick: move |e: MouseEvent| { e.stop_propagation(); on_status.call((vec![id], Status::Unchecked)); },
                                    circle { cx: "{cx}", cy: "{cy}", r: "{0.5 * s}", fill: "#2f855a" }
                                    text { x: "{cx}", y: "{cy}", font_size: "{0.7 * s}", fill: "#fff", text_anchor: "middle", dominant_baseline: "central", "✓" }
                                    title { "Accepted. Click to undo." }
                                }
                            },
                            Status::Rejected => rsx! {
                                g { key: "c{id}", class: "sc-chip done",
                                    onpointerdown: move |e: PointerEvent| e.stop_propagation(),
                                    onclick: move |e: MouseEvent| { e.stop_propagation(); on_status.call((vec![id], Status::Unchecked)); },
                                    circle { cx: "{cx}", cy: "{cy}", r: "{0.5 * s}", fill: "#fff", stroke: "#8a94a3", stroke_width: "{0.08 * s}" }
                                    text { x: "{cx}", y: "{cy}", font_size: "{0.7 * s}", fill: "#8a94a3", text_anchor: "middle", dominant_baseline: "central", "↶" }
                                    title { "Discarded. Click to bring it back." }
                                }
                            },
                        }
                    }
                }
                for (ids, open, at) in badges {
                    {
                        let n = ids.len();
                        let first = ids.first().copied();
                        let (cx, cy) = (at[0], y(at[1]));
                        let label = if open > 0 { format!("{open}") } else { "✓".to_string() };
                        rsx! {
                            g { key: "b{first:?}", class: "sc-chip badge",
                                onpointerdown: move |e: PointerEvent| e.stop_propagation(),
                                onclick: move |e: MouseEvent| { e.stop_propagation(); on_box.call(ids.clone()); },
                                circle { cx: "{cx}", cy: "{cy}", r: "{0.75 * s}", fill: if open > 0 { "#1a56db" } else { "#2f855a" }, stroke: "#fff", stroke_width: "{0.1 * s}" }
                                text { x: "{cx}", y: "{cy}", font_size: "{0.8 * s}", fill: "#fff", text_anchor: "middle", dominant_baseline: "central", "{label}" }
                                title { "{n} here, {open} to check. Click to select them all." }
                            }
                        }
                    }
                }
            }
            if let Some(b) = boxed {
                rect { x: "{b[0].min(b[2])}", y: "{y(b[1].max(b[3]))}", width: "{(b[2] - b[0]).abs()}", height: "{(b[3] - b[1]).abs()}", fill: "#1a56db", fill_opacity: "0.06", stroke: "#1a56db", stroke_width: "{0.06 * s}", stroke_dasharray: "{0.3 * s} {0.2 * s}", pointer_events: "none" }
            }
            // With a tool in hand the plan is paper: nothing under the pointer
            // is picked or dragged.
            if can_edit && mode != Mode::Check {
                rect { x: "{bb[0]}", y: "{bb[1]}", width: "{vw}", height: "{vh}", fill: "#fff", fill_opacity: "0", style: "cursor: crosshair",
                    onpointerdown: move |e: PointerEvent| {
                        if e.trigger_button() == Some(dioxus::html::input_data::MouseButton::Primary) {
                            e.prevent_default();
                            let c = e.client_coordinates();
                            start_draw.call((c.x, c.y));
                        }
                    },
                }
            }
            if let Some((a, b)) = ghost {
                {
                    let area = matches!(mode, Mode::Add(i) if add::TOOLS[i].draws == add::Draws::Area);
                    let e = if area { b } else { add::square(a, b) };
                    let ft = |v: f64| suite_draft::expr::ft_in(v.abs() * 12.0);
                    let said = if area { format!("{} x {}", ft(b[0] - a[0]), ft(b[1] - a[1])) } else { ft((e[0] - a[0]).hypot(e[1] - a[1])) };
                    rsx! {
                        g { pointer_events: "none",
                            circle { cx: "{a[0]}", cy: "{y(a[1])}", r: "{0.3 * s}", fill: "#1a56db" }
                            if area {
                                rect { x: "{a[0].min(b[0])}", y: "{y(a[1].max(b[1]))}", width: "{(b[0] - a[0]).abs()}", height: "{(b[1] - a[1]).abs()}", fill: "#1a56db", fill_opacity: "0.08", stroke: "#1a56db", stroke_width: "{0.12 * s}" }
                            } else {
                                line { x1: "{a[0]}", y1: "{y(a[1])}", x2: "{e[0]}", y2: "{y(e[1])}", stroke: "#1a56db", stroke_width: "{0.25 * s}" }
                            }
                            text { x: "{e[0] + 0.6 * s}", y: "{y(e[1]) - 0.6 * s}", font_size: "{1.1 * s}", fill: "#1a56db", "{said}" }
                        }
                    }
                }
            }
            if let Some(t) = drag_note {
                text { x: "{bb[0] + 1.0}", y: "{bb[1] + font * 1.6}", font_size: "{font * 1.3}", fill: "#1a56db", "{t}" }
            }
            }
        }
    }
}
