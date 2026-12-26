//! Prototypes, the things made from them, their values and connections
//! (ADR 0083).
//!
//! A prototype is one node (space `proto_def`), content-addressed by its
//! id, so it keeps its node for life. Its version is the node's version:
//! a change to it or to any item moves it. Every item (a value, a port, a
//! generator, a held prototype, a join, a note) is its own node (space
//! `proto_item`) tied by `proto.item`. Links are edges, never fields:
//!
//! | edge | from | to |
//! |---|---|---|
//! | `proto.derives` | prototype (`proto`) | its parent (`from`), attr `version` |
//! | `proto.is` | prototype (`proto`) | its kind (`kind`) |
//! | `proto.item` | prototype (`proto`) | item (`item`), attr `order` |
//! | `item.is` | port, generator or join item (`item`) | its kind (`kind`) |
//! | `item.uses` | held-prototype item (`item`) | that prototype (`proto`) |
//! | `proto.type` | prototype (`proto`) | its roles as a type (`type`) |
//! | `proto.of` | thing (`thing`) | the prototype it is made from (`proto`), attr `version` |
//! | `value.on` | override value (`value`) | the thing (`thing`), attr `name` |
//! | `conn.joins` | connection thing (`conn`) | each thing it joins (role = join role), attrs `<role>.port` |
//! | `proto.came_from` | a project's copy (`proto`) | what it was copied from (`from`), attr `version` |
//!
//! A thing made from a prototype pins the version it was made from. A
//! prototype changed later never rewrites its things: [`out_of_date`]
//! finds them. A connection is something physical: it is the `conn.joins`
//! hyperedge, and the edge names a thing of its own (`conn`) so it can
//! hold parts and smaller connections, be drawn, scheduled and checked.
//! This crate has no domain words.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::migrate::{content_id, link_id};
use ses_ports::{
    Edge, Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, spaces,
};
use ses_system::{
    Generator, Join, KindRef, Level, Param, PortDef, ProtoRef, Protos, Prototype, Rule, Thing,
    ThingId, Type, Use, ValueOf, kind_node, values_in, values_of,
};

use crate::{Saved, Store};
use ses_units::Length;

use crate::types::{load_type, save_type, type_node};

/// Edge kinds this module writes.
pub mod kinds {
    pub const DERIVES: &str = "proto.derives";
    pub const IS: &str = "proto.is";
    pub const ITEM: &str = "proto.item";
    pub const ITEM_IS: &str = "item.is";
    pub const USES: &str = "item.uses";
    pub const TYPE: &str = "proto.type";
    pub const OF: &str = "proto.of";
    pub const VALUE_ON: &str = "value.on";
    pub const JOINS: &str = "conn.joins";
    /// A project's copy (`proto`) to what it was copied from (`from`),
    /// attr `version` = the source's version when copied or last taken
    /// (ADR 0101). Provenance only: nothing acts through it.
    pub const CAME_FROM: &str = "proto.came_from";
}

/// The graph spaces this module writes.
pub const SPACES: &[ses_ports::SpaceDecl] = &[
    spaces::PROTO_DEF,
    spaces::PROTO_ITEM,
    spaces::VALUE_SET,
    spaces::TYPE_DEF,
    spaces::TYPE_ROLE,
    spaces::KIND_LIBRARY,
];

#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
struct ProtoRec {
    #[n(0)]
    id: String,
    #[n(1)]
    name: String,
    /// Empty when the parent's level stands.
    #[n(2)]
    level: String,
    #[n(3)]
    draw_by: String,
    #[n(4)]
    source: String,
    #[n(5)]
    checked: bool,
}

/// What an item is.
const PARAM: u8 = 0;
const PORT: u8 = 1;
const GEN: u8 = 2;
const USE: u8 = 3;
const JOIN: u8 = 4;
const NOTE: u8 = 5;
/// A value a held prototype gets (`name` = `$use|value`).
const SET: u8 = 6;
/// Which outer end a held connection's join takes (`name` = `$use|$join`).
const END: u8 = 7;

