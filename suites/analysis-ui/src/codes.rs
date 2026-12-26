//! The code library's verify screen (ADR 0007).
//!
//! Everything shown is read from the database: the library as a higraph
//! (editions, their contents, equations and tables, what replaced what)
//! and the checks recorded against it. An engineer works down an edition,
//! compares each `?` item with the printed standard, and either confirms
//! it or corrects it. A check is stored in the ledger with who, when and
//! the copy it was checked against; a correction is a new revision of the
//! item, and the old one is kept.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    Badge, Banner, Button, Checkbox, ClickableRow, EmptyState, KeyValue, Page, Pod, Ribbon,
    RibbonGroup, RibbonLink, Stage, Suite, Table, TextInput, Tone, reload, show, use_action,
    use_api, use_get, use_get_when, use_principal,
};
use suite_analysis::client;
use suite_analysis::dto::{
    CheckInput, CheckRec, CheckTarget, FormulaView, ItemView, LibrarySummary, LookupView,
    OutlineRow, Related,
};

const BASE: &str = "/analysis/codes";

fn edition_path(key: &str) -> String {
    format!("{BASE}/{key}")
}

fn item_path(key: &str, node: &NodeRef) -> String {
    format!("{BASE}/{key}/{node}")
}

fn num(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

fn cells(values: &[Option<f64>]) -> String {
    values
        .iter()
        .map(|v| v.map_or("-".to_string(), num))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `1.3 1.2 -` → values; `None` when a word is not a number or `-`.
fn parse_cells(text: &str, n: usize) -> Option<Vec<Option<f64>>> {
    let out: Option<Vec<Option<f64>>> = text
        .split_whitespace()
        .map(|w| {
            if w == "-" {
                Some(None)
            } else {
                w.parse::<f64>().ok().map(Some)
            }
        })
        .collect();
    out.filter(|v| v.len() == n)
}

fn when(at: u64) -> String {
    ses_ui::stamp((at as i64) * 1000)
}

/// The ribbon: overview, then each edition grouped by standard.
#[component]
fn CodesFrame(active: String, children: Element) -> Element {
    let lib = use_get::<LibrarySummary>(client::code_library);
    rsx! {
        Suite { drawn: true,
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Code library",
                        RibbonLink { to: BASE.to_string(), label: "All editions", active: active.is_empty() }
                        RibbonLink { to: "/analysis".to_string(), label: "Back to analysis", active: false }
                    }
                    {show(lib, move |lib| {
                        let mut families: Vec<(String, Vec<(String, String)>)> = Vec::new();
                        for e in &lib.editions {
                            let fam = e.id.split_whitespace().next().unwrap_or("").to_string();
                            let label = if e.flagged > 0 { format!("{} ({})", e.id, e.flagged) } else { e.id.clone() };
                            match families.iter_mut().find(|(f, _)| *f == fam) {
                                Some((_, list)) => list.push((e.key.clone(), label)),
                                None => families.push((fam, vec![(e.key.clone(), label)])),
                            }
                        }
                        rsx! {
                            for (fam, list) in families {
                                RibbonGroup { key: "{fam}", label: fam.clone(),
                                    for (key, label) in list {
                                        RibbonLink {
                                            key: "{key}",
                                            to: edition_path(&key),
                                            label,
                                            active: active == key,
                                        }
                                    }
                                }
                            }
                        }
                    })}
                }
            },
            Stage { {children} }
        }
    }
}

