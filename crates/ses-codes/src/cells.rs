//! Code tables as hypergraphs (ADR 0106, plan stage D).
//!
//! A table used to be one record holding all its rows. Now each number is a
//! **cell** node. A `code.cell` hyperedge joins the cell to its table and
//! to one **key** node per axis (`species` `DF-L`, `grade` `No.2`,
//! `property` `Fb`). Key nodes are shared: every table keyed on `DF-L`
//! meets at the same node, and that is what a material higraph is drawn
//! over ([`crate::material`]).
//!
//! The printed table is derived. [`rows`] pivots a table's cells back into
//! rows in printed order, and every reader of the library (the browser,
//! the master copy, the checks) goes through it. A lookup is then a walk
//! from keys to a cell, not a search through a blob.

use std::collections::{BTreeMap, HashMap};

use ses_ports::{Endpoint, Graph, GraphExt, GraphResult, NewEdge, NodeRef};

use crate::registry::kinds;
use crate::store::{LibRec, RowRec};

/// The identity of a row within its table: FNV-1a over its keys.
pub fn ident(keys: &[String]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for k in keys {
        for b in k.to_lowercase().bytes().chain([0x1f]) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// The axis value nodes a row's keys are (`axes[i]`, `keys[i]`).
pub fn key_recs(axes: &[String], keys: &[String]) -> Vec<LibRec> {
    axes.iter()
        .zip(keys)
        .map(|(a, k)| LibRec::Key { axis: a.clone(), text: k.clone() })
        .collect()
}

/// The hyperedge of one cell.
pub fn cell_edge(cell: NodeRef, table: NodeRef, keys: &[NodeRef]) -> NewEdge {
    let mut ends = vec![Endpoint::new("cell", cell), Endpoint::new("table", table)];
    for (i, k) in keys.iter().enumerate() {
        ends.push(Endpoint::new(format!("k{i}"), *k));
    }
    NewEdge::new(kinds::CELL, ends)
}

/// One cell read back.
#[derive(Debug, Clone, PartialEq)]
pub struct CellAt {
    pub cell: NodeRef,
    pub keys: Vec<String>,
    pub seq: u32,
    pub output: String,
    pub value: Option<f64>,
    pub verify: bool,
}

/// Every cell of `table`, read through its hyperedges.
pub fn cells(graph: &dyn Graph, table: &NodeRef) -> GraphResult<Vec<CellAt>> {
    let mut out = Vec::new();
    let mut key_text: HashMap<NodeRef, String> = HashMap::new();
    for e in graph.edges_at(table, Some(kinds::CELL))? {
        if e.role("table") != Some(*table) {
            continue;
        }
        let Some(cell) = e.role("cell") else { continue };
        let Some(LibRec::Cell { seq, output, value, verify, .. }) = graph.get_cbor::<LibRec>(&cell)? else {
            continue;
        };
        let mut keys = Vec::new();
        for i in 0.. {
            let Some(k) = e.role(&format!("k{i}")) else { break };
            let text = match key_text.get(&k) {
                Some(t) => t.clone(),
                None => {
                    let t = match graph.get_cbor::<LibRec>(&k)? {
                        Some(LibRec::Key { text, .. }) => text,
                        _ => String::new(),
                    };
                    key_text.insert(k, t.clone());
                    t
                }
            };
            keys.push(text);
        }
        out.push(CellAt { cell, keys, seq, output, value, verify });
    }
    Ok(out)
}

/// The table's rows in printed order, pivoted from its cells; `legacy`
/// (rows still held on the table record by an older library) when the
/// table has no cells.
pub fn rows(graph: &dyn Graph, table: &NodeRef, outputs: &[String], legacy: &[RowRec]) -> GraphResult<Vec<RowRec>> {
    let cells = cells(graph, table)?;
    if cells.is_empty() {
        return Ok(legacy.to_vec());
    }
    Ok(pivot(&cells, outputs))
}

/// Cells into rows: one row per key set, a column per output.
pub fn pivot(cells: &[CellAt], outputs: &[String]) -> Vec<RowRec> {
    let mut by_row: BTreeMap<(u32, Vec<String>), RowRec> = BTreeMap::new();
    for c in cells {
        let row = by_row.entry((c.seq, c.keys.clone())).or_insert_with(|| RowRec {
            keys: c.keys.clone(),
            values: vec![None; outputs.len()],
            verify: false,
        });
        if let Some(i) = outputs.iter().position(|o| *o == c.output) {
            row.values[i] = c.value;
        }
        row.verify |= c.verify;
    }
    by_row.into_values().collect()
}

/// Put each table's rows (from its cells) on its record, so code that
/// reads table records sees the table as printed.
pub fn fill_rows(graph: &dyn Graph, recs: &mut HashMap<NodeRef, LibRec>) -> GraphResult<()> {
    for (node, rec) in recs.iter_mut() {
        if let LibRec::Lookup { outputs, rows: r, .. } = rec {
            *r = rows(graph, node, outputs, r)?;
        }
    }
    Ok(())
}

/// The number at `keys` in `table`, `output` column: a walk from the
/// table's hyperedges to the one cell whose keys match (case ignored).
pub fn lookup(graph: &dyn Graph, table: &NodeRef, keys: &[&str], output: &str) -> GraphResult<Option<f64>> {
    Ok(cells(graph, table)?
        .into_iter()
        .find(|c| {
            c.output == output
                && c.keys.len() == keys.len()
                && c.keys.iter().zip(keys).all(|(a, b)| a.eq_ignore_ascii_case(b))
        })
        .and_then(|c| c.value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::seed_document;
    use crate::higraph::CodeHigraph;
    use ses_graph::GraphDb;

    fn graph() -> (tempfile::TempDir, GraphDb) {
        let dir = tempfile::tempdir().unwrap();
        let g = GraphDb::open(dir.path()).unwrap();
        g.declare(&[crate::CODE_LIBRARY, crate::checks::CODE_CHECK]).unwrap();
        (dir, g)
    }

    /// Every table of every edition, pivoted back from its cells, is the
    /// table as imported: the printed table is derived, nothing is lost.
    #[test]
    fn every_table_is_its_cells() {
        let (_d, g) = graph();
        seed_document(&g).unwrap();
        let h = CodeHigraph::read(&g).unwrap();
        let mut tables = 0;
        let mut cells_n = 0;
        for ed in &crate::catalog().editions {
            for p in &ed.provisions {
                for (i, l) in p.lookups.iter().enumerate() {
                    let node = h.node(&format!("l:{}/{}#{i}", ed.id, p.loc)).expect("table node");
                    // The stored record holds no rows.
                    let Some(LibRec::Lookup { rows: stored, .. }) = g.get_cbor::<LibRec>(&node).unwrap() else {
                        panic!("not a table")
                    };
                    assert!(stored.is_empty(), "{} {} still holds rows", ed.id, p.loc);
                    let rows = rows(&g, &node, &l.outputs, &[]).unwrap();
                    assert_eq!(rows.len(), l.rows.len(), "{} {}", ed.id, p.loc);
                    for (a, b) in rows.iter().zip(&l.rows) {
                        assert_eq!(a.keys, b.keys, "{} {}", ed.id, p.loc);
                        assert_eq!(a.values, b.values, "{} {} {:?}", ed.id, p.loc, a.keys);
                        assert_eq!(a.verify, b.verify, "{} {} {:?}", ed.id, p.loc, a.keys);
                    }
                    tables += 1;
                    cells_n += cells(&g, &node).unwrap().len();
                }
            }
        }
        assert!(tables > 100 && cells_n > 2000, "{tables} tables, {cells_n} cells");
    }

    /// A key is one node however many tables use it, and a lookup is a
    /// walk to one cell.
    #[test]
    fn keys_are_shared_and_a_lookup_walks_to_a_cell() {
        let (_d, g) = graph();
        seed_document(&g).unwrap();
        let df = crate::ids::node("k:species/DFL");
        let tables: std::collections::BTreeSet<NodeRef> = g
            .edges_at(&df, Some(kinds::CELL))
            .unwrap()
            .into_iter()
            .filter_map(|e| e.role("table"))
            .collect();
        assert!(tables.len() >= 4, "DFL keys {} tables", tables.len());
        let h = CodeHigraph::read(&g).unwrap();
        let t = h.node("l:NDS 2024/Table 2.3.2#0").expect("CD table");
        let lib = crate::catalog().edition("NDS 2024").unwrap().provision("Table 2.3.2").unwrap().lookups[0].value(&["ten_years"], "CD");
        assert_eq!(lookup(&g, &t, &["ten_years"], "CD").unwrap(), lib);
        assert_eq!(lib, Some(1.0));
    }
}
