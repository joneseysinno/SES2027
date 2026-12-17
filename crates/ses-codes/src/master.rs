//! Read the whole library back out of the database (ADR 0007).
//!
//! The database is the master copy. [`load_catalog`] rebuilds the same
//! [`Catalog`] the parser builds from `.code` text, from records and
//! relationships alone: places from `code.contains`, a formula's provision
//! from `code.interior`, a symbol's quantity from `code.denotes`,
//! renumbering from `code.supersedes`, authored withdrawal notes from
//! `code.withdraws`, adoption order from `code.adopts`. Everything that
//! reads the library (the resolver, calculators' lookups, the verify
//! list, [`crate::export`]) can then work from the database.
//!
//! The round trip is tested: import the shipped release, load it back,
//! export both, and the two texts are identical.

use std::collections::HashMap;

use ses_ports::{Graph, GraphError, GraphResult, NodeRef};

use crate::CODE_LIBRARY;
use crate::expr::Formula;
use crate::outline::{
    Bundle, Catalog, EditionDoc, FormulaDef, Golden, Gone, Kind, LookupDef, Provision, QuantityDef,
    Row, SymbolDef, Was,
};
use crate::registry::kinds;
use crate::store::LibRec;

/// The library as stored. Editions written by the starter seed alone (no
/// file key) are not part of the document library and are left out.
pub fn load_catalog(graph: &dyn Graph) -> GraphResult<Catalog> {
    let mut recs: HashMap<NodeRef, LibRec> = HashMap::new();
    for (node, bytes) in graph.list(CODE_LIBRARY)? {
        if let Ok(rec) = ses_ports::cbor::decode::<LibRec>(&bytes) {
            recs.insert(node, rec);
        }
    }
    // Tables as printed, pivoted from their cells (ADR 0106).
    crate::cells::fill_rows(graph, &mut recs)?;
    let bad = |m: String| GraphError::Invalid(format!("code library: {m}"));

    let mut quantities: Vec<(u32, QuantityDef)> = Vec::new();
    let mut editions: Vec<(u32, NodeRef, EditionDoc)> = Vec::new();
    let mut bundles: Vec<(u32, NodeRef, String)> = Vec::new();
    let mut symbols: HashMap<String, Vec<(u32, NodeRef, String, String)>> = HashMap::new();
    let mut provisions: HashMap<String, Vec<(u32, NodeRef, Provision)>> = HashMap::new();
    let mut formulas: HashMap<(String, String), Vec<(u16, FormulaDef)>> = HashMap::new();
    let mut lookups: HashMap<(String, String), Vec<(u16, LookupDef)>> = HashMap::new();

    for (node, rec) in &recs {
        match rec.clone() {
            LibRec::Quantity {
                id,
                name,
                unit,
                seq: Some(seq),
            } => {
                quantities.push((seq, QuantityDef { id, unit, name }));
            }
            LibRec::Edition {
                id,
                title,
                key: Some(key),
                units,
                scope,
                seq: Some(seq),
            } => {
                editions.push((
                    seq,
                    *node,
                    EditionDoc {
                        id,
                        key,
                        title,
                        supersedes: None,
                        units: units.unwrap_or_else(|| "in-lb".into()),
                        scope,
                        symbols: Vec::new(),
                        provisions: Vec::new(),
                        gone: Vec::new(),
                    },
                ));
            }
            LibRec::Symbol {
                edition,
                text,
                var: Some(var),
                seq,
                ..
            } => {
                symbols.entry(edition).or_default().push((
                    seq.unwrap_or(u32::MAX),
                    *node,
                    var,
                    text,
                ));
            }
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
            } => {
                let kind =
                    Kind::from_code(kind).ok_or_else(|| bad(format!("{loc}: kind {kind}")))?;
                let num = num.unwrap_or_else(|| loc.clone());
                provisions.entry(edition).or_default().push((
                    seq.unwrap_or(u32::MAX),
                    *node,
                    Provision {
                        kind,
                        num,
                        loc,
                        title,
                        verify,
                        parent: None,
                        was: Was::SameNumber,
                        change,
                        note,
                        formulas: Vec::new(),
                        lookups: Vec::new(),
                    },
                ));
            }
            LibRec::Formula {
                edition,
                loc,
                index,
                expr,
                unit_system,
                goldens,
            } => {
                let formula =
                    Formula::parse(&expr).map_err(|e| bad(format!("{edition} {loc}: {e}")))?;
                let goldens = goldens
                    .into_iter()
                    .map(|g| Golden {
                        inputs: g.names.into_iter().zip(g.values).collect(),
                        output: g.output,
                        tol: g.tol,
                    })
                    .collect();
                formulas.entry((edition, loc)).or_default().push((
                    index,
                    FormulaDef {
                        src: expr,
                        formula,
                        goldens,
                        unit_system,
                    },
                ));
            }
            LibRec::Lookup {
                edition,
                loc,
                index,
                axes,
                outputs,
                rows,
            } => {
                let rows = rows
                    .into_iter()
                    .map(|r| Row {
                        keys: r.keys,
                        values: r.values,
                        verify: r.verify,
                    })
                    .collect();
                lookups.entry((edition, loc)).or_default().push((
                    index,
                    LookupDef {
                        axes,
                        outputs,
                        rows,
                    },
                ));
            }
            LibRec::Bundle { id, seq } => bundles.push((seq.unwrap_or(u32::MAX), *node, id)),
            _ => {}
        }
    }

    let label = |n: &NodeRef| -> Option<String> {
        match recs.get(n)? {
            LibRec::Edition { id, .. } | LibRec::Quantity { id, .. } => Some(id.clone()),
            LibRec::Provision { loc, .. } => Some(loc.clone()),
            _ => None,
        }
    };

    editions.sort_by_key(|(seq, _, _)| *seq);
    let mut cat = Catalog::default();
    quantities.sort_by_key(|(seq, _)| *seq);
    cat.quantities = quantities.into_iter().map(|(_, q)| q).collect();

    let ed_ids: HashMap<NodeRef, String> = editions
        .iter()
        .map(|(_, n, e)| (*n, e.id.clone()))
        .collect();
    for (_, ed_node, mut ed) in editions {
        ed.supersedes = graph
            .edges_at(&ed_node, Some(kinds::SUPERSEDES))?
            .into_iter()
            .find(|e| e.role("new") == Some(ed_node))
            .and_then(|e| e.role("old"))
            .and_then(|o| ed_ids.get(&o).cloned());

        let mut syms = symbols.remove(&ed.id).unwrap_or_default();
        syms.sort_by_key(|(seq, _, _, _)| *seq);
        for (_, node, var, text) in syms {
            let quantity = graph
                .edges_at(&node, Some(kinds::DENOTES))?
                .into_iter()
                .find(|e| e.subject() == Some(node))
                .and_then(|e| e.role("quantity"))
                .and_then(|q| label(&q))
                .unwrap_or_default();
            ed.symbols.push(SymbolDef {
                var,
                text,
                quantity,
            });
        }

        let mut provs = provisions.remove(&ed.id).unwrap_or_default();
        provs.sort_by_key(|(seq, _, _)| *seq);
        for (_, node, mut p) in provs {
            for e in graph.edges_at(&node, None)? {
                if e.subject() != Some(node) {
                    continue;
                }
                if e.kind == kinds::CONTAINS {
                    p.parent = e
                        .role("in")
                        .filter(|n| *n != ed_node)
                        .and_then(|n| label(&n));
                } else if e.kind == kinds::SUPERSEDES && e.attr("change") == Some("renumbered") {
                    p.was = Was::Loc(e.role("old").and_then(|n| label(&n)).unwrap_or_default());
                } else if e.kind == kinds::SUPERSEDES {
                    p.was = Was::SameNumber;
                }
            }
            let key = (ed.id.clone(), p.loc.clone());
            if let Some(mut fs) = formulas.remove(&key) {
                fs.sort_by_key(|(i, _)| *i);
                p.formulas = fs.into_iter().map(|(_, f)| f).collect();
            }
            if let Some(mut ls) = lookups.remove(&key) {
                ls.sort_by_key(|(i, _)| *i);
                p.lookups = ls.into_iter().map(|(_, l)| l).collect();
            }
            ed.provisions.push(p);
        }
        cat.editions.push(ed);
    }

    // What needs the predecessor: an explicit "new" (a predecessor holds
    // the same locator but nothing succeeds it) and authored withdrawals.
    let snapshot = cat.clone();
    for ed in &mut cat.editions {
        let Some(pred) = ed.supersedes.as_deref().and_then(|p| snapshot.edition(p)) else {
            continue;
        };
        let ed_node = crate::ids::node(&format!("e:{}", ed.id));
        let mut gone = Vec::new();
        for e in graph.edges_at(&ed_node, Some(kinds::WITHDRAWS))? {
            if let (Some(old), Some(note)) = (e.role("old"), e.attr("note")) {
                gone.push((old, note.to_string()));
            }
        }
        let order: HashMap<&str, usize> = pred
            .provisions
            .iter()
            .enumerate()
            .map(|(i, p)| (p.loc.as_str(), i))
            .collect();
        let mut gone: Vec<Gone> = gone
            .into_iter()
            .filter_map(|(n, note)| {
                Some(Gone {
                    loc: label(&n)?,
                    note,
                })
            })
            .collect();
        gone.sort_by_key(|g| order.get(g.loc.as_str()).copied().unwrap_or(usize::MAX));
        ed.gone = gone;
        for p in &mut ed.provisions {
            let node = crate::ids::node(&format!("p:{}/{}", ed.id, p.loc));
            let has_edge = graph
                .edges_at(&node, Some(kinds::SUPERSEDES))?
                .iter()
                .any(|e| e.subject() == Some(node));
            let same = pred.provision(&p.loc).is_some_and(|o| o.kind == p.kind);
            if !has_edge && same {
                p.was = Was::New;
            }
        }
    }

    bundles.sort_by_key(|(seq, _, _)| *seq);
    for (_, node, id) in bundles {
        let mut eds: Vec<(usize, String)> = graph
            .edges_at(&node, Some(kinds::ADOPTS))?
            .into_iter()
            .filter(|e| e.subject() == Some(node))
            .filter_map(|e| {
                let n = e
                    .attr("n")
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(usize::MAX);
                Some((n, ed_ids.get(&e.role("edition")?).cloned()?))
            })
            .collect();
        eds.sort();
        cat.bundles.push(Bundle {
            id,
            editions: eds.into_iter().map(|(_, e)| e).collect(),
        });
    }
    Ok(cat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{seed_catalog, seed_document};
    use crate::export::export;
    use crate::outline::{catalog, parse_all};
    use ses_graph::GraphDb;
    use ses_ports::GraphExt;

    fn graph() -> (tempfile::TempDir, GraphDb) {
        let dir = tempfile::tempdir().unwrap();
        let g = GraphDb::open(dir.path()).unwrap();
        g.declare(&[CODE_LIBRARY]).unwrap();
        (dir, g)
    }

    fn first_difference(a: &[(String, String)], b: &[(String, String)]) -> String {
        for ((na, ta), (nb, tb)) in a.iter().zip(b) {
            if na != nb {
                return format!("file {na} vs {nb}");
            }
            for (i, (la, lb)) in ta.lines().zip(tb.lines()).enumerate() {
                if la != lb {
                    return format!("{na}:{}:\n  {la}\n  {lb}", i + 1);
                }
            }
            if ta.lines().count() != tb.lines().count() {
                return format!("{na}: line counts differ");
            }
        }
        format!("{} vs {} files", a.len(), b.len())
    }

    #[test]
    fn export_is_a_fixpoint_of_the_parser() {
        let once = export(catalog());
        let sources: Vec<(&str, &str)> =
            once.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
        let reparsed = parse_all(&sources).unwrap();
        assert!(reparsed.report().is_clean(), "{:?}", reparsed.report());
        let twice = export(&reparsed);
        assert!(once == twice, "{}", first_difference(&once, &twice));
    }

    #[test]
    fn the_database_holds_the_whole_library() {
        let (_d, g) = graph();
        seed_document(&g).unwrap();
        let t = std::time::Instant::now();
        let stored = load_catalog(&g).unwrap();
        eprintln!("load_catalog: {:?}", t.elapsed());
        let want = export(catalog());
        let got = export(&stored);
        assert!(want == got, "{}", first_difference(&want, &got));
    }

    #[test]
    fn an_edit_is_load_change_import_and_touches_one_node() {
        let (_d, g) = graph();
        seed_document(&g).unwrap();
        let mut cat = load_catalog(&g).unwrap();
        let ed = cat
            .editions
            .iter_mut()
            .find(|e| e.id == "NDS 2018")
            .unwrap();
        let (p, l) = ed
            .provisions
            .iter_mut()
            .find_map(|p| {
                let loc = p.loc.clone();
                p.lookups.first_mut().map(|l| (loc, l))
            })
            .unwrap();
        let before = l.rows[0].values[0];
        let first_out = l.outputs[0].clone();
        l.rows[0].values[0] = before.map(|v| v + 0.5);
        l.rows[0].verify = false;
        let (n, ix) = seed_catalog(&g, &cat, 42).unwrap();
        assert_eq!(n, 2, "the one cell and the release stamp");
        let node = ix.lookups[&format!("NDS 2018/{p}#0")];
        // The number is a cell of the table (ADR 0106): only it changed,
        // and its old value is kept.
        let cell = crate::cells::cells(&g, &node).unwrap().into_iter().find(|c| c.seq == 0 && c.output == first_out).unwrap();
        assert_eq!(g.history(&cell.cell).unwrap().len(), 2, "the old cell is kept");
        assert_eq!(g.history(&node).unwrap().len(), 1, "the table itself did not change");
        let again = load_catalog(&g).unwrap();
        let v = again
            .edition("NDS 2018")
            .unwrap()
            .provision(&p)
            .unwrap()
            .lookups[0]
            .rows[0]
            .values[0];
        assert_eq!(v, before.map(|v| v + 0.5));
        assert!(g.get_cbor::<LibRec>(&node).unwrap().is_some());
    }
}