#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
struct ItemRec {
    #[n(0)]
    what: u8,
    #[n(1)]
    name: String,
    /// A value as typed, where a port is, a generator's rule, a note.
    #[n(2)]
    text: String,
    /// A port's quantities; a generator's role and size.
    #[n(3)]
    more: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
struct ValueRec {
    #[n(0)]
    name: String,
    #[n(1)]
    text: String,
}

/// The node of prototype `id`.
pub fn proto_node(id: &ProtoRef) -> NodeRef {
    NodeRef::new(
        spaces::PROTO_DEF.id,
        content_id(&format!("proto|{}", id.as_str())),
    )
}

fn item_node(id: &ProtoRef, what: u8, name: &str) -> NodeRef {
    NodeRef::new(
        spaces::PROTO_ITEM.id,
        content_id(&format!("proto-item|{}|{what}|{name}", id.as_str())),
    )
}

fn value_node(thing: NodeRef, name: &str) -> NodeRef {
    NodeRef::new(
        spaces::VALUE_SET.id,
        content_id(&format!("value|{thing}|{name}")),
    )
}

/// The type that holds a prototype's roles. Its id is apart from the
/// shipped types' ids.
fn roles_type_id(id: &ProtoRef) -> String {
    format!("proto:{}", id.as_str())
}

fn edge(kind: &str, ends: Vec<Endpoint>, attrs: &[(&str, String)]) -> Edge {
    let mut new = NewEdge::new(kind, ends);
    for (k, v) in attrs {
        new = new.attr(*k, v.clone());
    }
    Edge {
        id: link_id(&new),
        kind: new.kind,
        endpoints: new.endpoints,
        attrs: new.attrs,
    }
}

fn invalid(m: impl Into<String>) -> SesError {
    SesError::Invalid(m.into())
}

/// One item as it is stored, with the edges that belong to it.
struct Item {
    node: NodeRef,
    rec: ItemRec,
    edges: Vec<Edge>,
}

fn items_of(p: &Prototype) -> Vec<Item> {
    let mut out = Vec::new();
    let mut add = |what: u8,
                   name: String,
                   text: String,
                   more: Vec<String>,
                   links: Vec<(&str, &str, NodeRef)>| {
        let node = item_node(&p.id, what, &name);
        let edges = links
            .into_iter()
            .map(|(kind, role, to)| {
                edge(
                    kind,
                    vec![Endpoint::new("item", node), Endpoint::new(role, to)],
                    &[],
                )
            })
            .collect();
        out.push(Item {
            node,
            rec: ItemRec {
                what,
                name,
                text,
                more,
            },
            edges,
        });
    };
    for x in &p.params {
        add(PARAM, x.name.clone(), x.text.clone(), vec![], vec![]);
    }
    for x in &p.ports {
        add(
            PORT,
            x.name.clone(),
            x.at.clone(),
            x.carries.clone(),
            vec![(kinds::ITEM_IS, "kind", kind_node(x.kind.as_str()))],
        );
    }
    for x in &p.gens {
        // Said only by a sloped one, so the others keep their versions.
        let line = [x.starts.clone(), x.ends.clone(), x.lies()];
        let line = if line.iter().all(String::is_empty) { Vec::new() } else { line.to_vec() };
        add(
            GEN,
            x.name.clone(),
            x.rule.text(),
            [vec![
                x.role.clone(),
                x.size.clone(),
                x.runs.clone(),
                if x.flat { "flat".into() } else { String::new() },
                x.at.clone(),
                x.length.clone(),
                x.section.clone(),
            ], line].concat(),
            vec![(kinds::ITEM_IS, "kind", kind_node(x.kind.as_str()))],
        );
    }
    for x in &p.uses {
        add(
            USE,
            x.name.clone(),
            String::new(),
            vec![],
            vec![(kinds::USES, "proto", proto_node(&x.proto))],
        );
        for (k, v) in &x.set {
            add(SET, format!("{}|{k}", x.name), v.clone(), vec![], vec![]);
        }
        for (k, v) in &x.ends {
            add(END, format!("{}|{k}", x.name), v.clone(), vec![], vec![]);
        }
    }
    for x in &p.joins {
        add(
            JOIN,
            x.role.clone(),
            String::new(),
            vec![],
            vec![(kinds::ITEM_IS, "kind", kind_node(x.port.as_str()))],
        );
    }
    for (k, x) in p.notes.iter().enumerate() {
        add(NOTE, format!("{k:04}"), x.clone(), vec![], vec![]);
    }
    out
}

/// Write `p`. Unchanged nodes and edges are not written again, so an
/// unchanged prototype keeps its version. Items taken out are deleted.
/// Its roles are saved as a type (`proto.type`). Answers its version.
pub fn save_proto(graph: &dyn Graph, p: &Prototype) -> SesResult<u64> {
    graph.declare(SPACES)?;
    if p.id.as_str().trim().is_empty() {
        return Err(invalid("a prototype needs an id"));
    }
    if p.from.is_none() && p.kind.is_none() {
        return Err(invalid(format!(
            "{} needs a kind or a prototype it derives from",
            p.id
        )));
    }
    if p.from.as_ref() == Some(&p.id) {
        return Err(invalid(format!("{} cannot derive from itself", p.id)));
    }
    let node = proto_node(&p.id);
    // Roles first: the type keeps its own version.
    let tid = roles_type_id(&p.id);
    let had_type = load_type(graph, &tid)?.is_some();
    if !p.roles.is_empty() || had_type {
        save_type(
            graph,
            &Type {
                id: tid.clone(),
                name: p.name.clone(),
                stand_ins: Vec::new(),
                roles: p.roles.clone(),
                checked: p.checked,
            },
        )?;
    }
    let _lock = graph.command();
    let rec = ProtoRec {
        id: p.id.as_str().to_string(),
        name: p.name.clone(),
        level: p.level.map(|l| l.name().to_string()).unwrap_or_default(),
        draw_by: p.draw_by.clone().unwrap_or_default(),
        source: p.source.clone(),
        checked: p.checked,
    };
    let mut ops = Vec::new();
    let mut changed = graph.get_cbor::<ProtoRec>(&node)?.as_ref() != Some(&rec);
    let mut want: Vec<Edge> = Vec::new();
    if let Some(k) = &p.kind {
        want.push(edge(
            kinds::IS,
            vec![
                Endpoint::new("proto", node),
                Endpoint::new("kind", kind_node(k.as_str())),
            ],
            &[],
        ));
    }
    if let Some(from) = &p.from {
        let v = graph.version(&proto_node(from))?;
        if v == 0 {
            return Err(invalid(format!(
                "{} derives from {from}, which is not saved",
                p.id
            )));
        }
        // The parent's version is not part of the edge's id: deriving again
        // from a newer parent rewrites the attribute.
        let new = NewEdge::new(
            kinds::DERIVES,
            vec![
                Endpoint::new("proto", node),
                Endpoint::new("from", proto_node(from)),
            ],
        );
        want.push(Edge {
            id: link_id(&new),
            kind: new.kind,
            endpoints: new.endpoints,
            attrs: [("version".to_string(), v.to_string())].into(),
        });
    }
    if !p.roles.is_empty() {
        want.push(edge(
            kinds::TYPE,
            vec![
                Endpoint::new("proto", node),
                Endpoint::new("type", type_node(&tid)),
            ],
            &[],
        ));
    }
    let items = items_of(p);
    let mut keep_items = BTreeSet::new();
    for (k, it) in items.iter().enumerate() {
        keep_items.insert(it.node);
        if graph.get_cbor::<ItemRec>(&it.node)?.as_ref() != Some(&it.rec) {
            ops.push(Op::put_cbor(it.node, &it.rec)?);
            changed = true;
        }
        want.push(edge(
            kinds::ITEM,
            vec![Endpoint::new("proto", node), Endpoint::new("item", it.node)],
            &[("order", k.to_string())],
        ));
        let have: BTreeSet<_> = graph
            .edges_at(&it.node, None)?
            .into_iter()
            .filter(|e| e.subject() == Some(it.node))
            .map(|e| e.id)
            .collect();
        for e in &it.edges {
            if !have.contains(&e.id) {
                ops.push(Op::LinkAs(e.clone()));
                changed = true;
            }
        }
        for e in graph.edges_at(&it.node, None)? {
            if e.subject() == Some(it.node) && it.edges.iter().all(|w| w.id != e.id) {
                ops.push(Op::Unlink(e.id));
                changed = true;
            }
        }
    }
    let wanted: BTreeMap<_, _> = want.iter().map(|e| (e.id, e)).collect();
    for e in graph.edges_at(&node, None)? {
        if e.subject() != Some(node) {
            continue;
        }
        if wanted.contains_key(&e.id) || e.kind == kinds::CAME_FROM {
            continue;
        }
        if e.kind == kinds::ITEM
            && let Some(old) = e.role("item")
            && !keep_items.contains(&old)
        {
            for x in graph.edges_at(&old, None)? {
                if x.id != e.id {
                    ops.push(Op::Unlink(x.id));
                }
            }
            ops.push(Op::Delete { node: old });
        }
        ops.push(Op::Unlink(e.id));
        changed = true;
    }
    let have: BTreeMap<_, _> = graph
        .edges_at(&node, None)?
        .into_iter()
        .filter(|e| e.subject() == Some(node))
        .map(|e| (e.id, e))
        .collect();
    for w in want {
        match have.get(&w.id) {
            Some(e) if e.attrs == w.attrs => {}
            _ => {
                ops.push(Op::LinkAs(w));
                changed = true;
            }
        }
    }
    if changed {
        ops.push(Op::put_cbor(node, &rec)?);
    }
    if !ops.is_empty() {
        graph.apply(ops)?;
    }
    Ok(graph.version(&node)?)
}

/// Prototype `id` and its version, or `None` when there is none.
pub fn load_proto(graph: &dyn Graph, id: &ProtoRef) -> SesResult<Option<(Prototype, u64)>> {
    graph.declare(SPACES)?;
    let kinds = kind_nodes(graph)?;
    load_proto_with(graph, id, &kinds)
}

/// The kind library's kinds by their nodes, for reading many prototypes
/// with one read of the library.
fn kind_nodes(graph: &dyn Graph) -> SesResult<BTreeMap<NodeRef, (KindRef, Option<Level>)>> {
    let library = ses_system::load(graph)?;
    Ok(library
        .kinds
        .iter()
        .map(|k| (kind_node(k.id.as_str()), (k.id.clone(), k.level)))
        .collect())
}

fn load_proto_with(
    graph: &dyn Graph,
    id: &ProtoRef,
    kinds: &BTreeMap<NodeRef, (KindRef, Option<Level>)>,
) -> SesResult<Option<(Prototype, u64)>> {
    let node = proto_node(id);
    let Some(rec) = graph.get_cbor::<ProtoRec>(&node)? else {
        return Ok(None);
    };
    let path_of = |n: NodeRef| -> Option<KindRef> { kinds.get(&n).map(|k| k.0.clone()) };
    let mut p = Prototype::new(id.clone());
    p.name = rec.name;
    p.level = Level::from_name(&rec.level);
    p.draw_by = (!rec.draw_by.is_empty()).then_some(rec.draw_by);
    p.source = rec.source;
    p.checked = rec.checked;
    let mut items: Vec<(u32, NodeRef)> = Vec::new();
    for e in graph.edges_at(&node, None)? {
        if e.subject() != Some(node) {
            continue;
        }
        match e.kind.as_str() {
            kinds::IS => {
                let kind = e.role("kind").and_then(|n| kinds.get(&n));
                p.kind = kind.map(|k| k.0.clone());
                // Prototypes saved before ADR 0136 may call one piece
                // a system; what its kind is now says better.
                if p.level == Some(Level::System)
                    && let Some(level) = kind.and_then(|k| k.1)
                {
                    p.level = Some(level);
                }
            }
            kinds::DERIVES => {
                if let Some(from) = e.role("from") {
                    let r: Option<ProtoRec> = graph.get_cbor(&from)?;
                    p.from = r.map(|r| ProtoRef::new(r.id));
                }
            }
            kinds::ITEM => {
                if let Some(it) = e.role("item") {
                    let order = e
                        .attr("order")
                        .and_then(|o| o.parse().ok())
                        .unwrap_or(u32::MAX);
                    items.push((order, it));
                }
            }
            _ => {}
        }
    }
    items.sort();
    let mut uses: BTreeMap<String, Use> = BTreeMap::new();
    let mut use_order: Vec<String> = Vec::new();
    for (_, it) in items {
        let Some(r) = graph.get_cbor::<ItemRec>(&it)? else {
            continue;
        };
        let links = graph.edges_at(&it, None)?;
        let kind_of = || {
            links
                .iter()
                .find(|e| e.kind == kinds::ITEM_IS)
                .and_then(|e| e.role("kind"))
                .and_then(path_of)
        };
        match r.what {
            PARAM => p.params.push(Param {
                name: r.name,
                text: r.text,
            }),
            PORT => p.ports.push(PortDef {
                name: r.name,
                kind: kind_of().ok_or_else(|| invalid("a port lost its kind"))?,
                at: r.text,
                carries: r.more,
            }),
            GEN => {
                let mut g = Generator {
                name: r.name,
                role: r.more.first().cloned().unwrap_or_default(),
                kind: kind_of().ok_or_else(|| invalid("a generator lost its kind"))?,
                rule: Rule::parse(&r.text).map_err(invalid)?,
                size: r.more.get(1).cloned().unwrap_or_default(),
                runs: r.more.get(2).cloned().unwrap_or_default(),
                flat: r.more.get(3).is_some_and(|f| f == "flat"),
                at: r.more.get(4).cloned().unwrap_or_default(),
                length: r.more.get(5).cloned().unwrap_or_default(),
                section: r.more.get(6).cloned().unwrap_or_default(),
                starts: r.more.get(7).cloned().unwrap_or_default(),
                ends: r.more.get(8).cloned().unwrap_or_default(),
                side: Default::default(),
                plumb: false,
                one_way: false,
                };
                g.set_lies(r.more.get(9).map_or("", String::as_str)).map_err(invalid)?;
                p.gens.push(g);
            }
            USE => {
                let to = links
                    .iter()
                    .find(|e| e.kind == kinds::USES)
                    .and_then(|e| e.role("proto"))
                    .ok_or_else(|| invalid("a held prototype lost its link"))?;
                let target: ProtoRec = graph
                    .get_cbor(&to)?
                    .ok_or_else(|| invalid("a held prototype is gone"))?;
                use_order.push(r.name.clone());
                uses.entry(r.name.clone())
                    .or_insert_with(|| Use {
                        name: r.name.clone(),
                        proto: ProtoRef::new(""),
                        set: BTreeMap::new(),
                        ends: BTreeMap::new(),
                    })
                    .proto = ProtoRef::new(target.id);
            }
            SET | END => {
                let (u, k) = r
                    .name
                    .split_once('|')
                    .ok_or_else(|| invalid("a bad held value"))?;
                let entry = uses.entry(u.to_string()).or_insert_with(|| Use {
                    name: u.to_string(),
                    proto: ProtoRef::new(""),
                    set: BTreeMap::new(),
                    ends: BTreeMap::new(),
                });
                if r.what == SET {
                    entry.set.insert(k.to_string(), r.text);
                } else {
                    entry.ends.insert(k.to_string(), r.text);
                }
            }
            JOIN => p.joins.push(Join {
                role: r.name,
                port: kind_of().ok_or_else(|| invalid("a join lost its port kind"))?,
            }),
            NOTE => p.notes.push(r.text),
            _ => {}
        }
    }
    for name in use_order {
        if let Some(u) = uses.remove(&name) {
            p.uses.push(u);
        }
    }
    if let Some((t, _)) = load_type(graph, &roles_type_id(id))? {
        p.roles = t.roles;
    }
    Ok(Some((p, graph.version(&node)?)))
}

/// Every prototype in the graph.
pub fn load_protos(graph: &dyn Graph) -> SesResult<Protos> {
    graph.declare(SPACES)?;
    let kinds = kind_nodes(graph)?;
    let mut list = Vec::new();
    for (node, _) in graph.list(spaces::PROTO_DEF)? {
        if let Some(rec) = graph.get_cbor::<ProtoRec>(&node)?
            && let Some((p, _)) = load_proto_with(graph, &ProtoRef::new(rec.id), &kinds)?
        {
            list.push(p);
        }
    }
    Protos::new(list).map_err(invalid)
}

/// Write each shipped prototype the graph does not have yet, parents
/// first. One already there is left alone (an engineer may have checked
/// or changed it). Answers how many were written.
pub fn seed(graph: &dyn Graph) -> SesResult<usize> {
    let shipped = ses_system::builtin_protos().map_err(SesError::Internal)?;
    ses_system::import_seeds(graph)?;
    graph.declare(SPACES)?;
    let mut n = 0;
    let mut done: BTreeSet<ProtoRef> = BTreeSet::new();
    // Parents before children: repeat until nothing more can be written.
    loop {
        let before = done.len();
        for (id, p) in &shipped.protos {
            if done.contains(id) {
                continue;
            }
            if let Some(from) = &p.from
                && !done.contains(from)
                && graph.version(&proto_node(from))? == 0
            {
                continue;
            }
            if load_proto(graph, id)?.is_none() {
                save_proto(graph, p)?;
                n += 1;
            }
            done.insert(id.clone());
        }
        if done.len() == before || done.len() == shipped.protos.len() {
            break;
        }
    }
    Ok(n)
}

/// The id of the prototype at node `node`.
pub(crate) fn proto_id_of(graph: &dyn Graph, node: NodeRef) -> SesResult<Option<ProtoRef>> {
    Ok(graph
        .get_cbor::<ProtoRec>(&node)?
        .map(|r| ProtoRef::new(r.id)))
}

/// What a thing is made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeFrom {
    pub proto: ProtoRef,
    /// The prototype's version when the thing was made (or last updated).
    pub pinned: u64,
}

