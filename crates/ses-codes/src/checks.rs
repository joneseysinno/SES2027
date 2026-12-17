//! Checks of the code library against printed copies (the verify screen).
//!
//! A check is a record in space 23 (`CODE_CHECK`) tied to the library item
//! it covers and to the person who made it by one `code.checks` hyperedge
//! (`check`, `item`, `by`). Recording a check also edits the item itself,
//! as a new revision of the same node: the `?` comes off, and a correction
//! (a title, a table row's values) replaces the old text. The ledger keeps
//! the revision before it, and the check keeps the before and after.
//!
//! A checked item belongs to the office from then on: a later release
//! import leaves it as it is ([`crate::document::seed_catalog`]).

use std::collections::HashSet;

use minicbor::{Decode, Encode};
use serde::{Deserialize, Serialize};
use ses_ports::{Endpoint, Graph, GraphError, GraphExt, GraphResult, NewEdge, NodeRef, Op};

use crate::registry::kinds;
use crate::store::LibRec;

/// Where check records live.
pub const CODE_CHECK: ses_ports::SpaceDecl = ses_ports::spaces::CODE_CHECK;

/// What a check covers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Target {
    /// A provision's number and title.
    Title,
    /// A provision's "what changed from the last edition" line.
    Change,
    /// One row of a table (the item is the table's lookup node).
    Row { row: u16 },
}

/// A check as asked for: what, a note (the copy it was checked against),
/// and an optional correction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckInput {
    pub target: Target,
    #[serde(default)]
    pub note: String,
    /// New title (a [`Target::Title`] check that corrects it).
    #[serde(default)]
    pub title: Option<String>,
    /// New values for the row, one per output; `None` is a blank cell.
    #[serde(default)]
    pub values: Option<Vec<Option<f64>>>,
    /// Refuse when the item changed since it was read (its version then).
    #[serde(default)]
    pub version: Option<u64>,
}

/// A stored check.
#[derive(Debug, Clone, PartialEq, Encode, Decode, Serialize, Deserialize)]
pub struct CheckRec {
    /// Unix seconds.
    #[n(0)]
    pub at: u64,
    /// The person's name when they checked it.
    #[n(1)]
    pub by: String,
    /// What was checked, in words: `title`, `change`, `row 2x4`.
    #[n(2)]
    pub what: String,
    #[n(3)]
    pub note: String,
    /// The text before and after, when the check corrected something.
    #[n(4)]
    pub before: Option<String>,
    #[n(5)]
    pub after: Option<String>,
}

