//! Shared picks: one decision, one node, many readers (ADR 0047).
//!
//! A shared value ([`crate::values`]) is a number. Some project decisions
//! are a choice instead: the roof diaphragm is flexible, the seismic
//! system is row A.15 of Table 12.2-1. Such a choice is never a string in
//! a payload; it is two library nodes and one edge:
//!
//! * The **criteria library** (space `criteria_library`): one node per
//!   criterion and per option, content-addressed by id, tied by
//!   `criterion.option`. An option may `value.cites` the provision that
//!   defines it (12.3.1.1 for flexible).
//! * A **pick** (space `criteria_pick`): one node per (owner, criterion),
//!   content-addressed, with `pick.of` to the owner and `pick.is` to the
//!   chosen option. Its record holds only the option's label (so its
//!   version moves exactly when the choice moves) and whether the owner
//!   chose it or took the library default.
//!
//! A calc links to the pick node like it links to a value node (the same
//! `calc.link` edge), reads the option's id through `pick.is`, and goes
//! stale when the pick's version moves.

use minicbor::{Decode, Encode};
use ses_ports::{Endpoint, Graph, GraphExt, GraphResult, NewEdge, NodeRef, Op, migrate::content_id, spaces};

use crate::registry::kinds;

/// A criterion or option node in the criteria library.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LibraryRec {
    #[n(0)]
    pub id: String,
    #[n(1)]
    pub label: String,
}

/// A pick node's record.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PickRec {
    /// The chosen option's label (`Flexible`).
    #[n(0)]
    pub label: String,
    /// The owner took the library default rather than choosing.
    #[n(1)]
    pub by_default: bool,
}

/// The library node of criterion `id`.
pub fn criterion_node(id: &str) -> NodeRef {
    NodeRef::new(spaces::CRITERIA_LIBRARY.id, content_id(&format!("criterion|{id}")))
}

/// The library node of option `option` of criterion `criterion`.
pub fn option_node(criterion: &str, option: &str) -> NodeRef {
    NodeRef::new(spaces::CRITERIA_LIBRARY.id, content_id(&format!("option|{criterion}|{option}")))
}

/// The pick node of `owner` for `criterion`.
pub fn pick_node(owner: NodeRef, criterion: &str) -> NodeRef {
    NodeRef::new(spaces::CRITERIA_PICK.id, content_id(&format!("pick|{owner}|{criterion}")))
}

/// What an owner wants one pick to be.
#[derive(Debug, Clone, PartialEq)]
pub struct WantedPick {
    pub criterion: String,
    pub criterion_label: String,
    pub option: String,
    pub option_label: String,
    pub by_default: bool,
    /// Provisions the option cites (skipped when not in the graph).
    pub cites: Vec<NodeRef>,
}

/// A pick as readers see it.
#[derive(Debug, Clone, PartialEq)]
pub struct SharedPick {
    pub node: NodeRef,
    pub criterion: String,
    pub criterion_label: String,
    pub option: String,
    pub label: String,
    pub by_default: bool,
    pub version: u64,
}

/// One pick node, with its criterion and option read through the edges.
pub fn read_pick(graph: &dyn Graph, node: &NodeRef) -> GraphResult<Option<SharedPick>> {
    if node.space != spaces::CRITERIA_PICK.id {
        return Ok(None);
    }
    let Some(rec) = graph.get_cbor::<PickRec>(node)? else {
        return Ok(None);
    };
    let Some(option) = graph.follow(node, kinds::PICK_IS, "option")? else {
        return Ok(None);
    };
    let Some(opt) = graph.get_cbor::<LibraryRec>(&option)? else {
        return Ok(None);
    };
    let Some(criterion) = graph.follow(&option, kinds::CRITERION_OPTION, "criterion")? else {
        return Ok(None);
    };
    let Some(crit) = graph.get_cbor::<LibraryRec>(&criterion)? else {
        return Ok(None);
    };
    Ok(Some(SharedPick {
        node: *node,
        criterion: crit.id,
        criterion_label: crit.label,
        option: opt.id,
        label: rec.label,
        by_default: rec.by_default,
        version: graph.version(node)?,
    }))
}

/// Every pick an owner has, by criterion.
pub fn picks_of(graph: &dyn Graph, owner: &NodeRef) -> GraphResult<Vec<SharedPick>> {
    let mut out = Vec::new();
    for edge in graph.edges_at(owner, Some(kinds::PICK_OF))? {
        let Some(p) = edge.role("pick") else { continue };
        if let Some(pick) = read_pick(graph, &p)? {
            out.push(pick);
        }
    }
    out.sort_by(|a, b| a.criterion.cmp(&b.criterion));
    Ok(out)
}

/// Ops that put a library node at `node` if it is missing or reads
/// differently, with `extra` ops for a new node.
fn ensure(graph: &dyn Graph, node: NodeRef, rec: &LibraryRec, ops: &mut Vec<Op>) -> GraphResult<bool> {
    match graph.get_cbor::<LibraryRec>(&node)? {
        Some(have) if have == *rec => Ok(false),
        Some(_) => {
            ops.push(Op::put_cbor(node, rec)?);
            Ok(false)
        }
        None => {
            ops.push(Op::put_cbor(node, rec)?);
            Ok(true)
        }
    }
}