/// What thing `thing` is made from, if anything.
pub fn made_from(graph: &dyn Graph, thing: NodeRef) -> SesResult<Option<MadeFrom>> {
    for e in graph.edges_at(&thing, Some(kinds::OF))? {
        if e.role("thing") == Some(thing)
            && let Some(p) = e.role("proto")
            && let Some(rec) = graph.get_cbor::<ProtoRec>(&p)?
        {
            return Ok(Some(MadeFrom {
                proto: ProtoRef::new(rec.id),
                pinned: e.attr("version").and_then(|v| v.parse().ok()).unwrap_or(0),
            }));
        }
    }
    Ok(None)
}

pub(crate) fn of_edge(thing: NodeRef, proto: &ProtoRef, version: u64) -> Edge {
    let new = NewEdge::new(
        kinds::OF,
        vec![
            Endpoint::new("thing", thing),
            Endpoint::new("proto", proto_node(proto)),
        ],
    );
    Edge {
        id: link_id(&new),
        kind: new.kind,
        endpoints: new.endpoints,
        attrs: [("version".to_string(), version.to_string())].into(),
    }
}

/// Save `model`, where some things are new copies of saved ones: each is
/// made from the same prototype, at the same version, with the same values
/// set. `copies`: a copy's id in `model`, and what it is a copy of. Answers
/// what was saved and each copy's node, in that order.
#[allow(clippy::too_many_arguments)]
pub fn save_copies(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    saved: &Saved,
    model: &ses_system::Model,
    copies: &[(ThingId, NodeRef)],
) -> SesResult<(Saved, Vec<NodeRef>)> {
    graph.declare(SPACES)?;
    let mut from = Vec::new();
    for (_, of) in copies {
        from.push((made_from(graph, *of)?, overrides(graph, *of)?));
    }
    let mut nodes = Vec::new();
    let done = store.save_then(who, project, saved.revision, saved.root.as_ref(), model, &saved.flows, |ids| {
        let mut ops = Vec::new();
        for ((key, _), (made, set)) in copies.iter().zip(&from) {
            let node = *ids.get(key).ok_or_else(|| invalid(format!("{key} was not saved")))?;
            nodes.push(node);
            ops.extend(made.iter().map(|m| Op::LinkAs(of_edge(node, &m.proto, m.pinned))));
            for (name, text) in set {
                ops.extend(set_value(node, name, text)?);
            }
        }
        Ok(ops)
    })?;
    Ok((done, nodes))
}

