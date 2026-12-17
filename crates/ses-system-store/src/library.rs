//! Each project owns its library (ADR 0101).
//!
//! The office library is a source, not a shared store. Using a prototype
//! in a project copies it (with its parents and the prototypes it holds)
//! into the project under the project's own id, `@<project>/<id>`. The
//! project owns the copy, like an owned value: the office has no hold on
//! it and cannot change it. The copy keeps a `proto.came_from` link to
//! the version it was copied from, like a weak reference: it records
//! where the copy came from, and only lets the project see that the
//! source has moved on ([`CameFrom::changed`]). Nothing changes unless the
//! project takes it ([`take_update`]).
//!
//! A project sees [`library`]: its own copies under their plain ids, then
//! the office prototypes it has no copy of yet (offered, copied on use).
//! It never sees another project's copies; [`copy_from_project`] brings
//! one in on purpose. This crate has no domain words.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::migrate::link_id;
use ses_ports::{Edge, Endpoint, Graph, NewEdge, NodeRef, Op, SesError, SesResult};
use ses_system::{ProtoRef, Protos, Prototype};

use crate::protos::{self, kinds, load_protos, made_from, proto_node, save_proto};

fn invalid(m: impl Into<String>) -> SesError {
    SesError::Invalid(m.into())
}

/// Project `project`'s own id for prototype `base`.
pub fn owned(project: NodeRef, base: &str) -> ProtoRef {
    ProtoRef::new(format!("@{project}/{}", base_str(base)))
}

fn base_str(id: &str) -> &str {
    match id.strip_prefix('@') {
        Some(rest) => rest.split_once('/').map(|(_, b)| b).unwrap_or(rest),
        None => id,
    }
}

/// The plain id a person sees: `family/name` for a project's copy
/// and for the office's own.
pub fn base(id: &ProtoRef) -> ProtoRef {
    ProtoRef::new(base_str(id.as_str()))
}

/// The project that owns `id`, or `None` for the office library.
pub fn owner(id: &ProtoRef) -> Option<NodeRef> {
    let rest = id.as_str().strip_prefix('@')?;
    rest.split_once('/')?.0.parse().ok()
}

/// What a project's copy came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameFrom {
    /// The source's full id (an office id, or another project's copy).
    pub from: ProtoRef,
    /// The source's version when copied, or when last taken.
    pub at: u64,
    /// The source's version now (0 when it is gone).
    pub now: u64,
}

impl CameFrom {
    /// The source has moved on since it was copied: offer the update.
    pub fn changed(&self) -> bool {
        self.now > self.at
    }
}

/// What `id` (a full id) came from, when it is a copy.
pub fn came_from(graph: &dyn Graph, id: &ProtoRef) -> SesResult<Option<CameFrom>> {
    let node = proto_node(id);
    for e in graph.edges_at(&node, Some(kinds::CAME_FROM))? {
        if e.role("proto") != Some(node) {
            continue;
        }
        let Some(from) = e.role("from") else { continue };
        let Some(rec) = record_id(graph, from)? else {
            continue;
        };
        return Ok(Some(CameFrom {
            from: rec,
            at: e.attr("version").and_then(|v| v.parse().ok()).unwrap_or(0),
            now: graph.version(&from)?,
        }));
    }
    Ok(None)
}

fn record_id(graph: &dyn Graph, node: NodeRef) -> SesResult<Option<ProtoRef>> {
    protos::proto_id_of(graph, node)
}

fn came_from_edge(copy: &ProtoRef, from: &ProtoRef, version: u64) -> Edge {
    // The version is not part of the edge's id: taking an update rewrites
    // the attribute.
    let new = NewEdge::new(
        kinds::CAME_FROM,
        vec![
            Endpoint::new("proto", proto_node(copy)),
            Endpoint::new("from", proto_node(from)),
        ],
    );
    Edge {
        id: link_id(&new),
        kind: new.kind,
        endpoints: new.endpoints,
        attrs: [("version".to_string(), version.to_string())].into(),
    }
}

/// One prototype of a project's library, as the project sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The full id to write with.
    pub id: ProtoRef,
    /// The project owns a copy (false: offered from the office, copied on
    /// first use).
    pub own: bool,
    pub came_from: Option<CameFrom>,
}

/// What project `project` sees, under plain ids: its own copies, then
/// the office prototypes it has none of. Never another project's.
pub struct Library {
    pub protos: Protos,
    pub entries: BTreeMap<ProtoRef, Entry>,
}

