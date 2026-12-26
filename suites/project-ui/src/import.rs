//! Bulk import of contacts from Excel, CSV, or rows pasted from a sheet.
//!
//! Three steps on one page:
//! 1. Choose a file (or drop one, or paste rows).
//! 2. Match its columns to contact fields. The app guesses from the column
//!    titles; every guess can be changed, and sample values show what each
//!    column holds.
//! 3. Check: the server runs the import as a dry run and reports, row by row,
//!    what would be added, updated, skipped as a duplicate, or rejected, and
//!    what it tidied. Only then does "Import" save anything.

use std::collections::BTreeSet;

use dioxus::html::HasFileData;
use dioxus::prelude::*;
use ses_ui::{
    Badge, Banner, Button, Commands, EngineerInput, Field, Fields, Page, Pod, Stat, Stats, Table,
    Tone, files, use_action, use_api, use_principal,
};

use crate::contacts::can_edit_contacts;
use crate::sheet::{self, Mapping, Sheet};
use suite_project::client;
use suite_project::contacts::{ContactField, ContactFields, guess_mapping};
use suite_project::dto::*;

/// Rows drawn in the preview table; the counts above it cover every row.
const PREVIEW_LIMIT: usize = 300;

#[derive(Clone, PartialEq)]
struct Loaded {
    file_name: String,
    sheets: Vec<Sheet>,
}

/// Which preview rows to show.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    New,
    Changes,
    Duplicates,
    Tidied,
    Problems,
}

impl Filter {
    const ALL: [Filter; 6] = [
        Filter::All,
        Filter::New,
        Filter::Changes,
        Filter::Duplicates,
        Filter::Tidied,
        Filter::Problems,
    ];

    fn label(self) -> &'static str {
        match self {
            Filter::All => "All rows",
            Filter::New => "New",
            Filter::Changes => "Updates",
            Filter::Duplicates => "Duplicates",
            Filter::Tidied => "Tidied",
            Filter::Problems => "Problems",
        }
    }

    fn keeps(self, row: &ImportRow) -> bool {
        match self {
            Filter::All => true,
            Filter::New => row.outcome == RowOutcome::Created,
            Filter::Changes => row.outcome == RowOutcome::Updated,
            Filter::Duplicates => row.reason.is_some(),
            Filter::Tidied => row.outcome != RowOutcome::Invalid && !row.notes.is_empty(),
            Filter::Problems => row.outcome == RowOutcome::Invalid,
        }
    }
}

fn outcome_tone(o: RowOutcome) -> Tone {
    match o {
        RowOutcome::Created => Tone::Ok,
        RowOutcome::Updated => Tone::Info,
        RowOutcome::Unchanged | RowOutcome::Skipped => Tone::Neutral,
        RowOutcome::Invalid => Tone::Bad,
    }
}

/// The sheet whose header row matches the most contact fields.
fn best_sheet(sheets: &[Sheet]) -> usize {
    sheets
        .iter()
        .enumerate()
        .max_by_key(|(_, s)| {
            let h = sheet::header_row(&s.rows);
            let mapped = s
                .rows
                .get(h)
                .map(|r| guess_mapping(r).iter().filter(|(_, c)| c.is_some()).count())
                .unwrap_or(0);
            (mapped, s.rows.len())
        })
        .map(|(i, _)| i)
        .unwrap_or(0)
}