/// The ops that set value `name` on the thing at `node`.
fn set_value(node: NodeRef, name: &str, text: &str) -> SesResult<[Op; 2]> {
    let v = value_node(node, name);
    let e = edge(kinds::VALUE_ON, vec![Endpoint::new("value", v), Endpoint::new("thing", node)], &[("name", name.to_string())]);
    Ok([Op::put_cbor(v, &ValueRec { name: name.to_string(), text: text.to_string() })?, Op::LinkAs(e)])
}

/// The values set on thing `thing` (its overrides), by name.
pub fn overrides(graph: &dyn Graph, thing: NodeRef) -> SesResult<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for e in graph.edges_at(&thing, Some(kinds::VALUE_ON))? {
        if e.role("thing") == Some(thing)
            && let Some(v) = e.role("value")
            && let Some(r) = graph.get_cbor::<ValueRec>(&v)?
        {
            out.insert(r.name, r.text);
        }
    }
    Ok(out)
}

/// Every value of thing `thing`: its own first, then its prototype's
/// chain, each with where it came from and what it is worth. `host`: how big
/// it is, for the values that follow from that.
pub fn values(graph: &dyn Graph, thing: NodeRef, host: Option<[Length; 3]>) -> SesResult<Vec<ValueOf>> {
    let made = made_from(graph, thing)?
        .ok_or_else(|| invalid(format!("{thing} is not made from a prototype")))?;
    let protos = load_protos(graph)?;
    let r = protos.resolve(&made.proto).map_err(invalid)?;
    Ok(values_in(&r, &overrides(graph, thing)?, host))
}

fn node_of(id: &ThingId) -> SesResult<NodeRef> {
    id.as_str()
        .parse::<NodeRef>()
        .map_err(|_| invalid(format!("{id} is not a saved thing")))
}