impl Library {
    /// The full id behind plain id `base`.
    pub fn full(&self, base: &ProtoRef) -> Option<&ProtoRef> {
        self.entries.get(base).map(|e| &e.id)
    }

    pub fn owns(&self, base: &ProtoRef) -> bool {
        self.entries.get(base).is_some_and(|e| e.own)
    }
}

fn renamed(p: &Prototype) -> Prototype {
    let mut q = p.clone();
    q.id = base(&p.id);
    q.from = p.from.as_ref().map(base);
    for u in &mut q.uses {
        u.proto = base(&u.proto);
    }
    q
}

/// Project `project`'s library (see [`Library`]).
pub fn library(graph: &dyn Graph, project: NodeRef) -> SesResult<Library> {
    let all = load_protos(graph)?;
    library_from(graph, project, &all)
}

/// [`library`] from prototypes already read.
pub fn library_from(graph: &dyn Graph, project: NodeRef, all: &Protos) -> SesResult<Library> {
    let mut list = Vec::new();
    let mut entries = BTreeMap::new();
    let mut nodes: BTreeMap<NodeRef, ProtoRef> = BTreeMap::new();
    for id in all.protos.keys() {
        nodes.insert(proto_node(id), id.clone());
    }
    for (id, p) in &all.protos {
        if owner(id) != Some(project) {
            continue;
        }
        let node = proto_node(id);
        let mut cf = None;
        for e in graph.edges_at(&node, Some(kinds::CAME_FROM))? {
            if e.role("proto") == Some(node)
                && let Some(from) = e.role("from")
                && let Some(src) = nodes.get(&from)
            {
                cf = Some(CameFrom {
                    from: src.clone(),
                    at: e.attr("version").and_then(|v| v.parse().ok()).unwrap_or(0),
                    now: graph.version(&from)?,
                });
            }
        }
        list.push(renamed(p));
        entries.insert(
            base(id),
            Entry {
                id: id.clone(),
                own: true,
                came_from: cf,
            },
        );
    }
    for (id, p) in &all.protos {
        if owner(id).is_some() || entries.contains_key(id) {
            continue;
        }
        list.push(p.clone());
        entries.insert(
            id.clone(),
            Entry {
                id: id.clone(),
                own: false,
                came_from: None,
            },
        );
    }
    Ok(Library {
        protos: Protos::new(list).map_err(invalid)?,
        entries,
    })
}

/// Copy `src` (a full id) into `project`, its parents and held
/// prototypes first (each adopted, not replaced). With `replace`, an
/// existing copy of `src` itself is written over (taking an update).
fn copy(
    graph: &dyn Graph,
    all: &Protos,
    src: &ProtoRef,
    project: NodeRef,
    replace: bool,
    seen: &mut BTreeSet<ProtoRef>,
) -> SesResult<ProtoRef> {
    let to = owned(project, src.as_str());
    if !seen.insert(src.clone()) {
        return Ok(to);
    }
    let exists = graph.version(&proto_node(&to))? != 0;
    if exists && !replace {
        return Ok(to);
    }
    let p = all
        .get(src)
        .ok_or_else(|| invalid(format!("there is no prototype {}", base(src))))?;
    let mut q = p.clone();
    q.id = to.clone();
    if let Some(f) = &p.from {
        q.from = Some(adopt_full(graph, all, f, project, seen)?);
    }
    for u in &mut q.uses {
        u.proto = adopt_full(graph, all, &u.proto, project, seen)?;
    }
    save_proto(graph, &q)?;
    let v = graph.version(&proto_node(src))?;
    graph.apply(vec![Op::LinkAs(came_from_edge(&to, src, v))])?;
    Ok(to)
}

/// `id` as the project's own: itself when the project owns it, else its
/// copy (made now when there is none).
fn adopt_full(
    graph: &dyn Graph,
    all: &Protos,
    id: &ProtoRef,
    project: NodeRef,
    seen: &mut BTreeSet<ProtoRef>,
) -> SesResult<ProtoRef> {
    if owner(id) == Some(project) {
        return Ok(id.clone());
    }
    let to = owned(project, id.as_str());
    if graph.version(&proto_node(&to))? != 0 {
        return Ok(to);
    }
    // A plain id copies the office's; another project's id copies that.
    copy(graph, all, id, project, false, seen)
}

