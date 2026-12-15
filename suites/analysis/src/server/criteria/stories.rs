//! The seismic sheet's story table on the graph (ADR 0072).
//!
//! A level is a node of its project (`story.level`), a row is a node of its
//! level (`story.at`), and the component a row weighs is a link to the
//! Building loads surface (`story.uses`), not a name in a payload. Each
//! record holds only what the engineer typed for it: a level its name and
//! height, a row its note, area, typed psf and whether it is storage. The
//! nodes are content-addressed by (project, id), so a row keeps one node
//! for life and a later link (an area measured in Drafting) has something
//! stable to point at. They belong to the project, like picks: an older
//! criteria revision shows today's table.

use std::collections::{HashMap, HashSet};

use ses_criteria::{SeismicBuildingCriteria, StoryItem, StoryLevel};
use ses_ports::migrate::content_id;
use ses_ports::{Edge, Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, SesResult, spaces};

use crate::kinds;

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct LevelRec {
    #[n(0)]
    id: String,
    #[n(1)]
    name: String,
    #[n(2)]
    elevation_ft: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct ItemRec {
    #[n(0)]
    id: String,
    #[n(1)]
    name: String,
    #[n(2)]
    psf: Option<f64>,
    #[n(3)]
    area_ft2: Option<f64>,
    #[n(4)]
    storage: bool,
}

pub(crate) fn level_node(project: NodeRef, id: &str) -> NodeRef {
    NodeRef::new(spaces::STORY_LEVEL.id, content_id(&format!("story_level|{project}|{id}")))
}

pub(crate) fn item_node(project: NodeRef, id: &str) -> NodeRef {
    NodeRef::new(spaces::STORY_ITEM.id, content_id(&format!("story_item|{project}|{id}")))
}

fn order(i: usize) -> String {
    format!("{i:06}")
}

/// The project's story table. `surface_id` names a surface node's id.
pub(super) fn load(
    graph: &dyn Graph,
    project: &NodeRef,
    surface_id: &dyn Fn(&NodeRef) -> Option<String>,
) -> SesResult<(Vec<StoryLevel>, Vec<StoryItem>)> {
    let mut levels: Vec<(String, NodeRef, StoryLevel)> = Vec::new();
    for edge in graph.edges_at(project, Some(kinds::STORY_LEVEL))? {
        let Some(n) = edge.role("level") else { continue };
        if let Some(r) = graph.get_cbor::<LevelRec>(&n)? {
            let level = StoryLevel { id: r.id, name: r.name, elevation_ft: r.elevation_ft };
            levels.push((edge.attr("order").unwrap_or("").to_string(), n, level));
        }
    }
    levels.sort_by(|a, b| a.0.cmp(&b.0));
    let mut items: Vec<(String, StoryItem)> = Vec::new();
    for (_, ln, level) in &levels {
        for edge in graph.edges_at(ln, Some(kinds::STORY_AT))? {
            let Some(n) = edge.role("item") else { continue };
            let Some(r) = graph.get_cbor::<ItemRec>(&n)? else { continue };
            let surface = graph
                .follow(&n, kinds::STORY_USES, "surface")?
                .and_then(|s| surface_id(&s));
            items.push((
                edge.attr("order").unwrap_or("").to_string(),
                StoryItem {
                    id: r.id,
                    level: level.id.clone(),
                    surface,
                    psf: r.psf,
                    area_ft2: r.area_ft2,
                    name: r.name,
                    storage: r.storage,
                },
            ));
        }
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((
        levels.into_iter().map(|(_, _, l)| l).collect(),
        items.into_iter().map(|(_, i)| i).collect(),
    ))
}

/// Unlink every edge at `node` and delete it.
fn drop_node(graph: &dyn Graph, node: NodeRef, gone: &mut HashSet<ses_ports::EdgeId>, ops: &mut Vec<Op>) -> SesResult<()> {
    for e in graph.edges_at(&node, None)? {
        if gone.insert(e.id) {
            ops.push(Op::Unlink(e.id));
        }
    }
    ops.push(Op::Delete { node });
    Ok(())
}

/// Make `owner`-side edge `kind` from `node` match: one edge to `target`
/// with `attr` order (none when `target` is `None`). Unchanged: no op.
fn one_edge(
    have: Vec<Edge>,
    want: Option<NewEdge>,
    target_role: &str,
    gone: &mut HashSet<ses_ports::EdgeId>,
    ops: &mut Vec<Op>,
) {
    let same = |e: &Edge, w: &NewEdge| {
        let to = w.endpoints.iter().find(|p| p.role == target_role).map(|p| p.node);
        e.role(target_role) == to && w.attrs.iter().all(|(k, v)| e.attr(k) == Some(v.as_str()))
    };
    match &want {
        Some(w) if have.len() == 1 && same(&have[0], w) => {}
        _ => {
            for e in have {
                if gone.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
            if let Some(w) = want {
                ops.push(Op::Link(w));
            }
        }
    }
}

/// Ops that make the project's story table equal `sb`'s. `surfaces` maps a
/// surface id to the node it is stored at after this save. A row whose
/// level is not in the table is not kept.
pub(super) fn sync_ops(
    graph: &dyn Graph,
    project: NodeRef,
    sb: &SeismicBuildingCriteria,
    surfaces: &HashMap<String, NodeRef>,
) -> SesResult<Vec<Op>> {
    let mut ops = Vec::new();
    let mut gone = HashSet::new();
    let mut have_levels = HashSet::new();
    let mut have_items = HashSet::new();
    for edge in graph.edges_at(&project, Some(kinds::STORY_LEVEL))? {
        let Some(ln) = edge.role("level") else { continue };
        have_levels.insert(ln);
        for e in graph.edges_at(&ln, Some(kinds::STORY_AT))? {
            if let Some(i) = e.role("item") {
                have_items.insert(i);
            }
        }
    }

    let mut kept_levels = HashSet::new();
    for (i, l) in sb.levels.iter().enumerate() {
        let node = level_node(project, &l.id);
        if !kept_levels.insert(node) {
            continue; // a repeated id
        }
        let rec = LevelRec { id: l.id.clone(), name: l.name.clone(), elevation_ft: l.elevation_ft };
        if graph.get_cbor::<LevelRec>(&node)?.as_ref() != Some(&rec) {
            ops.push(Op::put_cbor(node, &rec)?);
        }
        let have = graph.edges_at(&node, Some(kinds::STORY_LEVEL))?;
        let want = NewEdge::new(
            kinds::STORY_LEVEL,
            vec![Endpoint::new("level", node), Endpoint::new("project", project)],
        )
        .attr("order", order(i));
        one_edge(have, Some(want), "project", &mut gone, &mut ops);
    }

    let mut kept_items = HashSet::new();
    for (i, it) in sb.items.iter().enumerate() {
        let level = level_node(project, &it.level);
        if !kept_levels.contains(&level) {
            continue;
        }
        let node = item_node(project, &it.id);
        if !kept_items.insert(node) {
            continue;
        }
        let rec = ItemRec {
            id: it.id.clone(),
            name: it.name.clone(),
            psf: it.psf,
            area_ft2: it.area_ft2,
            storage: it.storage,
        };
        if graph.get_cbor::<ItemRec>(&node)?.as_ref() != Some(&rec) {
            ops.push(Op::put_cbor(node, &rec)?);
        }
        let at = NewEdge::new(
            kinds::STORY_AT,
            vec![Endpoint::new("item", node), Endpoint::new("level", level)],
        )
        .attr("order", order(i));
        one_edge(graph.edges_at(&node, Some(kinds::STORY_AT))?, Some(at), "level", &mut gone, &mut ops);
        let uses = it.surface.as_ref().and_then(|s| surfaces.get(s)).map(|s| {
            NewEdge::new(
                kinds::STORY_USES,
                vec![Endpoint::new("item", node), Endpoint::new("surface", *s)],
            )
        });
        one_edge(graph.edges_at(&node, Some(kinds::STORY_USES))?, uses, "surface", &mut gone, &mut ops);
    }

    for n in have_items.into_iter().filter(|n| !kept_items.contains(n)) {
        drop_node(graph, n, &mut gone, &mut ops)?;
    }
    for n in have_levels.into_iter().filter(|n| !kept_levels.contains(n)) {
        drop_node(graph, n, &mut gone, &mut ops)?;
    }
    Ok(ops)
}