/// Make a thing from prototype `proto` in `project`'s system (made from
/// revision `base`). `thing` gives its id (a new one), name, parent and
/// place; its kind is the prototype's (or `thing.kind` when that is a
/// descendant of it) and its level the prototype's when it has one.
/// Writes the thing and `proto.of` at the prototype's version in one save.
/// Answers the new revision and the thing's id.
#[allow(clippy::too_many_arguments)]
pub fn instantiate(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    proto: &ProtoRef,
    mut thing: Thing,
) -> SesResult<(u64, ThingId)> {
    graph.declare(SPACES)?;
    let protos = load_protos(graph)?;
    let r = protos.resolve(proto).map_err(invalid)?;
    let library = ses_system::load(graph)?;
    if thing.kind.as_str().is_empty() || !library.is_a(&thing.kind, &r.kind) {
        thing.kind = r.kind.clone();
    }
    if let Some(level) = r.level {
        thing.level = level;
    }
    if thing.name.is_empty() {
        thing.name = r.name.clone();
    }
    let version = graph.version(&proto_node(proto))?;
    let saved = store.load(who, project)?;
    let mut model = saved.model.clone();
    let key = thing.id.clone();
    if model.get(&key).is_some() {
        return Err(invalid(format!("{key} is already in this system")));
    }
    model.things.push(thing);
    let root = saved.root.clone().or_else(|| Some(key.clone()));
    let done = store.save_then(
        who,
        project,
        base,
        root.as_ref(),
        &model,
        &saved.flows,
        |ids| Ok(vec![Op::LinkAs(of_edge(ids[&key], proto, version))]),
    )?;
    let id = done
        .model
        .things
        .iter()
        .map(|t| t.id.clone())
        .find(|id| !saved.model.things.iter().any(|t| &t.id == id))
        .ok_or_else(|| invalid("the new thing was not saved"))?;
    Ok((done.revision, id))
}

/// Set or clear values on thing `thing` (overrides). `None` clears one,
/// so the prototype's value shows again. Refuses a name the thing's
/// prototype does not have. Answers the new revision.
pub fn set_values(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    thing: &ThingId,
    set: &[(String, Option<String>)],
) -> SesResult<u64> {
    graph.declare(SPACES)?;
    let node = node_of(thing)?;
    let made = made_from(graph, node)?
        .ok_or_else(|| invalid(format!("{thing} is not made from a prototype")))?;
    let r = load_protos(graph)?.resolve(&made.proto).map_err(invalid)?;
    store.commit(who, project, base, value_ops(graph, node, &made.proto, &r, set)?)
}

/// What writes `set` on thing `node`, made from `proto` (resolved to `r`).
fn value_ops(graph: &dyn Graph, node: NodeRef, proto: &ProtoRef, r: &ses_system::Resolved, set: &[(String, Option<String>)]) -> SesResult<Vec<Op>> {
    let mut ops = Vec::new();
    for (name, text) in set {
        if r.param(name).is_none() {
            return Err(invalid(format!("{} has no value {name}", proto)));
        }
        match text {
            Some(text) => ops.extend(set_value(node, name, text)?),
            None => {
                let v = value_node(node, name);
                if graph.get(&v)?.is_some() {
                    let e = edge(kinds::VALUE_ON, vec![Endpoint::new("value", v), Endpoint::new("thing", node)], &[("name", name.clone())]);
                    ops.push(Op::Unlink(e.id));
                    ops.push(Op::Delete { node: v });
                }
            }
        }
    }
    Ok(ops)
}

/// A thing whose prototype has changed since it was pinned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutOfDate {
    pub thing: NodeRef,
    pub pinned: u64,
    pub now: u64,
}

/// Things made from `proto` at an older version than its current one.
pub fn out_of_date(graph: &dyn Graph, proto: &ProtoRef) -> SesResult<Vec<OutOfDate>> {
    let node = proto_node(proto);
    let now = graph.version(&node)?;
    let mut out = Vec::new();
    for e in graph.edges_at(&node, Some(kinds::OF))? {
        if e.role("proto") != Some(node) {
            continue;
        }
        let pinned = e.attr("version").and_then(|v| v.parse().ok()).unwrap_or(0);
        if let Some(thing) = e.role("thing")
            && pinned < now
        {
            out.push(OutOfDate { thing, pinned, now });
        }
    }
    out.sort_by_key(|o| o.thing);
    Ok(out)
}

/// Take the prototype's current version on `thing` (the "update" button).
pub fn update_pin(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    thing: &ThingId,
) -> SesResult<u64> {
    let node = node_of(thing)?;
    let made = made_from(graph, node)?
        .ok_or_else(|| invalid(format!("{thing} is not made from a prototype")))?;
    let now = graph.version(&proto_node(&made.proto))?;
    store.commit(
        who,
        project,
        base,
        vec![Op::LinkAs(of_edge(node, &made.proto, now))],
    )
}

/// Save what a person tweaked on `thing` as a variation in the library:
/// a new prototype `id` that derives from the thing's prototype and holds
/// only those values. The thing then points at the variation and keeps no
/// values of its own. Answers the system's new revision and the
/// variation's version.
#[allow(clippy::too_many_arguments)]
pub fn save_as_variation(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    thing: &ThingId,
    id: &ProtoRef,
    name: &str,
) -> SesResult<(u64, u64)> {
    let node = node_of(thing)?;
    let made = made_from(graph, node)?
        .ok_or_else(|| invalid(format!("{thing} is not made from a prototype")))?;
    if graph.version(&proto_node(id))? != 0 {
        return Err(invalid(format!("there is already a prototype {id}")));
    }
    let mine = overrides(graph, node)?;
    // Refuse before anything is written: the project must be writable and
    // still at `base`.
    store.commit(who, project, base, vec![])?;
    let version = save_proto(
        graph,
        &Prototype::variation(id.clone(), name, &made.proto, &mine),
    )?;
    let mut ops = vec![
        Op::Unlink(of_edge(node, &made.proto, 0).id),
        Op::LinkAs(of_edge(node, id, version)),
    ];
    for name in mine.keys() {
        let v = value_node(node, name);
        ops.push(Op::Unlink(
            edge(
                kinds::VALUE_ON,
                vec![Endpoint::new("value", v), Endpoint::new("thing", node)],
                &[("name", name.clone())],
            )
            .id,
        ));
        ops.push(Op::Delete { node: v });
    }
    let revision = store.commit(who, project, base, ops)?;
    Ok((revision, version))
}

/// What a drawing tool drew, on a plane of a thing: never a world
/// position, only offsets along that thing's face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// A path through points: one thing per straight run, as tall as the
    /// prototype's `height` and as thick as its `thickness`.
    Path(Vec<[Length; 2]>),
    /// An outline: one thing, a prism as deep as the prototype's `depth`.
    Outline(Vec<[Length; 2]>),
    /// A point (ADR 0110): one thing standing on it, centred, `width` by
    /// `thickness` and `height` tall (a column).
    Point([Length; 2]),
}

fn length_value(values: &[ValueOf], name: &str, proto: &ProtoRef) -> SesResult<Length> {
    let v = values
        .iter()
        .find(|v| v.name == name)
        .ok_or_else(|| invalid(format!("{proto} has no {name}, which this gesture needs")))?;
    match v.number() {
        Some(n) if n > 0.0 => Ok(Length::from_in_f64(n)),
        _ => Err(invalid(format!(
            "{proto}'s {name} is not a length more than zero"
        ))),
    }
}