/// Ops that make `owner`'s picks equal `wanted`: the library nodes a pick
/// needs (written once, then shared by every owner), a pick node per
/// criterion, and `pick.is` moved when the choice moves. Unchanged picks
/// get no op. Picks for criteria no longer wanted are deleted.
pub fn sync_picks(graph: &dyn Graph, owner: NodeRef, wanted: &[WantedPick]) -> GraphResult<Vec<Op>> {
    let mut ops = Vec::new();
    let mut made: Vec<NodeRef> = Vec::new();
    let mut kept = std::collections::HashSet::new();
    for w in wanted {
        let crit = criterion_node(&w.criterion);
        if !made.contains(&crit) {
            ensure(graph, crit, &LibraryRec { id: w.criterion.clone(), label: w.criterion_label.clone() }, &mut ops)?;
            made.push(crit);
        }
        let opt = option_node(&w.criterion, &w.option);
        if !made.contains(&opt) {
            let new = ensure(graph, opt, &LibraryRec { id: w.option.clone(), label: w.option_label.clone() }, &mut ops)?;
            if new {
                ops.push(Op::Link(NewEdge::new(
                    kinds::CRITERION_OPTION,
                    vec![Endpoint::new("criterion", crit), Endpoint::new("option", opt)],
                )));
                for c in &w.cites {
                    if graph.get(c)?.is_some() {
                        ops.push(Op::Link(NewEdge::new(
                            kinds::CITES,
                            vec![Endpoint::new("value", opt), Endpoint::new("provision", *c)],
                        )));
                    }
                }
            }
            made.push(opt);
        }
        let pick = pick_node(owner, &w.criterion);
        kept.insert(pick);
        let rec = PickRec { label: w.option_label.clone(), by_default: w.by_default };
        let have = graph.get_cbor::<PickRec>(&pick)?;
        let is = graph.edges_at(&pick, Some(kinds::PICK_IS))?;
        let points_right = is.len() == 1 && is[0].role("option") == Some(opt);
        // The record is rewritten whenever the choice moves, so the pick's
        // version moves with it even if two options share a label.
        if have.as_ref() != Some(&rec) || !points_right {
            ops.push(Op::put_cbor(pick, &rec)?);
        }
        if have.is_none() {
            ops.push(Op::Link(NewEdge::new(
                kinds::PICK_OF,
                vec![Endpoint::new("pick", pick), Endpoint::new("owner", owner)],
            )));
        }
        if !points_right {
            ops.extend(is.into_iter().map(|e| Op::Unlink(e.id)));
            ops.push(Op::Link(NewEdge::new(
                kinds::PICK_IS,
                vec![Endpoint::new("pick", pick), Endpoint::new("option", opt)],
            )));
        }
    }
    for edge in graph.edges_at(&owner, Some(kinds::PICK_OF))? {
        let Some(p) = edge.role("pick") else { continue };
        if kept.contains(&p) {
            continue;
        }
        for e in graph.edges_at(&p, None)? {
            ops.push(Op::Unlink(e.id));
        }
        ops.push(Op::Delete { node: p });
    }
    Ok(ops)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph() -> (tempfile::TempDir, ses_graph::GraphDb) {
        let dir = tempfile::tempdir().unwrap();
        let g = ses_graph::GraphDb::open(dir.path()).unwrap();
        ses_ports::Graph::declare(&g, &[spaces::CRITERIA_LIBRARY, spaces::CRITERIA_PICK, spaces::ANALYSIS_CRITERIA]).unwrap();
        (dir, g)
    }

    fn want(option: &str, label: &str) -> WantedPick {
        WantedPick {
            criterion: "roof_diaphragm".into(),
            criterion_label: "Roof diaphragm".into(),
            option: option.into(),
            option_label: label.into(),
            by_default: false,
            cites: vec![],
        }
    }

    #[test]
    fn a_pick_is_an_edge_to_a_shared_option_and_moves_its_version() {
        let (_d, g) = graph();
        let owner = NodeRef::new(spaces::ANALYSIS_CRITERIA.id, 7);
        g.apply(vec![Op::put_cbor(owner, &LibraryRec { id: "p".into(), label: "p".into() }).unwrap()]).unwrap();
        g.apply(sync_picks(&g, owner, &[want("flexible", "Flexible")]).unwrap()).unwrap();
        let p = picks_of(&g, &owner).unwrap();
        assert_eq!((p.len(), p[0].option.as_str(), p[0].criterion.as_str()), (1, "flexible", "roof_diaphragm"));
        let v1 = p[0].version;

        assert!(sync_picks(&g, owner, &[want("flexible", "Flexible")]).unwrap().is_empty(), "unchanged: no op");

        g.apply(sync_picks(&g, owner, &[want("rigid", "Rigid")]).unwrap()).unwrap();
        let p = picks_of(&g, &owner).unwrap();
        assert_eq!(p[0].option, "rigid");
        assert!(p[0].version > v1, "the pick's version moves with the choice");
        assert_eq!(g.edges_at(&p[0].node, Some(kinds::PICK_IS)).unwrap().len(), 1);

        g.apply(sync_picks(&g, owner, &[]).unwrap()).unwrap();
        assert!(picks_of(&g, &owner).unwrap().is_empty());
        assert!(g.get(&option_node("roof_diaphragm", "rigid")).unwrap().is_some(), "the library stays");
    }
}
