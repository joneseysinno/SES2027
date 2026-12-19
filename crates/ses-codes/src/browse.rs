//! What the verify screen shows, read from the database.
//!
//! Everything comes from [`CodeHigraph`] (structure and links) and the
//! stored records; nothing is read from `.code` text. These types are the
//! wire format (the analysis suite's `/codes` API sends them as JSON).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ses_ports::{Graph, GraphError, GraphResult, NodeRef};

use crate::checks::{CheckRec, checks_of};
use crate::higraph::CodeHigraph;
use crate::outline::{Kind, close};
use crate::registry::kinds;
use crate::store::LibRec;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditionSummary {
    pub id: String,
    /// File key (`asce-7-22`): what URLs use.
    pub key: String,
    pub title: String,
    pub scope: Option<String>,
    pub supersedes: Option<String>,
    pub provisions: usize,
    /// Provisions with something still marked `?`.
    pub flagged: usize,
    /// Provisions (or their tables) checked at least once.
    pub checked: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleSummary {
    pub id: String,
    pub editions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibrarySummary {
    pub editions: Vec<EditionSummary>,
    pub bundles: Vec<BundleSummary>,
    /// Problems the higraph reader found (empty when the library is sound).
    pub problems: Vec<String>,
}

/// One line of an edition's table of contents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutlineRow {
    pub node: NodeRef,
    pub depth: u16,
    /// `ch`, `app`, `sec`, `tab`, `eq`, `fig`.
    pub kind: String,
    pub loc: String,
    pub title: String,
    pub flagged: bool,
    pub checked: bool,
    /// Equations and tables encoded inside it.
    pub interiors: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldenView {
    pub inputs: Vec<(String, f64)>,
    pub expected: f64,
    /// What the encoding gives now; `None` when it cannot be evaluated.
    pub got: Option<f64>,
    pub passes: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortView {
    pub var: String,
    /// The symbol as printed (`f′c`), and its quantity concept.
    pub symbol: String,
    pub quantity: Option<String>,
    pub dir: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormulaView {
    pub node: NodeRef,
    pub expr: String,
    pub unit_system: Option<String>,
    pub ports: Vec<PortView>,
    pub goldens: Vec<GoldenView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RowView {
    pub keys: Vec<String>,
    pub values: Vec<Option<f64>>,
    pub verify: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LookupView {
    pub node: NodeRef,
    pub version: u64,
    pub axes: Vec<String>,
    pub outputs: Vec<String>,
    pub rows: Vec<RowView>,
    pub checks: Vec<CheckRec>,
}

/// A provision in another edition, and how the two relate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Related {
    pub node: NodeRef,
    pub edition: String,
    pub loc: String,
    pub title: String,
    /// `same-number`, `renumbered`, `withdrawn`.
    pub relation: String,
    /// Port diff and notes, as stored on the link.
    pub detail: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemView {
    pub node: NodeRef,
    pub version: u64,
    pub edition: String,
    pub kind: String,
    pub loc: String,
    pub title: String,
    pub verify: bool,
    pub change: Option<String>,
    pub note: Option<String>,
    /// From the edition down to this provision's container.
    pub path: Vec<(NodeRef, String)>,
    pub formulas: Vec<FormulaView>,
    pub lookups: Vec<LookupView>,
    pub previous: Option<Related>,
    pub next: Vec<Related>,
    /// Adoption bundles it is in force under.
    pub in_force: Vec<String>,
    pub checks: Vec<CheckRec>,
    /// How many revisions the ledger holds (edits and checks included).
    pub revisions: usize,
}

/// One provision still carrying a `?`, with what to look at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlaggedItem {
    pub node: NodeRef,
    pub edition: String,
    pub loc: String,
    pub title: String,
    pub what: Vec<String>,
}

fn kind_word(code: u8) -> &'static str {
    match Kind::from_code(code) {
        Some(Kind::Chapter) => "ch",
        Some(Kind::Appendix) => "app",
        Some(Kind::Section) => "sec",
        Some(Kind::Table) => "tab",
        Some(Kind::Equation) => "eq",
        Some(Kind::Figure) => "fig",
        None => "?",
    }
}

/// What is still marked `?` on a provision and its tables.
fn flags(h: &CodeHigraph, node: &NodeRef) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(LibRec::Provision { verify, change, .. }) = h.record(node) {
        if *verify {
            out.push("number or title".to_string());
        }
        if change.as_deref().is_some_and(|c| c.ends_with('?')) {
            out.push("what changed".to_string());
        }
    }
    for c in h.children(node) {
        if let Some(LibRec::Lookup { rows, outputs, .. }) = h.record(&c) {
            for r in rows.iter().filter(|r| r.verify) {
                out.push(format!("row {} ({})", r.keys.join(" "), outputs.join(", ")));
            }
        }
    }
    out
}

/// Checked: the provision or one of its tables has a check.
fn checked(h: &CodeHigraph, checked: &std::collections::HashSet<NodeRef>, node: &NodeRef) -> bool {
    checked.contains(node) || h.children(node).iter().any(|c| checked.contains(c))
}

fn provisions_of(h: &CodeHigraph, edition: &NodeRef) -> Vec<(usize, NodeRef)> {
    h.outline(edition)
        .into_iter()
        .filter(|(_, n)| matches!(h.record(n), Some(LibRec::Provision { .. })))
        .collect()
}

pub fn library(graph: &dyn Graph) -> GraphResult<LibrarySummary> {
    let h = CodeHigraph::cached(graph)?;
    let done = crate::checks::checked_items(graph)?;
    let mut editions = Vec::new();
    for ed in h.editions() {
        let Some(LibRec::Edition {
            id,
            title,
            scope,
            key,
            ..
        }) = h.record(&ed)
        else {
            continue;
        };
        let provs = provisions_of(&h, &ed);
        let supersedes = h.predecessor(&ed).map(|(o, _)| h.label(&o));
        editions.push(EditionSummary {
            id: id.clone(),
            key: key.clone().unwrap_or_default(),
            title: title.clone(),
            scope: scope.clone(),
            supersedes,
            provisions: provs.len(),
            flagged: provs
                .iter()
                .filter(|(_, n)| !flags(&h, n).is_empty())
                .count(),
            checked: provs.iter().filter(|(_, n)| checked(&h, &done, n)).count(),
        });
    }
    let mut bundles: Vec<(u32, BundleSummary)> = Vec::new();
    for (key, b) in bundle_nodes(&h) {
        bundles.push((
            key,
            BundleSummary {
                id: h.label(&b),
                editions: h.adopted(&b).iter().map(|e| h.label(e)).collect(),
            },
        ));
    }
    bundles.sort_by_key(|(k, _)| *k);
    let r = h.report();
    let mut problems = Vec::new();
    if !r.is_clean() {
        problems.push(format!(
            "{} items with two places, {} cycles, {} region conflicts, {} links missing an end",
            r.unresolved.len(),
            r.cycles.len() + r.enclosure_cycles.len(),
            r.multiply_assigned.len(),
            r.unoriented
        ));
    }
    Ok(LibrarySummary {
        editions,
        bundles: bundles.into_iter().map(|(_, b)| b).collect(),
        problems,
    })
}

fn bundle_nodes(h: &CodeHigraph) -> Vec<(u32, NodeRef)> {
    h.view
        .enclosure
        .keys()
        .filter_map(|n| match h.record(n) {
            Some(LibRec::Bundle { seq, .. }) => Some((seq.unwrap_or(u32::MAX), *n)),
            _ => None,
        })
        .collect()
}

pub fn outline(graph: &dyn Graph, edition: &str) -> GraphResult<Vec<OutlineRow>> {
    let h = CodeHigraph::cached(graph)?;
    let done = crate::checks::checked_items(graph)?;
    let ed = h
        .edition(edition)
        .or_else(|| h.edition_by_key(edition))
        .ok_or_else(|| GraphError::Invalid(format!("no edition '{edition}' in the library")))?;
    Ok(provisions_of(&h, &ed)
        .into_iter()
        .filter_map(|(depth, n)| {
            let Some(LibRec::Provision {
                loc, kind, title, ..
            }) = h.record(&n)
            else {
                return None;
            };
            let interiors = h
                .children(&n)
                .iter()
                .filter(|c| {
                    matches!(
                        h.record(c),
                        Some(LibRec::Formula { .. } | LibRec::Lookup { .. })
                    )
                })
                .count();
            Some(OutlineRow {
                node: n,
                depth: depth as u16,
                kind: kind_word(*kind).to_string(),
                loc: loc.clone(),
                title: title.clone(),
                flagged: !flags(&h, &n).is_empty(),
                checked: checked(&h, &done, &n),
                interiors,
            })
        })
        .collect())
}

fn related(
    h: &CodeHigraph,
    node: NodeRef,
    relation: &str,
    attrs: Vec<(String, String)>,
) -> Option<Related> {
    let Some(LibRec::Provision {
        edition,
        loc,
        title,
        ..
    }) = h.record(&node)
    else {
        return None;
    };
    Some(Related {
        node,
        edition: edition.clone(),
        loc: loc.clone(),
        title: title.clone(),
        relation: relation.to_string(),
        detail: attrs,
    })
}

/// A provision with everything the verify screen shows. A formula or table
/// node opens its provision.
pub fn item(graph: &dyn Graph, node: NodeRef) -> GraphResult<ItemView> {
    let h = CodeHigraph::cached(graph)?;
    let node = match h.record(&node) {
        Some(LibRec::Formula { .. } | LibRec::Lookup { .. }) => h.parent(&node).unwrap_or(node),
        _ => node,
    };
    let Some(LibRec::Provision {
        edition,
        loc,
        kind,
        title,
        verify,
        change,
        note,
        ..
    }) = h.record(&node).cloned()
    else {
        return Err(GraphError::Invalid(
            "not a provision of the code library".into(),
        ));
    };
    let mut path: Vec<(NodeRef, String)> = h.path(&node).iter().map(|n| (*n, h.label(n))).collect();
    if path.is_empty() {
        path.push((node, edition.clone()));
    }

    // Symbols by node, for port labels.
    let mut formulas = Vec::new();
    let mut lookups = Vec::new();
    for c in h.children(&node) {
        match h.record(&c) {
            Some(LibRec::Formula {
                expr,
                unit_system,
                goldens,
                ..
            }) => {
                let parsed = crate::expr::Formula::parse(expr).ok();
                let ports = h
                    .view
                    .links_at(&c, Some(kinds::USES))
                    .filter(|e| e.role("by") == Some(c))
                    .filter_map(|e| {
                        let sym = e.role("symbol")?;
                        let quantity = h
                            .view
                            .links_at(&sym, Some(kinds::DENOTES))
                            .find(|d| d.role("by") == Some(sym))
                            .and_then(|d| d.role("quantity"))
                            .map(|q| h.label(&q));
                        Some(PortView {
                            var: e.attr("var").unwrap_or("").to_string(),
                            symbol: h.label(&sym),
                            quantity,
                            dir: e.attr("dir").unwrap_or("").to_string(),
                        })
                    })
                    .collect::<Vec<_>>();
                let mut ports = ports;
                ports.sort_by(|a, b| b.dir.cmp(&a.dir).then(a.var.cmp(&b.var)));
                let goldens = goldens
                    .iter()
                    .map(|g| {
                        let vars: HashMap<String, f64> = g
                            .names
                            .iter()
                            .cloned()
                            .zip(g.values.iter().copied())
                            .collect();
                        let got = parsed.as_ref().and_then(|f| f.expr.eval(&vars).ok());
                        GoldenView {
                            inputs: g
                                .names
                                .iter()
                                .cloned()
                                .zip(g.values.iter().copied())
                                .collect(),
                            expected: g.output,
                            got,
                            passes: got.is_some_and(|v| close(v, g.output, g.tol)),
                        }
                    })
                    .collect();
                formulas.push(FormulaView {
                    node: c,
                    expr: expr.clone(),
                    unit_system: unit_system.clone(),
                    ports,
                    goldens,
                });
            }
            Some(LibRec::Lookup {
                axes,
                outputs,
                rows,
                ..
            }) => {
                lookups.push(LookupView {
                    node: c,
                    version: graph.version(&c)?,
                    axes: axes.clone(),
                    outputs: outputs.clone(),
                    rows: rows
                        .iter()
                        .map(|r| RowView {
                            keys: r.keys.clone(),
                            values: r.values.clone(),
                            verify: r.verify,
                        })
                        .collect(),
                    checks: checks_of(graph, &c)?,
                });
            }
            _ => {}
        }
    }

    let attrs = |e: &ses_ports::Edge| -> Vec<(String, String)> {
        e.attrs
            .iter()
            .filter(|(k, _)| *k != "change")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };
    let previous = h
        .view
        .links_at(&node, Some(kinds::SUPERSEDES))
        .find(|e| e.role("new") == Some(node))
        .and_then(|e| {
            related(
                &h,
                e.role("old")?,
                e.attr("change").unwrap_or("same-number"),
                attrs(e),
            )
        });
    let mut next: Vec<Related> = h
        .view
        .links_at(&node, Some(kinds::SUPERSEDES))
        .filter(|e| e.role("old") == Some(node))
        .filter_map(|e| {
            related(
                &h,
                e.role("new")?,
                e.attr("change").unwrap_or("same-number"),
                attrs(e),
            )
        })
        .collect();
    for e in h.view.links_at(&node, Some(kinds::WITHDRAWS)) {
        if e.role("old") == Some(node)
            && let Some(by) = e.role("by")
        {
            next.push(Related {
                node: by,
                edition: h.label(&by),
                loc: String::new(),
                title: String::new(),
                relation: "withdrawn".into(),
                detail: e
                    .attrs
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            });
        }
    }
    let mut in_force: Vec<(u32, String)> = bundle_nodes(&h)
        .into_iter()
        .filter(|(_, b)| h.in_force(b, &node))
        .map(|(k, b)| (k, h.label(&b)))
        .collect();
    in_force.sort();

    Ok(ItemView {
        node,
        version: graph.version(&node)?,
        edition,
        kind: kind_word(kind).to_string(),
        loc,
        title,
        verify,
        change,
        note,
        path,
        formulas,
        lookups,
        previous,
        next,
        in_force: in_force.into_iter().map(|(_, b)| b).collect(),
        checks: checks_of(graph, &node)?,
        revisions: graph.history(&node)?.len(),
    })
}

/// Everything still marked `?`, edition by edition in printed order.
pub fn flagged(graph: &dyn Graph, edition: Option<&str>) -> GraphResult<Vec<FlaggedItem>> {
    let h = CodeHigraph::cached(graph)?;
    let mut out = Vec::new();
    for ed in h.editions() {
        let id = h.label(&ed);
        let key = match h.record(&ed) {
            Some(LibRec::Edition { key, .. }) => key.clone().unwrap_or_default(),
            _ => String::new(),
        };
        if edition.is_some_and(|e| e != id && e != key) {
            continue;
        }
        for (_, n) in provisions_of(&h, &ed) {
            let what = flags(&h, &n);
            if what.is_empty() {
                continue;
            }
            if let Some(LibRec::Provision { loc, title, .. }) = h.record(&n) {
                out.push(FlaggedItem {
                    node: n,
                    edition: id.clone(),
                    loc: loc.clone(),
                    title: title.clone(),
                    what,
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{CheckInput, Target, record_check};
    use crate::{CODE_LIBRARY, seed_document};
    use ses_graph::GraphDb;
    use ses_ports::spaces;

    fn graph() -> (tempfile::TempDir, GraphDb, NodeRef) {
        let dir = tempfile::tempdir().unwrap();
        let g = GraphDb::open(dir.path()).unwrap();
        g.declare(&[CODE_LIBRARY, crate::checks::CODE_CHECK, spaces::PERSON])
            .unwrap();
        seed_document(&g).unwrap();
        let aj = g.alloc_node(spaces::PERSON).unwrap();
        g.apply(vec![ses_ports::Op::Put { node: aj, payload: vec![0], tags: vec![] }])
            .unwrap();
        (dir, g, aj)
    }

    #[test]
    fn the_screen_reads_editions_outlines_and_items_from_the_database() {
        let (_d, g, _) = graph();
        let lib = library(&g).unwrap();
        assert!(lib.problems.is_empty(), "{:?}", lib.problems);
        let asce = lib.editions.iter().find(|e| e.id == "ASCE 7-22").unwrap();
        assert!(asce.provisions > 100 && asce.flagged > 0, "{asce:?}");
        assert_eq!(asce.supersedes.as_deref(), Some("ASCE 7-16"));
        assert!(lib.bundles.iter().any(|b| b.id == "IBC 2024 adoption"));

        let toc = outline(&g, "ASCE 7-22").unwrap();
        assert_eq!(outline(&g, &asce.key).unwrap(), toc, "by file key too");
        assert_eq!(toc[0].depth, 1);
        assert_eq!(toc.len(), asce.provisions);
        let eq = toc.iter().find(|r| r.loc == "Eq. 26.10-1").unwrap();
        let view = item(&g, eq.node).unwrap();
        assert_eq!(view.path[0].1, "ASCE 7-22");
        assert!(!view.formulas.is_empty());
        assert!(
            view.formulas
                .iter()
                .all(|f| f.goldens.iter().all(|g| g.passes))
        );
        assert!(view.formulas[0].ports.iter().any(|p| p.dir == "out"));
        let prev = view.previous.unwrap();
        assert_eq!(prev.edition, "ASCE 7-16");
        assert!(prev.detail.iter().any(|(k, v)| k == "removed" && v == "Kd"));
        assert_eq!(
            view.in_force,
            vec!["IBC 2024 adoption".to_string(), "Utah IBC 2024 adoption".to_string()]
        );
    }

    #[test]
    fn checking_a_row_clears_its_flag_keeps_the_old_value_and_survives_a_release() {
        let (_d, g, aj) = graph();
        let todo = flagged(&g, None).unwrap();
        let first = todo
            .iter()
            .find(|f| f.what.iter().any(|w| w.starts_with("row")))
            .unwrap();
        let view = item(&g, first.node).unwrap();
        let (li, lookup) = view
            .lookups
            .iter()
            .enumerate()
            .find(|(_, l)| l.rows.iter().any(|r| r.verify))
            .unwrap();
        let ri = lookup.rows.iter().position(|r| r.verify).unwrap();
        let mut corrected = lookup.rows[ri].values.clone();
        let old = corrected[0];
        corrected[0] = old.map(|v| v + 1.0).or(Some(1.0));
        let input = CheckInput {
            target: Target::Row { row: ri as u16 },
            note: "checked against my copy".into(),
            title: None,
            values: Some(corrected.clone()),
            version: Some(lookup.version),
        };
        let rec = record_check(&g, lookup.node, &input, aj, "aj", 1_765_000_000).unwrap();
        assert!(rec.before.is_some() && rec.after.is_some());

        let after = item(&g, first.node).unwrap();
        let l = &after.lookups[li];
        assert!(!l.rows[ri].verify);
        assert_eq!(l.rows[ri].values, corrected);
        assert_eq!(l.checks.len(), 1);
        assert_eq!(g.history(&l.node).unwrap().len(), 2, "old table kept");
        // The same version is stale now.
        assert!(record_check(&g, l.node, &input, aj, "aj", 1).is_err());

        // A new release (different stamp) does not undo the office's check.
        crate::document::seed_catalog(&g, crate::catalog(), 7).unwrap();
        let again = item(&g, first.node).unwrap();
        assert_eq!(again.lookups[li].rows[ri].values, corrected);
        assert!(!again.lookups[li].rows[ri].verify);
    }

    #[test]
    fn checking_a_title_can_correct_it() {
        let (_d, g, aj) = graph();
        let todo = flagged(&g, Some("ACI 318-19")).unwrap();
        let p = todo
            .iter()
            .find(|f| f.what.contains(&"number or title".to_string()))
            .unwrap();
        let input = CheckInput {
            target: Target::Title,
            note: String::new(),
            title: Some(format!("{} (corrected)", p.title)),
            values: None,
            version: None,
        };
        record_check(&g, p.node, &input, aj, "aj", 5).unwrap();
        let v = item(&g, p.node).unwrap();
        assert!(!v.verify && v.title.ends_with("(corrected)"));
        assert_eq!(v.checks[0].before.as_deref(), Some(p.title.as_str()));
        assert!(
            !flagged(&g, Some("ACI 318-19"))
                .unwrap()
                .iter()
                .any(|f| f.node == p.node && f.what.contains(&"number or title".to_string()))
        );
        // And the export (the release text) carries the correction.
        let text = crate::export::export(&crate::master::load_catalog(&g).unwrap());
        assert!(text.iter().any(|(_, t)| t.contains("(corrected)")));
    }
}