/// `/analysis/codes`: every edition, what is left to check, the adoptions.
#[component]
pub fn CodeLibraryPage() -> Element {
    let lib = use_get::<LibrarySummary>(client::code_library);
    rsx! {
        CodesFrame { active: String::new(),
            Page {
                title: "Code library",
                subtitle: "Read from the database. Pick an edition to check it against your printed copy.".to_string(),
                {show(lib, |lib| rsx! {
                    for p in lib.problems.iter() {
                        Banner { tone: Tone::Bad, message: format!("The library's structure has problems: {p}") }
                    }
                    Table {
                        head: rsx! { tr { th { "Edition" } th { "Title" } th { "Supersedes" } th { class: "num", "Provisions" } th { class: "num", "To check" } th { class: "num", "Checked" } } },
                        body: rsx! {
                            for e in lib.editions.iter() {
                                ClickableRow { key: "{e.key}", to: edition_path(&e.key),
                                    td { "{e.id}" }
                                    td { "{e.title}" }
                                    td { {e.supersedes.clone().unwrap_or_default()} }
                                    td { class: "num", "{e.provisions}" }
                                    td { class: "num",
                                        if e.flagged > 0 { Badge { text: e.flagged.to_string(), tone: Tone::Warn } } else { "0" }
                                    }
                                    td { class: "num", "{e.checked}" }
                                }
                            }
                        },
                    }
                })}
            }
            Page { title: "Adoptions",
                subtitle: "Which editions a model code brings with it.".to_string(),
                {show(lib, |lib| rsx! {
                    for b in lib.bundles.iter() {
                        Pod { key: "{b.id}", title: b.id.clone(),
                            KeyValue { rows: vec![("Adopts".to_string(), b.editions.join(", "))] }
                        }
                    }
                    Pod { title: "How checking works",
                        p { "Every item marked ? is unverified: a number, title, table row or change line typed in from memory or a secondary source." }
                        p { "Open an edition, compare each flagged item with the printed standard, then confirm it or correct it. Each check is kept with who, when and what it was checked against; a correction keeps the old value in the history." }
                        p { "Checked items stay as you left them when SES ships a newer library." }
                    }
                })}
            }
        }
    }
}

/// `/analysis/codes/:edition`: the edition's contents, nothing open.
#[component]
pub fn CodeEditionPage(edition: ReadSignal<String>) -> Element {
    rsx! { CodeEditionScreen { edition, item: None } }
}

/// `/analysis/codes/:edition/:item`: contents beside one provision.
#[component]
pub fn CodeItemPage(edition: ReadSignal<String>, item: ReadSignal<String>) -> Element {
    let picked = item();
    rsx! { CodeEditionScreen { edition, item: Some(picked) } }
}

#[component]
fn CodeEditionScreen(edition: ReadSignal<String>, item: Option<String>) -> Element {
    let only_flagged = use_signal(|| false);
    let tick = use_signal(|| 0u64);
    let outline = use_get::<Vec<OutlineRow>>(move || {
        let _ = tick();
        client::code_outline(&edition())
    });
    let open = item.clone();
    rsx! {
        CodesFrame { active: edition(),
            Page {
                title: "Contents",
                subtitle: "? = still to check against the printed standard".to_string(),
                commands: rsx! { Checkbox { label: "Only items to check", checked: only_flagged } },
                {show(outline, move |rows| {
                    let shown: Vec<&OutlineRow> = rows.iter().filter(|r| !only_flagged() || r.flagged).collect();
                    let left = rows.iter().filter(|r| r.flagged).count();
                    rsx! {
                        div { class: "code-toc-summary",
                            if left == 0 { Badge { text: "Nothing left to check".to_string(), tone: Tone::Ok } }
                            else { Badge { text: format!("{left} to check"), tone: Tone::Warn } }
                        }
                        if shown.is_empty() {
                            EmptyState { message: "Nothing here." }
                        }
                        div { class: "code-toc",
                            for r in shown {
                                Link {
                                    key: "{r.node}",
                                    to: item_path(&edition(), &r.node),
                                    class: if open.as_deref() == Some(r.node.to_string().as_str()) { "code-toc-row active" } else { "code-toc-row" },
                                    style: format!("padding-left: {}px", 8 + (r.depth.saturating_sub(1) as usize) * 16),
                                    span { class: "code-toc-loc", "{r.loc}" }
                                    span { class: "code-toc-title", "{r.title}" }
                                    if r.interiors > 0 { span { class: "code-toc-tag", "{r.interiors} encoded" } }
                                    if r.flagged { Badge { text: "?".to_string(), tone: Tone::Warn } }
                                    else if r.checked { Badge { text: "checked".to_string(), tone: Tone::Ok } }
                                }
                            }
                        }
                    }
                })}
            }
            match item.clone() {
                None => rsx! {
                    Page { title: "Provision",
                        EmptyState { message: "Pick a provision from the contents." }
                    }
                },
                Some(node) => rsx! { CodeItemPanel { key: "{node}", edition: edition(), node, outline_tick: tick } },
            }
        }
    }
}