/// Make things from prototype `proto` by a gesture on face `face` of `on`
/// (a level, a floor): a path makes one thing per run, an outline one
/// prism. Each is placed on that face by offsets and a quarter turn, made
/// inside `parent` when given, and pinned to the
/// prototype. One save. Answers the new revision and the things made.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    proto: &ProtoRef,
    on: &ThingId,
    face: &str,
    parent: Option<ThingId>,
    gesture: &Gesture,
) -> SesResult<(u64, Vec<ThingId>)> {
    draw_at(
        store,
        graph,
        who,
        project,
        base,
        proto,
        on,
        face,
        Length::ZERO,
        parent,
        gesture,
    )
}

/// [`draw`] on a plane `gap` off face `face` of `on`, along its outward
/// normal: a work plane anywhere, placed relative to what it is off
/// (ADR 0099).
#[allow(clippy::too_many_arguments)]
pub fn draw_at(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    proto: &ProtoRef,
    on: &ThingId,
    face: &str,
    gap: Length,
    parent: Option<ThingId>,
    gesture: &Gesture,
) -> SesResult<(u64, Vec<ThingId>)> {
    graph.declare(SPACES)?;
    let protos = load_protos(graph)?;
    let r = protos.resolve(proto).map_err(invalid)?;
    let vals = values_of(&r, &BTreeMap::new());
    let saved = store.load(who, project)?;
    if saved.model.get(on).is_none() {
        return Err(invalid(format!("{on} is not in this system")));
    }
    let level = r.level.unwrap_or(Level::System);
    let mut made: Vec<Thing> = Vec::new();
    let new = |k: usize| {
        let mut t = Thing::new(
            ThingId::new(format!("new:drawn:{k}")),
            r.kind.clone(),
            level,
        );
        t.name = r.name.clone();
        t.parent = parent.clone();
        t
    };
    match gesture {
        Gesture::Path(points) => {
            let height = length_value(&vals, "height", proto)?;
            let thick = length_value(&vals, "thickness", proto)?;
            for (k, run) in ses_system::runs(points)
                .map_err(invalid)?
                .iter()
                .enumerate()
            {
                let mut t = new(k);
                t.body = ses_system::Body::new_box(run.length, thick, height);
                let mut place = ses_system::place_run(on, face, run);
                place.gap = gap;
                t.place = Some(place);
                made.push(t);
            }
        }
        Gesture::Point(at) => {
            let height = length_value(&vals, "height", proto)?;
            let thick = length_value(&vals, "thickness", proto)?;
            let width = length_value(&vals, "width", proto).unwrap_or(thick);
            let mut t = new(0);
            t.body = ses_system::Body::new_box(width, thick, height);
            let half = |l: Length| Length::from_quanta(l.quanta() / 2);
            let mut place = ses_system::place_run(
                on,
                face,
                &ses_system::Run {
                    at: [at[0] - half(width), at[1] - half(thick)],
                    length: Length::ZERO,
                    turn: 0,
                },
            );
            place.gap = gap;
            t.place = Some(place);
            made.push(t);
        }
        Gesture::Outline(points) => {
            // Its height may follow from how big it was drawn.
            let (_, flat) = ses_system::prism(points, Length::inches(1)).map_err(invalid)?;
            let vals = values_in(&r, &BTreeMap::new(), Some(flat.sizes()));
            let depth = length_value(&vals, "depth", proto)?;
            let (at, body) = ses_system::prism(points, depth).map_err(invalid)?;
            let mut t = new(0);
            t.body = body;
            let mut place = ses_system::place_run(
                on,
                face,
                &ses_system::Run {
                    at,
                    length: Length::ZERO,
                    turn: 0,
                },
            );
            place.gap = gap;
            t.place = Some(place);
            made.push(t);
        }
    }
    let keys: Vec<ThingId> = made.iter().map(|t| t.id.clone()).collect();
    let mut model = saved.model.clone();
    model.things.extend(made);
    let version = graph.version(&proto_node(proto))?;
    let done = store.save_then(
        who,
        project,
        base,
        saved.root.as_ref(),
        &model,
        &saved.flows,
        |ids| {
            Ok(keys
                .iter()
                .map(|k| Op::LinkAs(of_edge(ids[k], proto, version)))
                .collect())
        },
    )?;
    let ids: Vec<ThingId> = done
        .model
        .things
        .iter()
        .map(|t| t.id.clone())
        .filter(|id| !saved.model.things.iter().any(|t| &t.id == id))
        .collect();
    Ok((done.revision, ids))
}

/// Put an opening made from `proto` in `host` (ADR 0177), its left edge
/// `along` from the host's start. It hangs from its head on the host's
/// front face and goes right through, so it moves with the host.
#[allow(clippy::too_many_arguments)]
pub fn draw_opening(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    proto: &ProtoRef,
    host: &ThingId,
    along: Length,
) -> SesResult<(u64, ThingId)> {
    graph.declare(SPACES)?;
    let r = load_protos(graph)?.resolve(proto).map_err(invalid)?;
    let vals = values_of(&r, &BTreeMap::new());
    let saved = store.load(who, project)?;
    let on = saved
        .model
        .get(host)
        .ok_or_else(|| invalid(format!("{host} is not in this system")))?;
    let mut t = Thing::new("new:opening", r.kind.clone(), r.level.unwrap_or(Level::Element));
    t.name = r.name.clone();
    t.parent = Some(host.clone());
    let key = t.id.clone();
    let [_, thick, _] = on.body.sizes();
    let (width, height) = (length_value(&vals, "width", proto)?, length_value(&vals, "height", proto)?);
    t.body = ses_system::Body::new_box(width, height, thick);
    t.place = Some(ses_system::Place {
        on: host.clone(),
        face: "front".into(),
        at: [along, sill_of(&vals)? + height],
        gap: Length::ZERO,
        turn: 0,
        flip: true,
        locked: false,
    });
    let mut model = saved.model.clone();
    model.things.push(t);
    let version = graph.version(&proto_node(proto))?;
    let mut made = None;
    let done = store.save_then(who, project, base, saved.root.as_ref(), &model, &saved.flows, |ids| {
        made = Some(ids[&key]);
        Ok(vec![Op::LinkAs(of_edge(ids[&key], proto, version))])
    })?;
    let made = made.ok_or_else(|| invalid("the opening was not saved"))?;
    Ok((done.revision, ThingId::new(made.to_string())))
}

/// How far an opening's bottom is above its host's; a door's is zero.
fn sill_of(values: &[ValueOf]) -> SesResult<Length> {
    match values.iter().find(|v| v.name == "sill") {
        None => Ok(Length::ZERO),
        Some(v) => match v.number() {
            Some(n) if n >= 0.0 => Ok(Length::from_in_f64(n)),
            _ => Err(invalid(format!("sill must be a length, zero or more, not \"{}\"", v.text))),
        },
    }
}

/// An opening in a host is `draw-by opening` (ADR 0177).
pub const OPENING: &str = "opening";

/// One end of a connection: the thing, and its port the connection takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
    pub role: String,
    pub thing: ThingId,
    pub port: String,
}