/// Project `project`'s own copy of plain id `base` (the office's), copied
/// in now when the project has none. Answers the full id to write with.
pub fn adopt(graph: &dyn Graph, project: NodeRef, base_id: &ProtoRef) -> SesResult<ProtoRef> {
    let to = owned(project, base_id.as_str());
    if graph.version(&proto_node(&to))? != 0 {
        return Ok(to);
    }
    let all = load_protos(graph)?;
    let src = base(base_id);
    copy(graph, &all, &src, project, false, &mut BTreeSet::new())
}

/// Take the newer version of what `base` was copied from, over the
/// project's copy. Things made from it then show as out of date, each
/// updated on its own. Answers the copy's new version.
pub fn take_update(graph: &dyn Graph, project: NodeRef, base_id: &ProtoRef) -> SesResult<u64> {
    let id = owned(project, base_id.as_str());
    let cf = came_from(graph, &id)?
        .ok_or_else(|| invalid(format!("{base_id} was not copied from anywhere")))?;
    if cf.now == 0 {
        return Err(invalid(format!("what {base_id} was copied from is gone")));
    }
    let all = load_protos(graph)?;
    copy(graph, &all, &cf.from, project, true, &mut BTreeSet::new())?;
    Ok(graph.version(&proto_node(&id))?)
}

/// Copy project `source`'s own `base` into `project` (the same copy step,
/// with the other project as the source). Refuses one the project has.
pub fn copy_from_project(
    graph: &dyn Graph,
    project: NodeRef,
    source: NodeRef,
    base_id: &ProtoRef,
) -> SesResult<ProtoRef> {
    if source == project {
        return Err(invalid("That is this project"));
    }
    let src = owned(source, base_id.as_str());
    if graph.version(&proto_node(&src))? == 0 {
        return Err(invalid(format!("That project has no {base_id}")));
    }
    let to = owned(project, base_id.as_str());
    if graph.version(&proto_node(&to))? != 0 {
        return Err(invalid(format!(
            "This project already has {base_id}; take an update instead"
        )));
    }
    let all = load_protos(graph)?;
    copy(graph, &all, &src, project, false, &mut BTreeSet::new())
}

/// Save the project's `base` to the office library, a deliberate step:
/// its parents and held prototypes go first when the office lacks them.
/// The copy then counts as taken from that office version. Answers the
/// office version.
pub fn save_to_office(graph: &dyn Graph, project: NodeRef, base_id: &ProtoRef) -> SesResult<u64> {
    let all = load_protos(graph)?;
    to_office(graph, &all, project, &owned(project, base_id.as_str()))
}

fn to_office(graph: &dyn Graph, all: &Protos, project: NodeRef, id: &ProtoRef) -> SesResult<u64> {
    let p = all
        .get(id)
        .ok_or_else(|| invalid(format!("This project has no {}", base(id))))?;
    let mut q = p.clone();
    q.id = base(id);
    if let Some(f) = &p.from {
        let fb = base(f);
        if graph.version(&proto_node(&fb))? == 0 {
            to_office(graph, all, project, f)?;
        }
        q.from = Some(fb);
    }
    for u in &mut q.uses {
        let ub = base(&u.proto);
        if graph.version(&proto_node(&ub))? == 0 {
            to_office(graph, all, project, &u.proto)?;
        }
        u.proto = ub;
    }
    let v = save_proto(graph, &q)?;
    let own = owned(project, id.as_str());
    graph.apply(vec![Op::LinkAs(came_from_edge(&own, &q.id, v))])?;
    Ok(v)
}

/// Point every thing in `things` that is made from a prototype the
/// project does not own at the project's copy (made now when missing).
/// Projects that drew before ADR 0101 get their copies once this way.
/// Answers how many things moved.
pub fn adopt_things(
    graph: &dyn Graph,
    project: NodeRef,
    things: impl IntoIterator<Item = NodeRef>,
) -> SesResult<usize> {
    let mut ops = Vec::new();
    let mut n = 0;
    for thing in things {
        let Some(made) = made_from(graph, thing)? else {
            continue;
        };
        if owner(&made.proto) == Some(project) {
            continue;
        }
        let to = adopt(graph, project, &made.proto)?;
        let v = graph.version(&proto_node(&to))?;
        ops.push(Op::Unlink(protos::of_edge(thing, &made.proto, 0).id));
        ops.push(Op::LinkAs(protos::of_edge(thing, &to, v)));
        n += 1;
    }
    if !ops.is_empty() {
        graph.apply(ops)?;
    }
    Ok(n)
}