fn fmt_values(v: &[Option<f64>]) -> String {
    v.iter()
        .map(|x| x.map_or("-".to_string(), |x| x.to_string()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Record a check of `item` by `person`. Returns the stored check.
pub fn record_check(
    graph: &dyn Graph,
    item: NodeRef,
    input: &CheckInput,
    person: NodeRef,
    name: &str,
    at: u64,
) -> GraphResult<CheckRec> {
    let bad = |m: &str| GraphError::Invalid(m.to_string());
    let _lock = graph.command();
    let stored = graph
        .get_cbor::<LibRec>(&item)?
        .ok_or_else(|| bad("that library item does not exist"))?;
    // A table's rows are its cells (ADR 0106): check against them.
    let cells = match &stored {
        LibRec::Lookup { .. } => crate::cells::cells(graph, &item)?,
        _ => Vec::new(),
    };
    let rec = match stored.clone() {
        LibRec::Lookup { edition, loc, index, axes, outputs, rows } => {
            let rows = if cells.is_empty() { rows } else { crate::cells::pivot(&cells, &outputs) };
            LibRec::Lookup { edition, loc, index, axes, outputs, rows }
        }
        other => other,
    };
    let mut ops = Vec::new();
    if let Some(v) = input.version {
        ops.push(Op::Expect {
            node: item,
            version: v,
        });
    }
    let (new, what, before, after) = match (&input.target, rec.clone()) {
        (
            Target::Title,
            LibRec::Provision {
                edition,
                loc,
                kind,
                title,
                verify: _,
                change,
                note,
                num,
                seq,
            },
        ) => {
            let fixed = input
                .title
                .as_ref()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty() && *t != title);
            let (before, after) = match &fixed {
                Some(t) => (Some(title.clone()), Some(t.clone())),
                None => (None, None),
            };
            let title = fixed.unwrap_or(title);
            (
                LibRec::Provision {
                    edition,
                    loc,
                    kind,
                    title,
                    verify: false,
                    change,
                    note,
                    num,
                    seq,
                },
                "title".to_string(),
                before,
                after,
            )
        }
        (
            Target::Change,
            LibRec::Provision {
                edition,
                loc,
                kind,
                title,
                verify,
                change,
                note,
                num,
                seq,
            },
        ) => {
            let Some(c) = change else {
                return Err(bad("this provision has no change line"));
            };
            let cleared = c.trim_end_matches('?').trim_end().to_string();
            (
                LibRec::Provision {
                    edition,
                    loc,
                    kind,
                    title,
                    verify,
                    change: Some(cleared),
                    note,
                    num,
                    seq,
                },
                "change".to_string(),
                None,
                None,
            )
        }
        (
            Target::Row { row },
            LibRec::Lookup {
                edition,
                loc,
                index,
                axes,
                outputs,
                mut rows,
            },
        ) => {
            let r = rows
                .get_mut(*row as usize)
                .ok_or_else(|| bad("no such row"))?;
            let what = format!("row {}", r.keys.join(" "));
            let (mut before, mut after) = (None, None);
            if let Some(values) = &input.values {
                if values.len() != outputs.len() {
                    return Err(bad("give one value per column"));
                }
                if *values != r.values {
                    before = Some(fmt_values(&r.values));
                    after = Some(fmt_values(values));
                    r.values = values.clone();
                }
            }
            r.verify = false;
            (
                LibRec::Lookup {
                    edition,
                    loc,
                    index,
                    axes,
                    outputs,
                    rows,
                },
                what,
                before,
                after,
            )
        }
        _ => return Err(bad("that check does not fit this item")),
    };
    match (&new, cells.is_empty()) {
        // Write the row's numbers back to its cells; the table record
        // keeps no rows.
        (LibRec::Lookup { edition, loc, index, axes, outputs, rows }, false) => {
            // The table record is written again (without rows) so a check
            // made against the version before this one is refused.
            let table = LibRec::Lookup {
                edition: edition.clone(),
                loc: loc.clone(),
                index: *index,
                axes: axes.clone(),
                outputs: outputs.clone(),
                rows: Vec::new(),
            };
            ops.push(Op::put_cbor(item, &table)?);
            for r in rows {
                for (o, out) in outputs.iter().enumerate() {
                    let Some(c) = cells.iter().find(|c| c.output == *out && c.keys == r.keys) else {
                        continue;
                    };
                    let value = r.values.get(o).copied().flatten();
                    if c.value != value || c.verify != r.verify {
                        let Some(LibRec::Cell { edition, loc, index, ident, seq, output, .. }) =
                            graph.get_cbor::<LibRec>(&c.cell)?
                        else {
                            continue;
                        };
                        let cell = LibRec::Cell { edition, loc, index, ident, seq, output, value, verify: r.verify };
                        ops.push(Op::put_cbor(c.cell, &cell)?);
                    }
                }
            }
        }
        _ if new != rec => ops.push(Op::put_cbor(item, &new)?),
        _ => {}
    }
    let check = CheckRec {
        at,
        by: name.to_string(),
        what,
        note: input.note.trim().to_string(),
        before,
        after,
    };
    let node = graph.alloc_node(CODE_CHECK)?;
    ops.push(Op::put_cbor(node, &check)?);
    ops.push(Op::Link(NewEdge::new(
        kinds::CHECKS,
        vec![
            Endpoint::new("check", node),
            Endpoint::new("item", item),
            Endpoint::new("by", person),
        ],
    )));
    graph.apply(ops)?;
    Ok(check)
}

/// Checks of `item`, oldest first.
pub fn checks_of(graph: &dyn Graph, item: &NodeRef) -> GraphResult<Vec<CheckRec>> {
    let mut out = Vec::new();
    for e in graph.edges_at(item, Some(kinds::CHECKS))? {
        if e.role("item") != Some(*item) {
            continue;
        }
        if let Some(c) = e.role("check")
            && let Some(rec) = graph.get_cbor::<CheckRec>(&c)?
        {
            out.push(rec);
        }
    }
    out.sort_by_key(|c| c.at);
    Ok(out)
}

/// Every library item that has at least one check. Empty when the check
/// space is not declared.
pub fn checked_items(graph: &dyn Graph) -> GraphResult<HashSet<NodeRef>> {
    let mut out = HashSet::new();
    let Ok(list) = graph.list(CODE_CHECK) else {
        return Ok(out);
    };
    for (node, _) in list {
        for e in graph.edges_at(&node, Some(kinds::CHECKS))? {
            if let Some(item) = e.role("item") {
                out.insert(item);
            }
        }
    }
    Ok(out)
}