/// Join things with a connection made from prototype `proto`. Makes the
/// connection's thing (inside `parent` when given) with `proto.of`, and
/// the `conn.joins` hyperedge from it to each end. Each end's thing must
/// be made from a prototype with that port, and the port's kind must be
/// (or descend from) the join's port kind. Answers the new revision and
/// the connection's thing.
#[allow(clippy::too_many_arguments)]
pub fn connect(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    proto: &ProtoRef,
    parent: Option<ThingId>,
    ends: &[End],
) -> SesResult<(u64, ThingId)> {
    graph.declare(SPACES)?;
    let protos = load_protos(graph)?;
    let library = ses_system::load(graph)?;
    let r = protos.resolve(proto).map_err(invalid)?;
    if !r.is_connection() {
        return Err(invalid(format!(
            "{proto} joins nothing; it is not a connection"
        )));
    }
    let mut roles = BTreeSet::new();
    for end in ends {
        let join = r
            .join(&end.role)
            .ok_or_else(|| invalid(format!("{proto} has no end {}", end.role)))?;
        if !roles.insert(end.role.clone()) {
            return Err(invalid(format!("{} is given twice", end.role)));
        }
        let at = node_of(&end.thing)?;
        let made = made_from(graph, at)?
            .ok_or_else(|| invalid(format!("{} is not made from a prototype", end.thing)))?;
        let them = protos.resolve(&made.proto).map_err(invalid)?;
        let port = them
            .port(&end.port)
            .ok_or_else(|| invalid(format!("{} has no port {}", made.proto, end.port)))?;
        if !library.is_a(&port.kind, &join.port) {
            return Err(invalid(format!(
                "{}'s port {} is a {}, and {} takes a {}",
                end.thing, end.port, port.kind, end.role, join.port
            )));
        }
    }
    if roles.len() != r.joins.len() {
        return Err(invalid(format!(
            "{proto} joins {} things; {} given",
            r.joins.len(),
            roles.len()
        )));
    }
    let mut thing = Thing::new(
        "new:connection",
        r.kind.clone(),
        r.level.unwrap_or(Level::Assembly),
    );
    thing.parent = parent;
    thing.name = r.name.clone();
    let version = graph.version(&proto_node(proto))?;
    let saved = store.load(who, project)?;
    let mut model = saved.model.clone();
    let key = thing.id.clone();
    model.things.push(thing);
    let root = saved.root.clone().or_else(|| Some(key.clone()));
    let done = store.save_then(
        who,
        project,
        base,
        root.as_ref(),
        &model,
        &saved.flows,
        |ids| {
            let conn = ids[&key];
            let mut points = vec![Endpoint::new("conn", conn)];
            let mut attrs = Vec::new();
            for end in ends {
                points.push(Endpoint::new(end.role.clone(), node_of(&end.thing)?));
                attrs.push((format!("{}.port", end.role), end.port.clone()));
            }
            let mut new = NewEdge::new(kinds::JOINS, points);
            for (k, v) in attrs {
                new = new.attr(k, v);
            }
            let joins = Edge {
                id: link_id(&new),
                kind: new.kind,
                endpoints: new.endpoints,
                attrs: new.attrs,
            };
            Ok(vec![
                Op::LinkAs(of_edge(conn, proto, version)),
                Op::LinkAs(joins),
            ])
        },
    )?;
    let id = done
        .model
        .things
        .iter()
        .map(|t| t.id.clone())
        .find(|id| !saved.model.things.iter().any(|t| &t.id == id))
        .ok_or_else(|| invalid("the connection was not saved"))?;
    Ok((done.revision, id))
}

/// A connection at a thing: the connection's own thing, what it is made
/// from, and every end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    pub conn: NodeRef,
    pub proto: Option<ProtoRef>,
    pub ends: Vec<(String, NodeRef, String)>,
}

/// The connections that join `thing` to something (or that `thing` is).
pub fn connections_at(graph: &dyn Graph, thing: NodeRef) -> SesResult<Vec<Joined>> {
    let mut out = Vec::new();
    for e in graph.edges_at(&thing, Some(kinds::JOINS))? {
        let Some(conn) = e.role("conn") else { continue };
        let ends = e
            .endpoints
            .iter()
            .filter(|p| p.role != "conn")
            .map(|p| {
                let port = e
                    .attr(&format!("{}.port", p.role))
                    .unwrap_or("")
                    .to_string();
                (p.role.clone(), p.node, port)
            })
            .collect();
        out.push(Joined {
            conn,
            proto: made_from(graph, conn)?.map(|m| m.proto),
            ends,
        });
    }
    out.sort_by_key(|j| j.conn);
    Ok(out)
}

/// Let `thing`, made from `proto`, play the prototype's own role: the
/// first role (in the prototype, then its parents) whose kind the thing's
/// kind is or descends from. That role's check then has a slot for the
/// thing (`types::expected`). A thing whose prototype has no such role is
/// left alone: `None`. Otherwise the new revision.
#[allow(clippy::too_many_arguments)]
pub fn play_own_role(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    thing: &ThingId,
    proto: &ProtoRef,
) -> SesResult<Option<u64>> {
    let protos = load_protos(graph)?;
    let library = ses_system::load(graph)?;
    let r = protos.resolve(proto).map_err(invalid)?;
    let saved = store.load(who, project)?;
    let kind = saved
        .model
        .get(thing)
        .map(|t| t.kind.clone())
        .ok_or_else(|| invalid(format!("{thing} is not in this system")))?;
    for id in &r.chain {
        let tid = roles_type_id(id);
        let Some((t, _)) = load_type(graph, &tid)? else { continue };
        if let Some(role) = t.roles.iter().find(|role| library.is_a(&kind, &role.kind)) {
            let rev = crate::types::apply(store, graph, who, project, base, &tid, thing, &[(thing.clone(), role.name.clone())])?;
            return Ok(Some(rev));
        }
    }
    Ok(None)
}

/// The body a drawn thing should have from its values (ADR 0093): a box
/// drawn by path keeps its run length and takes `thickness` across and
/// `height` up; a prism takes `depth`. A value the prototype does not
/// have leaves that size alone.
pub fn fitted_body(body: &ses_system::Body, values: &[ValueOf]) -> SesResult<ses_system::Body> {
    let len = |name: &str| -> SesResult<Option<Length>> {
        let Some(v) = values.iter().find(|v| v.name == name) else { return Ok(None) };
        match v.number() {
            Some(n) if n > 0.0 => Ok(Some(Length::from_in_f64(n))),
            _ => match &v.worth {
                ses_system::Worth::Bad(why) => Err(invalid(format!("{name}: {why}"))),
                _ => Err(invalid(format!("{name} must be a length more than zero, not \"{}\"", v.text))),
            },
        }
    };
    let mut b = body.clone();
    match body {
        ses_system::Body::Box { .. } => {
            if let Some(t) = len("thickness")? {
                b = b.resized(1, t).map_err(invalid)?;
            }
            if let Some(h) = len("height")? {
                b = b.resized(2, h).map_err(invalid)?;
            }
        }
        ses_system::Body::Prism { .. } => {
            if let Some(d) = len("depth")? {
                b = b.resized(2, d).map_err(invalid)?;
            }
        }
        _ => {}
    }
    Ok(b)
}