#[component]
pub fn ImportContactsPage() -> Element {
    let me = use_principal();
    let api = use_api();
    let nav = navigator();
    let action = use_action();

    let mut loaded = use_signal(|| None::<Loaded>);
    let mut sheet_ix = use_signal(|| 0usize);
    let mut header = use_signal(|| 0usize);
    let mut mapping = use_signal(Mapping::new);
    let mut paste = use_signal(String::new);
    let mut policy = use_signal(DuplicatePolicy::default);
    let mut preview = use_signal(|| None::<ImportReport>);
    let mut done = use_signal(|| None::<ImportReport>);
    let mut filter = use_signal(|| Filter::All);
    let mut dragging = use_signal(|| false);
    // Rows the person marked "different contact" in the preview.
    let mut separate = use_signal(BTreeSet::<usize>::new);

    // Pick a sheet: find its header row and guess the columns.
    let mut choose_sheet = move |ix: usize| {
        let rows = loaded
            .peek()
            .as_ref()
            .and_then(|l| l.sheets.get(ix))
            .map(|s| s.rows.clone())
            .unwrap_or_default();
        let h = sheet::header_row(&rows);
        sheet_ix.set(ix);
        header.set(h);
        mapping.set(guess_mapping(&rows.get(h).cloned().unwrap_or_default()));
        preview.set(None);
        done.set(None);
        separate.set(BTreeSet::new());
    };

    let mut take = move |file_name: String, sheets: Vec<Sheet>| {
        let ix = best_sheet(&sheets);
        loaded.set(Some(Loaded { file_name, sheets }));
        choose_sheet(ix);
    };

    let read_files = move |list: Vec<dioxus::html::FileData>| {
        let Some(file) = list.into_iter().next() else {
            return;
        };
        action.run(async move {
            let name = file.name();
            let bytes = file.read_bytes().await.map_err(|e| ses_ui::ApiError {
                status: 0,
                message: format!("Could not read {name}: {e}"),
            })?;
            let sheets = sheet::read_file(&name, &bytes)
                .map_err(|message| ses_ui::ApiError { status: 0, message })?;
            take(name, sheets);
            Ok(())
        });
    };

    // The rows as they will be sent, with each row's line in the sheet.
    let rows_now = move || -> Vec<(usize, ContactFields)> {
        let l = loaded.read();
        let Some(s) = l.as_ref().and_then(|l| l.sheets.get(sheet_ix())) else {
            return Vec::new();
        };
        sheet::rows_to_contacts(&s.rows, header(), &mapping())
    };

    let run = move |dry_run: bool| {
        let api = api.clone();
        let rows: Vec<ContactFields> = rows_now().into_iter().map(|(_, c)| c).collect();
        if rows.is_empty() {
            return action
                .fail("There are no rows to import. Check the header row and the Name column.");
        }
        if !mapping()
            .iter()
            .any(|(f, c)| *f == ContactField::Name && c.is_some())
            && !mapping()
                .iter()
                .any(|(f, c)| *f == ContactField::ContactPerson && c.is_some())
        {
            return action.fail("Pick the column that holds each contact's name.");
        }
        let body = ImportContacts {
            rows,
            on_duplicate: policy(),
            keep_separate: separate().into_iter().collect(),
            dry_run,
        };
        action.run(async move {
            let report = client::import_clients(&api, &body).await?;
            if dry_run {
                preview.set(Some(report));
            } else {
                preview.set(None);
                done.set(Some(report));
            }
            Ok(())
        });
    };
    let check = {
        let run = run.clone();
        move |_| run(true)
    };
    let toggle_separate = {
        let run = run.clone();
        move |index: usize| {
            let mut set = separate.write();
            if !set.remove(&index) {
                set.insert(index);
            }
            drop(set);
            run(true);
        }
    };
    let commit = move |_| run(false);

    let state = loaded();
    let lines: Vec<usize> = rows_now().into_iter().map(|(line, _)| line).collect();

    rsx! {
        Page {
            title: "Import contacts",
            subtitle: "From an Excel workbook, a CSV file, or rows copied out of a spreadsheet".to_string(),
            commands: rsx! {
                Commands {
                    Button { icon: "template",
                        onclick: move |_| {
                            let template = sheet::contacts_csv(std::iter::empty());
                            if let Err(e) = files::save_and_open("SES Contacts", "contacts-template.csv", template.as_bytes()) {
                                action.fail(e);
                            }
                        },
                        "Blank template"
                    }
                    Button { icon: "back", onclick: move |_| { nav.push("/contacts"); }, "Back to contacts" }
                }
            },
            notices: rsx! { {action.error()} },
            ses_ui::RequireRole {
                allowed: can_edit_contacts(&me),
                message: "Only engineers, accounting and billing can import contacts.",

                if let Some(report) = done() {
                    Pod { title: "Import finished",
                        Banner { tone: Tone::Ok,
                            message: format!(
                                "Added {} new contact(s), updated {}, left {} duplicate(s) alone. {} row(s) had problems and were not imported.",
                                report.created, report.updated, report.skipped + report.unchanged, report.invalid
                            )
                        }
                        Commands {
                            Button { primary: true, onclick: move |_| { nav.push("/contacts"); }, "See contacts" }
                            Button { onclick: move |_| { loaded.set(None); done.set(None); paste.set(String::new()); },
                                "Import another file"
                            }
                        }
                    }
                } else {
                    // ---- Step 1: source -------------------------------------
                    Pod { title: "1. Choose your contact list",
                        note: "Excel (.xlsx, .xlsm, .xls), OpenDocument (.ods) or CSV. The first sheet that looks like a contact list is picked for you.".to_string(),
                        div {
                            class: if dragging() { "dropzone over" } else { "dropzone" },
                            ondragover: move |e| { e.prevent_default(); dragging.set(true); },
                            ondragleave: move |_| dragging.set(false),
                            ondrop: move |e| {
                                e.prevent_default();
                                dragging.set(false);
                                read_files(e.files());
                            },
                            div { class: "dropzone-title", "Drop a spreadsheet here, or" }
                            input { r#type: "file",
                                accept: ".xlsx,.xlsm,.xls,.xlsb,.ods,.csv,.tsv,.txt",
                                onchange: move |e| read_files(e.files()) }
                            if let Some(l) = &state {
                                div { class: "muted", style: "margin-top:8px",
                                    "Loaded {l.file_name}: {l.sheets.len()} sheet(s)"
                                }
                            }
                        }
                        details { class: "paste",
                            summary { "…or paste rows copied from Excel or Google Sheets" }
                            EngineerInput { compact: true, multiline: true, class: "paste-box", text: paste(),
                                placeholder: "Copy the header row and the rows under it, then paste here.",
                                on_text: move |t: String| paste.set(t) }
                            Commands {
                                Button { small: true, disabled: paste().trim().is_empty(),
                                    onclick: move |_| {
                                        let rows = sheet::read_delimited(&paste());
                                        take("Pasted rows".to_string(), vec![Sheet { name: "Pasted".into(), rows }]);
                                    },
                                    "Use pasted rows"
                                }
                            }
                        }
                    }

                    if let Some(l) = &state {
                        // ---- Step 2: mapping ---------------------------------
                        MappingPod {
                            loaded: l.clone(),
                            sheet_ix: sheet_ix(),
                            header: header(),
                            mapping,
                            row_count: lines.len(),
                            on_sheet: choose_sheet,
                            on_header: move |h: usize| {
                                header.set(h);
                                let rows = loaded.peek().as_ref()
                                    .and_then(|l| l.sheets.get(sheet_ix()))
                                    .and_then(|s| s.rows.get(h).cloned())
                                    .unwrap_or_default();
                                mapping.set(guess_mapping(&rows));
                                preview.set(None);
                                separate.set(BTreeSet::new());
                            },
                            on_change: move |_| { preview.set(None); separate.set(BTreeSet::new()); },
                        }

                        // ---- Step 3: check and import -----------------------
                        Pod { title: "3. Check, then import",
                            note: "Checking saves nothing. It shows what each row will do, and what was tidied on the way (phone format, emails in the wrong column, codes in capitals).".to_string(),
                            Fields {
                                Field { label: "When a row matches a contact you already have",
                                    select { value: "{policy().id()}",
                                        onchange: move |e| { policy.set(DuplicatePolicy::from_id(&e.value())); preview.set(None); },
                                        for p in DuplicatePolicy::ALL {
                                            option { key: "{p.id()}", value: "{p.id()}", selected: p == policy(), "{p.label()}" }
                                        }
                                    }
                                }
                            }
                            div { class: "muted", style: "margin-bottom:10px",
                                "A row matches when it has the same email, or the same name with the same (or no) contact person. "
                                "Rows that repeat inside the file are folded into one contact."
                            }
                            Commands {
                                Button { busy: action.busy(), onclick: check, "Check {lines.len()} row(s)" }
                                if let Some(r) = preview() {
                                    Button { primary: true, busy: action.busy(),
                                        disabled: r.created + r.updated == 0,
                                        onclick: commit,
                                        "Import {r.created} new, update {r.updated}"
                                    }
                                }
                            }
                            if let Some(r) = preview() {
                                div { style: "height:12px" }
                                Stats {
                                    Stat { label: "New", value: r.created.to_string() }
                                    Stat { label: "Updates", value: r.updated.to_string() }
                                    Stat { label: "Duplicates", value: (r.skipped + r.unchanged).to_string() }
                                    Stat { label: "Problems", value: r.invalid.to_string() }
                                }
                                div { class: "chips", style: "margin:8px 0",
                                    for f in Filter::ALL {
                                        button { key: "{f.label()}",
                                            class: if filter() == f { "chip active" } else { "chip" },
                                            onclick: move |_| filter.set(f),
                                            "{f.label()}"
                                        }
                                    }
                                }
                                div { class: "table-scroll",
                                    PreviewTable {
                                        report: r.clone(),
                                        lines: lines.clone(),
                                        filter: filter(),
                                        separate: separate(),
                                        on_toggle: toggle_separate,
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

#[component]
fn MappingPod(
    loaded: Loaded,
    sheet_ix: usize,
    header: usize,
    mapping: Signal<Mapping>,
    row_count: usize,
    on_sheet: EventHandler<usize>,
    on_header: EventHandler<usize>,
    on_change: EventHandler<()>,
) -> Element {
    let mut mapping = mapping;
    let Some(sheet) = loaded.sheets.get(sheet_ix) else {
        return rsx! {};
    };
    let titles = sheet::headers(&sheet.rows, header);
    let header_choices: Vec<(usize, String)> = sheet
        .rows
        .iter()
        .enumerate()
        .take(15)
        .map(|(i, r)| {
            let preview: Vec<&str> = r
                .iter()
                .filter(|c| !c.is_empty())
                .take(4)
                .map(String::as_str)
                .collect();
            (i, format!("Row {}: {}", i + 1, preview.join(" · ")))
        })
        .collect();
    let used: Vec<usize> = mapping().iter().filter_map(|(_, c)| *c).collect();
    let unused: Vec<String> = titles
        .iter()
        .enumerate()
        .filter(|(i, _)| !used.contains(i))
        .filter(|(i, _)| !sheet::samples(&sheet.rows, header, *i, 1).is_empty())
        .map(|(_, t)| t.clone())
        .collect();

    rsx! {
        Pod { title: "2. Match the columns",
            note: format!("{row_count} row(s) with data under the header. Columns were matched by their titles; change any that are wrong."),
            Fields {
                if loaded.sheets.len() > 1 {
                    Field { label: "Sheet",
                        select { value: "{sheet_ix}",
                            onchange: move |e| {
                                if let Ok(ix) = e.value().parse::<usize>() {
                                    on_sheet.call(ix);
                                }
                            },
                            for (i, s) in loaded.sheets.iter().enumerate() {
                                option { key: "{i}", value: "{i}", selected: i == sheet_ix, "{s.name} ({s.rows.len()} rows)" }
                            }
                        }
                    }
                }
                Field { label: "Column titles are in",
                    select { value: "{header}",
                        onchange: move |e| {
                            if let Ok(h) = e.value().parse::<usize>() {
                                on_header.call(h);
                            }
                        },
                        for (i, label) in header_choices {
                            option { key: "{i}", value: "{i}", selected: i == header, "{label}" }
                        }
                    }
                }
            }
            table { class: "mapping",
                thead { tr { th { "Contact field" } th { "Comes from column" } th { "Examples" } } }
                tbody {
                    for (pos, (field, col)) in mapping().into_iter().enumerate() {
                        tr { key: "{pos}",
                            td {
                                "{field.label()}"
                                if field == ContactField::Name { span { class: "muted", " (required)" } }
                            }
                            td {
                                select {
                                    value: col.map(|c| c.to_string()).unwrap_or_default(),
                                    onchange: move |e| {
                                        let pick = e.value().parse::<usize>().ok();
                                        let mut m = mapping.write();
                                        // A column feeds one field: take it from any other.
                                        if let Some(p) = pick {
                                            for slot in m.iter_mut() {
                                                if slot.1 == Some(p) { slot.1 = None; }
                                            }
                                        }
                                        m[pos].1 = pick;
                                        drop(m);
                                        on_change.call(());
                                    },
                                    option { value: "", selected: col.is_none(), "— not imported —" }
                                    for (i, t) in titles.iter().enumerate() {
                                        option { key: "{i}", value: "{i}", selected: col == Some(i),
                                            "{sheet::column_letter(i)}: {t}"
                                        }
                                    }
                                }
                            }
                            td { class: "muted",
                                if let Some(c) = col {
                                    "{sheet::samples(&sheet.rows, header, c, 3).join(\" · \")}"
                                }
                            }
                        }
                    }
                }
            }
            if !unused.is_empty() {
                div { class: "muted", style: "margin-top:8px",
                    "Not imported: {unused.join(\", \")}. Map one to Notes if you want to keep it."
                }
            }
        }
    }
}

#[component]
fn PreviewTable(
    report: ImportReport,
    lines: Vec<usize>,
    filter: Filter,
    separate: BTreeSet<usize>,
    on_toggle: EventHandler<usize>,
) -> Element {
    let line = |index: usize| lines.get(index).copied().unwrap_or(index + 1);
    let shown: Vec<&ImportRow> = report.rows.iter().filter(|r| filter.keeps(r)).collect();
    let total = shown.len();
    rsx! {
        Table {
            empty: shown.is_empty(),
            empty_message: "No rows in this group.".to_string(),
            head: rsx! {
                tr {
                    th { "Row" } th { "Result" } th { "Name" } th { "Contact" } th { "Code" }
                    th { "Email" } th { "Phone" } th { "City" } th { "Notes" }
                }
            },
            body: rsx! {
                for r in shown.iter().take(PREVIEW_LIMIT) {
                    tr { key: "{r.index}",
                        td { class: "num", "{line(r.index)}" }
                        td { Badge { text: r.outcome.label(report.dry_run), tone: outcome_tone(r.outcome) } }
                        td { "{r.contact.name}" }
                        td { "{r.contact.contact_person}" }
                        td { class: "mono", "{r.contact.code}" }
                        td { "{r.contact.email}" }
                        td { class: "nowrap", "{crate::contacts::phone_of(&r.contact)}" }
                        td { "{crate::contacts::place_of(&r.contact)}" }
                        td { class: "import-notes",
                            if let (Some(name), Some(reason)) = (&r.matched_name, r.reason) {
                                div {
                                    match r.matched_row {
                                        Some(other) => rsx! { "Repeats row {line(other)}, {name} ({reason.label()}) " },
                                        None => rsx! { "Matches {name} ({reason.label()}) " },
                                    }
                                    Button { small: true, ghost: true,
                                        onclick: { let i = r.index; move |_| on_toggle.call(i) },
                                        "Different contact"
                                    }
                                }
                            }
                            if separate.contains(&r.index) {
                                div { "Kept separate. "
                                    Button { small: true, ghost: true,
                                        onclick: { let i = r.index; move |_| on_toggle.call(i) },
                                        "Undo"
                                    }
                                }
                            }
                            for n in r.notes.iter() {
                                div { "{n}" }
                            }
                        }
                    }
                }
            },
            total: if total > PREVIEW_LIMIT {
                Some(format!("Showing the first {PREVIEW_LIMIT} of {total} rows"))
            } else {
                None
            },
        }
    }
}
