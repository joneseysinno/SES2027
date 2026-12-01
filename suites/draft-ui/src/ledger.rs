//! The ledger: everything the fields say about the assembly, as tables.
//! Picking a row focuses it in the field view and the sections.

use dioxus::prelude::*;
use ses_ui::{Badge, Button, Commands, EmptyState, Pod, Tone, use_action, use_api};
use suite_draft::client;
use suite_draft::dto::{AssemblyDto, EditPart, SimilarHit, SimilarKind, SimilarQuery};
use suite_draft::geom::V3;
use suite_draft::model::{Assembly, ZoneKind};
use suite_draft::relate::{JointForm, Relations, Severity};

/// What the drafter is looking at.
#[derive(Clone, Debug, PartialEq)]
pub enum Picked {
    None,
    Part(String),
    /// Index into `Relations::contacts`.
    Joint(usize),
    Bore(usize),
    Finding(usize),
    Zone(String),
    Bead(String),
}

impl Picked {
    /// The solids to focus and the contact patch to light up.
    pub fn focus(&self, asm: &Assembly, rel: Option<&Relations>) -> (Vec<String>, Vec<V3>) {
        match self {
            Picked::None => (Vec::new(), Vec::new()),
            Picked::Part(m) => {
                // A part and the welds on it.
                let mut marks = vec![m.clone()];
                if let Some(r) = rel {
                    for b in &r.beads {
                        if b.parts.contains(m) {
                            marks.push(b.bead.clone());
                        }
                    }
                }
                (marks, Vec::new())
            }
            Picked::Bead(m) => {
                let mut marks = vec![m.clone()];
                if let Some(b) = rel.and_then(|r| r.beads.iter().find(|b| b.bead == *m)) {
                    marks.extend(b.parts.iter().cloned());
                }
                (marks, Vec::new())
            }
            Picked::Joint(i) => match rel.and_then(|r| r.contacts.get(*i)) {
                Some(c) => {
                    let mut marks = vec![c.a.clone(), c.b.clone()];
                    marks.extend(c.beads.iter().cloned());
                    (marks, c.patch.clone())
                }
                None => (Vec::new(), Vec::new()),
            },
            Picked::Bore(i) => match rel.and_then(|r| r.bores.get(*i)) {
                Some(b) => (
                    b.layers.iter().map(|l| l.part.clone()).collect(),
                    Vec::new(),
                ),
                None => (Vec::new(), Vec::new()),
            },
            Picked::Finding(i) => match rel.and_then(|r| r.findings.get(*i)) {
                Some(f) => (f.parts.clone(), Vec::new()),
                None => (Vec::new(), Vec::new()),
            },
            Picked::Zone(m) => {
                let mut marks = vec![m.clone()];
                if let Some(z) = rel.and_then(|r| r.zones.iter().find(|z| z.zone == *m)) {
                    marks.extend(z.closest.iter().cloned());
                    marks.extend(z.intruders.iter().cloned());
                }
                let _ = asm;
                (marks, Vec::new())
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Findings,
    Joints,
    Parts,
    Welds,
    Bores,
    Zones,
}

impl Tab {
    const ALL: [Tab; 6] = [
        Tab::Findings,
        Tab::Joints,
        Tab::Parts,
        Tab::Welds,
        Tab::Bores,
        Tab::Zones,
    ];
    fn label(self) -> &'static str {
        match self {
            Tab::Findings => "Findings",
            Tab::Joints => "Joints",
            Tab::Parts => "Parts",
            Tab::Welds => "Welds",
            Tab::Bores => "Bores",
            Tab::Zones => "Zones",
        }
    }
}

pub fn form_label(f: JointForm) -> &'static str {
    match f {
        JointForm::Lap => "Lap",
        JointForm::Tee => "Tee",
        JointForm::Butt => "Butt",
        JointForm::Interference => "Clash",
    }
}

fn severity_badge(s: Severity) -> Element {
    match s {
        Severity::Problem => rsx! { Badge { tone: Tone::Bad, text: "Problem".to_string() } },
        Severity::Warn => rsx! { Badge { tone: Tone::Warn, text: "Check".to_string() } },
        Severity::Info => rsx! { Badge { tone: Tone::Info, text: "Info".to_string() } },
    }
}

#[component]
pub fn Ledger(
    asm: Assembly,
    relations: Relations,
    keys: Vec<String>,
    picked: Signal<Picked>,
) -> Element {
    let mut tab = use_signal(|| Tab::Findings);
    let r = &relations;
    let u = asm.units.clone();
    let count = |t: Tab| match t {
        Tab::Findings => r.findings.len(),
        Tab::Joints => r.contacts.len(),
        Tab::Parts => asm.parts.len(),
        Tab::Welds => r.beads.len(),
        Tab::Bores => r.bores.len(),
        Tab::Zones => r.zones.len(),
    };
    let row = move |p: Picked| if picked() == p { "picked" } else { "" };
    rsx! {
        Pod { title: "Ledger".to_string(),
            note: "Found from the fields, never typed in: change a part and this list changes with it.".to_string(),
            div { class: "chips", style: "margin-bottom: 8px",
                for t in Tab::ALL {
                    button { key: "{t.label()}", class: if tab() == t { "chip active" } else { "chip" },
                        onclick: move |_| tab.set(t), "{t.label()} ({count(t)})" }
                }
            }
            div { class: "draft-ledger",
                match tab() {
                    Tab::Findings => rsx! {
                        if r.findings.is_empty() {
                            EmptyState { message: "Nothing to report.".to_string() }
                        }
                        table {
                            tbody {
                                for (i, f) in r.findings.iter().enumerate() {
                                    tr { key: "f{i}", class: row(Picked::Finding(i)), onclick: move |_| picked.set(Picked::Finding(i)),
                                        td { {severity_badge(f.severity)} }
                                        td { "{f.message}" }
                                    }
                                }
                            }
                        }
                    },
                    Tab::Joints => rsx! {
                        table {
                            thead { tr { th { "Joint" } th { "Form" } th { "Length" } th { "Weld" } } }
                            tbody {
                                for (i, c) in r.contacts.iter().enumerate() {
                                    tr { key: "j{i}", class: row(Picked::Joint(i)), onclick: move |_| picked.set(Picked::Joint(i)),
                                        td { class: "draft-mono", "{keys.get(i).cloned().unwrap_or_default()}" }
                                        td { "{form_label(c.form)}" }
                                        td { "{c.length:.2} {u}" }
                                        td {
                                            if c.beads.is_empty() && c.bores.is_empty() {
                                                span { class: "muted", "none" }
                                            } else if c.beads.is_empty() {
                                                "pinned"
                                            } else {
                                                "{c.beads.join(\", \")}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                    Tab::Parts => rsx! {
                        table {
                            thead { tr { th { "Mark" } th { "Name" } th { "Role" } th { "Material" } } }
                            tbody {
                                for p in asm.parts.iter() {
                                    tr { key: "{p.mark}", class: row(Picked::Part(p.mark.clone())),
                                        onclick: { let m = p.mark.clone(); move |_| picked.set(Picked::Part(m.clone())) },
                                        td { class: "draft-mono", "{p.mark}" }
                                        td { "{p.name}" }
                                        td { "{p.role}" }
                                        td { if p.material.is_empty() { span { class: "muted", "not set" } } else { "{p.material}" } }
                                    }
                                }
                            }
                        }
                    },
                    Tab::Welds => rsx! {
                        table {
                            thead { tr { th { "Weld" } th { "Joins" } th { "Leg" } th { "Length" } } }
                            tbody {
                                for b in r.beads.iter() {
                                    tr { key: "{b.bead}", class: row(Picked::Bead(b.bead.clone())),
                                        onclick: { let m = b.bead.clone(); move |_| picked.set(Picked::Bead(m.clone())) },
                                        td { class: "draft-mono", "{b.bead}" }
                                        td { if b.parts.len() == 2 { "{b.parts.join(\" to \")}" } else { Badge { tone: Tone::Warn, text: format!("{} part(s)", b.parts.len()) } } }
                                        td { "{b.leg:.3} {u}" }
                                        td { "{b.length:.2} {u}" }
                                    }
                                }
                            }
                        }
                    },
                    Tab::Bores => rsx! {
                        table {
                            thead { tr { th { "Bore" } th { "Through" } th { "Ø" } th { "Grip" } } }
                            tbody {
                                for (i, b) in r.bores.iter().enumerate() {
                                    tr { key: "{b.mark}", class: row(Picked::Bore(i)), onclick: move |_| picked.set(Picked::Bore(i)),
                                        td { class: "draft-mono", "{b.mark}" }
                                        td { "{b.layers.iter().map(|l| l.part.as_str()).collect::<Vec<_>>().join(\" + \")}" }
                                        td {
                                            if b.r_max - b.r_min > 0.001 { "{2.0 * b.r_min:.3}–{2.0 * b.r_max:.3}" } else { "{2.0 * b.r_min:.3}" }
                                        }
                                        td { "{b.grip:.3} {u}" }
                                    }
                                }
                            }
                        }
                    },
                    Tab::Zones => rsx! {
                        if r.zones.is_empty() {
                            EmptyState { message: "No zones. A zone is a boundary written as a field: a pin path, a keep-out for a shackle, a weld torch's reach.".to_string() }
                        }
                        table {
                            tbody {
                                for z in r.zones.iter() {
                                    tr { key: "{z.zone}", class: row(Picked::Zone(z.zone.clone())),
                                        onclick: { let m = z.zone.clone(); move |_| picked.set(Picked::Zone(m.clone())) },
                                        td { class: "draft-mono", "{z.zone}" }
                                        td {
                                            "{asm.zones.iter().find(|x| x.mark == z.zone).map(|x| x.name.clone()).unwrap_or_default()}"
                                            div { class: "muted",
                                                "{zone_kind(&asm, &z.zone)} · clearance {z.clearance:.3} {u}"
                                                if let Some(c) = &z.closest { " to {c}" }
                                            }
                                        }
                                        td {
                                            if z.intruders.is_empty() {
                                                Badge { tone: Tone::Ok, text: "Clear".to_string() }
                                            } else {
                                                Badge { tone: Tone::Bad, text: format!("{} inside", z.intruders.join(", ")) }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

fn zone_kind(asm: &Assembly, mark: &str) -> &'static str {
    match asm.zones.iter().find(|z| z.mark == mark).map(|z| z.kind) {
        Some(ZoneKind::KeepOut) => "Keep out",
        Some(ZoneKind::Clear) => "Keep clear",
        Some(ZoneKind::KeepIn) => "Keep in",
        None => "",
    }
}

/// The picked part or joint: what it is, moving it, and finding others
/// like it across every assembly the drafter can see.
#[component]
pub fn PickedDetail(
    asm: AssemblyDto,
    relations: Option<Relations>,
    keys: Vec<String>,
    picked: Signal<Picked>,
    on_asm: EventHandler<AssemblyDto>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let mut similar = use_signal(|| None::<Vec<SimilarHit>>);
    let mut step = use_signal(|| {
        if asm.assembly.units == "mm" {
            3.0
        } else {
            0.125
        }
    });
    let now = picked();
    use_effect(use_reactive!(|now| {
        let _ = now;
        similar.set(None);
    }));
    let id = asm.summary.id;
    let revision = asm.summary.revision;
    let u = asm.assembly.units.clone();
    let steps: &[f64] = if u == "mm" {
        &[1.0, 3.0, 10.0, 25.0]
    } else {
        &[0.0625, 0.125, 0.25, 1.0]
    };

    let (title, lines, query) = match picked() {
        Picked::Part(m) => {
            let p = asm.assembly.part(&m);
            let joints = relations
                .as_ref()
                .map(|r| r.contacts.iter().filter(|c| c.a == m || c.b == m).count())
                .unwrap_or(0);
            let lines = match p {
                Some(p) => vec![
                    format!(
                        "{} · {}",
                        p.name,
                        if p.role.is_empty() {
                            "no role"
                        } else {
                            &p.role
                        }
                    ),
                    format!("{joints} joint(s) found from its field"),
                    if p.source.is_empty() {
                        String::new()
                    } else {
                        format!("From {}", p.source)
                    },
                ],
                None => vec!["That is a weld or zone, not a part.".to_string()],
            };
            let q = p.map(|_| SimilarQuery {
                kind: SimilarKind::Part,
                key: m.clone(),
                k: 8,
            });
            (format!("Part {m}"), lines, q)
        }
        Picked::Joint(i) => match relations.as_ref().and_then(|r| r.contacts.get(i)) {
            Some(c) => {
                let key = keys.get(i).cloned().unwrap_or_default();
                let lines = vec![
                    format!(
                        "{} joint, {:.2} × {:.2} {u}, about {:.1} sq {u}",
                        form_label(c.form),
                        c.length,
                        c.width,
                        c.area
                    ),
                    if c.form == JointForm::Tee {
                        format!("{} runs through; {} is the stem", c.a, c.b)
                    } else {
                        String::new()
                    },
                    if c.beads.is_empty() {
                        "No weld found on this joint".to_string()
                    } else {
                        format!("Welds {} ({:.1} {u})", c.beads.join(", "), c.weld_length)
                    },
                    if c.overlap > 0.0 {
                        format!("Overlap {:.3} {u}", c.overlap)
                    } else {
                        String::new()
                    },
                ];
                (
                    format!("Joint {key}"),
                    lines,
                    Some(SimilarQuery {
                        kind: SimilarKind::Joint,
                        key,
                        k: 8,
                    }),
                )
            }
            None => ("Joint".to_string(), vec![], None),
        },
        other => {
            let (marks, _) = other.focus(&asm.assembly, relations.as_ref());
            ("Picked".to_string(), vec![marks.join(", ")], None)
        }
    };
    let part_mark = match picked() {
        Picked::Part(m) if asm.assembly.part(&m).is_some() => Some(m),
        _ => None,
    };

    let nudge = {
        let api = api.clone();
        move |mark: String, by: V3| {
            let api = api.clone();
            action.run(async move {
                let a = client::move_part(&api, id, &mark, revision, by).await?;
                on_asm.call(a);
                Ok(())
            });
        }
    };
    let find = {
        let api = api.clone();
        move |q: SimilarQuery| {
            let api = api.clone();
            action.run(async move {
                similar.set(Some(client::similar(&api, id, &q).await?));
                Ok(())
            });
        }
    };

    rsx! {
        Pod { title, commands: rsx! { Button { small: true, ghost: true, onclick: move |_| picked.set(Picked::None), "Close" } },
            {action.error()}
            for (i, l) in lines.iter().filter(|l| !l.is_empty()).enumerate() {
                div { key: "l{i}", "{l}" }
            }
            if let (Some(mark), true) = (part_mark.clone(), asm.can_edit) {
                div { style: "margin-top: 10px",
                    div { class: "muted", style: "margin-bottom: 4px", "Move {mark} (its welds stay put, so the ledger shows what the move breaks)" }
                    div { class: "draft-nudge",
                        select { value: "{step()}",
                            onchange: move |e| { if let Ok(v) = e.value().parse() { step.set(v) } },
                            for s in steps.iter() {
                                option { key: "{s}", value: "{s}", "{s} {u}" }
                            }
                        }
                        for (axis, label) in [(0usize, "X"), (1, "Y"), (2, "Z")] {
                            for sign in [-1.0f64, 1.0] {
                                Button { key: "{label}{sign}", small: true, busy: action.busy(),
                                    onclick: {
                                        let nudge = nudge.clone();
                                        let mark = mark.clone();
                                        move |_| {
                                            let mut by = [0.0; 3];
                                            by[axis] = sign * step();
                                            nudge(mark.clone(), by);
                                        }
                                    },
                                    if sign < 0.0 { "{label}−" } else { "{label}+" }
                                }
                            }
                        }
                    }
                }
            }
            if let (Some(mark), true) = (part_mark.clone(), asm.can_edit) {
                PartWords { asm: asm.clone(), mark, on_asm }
            }
            if let Some(q) = query {
                Commands {
                    Button { small: true, busy: action.busy(), onclick: { let find = find.clone(); move |_| find(q.clone()) },
                        "Find similar"
                    }
                }
            }
            if let Some(hits) = similar() {
                if hits.is_empty() {
                    EmptyState { message: "Nothing similar yet.".to_string() }
                } else {
                    div { class: "draft-hint", "Nearest by shape fingerprint (1.000 is identical), across every assembly you can see:" }
                    table { style: "width: 100%; font-size: 13px",
                        tbody {
                            for h in hits.iter() {
                                tr { key: "{h.assembly}{h.key}",
                                    td { class: "draft-mono", "{h.key}" }
                                    td { if h.assembly == id { span { class: "muted", "this assembly" } } else { "{h.assembly_name}" } }
                                    td { "{h.score:.3}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Name, role and material: words that seed AI retrieval ("other cheek
/// plates") and the cut list.
#[component]
fn PartWords(asm: AssemblyDto, mark: String, on_asm: EventHandler<AssemblyDto>) -> Element {
    let api = use_api();
    let action = use_action();
    let part = asm.assembly.part(&mark).cloned();
    let Some(part) = part else { return rsx! {} };
    let mut role = use_signal(|| part.role.clone());
    let mut material = use_signal(|| part.material.clone());
    // Show the stored words again when another part is picked or saved.
    let stored = (
        mark.clone(),
        asm.summary.revision,
        part.role.clone(),
        part.material.clone(),
    );
    use_effect(use_reactive!(|stored| {
        role.set(stored.2.clone());
        material.set(stored.3.clone());
    }));
    let changed = role() != part.role || material() != part.material;
    let id = asm.summary.id;
    let revision = asm.summary.revision;
    rsx! {
        div { style: "display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin-top: 10px",
            label { class: "muted", "Role"
                input { value: "{role}", oninput: move |e| role.set(e.value()) }
            }
            label { class: "muted", "Material"
                input { value: "{material}", placeholder: "e.g. A572 Gr 50", oninput: move |e| material.set(e.value()) }
            }
        }
        if changed {
            {action.error()}
            Commands {
                Button { small: true, primary: true, busy: action.busy(),
                    onclick: move |_| {
                        let api = api.clone();
                        let mark = mark.clone();
                        action.run(async move {
                            let a = client::edit_part(&api, id, &mark, &EditPart {
                                revision,
                                role: Some(role()),
                                material: Some(material()),
                                ..Default::default()
                            }).await?;
                            on_asm.call(a);
                            Ok(())
                        });
                    },
                    "Save"
                }
            }
        }
    }
}
