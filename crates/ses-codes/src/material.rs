//! A wood material as a higraph (ADR 0106, plan stage D).
//!
//! Drawn over the table cells ([`crate::cells`]), nothing stored. The
//! material is a species key node (`species` `DFL`). Its blob holds:
//!
//! * the grades its reference tables key on, together with the species (region 0);
//! * one **orthogonal region** per adjustment factor table of the edition
//!   (load duration CD, wet service CM, temperature Ct, incising Ci,
//!   repetitive Cr, size CF, creep Kcr...). A state of a region is one row
//!   of its table. Being in one state of every region at once is one
//!   service condition, and the adjusted value is the reference value times
//!   the factor of each state: Harel's AND-decomposition, read as the NDS
//!   reads it (4.3.1).
//!
//! A factor table is one of the edition's tables that does not key on
//! species and whose outputs are factors (`C…` or `K…`). A table that is
//! keyed on the species is the material's own (reference values, G).

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::describe::{GraphPart, NodeInfo};
use ses_ports::{Graph, GraphExt, GraphResult, NodeRef};

use crate::cells::{CellAt, cells};
use crate::registry::kinds;
use crate::store::LibRec;

/// Region of a material blob that holds its grades.
pub const GRADES: u64 = 0;

/// The suite name the node editor colours these by.
pub const SUITE: &str = "codes";

/// One table read for the material.
#[derive(Debug, Clone)]
pub struct Table {
    pub node: NodeRef,
    pub loc: String,
    pub axes: Vec<String>,
    pub outputs: Vec<String>,
    pub cells: Vec<CellAt>,
}

/// A material: its own tables and the factor regions that adjust it.
#[derive(Debug, Clone)]
pub struct Material {
    pub edition: String,
    pub species: NodeRef,
    pub species_text: String,
    pub grades: BTreeSet<String>,
    pub own: Vec<Table>,
    pub regions: Vec<Table>,
}

fn is_factor(out: &str) -> bool {
    let mut c = out.chars();
    matches!(c.next(), Some('C' | 'K')) && c.next().is_some()
}

fn table_of(graph: &dyn Graph, node: NodeRef) -> GraphResult<Option<(String, Table)>> {
    let Some(LibRec::Lookup { edition, loc, axes, outputs, .. }) = graph.get_cbor::<LibRec>(&node)? else {
        return Ok(None);
    };
    let cells = cells(graph, &node)?;
    Ok(Some((edition, Table { node, loc, axes, outputs, cells })))
}

/// The material `species` (a key text, `DFL`) in `edition`; `None` when
/// no table of the edition keys on it.
pub fn wood(graph: &dyn Graph, edition: &str, species: &str) -> GraphResult<Option<Material>> {
    let sp = crate::ids::node(&format!("k:species/{species}"));
    // Its own tables: every table a cell of which is keyed on the species.
    let mut own_nodes = BTreeSet::new();
    for e in graph.edges_at(&sp, Some(kinds::CELL))? {
        if let Some(t) = e.role("table") {
            own_nodes.insert(t);
        }
    }
    let mut own = Vec::new();
    let mut grades = BTreeSet::new();
    for t in own_nodes {
        let Some((ed, mut table)) = table_of(graph, t)? else { continue };
        if ed != edition {
            continue;
        }
        let si = table.axes.iter().position(|a| a == "species");
        table.cells.retain(|c| si.is_none_or(|i| c.keys.get(i).is_some_and(|k| k.eq_ignore_ascii_case(species))));
        if let Some(gi) = table.axes.iter().position(|a| a == "grade") {
            grades.extend(table.cells.iter().filter_map(|c| c.keys.get(gi).cloned()));
        }
        own.push(table);
    }
    if own.is_empty() {
        return Ok(None);
    }
    // Factor tables of the edition: every lookup of the edition that does
    // not key on species and gives factors.
    let mut regions = Vec::new();
    let library = crate::higraph::CodeHigraph::cached(graph)?;
    for (node, rec) in library.records() {
        let node = *node;
        let LibRec::Lookup { edition: ed, axes, outputs, .. } = rec else {
            continue;
        };
        if ed != edition || axes.iter().any(|a| a == "species") || !outputs.iter().all(|o| is_factor(o)) {
            continue;
        }
        if let Some((_, t)) = table_of(graph, node)? {
            regions.push(t);
        }
    }
    regions.sort_by(|a, b| a.loc.cmp(&b.loc).then(a.outputs.cmp(&b.outputs)));
    Ok(Some(Material {
        edition: edition.into(),
        species: sp,
        species_text: species.into(),
        grades,
        own,
        regions,
    }))
}

/// The material `species` in the newest edition that tables it: among
/// the editions whose tables key on it, the one no other of them
/// supersedes.
pub fn current(graph: &dyn Graph, species: &str) -> GraphResult<Option<Material>> {
    let sp = crate::ids::node(&format!("k:species/{species}"));
    let mut eds = BTreeSet::new();
    for e in graph.edges_at(&sp, Some(kinds::CELL))? {
        if let Some(t) = e.role("table")
            && let Some(LibRec::Lookup { edition, .. }) = graph.get_cbor::<LibRec>(&t)?
        {
            eds.insert(edition);
        }
    }
    let superseded: BTreeSet<String> = eds
        .iter()
        .filter_map(|ed| {
            let node = crate::ids::node(&format!("e:{ed}"));
            let olds: Vec<String> = graph
                .edges_at(&node, Some(kinds::SUPERSEDES))
                .ok()?
                .into_iter()
                .filter(|e| e.role("new") == Some(node))
                .filter_map(|e| e.role("old"))
                .filter_map(|o| match graph.get_cbor::<LibRec>(&o).ok()? {
                    Some(LibRec::Edition { id, .. }) => Some(id),
                    _ => None,
                })
                .collect();
            Some(olds)
        })
        .flatten()
        .collect();
    match eds.iter().find(|e| !superseded.contains(*e)) {
        Some(ed) => wood(graph, ed, species),
        None => Ok(None),
    }
}

