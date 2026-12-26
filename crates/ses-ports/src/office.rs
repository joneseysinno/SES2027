//! The office's defaults, and the copy each new project keeps (ADR 0215).
//!
//! The analysis suite owns what the record says. The project suite only
//! copies its bytes when it makes a project, so a later change to the
//! office's defaults cannot reach a project already under way.

use crate::error::SesResult;
use crate::graph::{Endpoint, Graph, GraphExt, NewEdge, Op};
use crate::node::{NodeRef, spaces};

/// start (role `start`) - project (role `project`): the office's defaults
/// as they were when the project was made. A project made before the office
/// set any has none.
pub const START: &str = "office.start";

/// The office's one defaults record.
pub fn defaults_node() -> NodeRef {
    NodeRef::new(spaces::OFFICE_DEFAULTS.id, 1)
}

/// Keep today's office defaults with the new `project`. Nothing when the
/// office has set none.
pub fn start_ops(graph: &dyn Graph, project: NodeRef) -> SesResult<Vec<Op>> {
    let Some(payload) = graph.get(&defaults_node())? else { return Ok(Vec::new()) };
    let start = graph.alloc_node(spaces::OFFICE_START)?;
    Ok(vec![
        Op::Put { node: start, payload, tags: Vec::new() },
        Op::Link(NewEdge::new(START, vec![Endpoint::new("start", start), Endpoint::new("project", project)])),
    ])
}

/// The record `project` was started with, still encoded.
pub fn started_with(graph: &dyn Graph, project: NodeRef) -> SesResult<Option<Vec<u8>>> {
    match graph.follow(&project, START, "start")? {
        Some(n) => Ok(graph.get(&n)?),
        None => Ok(None),
    }
}
