//! What a workflow may wait for from calculations (ADR 0133), and what a
//! reviewer reads of them (ADR 0141).

use serde_json::Value;
use ses_calc::schema::Kind;
use ses_calc::{Governing, Schema};
use ses_ports::{GraphExt, NodeRef, Piece, Proof, SesError, SesResult, SignalDecl, SignalSource, SignalState, spaces};

use super::{CalcStore, Currents, Rec, record};
use crate::dto::CalcNodeDto;
use crate::kinds;

const ISSUED: &str = "analysis.issued";
const PASSES: &str = "analysis.passes";

impl CalcStore {
    /// The project's calcs whose title or method contains every word of
    /// `detail`.
    fn calcs_like(&self, project: NodeRef, detail: &str) -> SesResult<Vec<CalcNodeDto>> {
        let words: Vec<String> = detail.split_whitespace().map(str::to_lowercase).collect();
        let mut currents = Currents::new();
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::ABOUT))? {
            let Some(id) = edge.role("run") else { continue };
            let Some(rec) = record::read(self.graph.as_ref(), id, kinds::INPUT)? else { continue };
            let calc = self.dto(id, project, &rec, &mut currents)?;
            let hay = format!("{} {}", calc.title, calc.method_name).to_lowercase();
            if words.iter().all(|w| hay.contains(w)) {
                out.push(calc);
            }
        }
        out.sort_by(|a, b| a.title.cmp(&b.title).then(a.id.cmp(&b.id)));
        Ok(out)
    }
}

impl SignalSource for CalcStore {
    fn signals(&self) -> Vec<SignalDecl> {
        let hint = "name contains";
        vec![
            SignalDecl::new(ISSUED, "Analysis", "every calculation is issued").detail(hint).items().stamped(),
            SignalDecl::new(PASSES, "Analysis", "every calculation passes").detail(hint).items(),
        ]
    }

    /// A calc whose inputs moved on since counts for neither. No calc at all
    /// proves nothing.
    fn read(&self, project: NodeRef, signal: &str, detail: &str) -> SesResult<SignalState> {
        let (good, word): (fn(&CalcNodeDto) -> bool, &str) = match signal {
            ISSUED => (|c| c.issued_at.is_some() && !c.stale, "issued"),
            PASSES => (|c| c.passes == Some(true) && !c.stale, "pass"),
            _ => return Err(SesError::Invalid(format!("Analysis does not answer \"{signal}\""))),
        };
        let all = self.calcs_like(project, detail)?;
        let proof: Vec<Proof> = all
            .iter()
            .filter(|c| good(c))
            .map(|c| Proof { node: c.id, version: c.revision, title: c.title.clone() })
            .collect();
        Ok(SignalState {
            met: !all.is_empty() && proof.len() == all.len(),
            says: match all.len() {
                0 => "no such calculation yet".into(),
                n => format!("{} of {n} {word}", proof.len()),
            },
            proof,
        })
    }

    fn title(&self, node: NodeRef) -> SesResult<Option<String>> {
        if node.space != spaces::ANALYSIS_RUN.id {
            return Ok(None);
        }
        // A saved revision is a calc's too, so ask for the project it is on.
        if self.graph.follow(&node, kinds::ABOUT, "project")?.is_none() {
            return Ok(None);
        }
        Ok(record::read(self.graph.as_ref(), node, kinds::INPUT)?.map(|r| r.title))
    }

    fn pieces(&self, project: NodeRef) -> SesResult<Vec<Piece>> {
        Ok(self.calcs_like(project, "")?.iter().map(piece).collect())
    }

    fn changes(&self, node: NodeRef, version: u64) -> SesResult<Option<Vec<String>>> {
        if node.space != spaces::ANALYSIS_RUN.id {
            return Ok(None);
        }
        let (Some(was), Some(now)) = (
            record::at_version(self.graph.as_ref(), node, version)?,
            record::read(self.graph.as_ref(), node, kinds::INPUT)?,
        ) else {
            return Ok(Some(Vec::new()));
        };
        let schema = self.registry.find(&now.calculator).ok().and_then(|m| m.schema());
        Ok(Some(told(&was, &now, schema.as_ref())))
    }
}

/// The check closest to its limit, or furthest past it.
fn worst(list: &[Governing]) -> Option<&Governing> {
    list.iter().filter(|g| g.ratio.is_finite()).max_by(|a, b| a.ratio.total_cmp(&b.ratio))
}

fn percent(ratio: f64) -> String {
    format!("{:.0}%", ratio * 100.0)
}

fn piece(c: &CalcNodeDto) -> Piece {
    let mut says = vec![if c.issued_at.is_some() { "issued".to_string() } else { "not issued".into() }];
    if c.stale {
        says.push("its inputs changed since it was run".into());
    }
    if c.passes == Some(false) {
        says.push("does not pass".into());
    }
    let worst = worst(&c.governing);
    if let Some(g) = worst {
        says.push(format!("{} at {}", g.label, percent(g.ratio)));
    }
    Piece {
        node: c.id,
        version: c.revision,
        group: "Calculations".into(),
        title: c.title.clone(),
        says: says.join(", "),
        worry: c.stale || c.passes == Some(false) || c.issued_at.is_none(),
        ratio: worst.map(|g| g.ratio),
        open: format!("engineering/runs/{}", c.id),
    }
}