/// A node standing for one row of a table inside the material's picture
/// (never stored): a state of a region.
pub fn state_node(table: &NodeRef, keys: &[String]) -> NodeRef {
    crate::ids::node(&format!("state:{}:{}/{:016x}", table.space, table.id, crate::cells::ident(keys)))
}

fn fmt(v: Option<f64>) -> String {
    match v {
        Some(x) if x.fract() == 0.0 && x.abs() < 1e9 => format!("{x:.0}"),
        Some(x) => format!("{x}"),
        None => "-".into(),
    }
}

/// The material as a higraph for the node editor: the species blob with
/// its grades in region 0 and one orthogonal region per factor table,
/// each region a blob of its states (table rows).
pub fn part(m: &Material) -> GraphPart {
    let mut part = GraphPart::default();
    let mut info = NodeInfo::new(format!("{} ({})", m.species_text, m.edition), SUITE);
    info.subtitle = format!(
        "Wood material: {} grades, {} adjustment regions",
        m.grades.len(),
        m.regions.len()
    );
    for t in &m.own {
        info = info.fact("Own table", format!("{} ({})", t.loc, t.outputs.join(", ")));
    }
    part.nodes.insert(m.species, info);
    for g in &m.grades {
        let n = crate::ids::node(&format!("k:grade/{g}"));
        let mut gi = NodeInfo::new(g.clone(), SUITE);
        gi.subtitle = "Grade".into();
        // Its reference values, from the material's own tables.
        for t in &m.own {
            if let Some(i) = t.axes.iter().position(|a| a == "grade") {
                for c in t.cells.iter().filter(|c| c.keys.get(i) == Some(g)) {
                    gi = gi.fact(format!("{} ({})", c.output, t.loc), fmt(c.value));
                }
            }
        }
        part.nodes.insert(n, gi);
        part.blobs.push((m.species, n, Some(GRADES)));
    }
    for (r, t) in m.regions.iter().enumerate() {
        let region = r as u64 + 1;
        let mut ti = NodeInfo::new(format!("{} {}", t.outputs.join(", "), t.loc), SUITE);
        ti.subtitle = format!("Orthogonal region: one state per {}", t.axes.join(" and "));
        part.nodes.insert(t.node, ti);
        part.blobs.push((m.species, t.node, Some(region)));
        let mut rows: BTreeMap<(u32, Vec<String>), Vec<&CellAt>> = BTreeMap::new();
        for c in &t.cells {
            rows.entry((c.seq, c.keys.clone())).or_default().push(c);
        }
        for ((_, keys), cs) in rows {
            let s = state_node(&t.node, &keys);
            let mut si = NodeInfo::new(keys.join(" "), SUITE);
            si.subtitle = cs
                .iter()
                .map(|c| format!("{} = {}", c.output, fmt(c.value)))
                .collect::<Vec<_>>()
                .join(", ");
            if cs.iter().any(|c| c.verify) {
                si = si.fact("Check", "still marked ? against the printed copy");
            }
            part.nodes.insert(s, si);
            part.nests.push((s, t.node));
        }
    }
    part
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::seed_document;
    use ses_graph::GraphDb;

    #[test]
    fn douglas_fir_is_a_blob_with_grades_and_factor_regions() {
        let dir = tempfile::tempdir().unwrap();
        let g = GraphDb::open(dir.path()).unwrap();
        g.declare(&[crate::CODE_LIBRARY]).unwrap();
        seed_document(&g).unwrap();
        let m = wood(&g, "NDS 2024", "DFL").unwrap().expect("DF-L in NDS 2024");
        assert!(m.grades.contains("No2") && m.grades.contains("SS"), "{:?}", m.grades);
        let reference = m.own.iter().find(|t| t.loc == "Table 4A").expect("Table 4A is its own");
        let fb = reference
            .cells
            .iter()
            .find(|c| c.output == "Fb" && c.keys == ["DFL", "No2"])
            .and_then(|c| c.value);
        assert_eq!(fb, Some(900.0));
        let names: Vec<_> = m.regions.iter().map(|t| t.outputs.join(",")).collect();
        for want in ["CD", "Ci", "Cr", "Kcr"] {
            assert!(names.iter().any(|n| n == want), "no {want} region in {names:?}");
        }
        // Each region's states are its rows; CD has one per duration.
        let cd = m.regions.iter().find(|t| t.outputs == ["CD"]).unwrap();
        assert_eq!(cd.cells.len(), 6);
        let p = part(&m);
        assert!(p.blobs.iter().any(|(b, _, r)| *b == m.species && *r == Some(GRADES)));
        assert!(p.blobs.iter().filter(|(b, _, r)| *b == m.species && *r != Some(GRADES)).count() >= 4);
        // No other species leaks in.
        assert!(!m.own.iter().any(|t| t.cells.iter().any(|c| c.keys.iter().any(|k| k == "SPF"))));
        assert!(wood(&g, "NDS 2024", "NOPE").unwrap().is_none());
        assert_eq!(current(&g, "DFL").unwrap().unwrap().edition, "NDS 2024");
    }
}