#[component]
fn CodeItemPanel(edition: String, node: String, outline_tick: Signal<u64>) -> Element {
    let me = use_principal();
    let api = use_api();
    let action = use_action();
    let note = use_signal(String::new);
    let title_fix = use_signal(String::new);
    let node_for_get = node.clone();
    let view = use_get_when::<ItemView>(move || {
        node_for_get.parse::<NodeRef>().ok().map(client::code_item)
    });
    let can_check = me.can_run_analysis();

    // One way to send a check: then reload this panel and the contents.
    let send = {
        let api = api.clone();
        move |target: NodeRef, input: CheckInput| {
            let api = api.clone();
            let mut outline_tick = outline_tick;
            action.run(async move {
                client::check_code_item(&api, target, &input).await?;
                reload(view);
                let next = *outline_tick.peek() + 1;
                outline_tick.set(next);
                Ok(())
            });
        }
    };

    rsx! {
        {show(view, move |maybe| {
            let Some(v) = maybe.clone() else {
                return rsx! { Page { title: "Provision", EmptyState { message: "Not a library item." } } };
            };
            let send_title = send.clone();
            let send_title_fix = send.clone();
            let send_change = send.clone();
            let send_rows = send.clone();
            let node = v.node;
            let version = v.version;
            let title_now = v.title.clone();
            let mut facts = vec![
                ("Edition".to_string(), v.edition.clone()),
                ("In force under".to_string(), if v.in_force.is_empty() { "no adoption in the library".into() } else { v.in_force.join(", ") }),
                ("Revisions".to_string(), v.revisions.to_string()),
            ];
            if let Some(n) = &v.note { facts.push(("Our note".to_string(), n.clone())); }
            rsx! {
                Page {
                    title: format!("{} {}", v.loc, v.title),
                    subtitle: v.path.iter().map(|(_, l)| l.clone()).collect::<Vec<_>>().join(" › "),
                    status: rsx! {
                        if v.verify { Badge { text: "number or title to check".to_string(), tone: Tone::Warn } }
                        else if !v.checks.is_empty() { Badge { text: "checked".to_string(), tone: Tone::Ok } }
                    },
                    {action.error()}
                    if !can_check {
                        Banner { tone: Tone::Info, message: "Only engineers can record checks. You can read everything here.".to_string() }
                    }
                    if can_check {
                        Pod { title: "Checked against",
                            note: "Say which copy you compared with (edition, printing, errata). It is kept with every check you record here.".to_string(),
                            TextInput { label: "Copy", value: note, placeholder: "e.g. ASCE 7-22 printed, with errata to 2024".to_string() }
                        }
                    }
                    Pod { title: "Number and title",
                        KeyValue { rows: facts }
                        if can_check && v.verify {
                            div { class: "code-check-row",
                                Button { primary: true, busy: action.busy(),
                                    onclick: move |_| send_title(node, CheckInput { target: CheckTarget::Title, note: note(), title: None, values: None, version: Some(version) }),
                                    "Number and title match my copy"
                                }
                            }
                        }
                        if can_check {
                            div { class: "code-check-row",
                                TextInput { label: "Correct the title", value: title_fix, placeholder: title_now.clone() }
                                Button { busy: action.busy(),
                                    disabled: title_fix().trim().is_empty(),
                                    onclick: move |_| send_title_fix(node, CheckInput { target: CheckTarget::Title, note: note(), title: Some(title_fix()), values: None, version: Some(version) }),
                                    "Save correction"
                                }
                            }
                        }
                    }
                    if let Some(c) = v.change.clone() {
                        Pod { title: "What changed from the previous edition",
                            p { "{c}" }
                            if can_check && c.ends_with('?') {
                                Button { busy: action.busy(),
                                    onclick: move |_| send_change(node, CheckInput { target: CheckTarget::Change, note: note(), title: None, values: None, version: Some(version) }),
                                    "Confirmed"
                                }
                            }
                        }
                    }
                    {editions_pod(&edition, v.previous.as_ref(), &v.next)}
                    for f in v.formulas.iter() {
                        {formula_pod(f)}
                    }
                    for l in v.lookups.iter() {
                        LookupPod { key: "{l.node}", lookup: l.clone(), can_check, busy: action.busy(), note,
                            on_check: {
                                let send = send_rows.clone();
                                move |(target, input): (NodeRef, CheckInput)| send(target, input)
                            }
                        }
                    }
                    {checks_pod("Checks of this provision", &v.checks)}
                }
            }
        })}
    }
}