/// Most lines one calculation's changes take on a page.
const MOST_LINES: usize = 12;

/// What moved between two saves: inputs by the names on the sheet, then the
/// checks they moved, then whether it was issued.
fn told(was: &Rec, now: &Rec, schema: Option<&Schema>) -> Vec<String> {
    let mut out = Vec::new();
    if was.title != now.title {
        out.push(format!("Renamed from \"{}\"", was.title));
    }
    let mut named = false;
    if was.input != now.input {
        for s in schema.map(|s| s.inputs.as_slice()).unwrap_or_default() {
            let (a, b) = (was.input.pointer(&s.path), now.input.pointer(&s.path));
            if a == b {
                continue;
            }
            named = true;
            input_changes(&s.label, a, b, &s.kind, &mut out);
        }
        if !named {
            out.push("Its inputs changed".into());
        }
    }
    if was.stored_version() != now.stored_version() {
        out.push(format!("Worked with version {} of the calculator, was {}", now.stored_version(), was.stored_version()));
    }
    let mut labels: Vec<&str> = Vec::new();
    for g in was.governing.iter().chain(&now.governing) {
        if !labels.contains(&g.label.as_str()) {
            labels.push(&g.label);
        }
    }
    let of = |list: &[Governing], label: &str| {
        let same: Vec<Governing> = list.iter().filter(|g| g.label == label).cloned().collect();
        worst(&same).map(|g| percent(g.ratio)).unwrap_or_else(|| "none".into())
    };
    for label in labels {
        let (a, b) = (of(&was.governing, label), of(&now.governing, label));
        if a != b {
            out.push(format!("{label}: {a}, now {b}"));
        }
    }
    match (was.passes, now.passes) {
        (Some(true), Some(false)) => out.push("It passed, and no longer does".into()),
        (Some(false), Some(true)) => out.push("It did not pass, and now does".into()),
        _ => {}
    }
    match (was.issued_at.is_some(), now.issued_at.is_some()) {
        (false, true) => out.push("Issued".into()),
        (true, false) => out.push("Reopened: it is no longer issued".into()),
        _ => {}
    }
    if out.is_empty() {
        out.push("Saved again with the same inputs and results".into());
    }
    if out.len() > MOST_LINES {
        let more = out.len() - (MOST_LINES - 1);
        out.truncate(MOST_LINES - 1);
        out.push(format!("and {more} more changes"));
    }
    out
}

/// One changed input. A table is told cell by cell while its rows still line
/// up, else by how many it has.
fn input_changes(label: &str, a: Option<&Value>, b: Option<&Value>, kind: &Kind, out: &mut Vec<String>) {
    if let Kind::Table { columns, .. } = kind {
        let rows = |v: Option<&Value>| v.and_then(Value::as_array).cloned().unwrap_or_default();
        let (a, b) = (rows(a), rows(b));
        if a.len() != b.len() {
            let count = |n: usize| if n == 1 { "1 row".to_string() } else { format!("{n} rows") };
            out.push(format!("{label}: {}, now {}", count(a.len()), count(b.len())));
            return;
        }
        let before = out.len();
        for (i, (a, b)) in a.iter().zip(&b).enumerate() {
            for c in columns {
                let (a, b) = (a.pointer(&c.path), b.pointer(&c.path));
                if a != b {
                    input_changes(&format!("{label}, row {}, {}", i + 1, c.label), a, b, &c.kind, out);
                }
            }
        }
        if out.len() == before {
            out.push(format!("{label} changed"));
        }
        return;
    }
    out.push(match (shown(a, kind), shown(b, kind)) {
        (Some(a), Some(b)) => format!("{label}: {a}, now {b}"),
        _ => format!("{label} changed"),
    });
}

/// An input's value as the sheet shows it. `None` for a table.
fn shown(v: Option<&Value>, kind: &Kind) -> Option<String> {
    let blank = || Some("blank".to_string());
    match (kind, v) {
        (Kind::Table { .. }, _) => None,
        (_, None | Some(Value::Null)) => blank(),
        (Kind::Number { unit, .. }, Some(v)) => {
            let n = v.as_f64()?;
            let n = format!("{n:.3}");
            let n = n.trim_end_matches('0').trim_end_matches('.');
            Some(if unit.is_empty() { n.to_string() } else { format!("{n} {unit}") })
        }
        (Kind::Choice { options }, Some(v)) => Some(
            options
                .iter()
                .find(|o| Value::from(o.value.clone()) == *v)
                .map(|o| o.label.clone())
                .unwrap_or_else(|| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())),
        ),
        (Kind::Toggle, Some(v)) => Some(if v.as_bool()? { "yes" } else { "no" }.into()),
        (Kind::Text { .. }, Some(v)) => match v.as_str()? {
            "" => blank(),
            s if s.chars().count() > 60 => None,
            s => Some(format!("\"{s}\"")),
        },
    }
}
