//! Read drawings from a PDF and check what was found (ADR 0051).
//!
//! A drafter drops in a plan set, CAD export or scan. Each plan view comes
//! back as the drawing's own lines with the finds drawn over them: the
//! floor's outline, walls, openings, foundation walls, footings, pads. A
//! tick says the reader was right; a kind picked from the library says what
//! it really is (and ticks it); "Not structural" sets it aside. Build makes
//! the checked finds into things in the project's system.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Badge, Banner, Button, Commands, DocSpec, Pod, Stat, Stats, Stored, Tone, use_action, use_api, use_doc, use_get};
use suite_draft::client;
use suite_draft::scan::{FindDto, FindPick, FindShape, KindChoice, Roles, ScanDto, ScanReview, ScanSummary, ScanViewDto, SheetSvg, Status, is_layout};

const CSS: &str = r#"
.sc-head { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 8px; }
.sc-grow { flex: 1; }
.sc-grid { display: grid; grid-template-columns: minmax(0, 3fr) minmax(360px, 2fr); gap: 12px; align-items: start; }
@media (max-width: 1100px) { .sc-grid { grid-template-columns: 1fr; } }
.sc-draw { border: 1px solid var(--line, #d0d5dc); border-radius: 6px; background: #fff; }
.sc-draw svg { width: 100%; height: auto; display: block; max-height: 72vh; }
.sc-find { cursor: pointer; }
.sc-find:hover { opacity: 0.8; }
.sc-list { font-size: 13px; }
.sc-row { display: grid; grid-template-columns: 22px 64px minmax(120px, 1fr) 54px; gap: 6px; align-items: center; padding: 5px 4px; border-bottom: 1px solid var(--line, #e6e9ee); cursor: pointer; }
.sc-row.on { background: var(--info-tint, #e8f1fb); }
.sc-row.rejected { opacity: 0.5; }
.sc-why { grid-column: 2 / -1; color: var(--muted, #667); font-size: 12px; }
.sc-row select { width: 100%; font-size: 12px; }
.sc-key { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; }
.sc-legend { display: flex; flex-wrap: wrap; gap: 10px; font-size: 12px; color: var(--muted, #667); margin-top: 6px; }
.sc-sheet { border: 1px solid var(--line, #d0d5dc); border-radius: 6px; background: #fff; overflow: auto; max-height: 80vh; }
.sc-sheet svg { width: 100%; height: auto; display: block; }
.sc-facts { font-size: 12px; color: var(--muted, #667); margin: 4px 0 8px; }
.sc-roles { grid-column: 2 / -1; display: flex; flex-wrap: wrap; gap: 12px; font-size: 12px; }
.sc-roles label { display: inline-flex; gap: 4px; align-items: center; cursor: pointer; }
.sc-vals { grid-column: 2 / -1; display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 6px; font-size: 12px; }
.sc-moved { grid-column: 2 / -1; font-size: 12px; display: flex; gap: 8px; align-items: center; }
.sc-hint { font-size: 12px; color: var(--muted, #667); margin: 4px 0; }
.sc-handle { cursor: grab; }
.sc-legend i { display: inline-block; width: 14px; height: 4px; margin-right: 4px; vertical-align: middle; }
"#;

/// Colour of a find by what it is.
fn colour(kind: &str) -> &'static str {
    match kind {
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
            Ok(Stored { revision: r.revision, doc: r.review })
        },
        move |api, d: ScanReview, rev| async move {
            let r = client::save_review(&api, id, rev, &d).await?;
            Ok(Stored { revision: r.revision, doc: r.review })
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

    let read_files = move |files: Vec<dioxus::html::FileData>| {
        let Some(file) = files.into_iter().next() else { return };
        let api = api.clone();
        action.run(async move {
            let fname = file.name();
            let bytes = file.read_bytes().await.map_err(|e| ses_ui::ApiError { status: 0, message: format!("Could not read {fname}: {e}") })?;
            let set = if name.peek().trim().is_empty() { fname.trim_end_matches(".pdf").trim_end_matches(".PDF").to_string() } else { name.peek().clone() };
            let dto = client::create_scan(&api, *pid_sig.peek(), &set, bytes.to_vec()).await?;
            open.set(Some(dto.summary.id));
            name.set(String::new());
            version += 1;
            Ok(())
        });
    };

    let sets: Vec<ScanSummary> = match &*list.read() {
        Some(Ok(v)) => v.clone(),
        _ => Vec::new(),
    };
    let current = open().filter(|o| sets.iter().any(|s| s.id == *o)).or_else(|| sets.first().map(|s| s.id));

    rsx! {
        style { {CSS} }
        style { {crate::learn::CSS} }
        Pod { collapsible: true, stack: true, title: "Read a drawing set",
            p { class: "muted",
                "Drop in a plan set as a PDF: a CAD export (exact lines and layers) or a scan (150 dpi or better; it is squared up and its lines traced). "
                "SES proposes each floor outline, wall, opening, foundation wall, footing and pad, and reads the levels, roof pitch and framing notes off the elevations and sections. Tick what it got right, pick the right kind where it did not. "
                "An architect's set with no structural plans? Propose structure adds footings, joists, headers, the ridge beam and rafters to check the same way, and Structural sheets draws them. "
                "Nothing goes into the building until you build."
            }
            Commands {
                input { r#type: "file", accept: ".pdf", onchange: move |e| read_files(e.files()) }
                if action.busy() { span { class: "muted", "Reading the drawings..." } }
            }
            {action.error()}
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
            }
        }
        if let Some(id) = current {
            ScanReviewScreen { key: "{id}", id, on_changed: move |_| version += 1 }
        }
    }
}

/// One set: its views, the finds over each, and the checks.
#[component]
fn ScanReviewScreen(id: NodeRef, on_changed: EventHandler<()>) -> Element {
    let mut refresh = use_signal(|| 0u32);
    let data = use_get::<ScanDto>(move || {
        let _ = refresh();
        client::scan(id)
    });
    let kinds = use_get::<Vec<KindChoice>>(|| format!("{}/scan-kinds", client::BASE));
    let doc = use_doc(Some(suite_draft::keys::scan(id)), move || spec(id));
    let mut view_at = use_signal(|| 0usize);
    let mut picked = use_signal(|| None::<NodeRef>);
    let mut only_unchecked = use_signal(|| false);
    let mut notes = use_signal(Vec::<String>::new);
    let mut sheets_on = use_signal(|| false);
    // The learner's second opinion (ADR 0058), filled by `LearnPanel`.
    let learned = use_signal(|| None::<suite_draft::learn::LearnedDto>);

    let Some(Ok(scan)) = &*data.read() else {
        return match &*data.read() {
            Some(Err(e)) => rsx! { Banner { tone: Tone::Bad, message: e.to_string() } },
            _ => rsx! { p { class: "muted", "Loading the drawings..." } },
        };
    };
    let scan = scan.clone();
    let Some(doc) = doc else { return rsx! {} };
    let Some(review) = doc.get() else { return rsx! { p { class: "muted", "Loading the review..." } } };
    let kinds: Vec<KindChoice> = match &*kinds.read() {
        Some(Ok(k)) => k.clone(),
        _ => Vec::new(),
    };
    let pick_of = |f: NodeRef| review.finds.iter().find(|p| p.id == f).cloned();
    let vi = view_at().min(scan.views.len().saturating_sub(1));
    let Some(view) = scan.views.get(vi).cloned() else {
        return rsx! { p { class: "muted", "This set has no plan views." } };
    };
    let total = review.finds.len();
    let checked = review.finds.iter().filter(|f| f.status == Status::Confirmed).count();
    let unchecked = review.finds.iter().filter(|f| f.status == Status::Unchecked).count();
    let can_edit = scan.can_edit;

    let set_pick = move |f: NodeRef, change: Box<dyn FnOnce(&mut FindPick)>| {
        doc.edit(move |r: &mut ScanReview| {
            if let Some(p) = r.finds.iter_mut().find(|p| p.id == f) {
                change(p);
            }
        });
    };
    let view_ids: Vec<NodeRef> = view.finds.iter().map(|f| f.id).collect();
    let sure: Vec<(NodeRef, f64)> = view.finds.iter().map(|f| (f.id, f.confidence)).collect();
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
            for p in r.finds.iter_mut().filter(|p| p.status == Status::Unchecked && ids.contains(&p.id)) {
                p.status = Status::Confirmed;
            }
        });
    };
    let repropose = move || {
        doc.flush();
        doc.command(move |api, rev| async move {
            let b = client::frame_scan(&api, id, rev).await?;
            notes.set(b.notes.clone());
            refresh += 1;
            on_changed.call(());
            Ok(Stored { revision: b.review.revision, doc: b.review.review })
        });
    };
    let propose = move |_| repropose();
    let build = move |_| {
        doc.flush();
        doc.command(move |api, rev| async move {
            let b = client::build_scan(&api, id, rev).await?;
            notes.set(b.notes.clone());
            refresh += 1;
            on_changed.call(());
            Ok(Stored { revision: b.review.revision, doc: b.review.review })
        });
    };

    // Each wall's roles as the proposal sees them: your ticks, else the
    // reader's guess.
    let roles_of = suite_draft::scan::frame::wall_roles(&scan.views, &review, &scan.facts);
    let finds: Vec<(FindDto, FindPick)> = view.finds.iter().filter_map(|f| pick_of(f.id).map(|p| (f.clone(), p))).collect();
    let learn_views: Vec<Vec<NodeRef>> = scan.views.iter().map(|v| v.finds.iter().map(|f| f.id).collect()).collect();
    let shown: Vec<(FindDto, FindPick)> = finds.iter().filter(|(_, p)| !only_unchecked() || p.status == Status::Unchecked).cloned().collect();

    rsx! {
        div { class: "sc-head",
            Stats {
                Stat { label: "Plan views", value: scan.views.len().to_string(), small: true }
                Stat { label: "Checked", value: format!("{checked} of {total}"), small: true }
                Stat { label: "To check", value: unchecked.to_string(), small: true }
            }
            span { class: "sc-grow" }
            {doc.status_bar()}
            if can_edit {
                Button { small: true, onclick: check_sure, "Tick all 80% sure (this view)" }
                Button { small: true, onclick: check_view, "Tick the rest of this view" }
                Button { small: true, onclick: propose, "Propose structure" }
                Button { primary: true, onclick: build, disabled: checked == 0, "Build checked finds" }
            }
        }
        if let Some(b) = scan.built.clone() {
            p { class: "muted", "Built as takeoff {b}. Building again replaces it; things keep their ids where their finds made them before." }
        }
        for n in notes() {
            Banner { tone: Tone::Info, message: n }
        }
        if !scan.facts.levels.is_empty() || !scan.facts.notes.is_empty() {
            div { class: "sc-facts",
                {facts_line(&scan)}
            }
        }
        crate::learn::LearnPanel { id, revision: doc.revision(), can_edit, learned,
            on_pick: move |f: NodeRef| {
                if let Some(i) = learn_views.iter().position(|ids| ids.contains(&f)) {
                    view_at.set(i);
                }
                sheets_on.set(false);
                only_unchecked.set(false);
                picked.set(Some(f));
            },
        }
        div { class: "bd-tabs",
            for (i, v) in scan.views.iter().enumerate() {
                button { key: "{v.id}",
                    class: if i == vi && !sheets_on() { "dw-chip on" } else { "dw-chip" },
                    onclick: move |_| { view_at.set(i); picked.set(None); sheets_on.set(false); },
                    {view_label(v)}
                }
            }
            button {
                class: if sheets_on() { "dw-chip on" } else { "dw-chip" },
                onclick: move |_| { doc.flush(); sheets_on.set(true); },
                "Structural sheets"
            }
        }
        if sheets_on() {
            SheetsPanel { key: "{refresh}-{checked}-{unchecked}", id }
        } else {
        for n in view.notes.clone() {
            p { class: "muted", "{n}" }
        }
        div { class: "sc-grid",
            div {
                div { class: "sc-draw",
                    PlanPicture { view: view.clone(), review: review.clone(), picked: picked(), can_edit,
                        on_pick: move |f: NodeRef| picked.set(Some(f)),
                        on_move: move |(f, shape): (NodeRef, FindShape)| {
                            picked.set(Some(f));
                            set_pick(f, Box::new(move |p: &mut FindPick| { p.moved = Some(shape); p.status = Status::Confirmed; }));
                        },
                    }
                }
                if can_edit {
                    p { class: "sc-hint", "Right-click a wall to change its length: drag either end; it snaps to the drawing's corner lines and to other walls. Right-click again (or another wall) when done." }
                }
                div { class: "sc-legend",
                    for (label, kind) in [("Floor outline", "floor"), ("Wall", "wall"), ("Foundation wall", "support/stem-wall"), ("Footing", "support/footing"), ("Opening", "void/opening"), ("Post", "member/column/post")] {
                        span { key: "{kind}", i { style: "background: {colour(kind)}" } "{label}" }
                    }
                    span { "Dashed: not checked yet. Faint: rejected." }
                }
            }
            div { class: "sc-list",
                label { class: "muted", input { r#type: "checkbox", checked: only_unchecked(), onchange: move |e: FormEvent| only_unchecked.set(e.checked()) } " Only what is left to check" }
                for (f, p) in shown {
                    FindRow { key: "{f.id}", find: f.clone(), pick: p.clone(), kinds: kinds.clone(), on: picked() == Some(f.id), can_edit,
                        roles: roles_of.get(&f.id).cloned(),
                        learned: learned.read().as_ref().and_then(|l| l.find(f.id).cloned()),
                        on_pick: move |id: NodeRef| picked.set(Some(id)),
                        on_status: move |s: Status| set_pick(f.id, Box::new(move |p: &mut FindPick| p.status = s)),
                        on_kind: move |k: String| set_pick(f.id, Box::new(move |p: &mut FindPick| { p.kind = k; p.status = Status::Confirmed; })),
                        on_roles: move |r: Option<Roles>| set_pick(f.id, Box::new(move |p: &mut FindPick| p.roles = r)),
                        on_value: move |(k, v): (String, Option<f64>)| {
                            set_pick(f.id, Box::new(move |p: &mut FindPick| {
                                p.set.retain(|(x, _)| *x != k);
                                if let Some(v) = v {
                                    p.set.push((k, format!("{v}")));
                                }
                            }));
                            // The roof is redrawn with the new overhang.
                            repropose();
                        },
                        on_reset: move |_| set_pick(f.id, Box::new(move |p: &mut FindPick| p.moved = None)),
                    }
                }
            }
        }
        }
    }
}

/// What the elevations and sections said, in one line.
fn facts_line(scan: &ScanDto) -> String {
    let f = &scan.facts;
    let ft = |v: f64| suite_draft::expr::ft_in(v * 12.0);
    let mut parts = Vec::new();
    let floors = f.floors();
    if !floors.is_empty() {
        parts.push(format!("Finish floors {}", floors.iter().map(|v| ft(*v)).collect::<Vec<_>>().join(", ")));
    }
    if let Some(t) = f.named(&["T.O. FOOTING", "T.O. FTG"]).first() {
        parts.push(format!("top of footing {}", ft(t.0)));
    }
    if let Some(p) = f.main_pitch() {
        parts.push(format!("roof {p}:12"));
    }
    if !f.notes.is_empty() {
        parts.push(format!("{} framing notes ({} reviewer markups)", f.notes.len(), f.notes.iter().filter(|n| n.markup).count()));
    }
    format!("Read off the elevations and sections: {}.", parts.join("; "))
}

/// The structural sheets drawn from the set as checked (ADR 0052).
#[component]
fn SheetsPanel(id: NodeRef) -> Element {
    let sheets = use_get::<Vec<SheetSvg>>(move || format!("{}/sheets", client::scan(id)));
    let mut at = use_signal(|| 0usize);
    let list: Vec<SheetSvg> = match &*sheets.read() {
        Some(Ok(v)) => v.clone(),
        Some(Err(e)) => return rsx! { Banner { tone: Tone::Bad, message: e.to_string() } },
        None => return rsx! { p { class: "muted", "Drawing the sheets..." } },
    };
    if list.is_empty() {
        return rsx! { p { class: "muted", "Nothing to draw yet: check at least one plan's walls." } };
    }
    let i = at().min(list.len() - 1);
    let svg = list[i].svg.clone();
    rsx! {
        p { class: "muted", "Drawn from the plans as checked and the proposed structure. Members not checked yet carry a ?. Propose structure again after changing walls." }
        div { class: "bd-tabs",
            for (k, s) in list.iter().enumerate() {
                button { key: "{s.number}", class: if k == i { "dw-chip on" } else { "dw-chip" }, onclick: move |_| at.set(k), "{s.number} {s.title}" }
            }
        }
        div { class: "sc-sheet", dangerous_inner_html: "{svg}" }
    }
}

fn view_label(v: &ScanViewDto) -> String {
    if is_layout(&v.title) {
        return "Proposed structure".into();
    }
    let title = if v.title.is_empty() { format!("Plan on page {}", v.page) } else { v.title.clone() };
    format!("{} {}{}", v.sheet, title, if v.source == "scan" { " (scan)" } else { "" })
}

#[component]
#[allow(clippy::too_many_arguments)]
fn FindRow(
    find: FindDto,
    pick: FindPick,
    kinds: Vec<KindChoice>,
    on: bool,
    can_edit: bool,
    roles: Option<(Roles, String)>,
    learned: Option<suite_draft::learn::LearnedFind>,
    on_pick: EventHandler<NodeRef>,
    on_status: EventHandler<Status>,
    on_kind: EventHandler<String>,
    on_roles: EventHandler<Option<Roles>>,
    on_value: EventHandler<(String, Option<f64>)>,
    on_reset: EventHandler<()>,
) -> Element {
    let cls = match (on, pick.status) {
        (true, _) => "sc-row on",
        (false, Status::Rejected) => "sc-row rejected",
        _ => "sc-row",
    };
    let sure = (find.confidence * 100.0).round() as i64;
    let tone = if find.confidence >= 0.8 { Tone::Ok } else if find.confidence >= 0.6 { Tone::Info } else { Tone::Warn };
    let id = find.id;
    let mut options = kinds.clone();
    if !options.iter().any(|k| k.path == pick.kind) {
        options.insert(0, KindChoice { path: pick.kind.clone(), name: pick.kind.clone() });
    }
    let changed = pick.kind != find.proposed;
    let is_wall = (pick.kind == "wall" || pick.kind == "support/stem-wall") && pick.status != Status::Rejected;
    let (now, roles_why) = roles.clone().unwrap_or_default();
    let said = pick.roles.is_some();
    let typed: Vec<(&'static str, &'static str, Option<f64>)> = ["eave_ft", "rake_ft"]
        .iter()
        .zip(["Eave overhang", "Rake overhang"])
        .filter(|(k, _)| find.prop(k).is_some())
        .map(|(k, l)| (*k, l, pick.value(k).or(find.prop(k)).and_then(|v| v.parse().ok())))
        .collect();
    rsx! {
        div { class: cls, onclick: move |_| on_pick.call(id),
            input { r#type: "checkbox", title: "The reader got this right", disabled: !can_edit,
                checked: pick.status == Status::Confirmed,
                onclick: move |e: MouseEvent| e.stop_propagation(),
                onchange: move |e: FormEvent| on_status.call(if e.checked() { Status::Confirmed } else { Status::Unchecked }),
            }
            span { class: "sc-key", "{find.key}" }
            select { disabled: !can_edit,
                onclick: move |e: MouseEvent| e.stop_propagation(),
                onchange: move |e: FormEvent| {
                    let v = e.value();
                    if v == "-" { on_status.call(Status::Rejected) } else { on_kind.call(v) }
                },
                for k in options {
                    option { key: "{k.path}", value: "{k.path}", selected: k.path == pick.kind && pick.status != Status::Rejected, "{k.name}" }
                }
                option { value: "-", selected: pick.status == Status::Rejected, "Not there (reject)" }
            }
            Badge { text: format!("{sure}%"), tone }
            if is_wall {
                div { class: "sc-roles", onclick: move |e: MouseEvent| e.stop_propagation(),
                    label { title: "Carries floors or roof down to the foundation",
                        input { r#type: "checkbox", disabled: !can_edit, checked: now.bearing,
                            onchange: move |e: FormEvent| on_roles.call(Some(Roles { bearing: e.checked(), shear: now.shear })) }
                        "Bearing"
                    }
                    label { title: "Resists wind and earthquake along its length (a shear wall)",
                        input { r#type: "checkbox", disabled: !can_edit, checked: now.shear,
                            onchange: move |e: FormEvent| on_roles.call(Some(Roles { bearing: now.bearing, shear: e.checked() })) }
                        "Shear"
                    }
                    label { title: "A partition: neither bearing nor shear. Unticking it goes back to the reader's guess.",
                        input { r#type: "checkbox", disabled: !can_edit, checked: !now.structural(),
                            onchange: move |e: FormEvent| on_roles.call(if e.checked() { Some(Roles::NONE) } else { None }) }
                        "Non-structural"
                    }
                    span { class: "muted", if said { "Your choice." } else { "Reader's guess: {roles_why}" } }
                }
            }
            if !typed.is_empty() {
                div { class: "sc-vals", onclick: move |e: MouseEvent| e.stop_propagation(),
                    for (k, l, v) in typed {
                        ses_ui::EngineerInput { key: "{k}", label: l.to_string(), unit: "ft".to_string(), value: v, live: false, disabled: !can_edit,
                            on_value: move |v: Option<f64>| on_value.call((k.to_string(), v)) }
                    }
                }
            }
            if pick.moved.is_some() {
                div { class: "sc-moved", onclick: move |e: MouseEvent| e.stop_propagation(),
                    span { "You moved it." }
                    if can_edit {
                        Button { small: true, onclick: move |_| on_reset.call(()), "Back to as read" }
                    }
                }
            }
            div { class: "sc-why",
                "{find.why}"
                if changed { " Read as {find.proposed}; you changed it." }
            }
            if let Some(l) = learned {
                crate::learn::LearnLine { find: l }
            }
        }
    }
}

/// Where a dragged wall end lands: the nearest drawing line across the
/// wall's run (a corner line), another wall's face or centerline, or an
/// end of another wall, within `tol` ft; else where the pointer is.
fn snap(view: &ScanViewDto, others: &[(NodeRef, FindShape)], me: NodeRef, runs_x: bool, at: f64, thk: f64, s: f64, tol: f64) -> (f64, bool) {
    let band = thk / 2.0 + 1.5;
    let mut best: Option<(f64, f64)> = None;
    let mut take = |c: f64| {
        let d = (c - s).abs();
        if d < tol && best.is_none_or(|b| d < b.1) {
            best = Some((c, d));
        }
    };
    for l in &view.lines {
        let (ax, ay, bx, by) = (l[0] as f64, l[1] as f64, l[2] as f64, l[3] as f64);
        // A line across the run near the wall's line.
        if runs_x && (ax - bx).abs() < 0.05 && ay.min(by) < at + band && ay.max(by) > at - band {
            take(ax);
        } else if !runs_x && (ay - by).abs() < 0.05 && ax.min(bx) < at + band && ax.max(bx) > at - band {
            take(ay);
        }
    }
    for (id, sh) in others {
        if *id == me {
            continue;
        }
        let FindShape::Line { a, b, width } = sh else { continue };
        let other_x = (a[1] - b[1]).abs() < 1e-6;
        if other_x == runs_x {
            // A wall in line with this one: its ends.
            let (o_at, e0, e1) = if runs_x { (a[1], a[0], b[0]) } else { (a[0], a[1], b[1]) };
            if (o_at - at).abs() < 0.5 {
                take(e0);
                take(e1);
            }
        } else {
            // A wall across: its centerline and both faces, if it reaches.
            let (c, lo, hi) = if runs_x { (a[0], a[1].min(b[1]), a[1].max(b[1])) } else { (a[1], a[0].min(b[0]), a[0].max(b[0])) };
            if lo < at + band && hi > at - band {
                for v in [c, c - width / 2.0, c + width / 2.0] {
                    take(v);
                }
            }
        }
    }
    match best {
        Some((c, _)) => (c, true),
        None => (s, false),
    }
}

/// The view's own lines, with the finds drawn over them (north up as
/// drawn). Right-click a wall to drag its ends.
#[component]
fn PlanPicture(view: ScanViewDto, review: ScanReview, picked: Option<NodeRef>, can_edit: bool, on_pick: EventHandler<NodeRef>, on_move: EventHandler<(NodeRef, FindShape)>) -> Element {
    let mut editing = use_signal(|| None::<NodeRef>);
    // (wall, which end, the shape as it is being dragged, snapped)
    let mut drag = use_signal(|| None::<(NodeRef, usize, FindShape, bool)>);
    let mut mounted = use_signal(|| None::<std::rc::Rc<MountedData>>);
    let mut rect = use_signal(|| None::<[f64; 4]>);
    let [w, h] = view.size;
    let pad = 4.0;
    // Lines near the outline set the frame, so porches and posts show.
    let mut bb = [-pad, -pad, w + pad, h + pad];
    for f in &view.finds {
        let b = f.shape.bounds();
        bb = [bb[0].min(b[0] - 1.0), bb[1].min(b[1] - 1.0), bb[2].max(b[2] + 1.0), bb[3].max(b[3] + 1.0)];
    }
    let (vw, vh) = (bb[2] - bb[0], bb[3] - bb[1]);
    let y = move |v: f64| bb[3] - v + bb[1];
    let mut d = String::with_capacity(view.lines.len() * 28);
    for l in &view.lines {
        let (ax, ay, bx, by) = (l[0] as f64, l[1] as f64, l[2] as f64, l[3] as f64);
        if ax < bb[0] || bx < bb[0] || ax > bb[2] || bx > bb[2] || ay < bb[1] || by < bb[1] || ay > bb[3] || by > bb[3] {
            continue;
        }
        d.push_str(&format!("M{:.2} {:.2}L{:.2} {:.2}", ax, y(ay), bx, y(by)));
    }
    let pick_of = |f: NodeRef| review.finds.iter().find(|p| p.id == f);
    let status = |f: NodeRef| pick_of(f).map(|p| (p.status, p.kind.clone())).unwrap_or((Status::Unchecked, String::new()));
    // Where each find is now: dragged, moved by a person, or as read.
    let dragging = drag();
    let shape_of = |f: &FindDto| -> FindShape {
        match &dragging {
            Some((id, _, sh, _)) if *id == f.id => sh.clone(),
            _ => pick_of(f.id).and_then(|p| p.moved.clone()).unwrap_or_else(|| f.shape.clone()),
        }
    };
    let walls: Vec<(NodeRef, FindShape)> = view.finds.iter().filter(|f| matches!(status(f.id).1.as_str(), "wall" | "support/stem-wall")).map(|f| (f.id, shape_of(f))).collect();
    // Outlines under walls, walls under openings.
    let mut order: Vec<&FindDto> = view.finds.iter().collect();
    let rank = |f: &FindDto| match status(f.id).1.as_str() {
        "floor" | "roof" | "foundation" => 0,
        "support/footing" => 1,
        k if k.starts_with("void") || k.starts_with("filler") => 3,
        _ => 2,
    };
    order.sort_by_key(|f| rank(f));
    let font = (vw.max(vh) / 90.0).max(0.4);
    // The pointer in plan ft, from the picture's place on the screen (the
    // picture keeps its shape: "meet" scaling, centred).
    let to_plan = move |cx: f64, cy: f64| -> Option<[f64; 2]> {
        let [rx, ry, rw, rh] = rect()?;
        let k = (vw / rw).max(vh / rh);
        let (ox, oy) = ((rw - vw / k) / 2.0, (rh - vh / k) / 2.0);
        let sx = bb[0] + (cx - rx - ox) * k;
        let sy = bb[1] + (cy - ry - oy) * k;
        Some([sx, bb[3] - sy + bb[1]])
    };
    let measure = move || {
        spawn(async move {
            if let Some(m) = mounted.peek().clone()
                && let Ok(r) = m.get_client_rect().await
            {
                rect.set(Some([r.origin.x, r.origin.y, r.size.width, r.size.height]));
            }
        });
    };
    let view_m = view.clone();
    let walls_m = walls.clone();
    let on_drag = move |e: MouseEvent| {
        let now = drag.peek().clone();
        let Some((id, end, FindShape::Line { a, b, width }, _)) = now else { return };
        let c = e.client_coordinates();
        let Some(p) = to_plan(c.x, c.y) else { return };
        let runs_x = (a[1] - b[1]).abs() < 1e-6;
        let (at, s) = if runs_x { (a[1], p[0]) } else { (a[0], p[1]) };
        let tol = (vw.max(vh) / 60.0).clamp(0.3, 1.5);
        let (s, snapped) = snap(&view_m, &walls_m, id, runs_x, at, width, s, tol);
        let (mut a, mut b) = (a, b);
        let q = if runs_x { [s, at] } else { [at, s] };
        if end == 0 { a = q } else { b = q }
        // Keep at least a foot of wall.
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        if len >= 1.0 {
            drag.set(Some((id, end, FindShape::Line { a, b, width }, snapped)));
        }
    };
    let end_drag = move |_: MouseEvent| {
        let now = drag.peek().clone();
        if let Some((id, _, shape, _)) = now {
            drag.set(None);
            on_move.call((id, shape));
        }
    };
    let edit_id = editing();
    let drag_note = dragging.as_ref().and_then(|(_, _, sh, snapped)| match sh {
        FindShape::Line { a, b, .. } => Some(format!("{}{}", suite_draft::expr::ft_in(((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() * 12.0), if *snapped { " (snapped)" } else { "" })),
        _ => None,
    });
    rsx! {
        svg { view_box: "{bb[0]} {bb[1]} {vw} {vh}", xmlns: "http://www.w3.org/2000/svg",
            onmounted: move |e| { mounted.set(Some(e.data())); },
            onmousemove: on_drag,
            onmouseup: end_drag,
            onmouseleave: end_drag,
            rect { x: "{bb[0]}", y: "{bb[1]}", width: "{vw}", height: "{vh}", fill: "#fff" }
            path { d: "{d}", stroke: "#9aa3ad", stroke_width: "0.06", fill: "none" }
            for f in order {
                {
                    let (st, kind) = status(f.id);
                    let c = colour(&kind);
                    let id = f.id;
                    let on = picked == Some(id);
                    let opacity = match st { Status::Rejected => "0.15", Status::Confirmed => "0.85", Status::Unchecked => "0.6" };
                    let dash = if st == Status::Unchecked { "0.5 0.35" } else { "none" };
                    let is_wall = matches!(kind.as_str(), "wall" | "support/stem-wall");
                    match shape_of(f) {
                        FindShape::Line { a, b, width } => {
                            let sw = width.max(0.25) + if on { 0.4 } else { 0.0 };
                            let (mx, my) = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
                            let handles = can_edit && is_wall && edit_id == Some(id);
                            let r = (vw.max(vh) / 160.0).max(0.35);
                            rsx! {
                                g { key: "{id}", class: "sc-find", onclick: move |_| on_pick.call(id),
                                    oncontextmenu: move |e: MouseEvent| {
                                        e.prevent_default();
                                        if is_wall && can_edit {
                                            editing.set(if *editing.peek() == Some(id) { None } else { Some(id) });
                                            measure();
                                        }
                                        on_pick.call(id);
                                    },
                                    line { x1: "{a[0]}", y1: "{y(a[1])}", x2: "{b[0]}", y2: "{y(b[1])}", stroke: c, stroke_width: "{sw}", stroke_opacity: opacity, stroke_dasharray: dash }
                                    if on { text { x: "{mx}", y: "{y(my) - sw}", font_size: "{font}", fill: c, "{f.key}" } }
                                }
                                if handles {
                                    for (end, q) in [(0usize, a), (1usize, b)] {
                                        circle { key: "{id}-{end}", class: "sc-handle", cx: "{q[0]}", cy: "{y(q[1])}", r: "{r}", fill: "#fff", stroke: "#1a56db", stroke_width: "{r / 3.0}",
                                            onmousedown: move |e: MouseEvent| {
                                                e.stop_propagation();
                                                e.prevent_default();
                                                measure();
                                                drag.set(Some((id, end, FindShape::Line { a, b, width }, false)));
                                            },
                                        }
                                    }
                                }
                            }
                        }
                        FindShape::Rect { x0, y0, x1, y1 } => {
                            let outline = rank(f) == 0;
                            let fill = if outline { "none" } else { c };
                            rsx! {
                                g { key: "{id}", class: "sc-find", onclick: move |_| on_pick.call(id),
                                    rect { x: "{x0.min(x1)}", y: "{y(y0.max(y1))}", width: "{(x1 - x0).abs()}", height: "{(y1 - y0).abs()}",
                                        fill: fill, fill_opacity: if outline { "0" } else { "0.25" }, stroke: c,
                                        stroke_width: if on { "0.35" } else { "0.18" }, stroke_opacity: opacity, stroke_dasharray: dash }
                                    if on { text { x: "{x0.min(x1)}", y: "{y(y0.max(y1)) - 0.3}", font_size: "{font}", fill: c, "{f.key}" } }
                                }
                            }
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