fn related_line(r: &Related) -> String {
    let detail: Vec<String> = r.detail.iter().map(|(k, v)| format!("{k}: {v}")).collect();
    let mut s = format!("{} {} {} ({})", r.edition, r.loc, r.title, r.relation);
    if !detail.is_empty() {
        s.push_str(" · ");
        s.push_str(&detail.join(" · "));
    }
    s
}

fn editions_pod(_edition: &str, previous: Option<&Related>, next: &[Related]) -> Element {
    if previous.is_none() && next.is_empty() {
        return rsx! {};
    }
    rsx! {
        Pod { title: "Other editions",
            note: "From the supersedes links. Added / removed / reshaped are computed from the two encodings.".to_string(),
            if let Some(p) = previous {
                div { class: "code-related", "Replaces: ", {related_line(p)} }
            }
            for n in next.iter() {
                div { class: "code-related", key: "{n.node}",
                    if n.relation == "withdrawn" { "Withdrawn by: " } else { "Replaced by: " }
                    {related_line(n)}
                }
            }
        }
    }
}

fn formula_pod(f: &FormulaView) -> Element {
    let ok = f.goldens.iter().all(|g| g.passes);
    rsx! {
        Pod { key: "{f.node}", title: "Equation (our encoding)",
            note: if f.unit_system.is_some() { "Inch-pound units fixed by the equation.".to_string() } else { String::new() },
            div { class: "mono code-expr", "{f.expr}" }
            if !f.ports.is_empty() {
                div { class: "code-ports",
                    for p in f.ports.iter() {
                        span { class: "code-port", key: "{p.var}{p.dir}",
                            if p.dir == "out" { "→ " } else { "" }
                            "{p.symbol}"
                            if let Some(q) = &p.quantity { span { class: "code-port-q", " {q}" } }
                        }
                    }
                }
            }
            Table {
                empty: f.goldens.is_empty(),
                empty_message: "No worked examples.".to_string(),
                head: rsx! { tr { th { "Worked example" } th { class: "num", "Expected" } th { class: "num", "Gives" } th { "" } } },
                body: rsx! {
                    for (i, g) in f.goldens.iter().enumerate() {
                        tr { key: "{i}",
                            td { class: "mono", {g.inputs.iter().map(|(k, v)| format!("{k}={}", num(*v))).collect::<Vec<_>>().join("  ")} }
                            td { class: "num", {num(g.expected)} }
                            td { class: "num", {g.got.map(num).unwrap_or_else(|| "error".into())} }
                            td { if g.passes { Badge { text: "ok".to_string(), tone: Tone::Ok } } else { Badge { text: "fails".to_string(), tone: Tone::Bad } } }
                        }
                    }
                },
            }
            if !ok {
                Banner { tone: Tone::Bad, message: "A worked example fails: the encoding or the example is wrong.".to_string() }
            }
        }
    }
}