/// Set or clear values on a drawn thing and fit its body to them in the
/// same change (ADR 0093). Answers the new revision.
#[allow(clippy::too_many_arguments)]
pub fn set_values_and_fit(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    thing: &ThingId,
    set: &[(String, Option<String>)],
) -> SesResult<u64> {
    let rev = set_values(store, graph, who, project, base, thing, set)?;
    fit(store, graph, who, project, rev, thing)
}

/// Fit thing `thing`'s body to its values; no save when it already fits.
pub fn fit(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    thing: &ThingId,
) -> SesResult<u64> {
    let node = node_of(thing)?;
    let saved = store.load(who, project)?;
    let vals = values(graph, node, saved.model.get(thing).map(|t| t.body.sizes()))?;
    let mut model = saved.model.clone();
    let t = model
        .things
        .iter_mut()
        .find(|t| &t.id == thing)
        .ok_or_else(|| invalid(format!("{thing} is not in this system")))?;
    let was = t.clone();
    match made_from(graph, node)? {
        Some(m) => fit_to(t, &m.proto, &load_protos(graph)?.resolve(&m.proto).map_err(invalid)?, &vals)?,
        None => t.body = fitted_body(&t.body, &vals)?,
    }
    if *t == was {
        return Ok(saved.revision);
    }
    Ok(store
        .save(who, project, base, saved.root.as_ref(), &model, &saved.flows)?
        .revision)
}

/// Fit `t`, made from `proto` (resolved to `r`), to its values.
fn fit_to(t: &mut Thing, proto: &ProtoRef, r: &ses_system::Resolved, vals: &[ValueOf]) -> SesResult<()> {
    if r.draw_by.as_deref() == Some(OPENING) {
        // Its width and height lie in the host's face, hung from the head.
        let (w, h) = (length_value(vals, "width", proto)?, length_value(vals, "height", proto)?);
        t.body = t.body.resized(0, w).and_then(|b| b.resized(1, h)).map_err(invalid)?;
        if let Some(p) = t.place.as_mut() {
            p.at[1] = sill_of(vals)? + h;
        }
    } else {
        t.body = fitted_body(&t.body, vals)?;
    }
    Ok(())
}

/// A thing, and the values to set (or clear) on it.
pub type Changes = (ThingId, Vec<(String, Option<String>)>);

/// [`set_values_and_fit`] for several things in one write: every one is
/// worked out first, so either all of them change or none does, and the
/// error names the one that could not.
pub fn set_many_and_fit(store: &Store<'_>, graph: &dyn Graph, who: &Principal, project: NodeRef, base: u64, changes: &[Changes]) -> SesResult<u64> {
    graph.declare(SPACES)?;
    let _lock = graph.command();
    let protos = load_protos(graph)?;
    let saved = store.load(who, project)?;
    let mut model = saved.model.clone();
    let mut ops = Vec::new();
    for (thing, set) in changes {
        let node = node_of(thing)?;
        let t = model
            .things
            .iter_mut()
            .find(|t| t.id == *thing)
            .ok_or_else(|| invalid(format!("{thing} is not in this system")))?;
        let name = t.name.clone();
        let mut one = || -> SesResult<Vec<Op>> {
            let made = made_from(graph, node)?.ok_or_else(|| invalid("it is not made from a prototype"))?;
            let r = protos.resolve(&made.proto).map_err(invalid)?;
            let ops = value_ops(graph, node, &made.proto, &r, set)?;
            let mut own = overrides(graph, node)?;
            for (name, text) in set {
                match text {
                    Some(text) => own.insert(name.clone(), text.clone()),
                    None => own.remove(name),
                };
            }
            let vals = values_in(&r, &own, Some(t.body.sizes()));
            fit_to(t, &made.proto, &r, &vals)?;
            Ok(ops)
        };
        ops.extend(one().map_err(|e| match e {
            SesError::Invalid(why) => invalid(format!("{name}: {why}")),
            e => e,
        })?);
    }
    if model == saved.model {
        return store.commit(who, project, base, ops);
    }
    Ok(store.save_then(who, project, base, saved.root.as_ref(), &model, &saved.flows, |_| Ok(ops))?.revision)
}

/// Make `thing` from another prototype (ADR 0093): the new one's kind
/// must be the thing's kind or one it descends from (it stays the kind
/// of thing it was). Values the thing set that the new prototype also has are kept;
/// the rest are dropped and named in the answer. The pin moves to the new
/// prototype's current version and the body is fitted. Answers the new
/// revision and the dropped value names.
#[allow(clippy::too_many_arguments)]
pub fn change_proto(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    thing: &ThingId,
    to: &ProtoRef,
) -> SesResult<(u64, Vec<String>)> {
    graph.declare(SPACES)?;
    let node = node_of(thing)?;
    let made = made_from(graph, node)?
        .ok_or_else(|| invalid(format!("{thing} is not made from a prototype")))?;
    let protos = load_protos(graph)?;
    let library = ses_system::load(graph)?;
    let old = protos.resolve(&made.proto).map_err(invalid)?;
    let new = protos.resolve(to).map_err(invalid)?;
    if !(library.is_a(&new.kind, &old.kind) || library.is_a(&old.kind, &new.kind)) {
        return Err(invalid(format!(
            "{to} makes a {}, and {thing} is a {}",
            new.kind.as_str(),
            old.kind.as_str()
        )));
    }
    if new.draw_by != old.draw_by {
        return Err(invalid(format!("{to} is drawn by {:?}, {} by {:?}", new.draw_by, made.proto, old.draw_by)));
    }
    let mine = overrides(graph, node)?;
    let dropped: Vec<String> = mine.keys().filter(|n| new.param(n).is_none()).cloned().collect();
    let version = graph.version(&proto_node(to))?;
    let mut ops = vec![
        Op::Unlink(of_edge(node, &made.proto, 0).id),
        Op::LinkAs(of_edge(node, to, version)),
    ];
    for name in &dropped {
        let v = value_node(node, name);
        ops.push(Op::Unlink(
            edge(
                kinds::VALUE_ON,
                vec![Endpoint::new("value", v), Endpoint::new("thing", node)],
                &[("name", name.clone())],
            )
            .id,
        ));
        ops.push(Op::Delete { node: v });
    }
    let rev = store.commit(who, project, base, ops)?;
    let rev = fit(store, graph, who, project, rev, thing)?;
    Ok((rev, dropped))
}