#[component]
fn LookupPod(
    lookup: LookupView,
    can_check: bool,
    busy: bool,
    note: Signal<String>,
    on_check: EventHandler<(NodeRef, CheckInput)>,
) -> Element {
    let flagged = lookup.rows.iter().filter(|r| r.verify).count();
    let node = lookup.node;
    let version = lookup.version;
    let n_out = lookup.outputs.len();
    rsx! {
        Pod { title: format!("Table: {} → {}", lookup.axes.join(", "), lookup.outputs.join(", ")),
            note: if flagged > 0 { format!("{flagged} rows to check") } else { "Every row checked or not flagged.".to_string() },
            Table {
                head: rsx! {
                    tr {
                        for a in lookup.axes.iter() { th { key: "{a}", "{a}" } }
                        for o in lookup.outputs.iter() { th { class: "num", key: "{o}", "{o}" } }
                        th { "" }
                    }
                },
                body: rsx! {
                    for (i, r) in lookup.rows.iter().enumerate() {
                        RowLine { key: "{i}", index: i as u16, keys: r.keys.clone(), values: r.values.clone(), verify: r.verify,
                            n_out, can_check, busy, note, node, version, on_check }
                    }
                },
            }
            {checks_pod("Checks of this table", &lookup.checks)}
        }
    }
}

#[component]
fn RowLine(
    index: u16,
    keys: Vec<String>,
    values: Vec<Option<f64>>,
    verify: bool,
    n_out: usize,
    can_check: bool,
    busy: bool,
    note: Signal<String>,
    node: NodeRef,
    version: u64,
    on_check: EventHandler<(NodeRef, CheckInput)>,
) -> Element {
    let mut editing = use_signal(|| false);
    let mut text = use_signal(|| cells(&values));
    let parsed = parse_cells(&text(), n_out);
    let confirm = move |_| {
        on_check.call((
            node,
            CheckInput {
                target: CheckTarget::Row { row: index },
                note: note(),
                title: None,
                values: None,
                version: Some(version),
            },
        ))
    };
    let save = move |_| {
        if let Some(v) = parse_cells(&text(), n_out) {
            editing.set(false);
            on_check.call((
                node,
                CheckInput {
                    target: CheckTarget::Row { row: index },
                    note: note(),
                    title: None,
                    values: Some(v),
                    version: Some(version),
                },
            ));
        }
    };
    rsx! {
        tr { class: if verify { "code-row-flagged" } else { "" },
            for (i, k) in keys.iter().enumerate() { td { key: "k{i}", "{k}" } }
            if editing() {
                td { colspan: "{n_out}",
                    ses_ui::EngineerInput { compact: true, class: "mono", text: text(), on_text: move |t: String| text.set(t) }
                    if parsed.is_none() { span { class: "code-hint", " {n_out} numbers, - for blank" } }
                }
            } else {
                for (i, v) in values.iter().enumerate() {
                    td { class: "num", key: "v{i}", {v.map(num).unwrap_or_else(|| "-".into())} }
                }
            }
            td { class: "code-row-actions",
                if verify && !can_check { Badge { text: "?".to_string(), tone: Tone::Warn } }
                if can_check && !editing() {
                    if verify { Button { small: true, primary: true, busy, onclick: confirm, "Matches" } }
                    Button { small: true, ghost: true, onclick: move |_| editing.set(true), "Correct" }
                }
                if can_check && editing() {
                    Button { small: true, primary: true, busy, disabled: parsed.is_none(), onclick: save, "Save" }
                    Button { small: true, ghost: true, onclick: move |_| editing.set(false), "Cancel" }
                }
            }
        }
    }
}

fn checks_pod(title: &str, checks: &[CheckRec]) -> Element {
    if checks.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "code-checks",
            div { class: "code-checks-title", "{title}" }
            Table {
                head: rsx! { tr { th { "When" } th { "Who" } th { "What" } th { "Against" } th { "Change" } } },
                body: rsx! {
                    for (i, c) in checks.iter().enumerate().rev() {
                        tr { key: "{i}",
                            td { {when(c.at)} }
                            td { "{c.by}" }
                            td { "{c.what}" }
                            td { "{c.note}" }
                            td { class: "mono",
                                match (&c.before, &c.after) {
                                    (Some(b), Some(a)) => rsx! { "{b} → {a}" },
                                    _ => rsx! { "confirmed" },
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}
