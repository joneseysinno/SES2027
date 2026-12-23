//! Diff a system onto the graph.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::migrate::{content_id, link_id};
use ses_ports::shared::kinds as shared_kinds;
use ses_ports::{
    Edge, EdgeId, Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, Principal, SesError,
    SesResult, spaces,
};
use ses_system::{Constraint, Flow, Meaning, Model, Place, Port, Quantity, Share, Thing, ThingId};
use ses_units::Length;

use crate::record::{HeadRec, ThingRec};
use crate::{keys, kinds};

/// A system as the graph holds it. Thing ids are the nodes' text form, so
/// saving this value again keeps every node.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub root: Option<ThingId>,
    pub model: Model,
    pub flows: Vec<Flow>,
    /// The system's revision: send it back with the next save. 0 means
    /// the project has never had a system.
    pub revision: u64,
    /// Links other suites held to things this save deleted (a check, a
    /// task). They are gone with the thing; the owners should flag theirs.
    pub dropped: Vec<Edge>,
    /// How many graph ops the save wrote. A load leaves this at 0.
    pub writes: usize,
}

/// The door a suite uses. It does not own the things.
pub struct Store<'a> {
    graph: &'a dyn Graph,
    trusted: bool,
    /// Thing nodes a save may bring back (a restore, ADR 0094).
    revive: BTreeSet<NodeRef>,
}

impl<'a> Store<'a> {
    pub fn new(graph: &'a dyn Graph) -> Self {
        Self {
            graph,
            trusted: false,
            revive: BTreeSet::new(),
        }
    }

    /// For a suite that has already decided who may read or change this
    /// project (the drafting window asks its own project rules). The store
    /// still refuses a project that does not exist.
    pub fn trusted(graph: &'a dyn Graph) -> Self {
        Self {
            graph,
            trusted: true,
            revive: BTreeSet::new(),
        }
    }


    /// The system's current revision (0 when it was never saved).
    pub fn revision(&self, project: NodeRef) -> SesResult<u64> {
        self.graph.declare(crate::SPACES)?;
        Ok(self.graph.version(&head_node(project))?)
    }

    /// Write `model` as the project system, made from revision `base` (what
    /// the last load or save answered; 0 for a project with no system). A
    /// save from any other revision is refused as a conflict, so a stale
    /// copy never deletes what someone else added.
    ///
    /// A thing whose id is already a node of this project keeps that node.
    /// Any other id is allocated. A thing that was in the project and is
    /// absent here is deleted, and so are the edges that touch it; links
    /// other suites held to it come back in [`Saved::dropped`].
    pub fn save(
        &self,
        who: &Principal,
        project: NodeRef,
        base: u64,
        root: Option<&ThingId>,
        model: &Model,
        flows: &[Flow],
    ) -> SesResult<Saved> {
        self.save_then(who, project, base, root, model, flows, |_| Ok(Vec::new()))
    }

    /// [`Store::save`], plus the suite's own ops in the same write: `then`
    /// gets each thing's node (new ones included) and answers ops that
    /// link the suite's nodes to them. Nothing is written if it fails.
    #[allow(clippy::too_many_arguments)]
    pub fn save_then(
        &self,
        who: &Principal,
        project: NodeRef,
        base: u64,
        root: Option<&ThingId>,
        model: &Model,
        flows: &[Flow],
        then: impl FnOnce(&BTreeMap<ThingId, NodeRef>) -> SesResult<Vec<Op>>,
    ) -> SesResult<Saved> {
        authorize(self.graph, who, project, true, self.trusted)?;
        let _lock = self.graph.command();
        self.graph
            .declare(&[spaces::SYSTEM_THING, spaces::SYSTEM_HEAD, spaces::PROJECT])?;
        let head = head_node(project);
        let now = self.graph.version(&head)?;
        if now != base {
            return Err(SesError::Conflict(format!(
                "Someone saved this system since you opened it (revision {now}, yours {base}). Reload and try again."
            )));
        }
        check(root, model, flows)?;
        let previous = members(self.graph, project)?;
        let mut ids: BTreeMap<ThingId, NodeRef> = BTreeMap::new();
        for thing in &model.things {
            let node = if let Ok(n) = thing.id.as_str().parse::<NodeRef>()
                && self.revive.contains(&n)
                && !previous.contains(&n)
                && n.space == spaces::SYSTEM_THING.id
            {
                n
            } else if thing.id.as_str().parse::<NodeRef>().is_ok() {
                resolve(thing, &previous)?
            } else {
                self.graph.alloc_node(spaces::SYSTEM_THING)?
            };
            if ids.values().any(|kept| *kept == node) {
                return Err(invalid("two things would share one node"));
            }
            ids.insert(thing.id.clone(), node);
        }
        let kept: BTreeSet<NodeRef> = ids.values().copied().collect();
        let root_id = root.cloned();
        let mut desired_ids = BTreeSet::new();
        let mut desired_of: BTreeMap<NodeRef, Vec<Edge>> = BTreeMap::new();
        for thing in &model.things {
            let node = ids[&thing.id];
            let edges = edges_of(thing, &ids, project, root_id.as_ref(), flows);
            for edge in &edges {
                if !desired_ids.insert(edge.id) {
                    return Err(invalid(format!(
                        "{} lists the same {} twice",
                        thing.id, edge.kind
                    )));
                }
            }
            desired_of.insert(node, edges);
        }

        let mut ops = Vec::new();
        let mut unlinked = BTreeSet::new();
        let mut dropped = Vec::new();
        for node in previous.iter().filter(|node| !kept.contains(node)) {
            for edge in self.graph.edges_at(node, None)? {
                if !desired_ids.contains(&edge.id) && unlinked.insert(edge.id) {
                    ops.push(Op::Unlink(edge.id));
                    if !managed(&edge.kind) {
                        dropped.push(edge);
                    }
                }
            }
            ops.push(Op::Delete { node: *node });
        }
        for thing in &model.things {
            let node = ids[&thing.id];
            let rec = ThingRec::from_thing(thing);
            match self.graph.get_cbor::<ThingRec>(&node)? {
                Some(old) if old == rec => {}
                _ => ops.push(Op::put_cbor(node, &rec)?),
            }
            let desired = desired_of.remove(&node).unwrap_or_default();
            let existing = self.graph.edges_at(&node, None)?;
            let mut have = BTreeSet::new();
            for edge in existing {
                if edge.subject() != Some(node) || !managed(&edge.kind) {
                    continue;
                }
                if desired_ids.contains(&edge.id) {
                    have.insert(edge.id);
                } else if unlinked.insert(edge.id) {
                    ops.push(Op::Unlink(edge.id));
                }
            }
            for edge in desired {
                if !have.contains(&edge.id) {
                    ops.push(Op::LinkAs(edge));
                }
            }
        }
        let writes = ops.len();
        let extra = then(&ids)?;
        if writes == 0 && !extra.is_empty() {
            self.graph.apply(extra)?;
        } else if writes > 0 {
            let saves = self
                .graph
                .get_cbor::<HeadRec>(&head)?
                .map_or(0, |h| h.saves);
            let mut all = vec![Op::Expect {
                node: head,
                version: base,
            }];
            all.extend(ops);
            all.extend(extra);
            all.push(Op::put_cbor(head, &HeadRec { saves: saves + 1 })?);
            self.graph.apply(all)?;
        }
        let revision = self.graph.version(&head)?;
        let (model, flows, root) = rewrite(model, &ids, flows, root)?;
        dropped.sort_by_key(|e| e.id);
        Ok(Saved {
            root,
            model,
            flows,
            revision,
            dropped,
            writes,
        })
    }

    /// Write `ops` that change what hangs off this project's things (an
    /// override, a connection's edge) without changing a thing record:
    /// refused unless the system is still at `base`, and it moves the
    /// system's revision and announces it like a save. Answers the new
    /// revision.
    pub fn commit(
        &self,
        who: &Principal,
        project: NodeRef,
        base: u64,
        ops: Vec<Op>,
    ) -> SesResult<u64> {
        authorize(self.graph, who, project, true, self.trusted)?;
        let _lock = self.graph.command();
        self.graph
            .declare(&[spaces::SYSTEM_THING, spaces::SYSTEM_HEAD, spaces::PROJECT])?;
        let head = head_node(project);
        let now = self.graph.version(&head)?;
        if now != base {
            return Err(SesError::Conflict(format!(
                "Someone saved this system since you opened it (revision {now}, yours {base}). Reload and try again."
            )));
        }
        if ops.is_empty() {
            return Ok(now);
        }
        let saves = self
            .graph
            .get_cbor::<HeadRec>(&head)?
            .map_or(0, |h| h.saves);
        let mut all = vec![Op::Expect {
            node: head,
            version: base,
        }];
        all.extend(ops);
        all.push(Op::put_cbor(head, &HeadRec { saves: saves + 1 })?);
        self.graph.apply(all)?;
        let revision = self.graph.version(&head)?;
        Ok(revision)
    }

    /// The project system. Things are ordered by id.
    pub fn load(&self, who: &Principal, project: NodeRef) -> SesResult<Saved> {
        authorize(self.graph, who, project, false, self.trusted)?;
        // A suite may read before anything declared the store's spaces.
        self.graph.declare(crate::SPACES)?;
        let _lock = self.graph.command();
        let found = members(self.graph, project)?;
        let mut roots = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::OF))? {
            if edge.role("project") != Some(project) {
                continue;
            }
            if let Some(root) = edge.role("root") {
                roots.push(root);
            }
        }
        if roots.len() > 1 {
            return Err(invalid("a project has two roots"));
        }
        let root = roots.first().copied();
        if let Some(root) = root {
            if !found.contains(&root) {
                return Err(invalid("the root is not in the project"));
            }
        } else if !found.is_empty() {
            return Err(invalid("the project has things and no root"));
        }
        let mut things = Vec::new();
        let mut flows = Vec::new();
        for node in &found {
            let (thing, owned) = read_thing(self.graph, *node, &found)?;
            flows.extend(owned);
            things.push(thing);
        }
        things.sort_by(|a, b| a.id.cmp(&b.id));
        flows.sort_by_key(flow_key);
        Ok(Saved {
            root: root.map(thing_id),
            model: Model { things },
            flows,
            revision: self.graph.version(&head_node(project))?,
            dropped: Vec::new(),
            writes: 0,
        })
    }
}

/// The head of `project`'s system: a content address, so two first saves
/// race on one node and the second is refused.
fn head_node(project: NodeRef) -> NodeRef {
    NodeRef::new(
        spaces::SYSTEM_HEAD.id,
        content_id(&format!("system.head|{project}")),
    )
}

/// How often `project`'s system has been saved; 0 when it has none.
pub(crate) fn head_of(graph: &dyn Graph, project: NodeRef) -> SesResult<(NodeRef, u64)> {
    let head = head_node(project);
    Ok((head, graph.version(&head)?))
}

/// The project a thing belongs to.
pub fn project_of(graph: &dyn Graph, thing: NodeRef) -> SesResult<NodeRef> {
    for edge in graph.edges_at(&thing, Some(kinds::HAS))? {
        if edge.role("thing") == Some(thing)
            && let Some(project) = edge.role("project")
        {
            return Ok(project);
        }
    }
    Err(SesError::NotFound(format!("{thing} is not a thing")))
}

/// Who a trusted read is made as; the store does not look.
pub(crate) fn nobody() -> Principal {
    Principal {
        person: NodeRef::new(spaces::PERSON.id, 0),
        name: String::new(),
        email: String::new(),
        roles: Vec::new(),
    }
}

fn thing_id(node: NodeRef) -> ThingId {
    ThingId::new(node.to_string())
}

fn authorize(
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    writing: bool,
    trusted: bool,
) -> SesResult<()> {
    if project.space != spaces::PROJECT.id || graph.get(&project)?.is_none() {
        return Err(SesError::NotFound("That project does not exist.".into()));
    }
    if trusted || who.is_admin() || (!writing && who.sees_all_projects()) {
        return Ok(());
    }
    let member = graph
        .edges_at(&project, Some(shared_kinds::MEMBER))?
        .iter()
        .any(|edge| edge.role("person") == Some(who.person));
    if member {
        Ok(())
    } else {
        Err(SesError::Forbidden("You are not on that project.".into()))
    }
}

fn check(root: Option<&ThingId>, model: &Model, flows: &[Flow]) -> SesResult<()> {
    let mut seen = BTreeSet::new();
    for thing in &model.things {
        if !seen.insert(thing.id.clone()) {
            return Err(invalid(format!("{} is listed twice", thing.id)));
        }
        if thing.kind.as_str().is_empty() {
            return Err(invalid(format!("{} needs a kind", thing.id)));
        }
    }
    let root = match (root, model.things.is_empty()) {
        (Some(root), false) => root,
        (None, true) => return Ok(()),
        (None, false) => return Err(invalid("a system needs a root")),
        (Some(_), true) => return Err(invalid("an empty system has no root")),
    };
    if model.get(root).is_none() {
        return Err(invalid("the root is not in the system"));
    }
    for thing in &model.things {
        let mut walk = Some(thing.id.clone());
        let mut stack = BTreeSet::new();
        while let Some(id) = walk {
            if !stack.insert(id.clone()) {
                return Err(invalid("containment cycles"));
            }
            walk = model.get(&id).and_then(|found| found.parent.clone());
        }
        if let Some(parent) = &thing.parent
            && model.get(parent).is_none()
        {
            return Err(invalid(format!("{parent} is not in the system")));
        }
        if let Some(place) = &thing.place {
            require_known(model, &place.on)?;
            if place.face.is_empty() {
                return Err(invalid(format!("{} sits on a face with no name", thing.id)));
            }
        }
        for rel in &thing.rels {
            require_known(model, &rel.to)?;
        }
    }
    let flags = model.containment();
    if !flags.is_empty() {
        return Err(invalid(flags[0].message.clone()));
    }
    for flow in flows {
        require_known(model, &flow.from.thing)?;
        if flow.from.name.is_empty() || !quantity_ok(flow.quantity.as_str()) {
            return Err(invalid("a flow needs a quantity and a port"));
        }
        for port in &flow.to {
            require_known(model, &port.thing)?;
            if port.name.is_empty() {
                return Err(invalid("a flow needs a port"));
            }
        }
    }
    Ok(())
}

fn require_known(model: &Model, id: &ThingId) -> SesResult<()> {
    if model.get(id).is_none() {
        Err(invalid(format!("{id} is not in the system")))
    } else {
        Ok(())
    }
}

fn quantity_ok(quantity: &str) -> bool {
    let bytes = quantity.as_bytes();
    !bytes.is_empty()
        && bytes
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_')
}

fn resolve(thing: &Thing, previous: &BTreeSet<NodeRef>) -> SesResult<NodeRef> {
    match thing.id.as_str().parse::<NodeRef>() {
        Ok(node) if previous.contains(&node) && node.space == spaces::SYSTEM_THING.id => Ok(node),
        _ => Err(invalid(format!(
            "{} is not a thing in this project",
            thing.id
        ))),
    }
}

fn members(graph: &dyn Graph, project: NodeRef) -> SesResult<BTreeSet<NodeRef>> {
    let mut out = BTreeSet::new();
    for edge in graph.edges_at(&project, Some(kinds::HAS))? {
        if edge.role("project") == Some(project)
            && let Some(thing) = edge.role("thing")
        {
            out.insert(thing);
        }
    }
    Ok(out)
}

fn managed(kind: &str) -> bool {
    kind == kinds::OF
        || kind == kinds::HAS
        || kind == kinds::IN
        || kind.starts_with("rel.")
        || kind.starts_with("flow.")
}

fn edges_of(
    thing: &Thing,
    ids: &BTreeMap<ThingId, NodeRef>,
    project: NodeRef,
    root: Option<&ThingId>,
    flows: &[Flow],
) -> Vec<Edge> {
    let node = ids[&thing.id];
    let mut edges = vec![link(
        kinds::HAS,
        vec![
            Endpoint::new("thing", node),
            Endpoint::new("project", project),
        ],
        BTreeMap::new(),
    )];
    if root == Some(&thing.id) {
        edges.push(link(
            kinds::OF,
            vec![
                Endpoint::new("root", node),
                Endpoint::new("project", project),
            ],
            BTreeMap::new(),
        ));
    }
    if let Some(parent) = &thing.parent {
        edges.push(link(
            kinds::IN,
            vec![
                Endpoint::new("child", node),
                Endpoint::new("parent", ids[parent]),
            ],
            BTreeMap::new(),
        ));
    }
    if let Some(place) = &thing.place {
        edges.push(place_edge(node, ids[&place.on], place));
    }
    for rel in &thing.rels {
        edges.push(rel_edge(node, ids[&rel.to], rel));
    }
    for flow in flows {
        if flow.from.thing != thing.id {
            continue;
        }
        edges.push(flow_edge(flow, ids));
    }
    edges
}

fn place_edge(thing: NodeRef, on: NodeRef, place: &Place) -> Edge {
    link(
        Meaning::Mates.id(),
        vec![Endpoint::new("thing", thing), Endpoint::new("on", on)],
        pairs(&[
            ("face", place.face.clone()),
            ("at0", q(place.at[0])),
            ("at1", q(place.at[1])),
            ("gap", q(place.gap)),
            ("turn", place.turn.to_string()),
            ("flip", bit(place.flip)),
            ("locked", bit(place.locked)),
        ]),
    )
}

fn rel_edge(thing: NodeRef, to: NodeRef, rel: &Constraint) -> Edge {
    let mut attrs = pairs(&[
        ("own_face", rel.own_face.clone()),
        ("face", rel.face.clone()),
        ("offset", q(rel.offset)),
        ("locked", bit(rel.locked)),
    ]);
    for (key, value) in &rel.said {
        attrs.insert(format!("{SAID}{key}"), value.clone());
    }
    link(
        rel.meaning.id(),
        vec![Endpoint::new("thing", thing), Endpoint::new("to", to)],
        attrs,
    )
}

/// Attributes a writer keeps on a relationship edge ([`Constraint::said`]).
const SAID: &str = "said.";

fn flow_edge(flow: &Flow, ids: &BTreeMap<ThingId, NodeRef>) -> Edge {
    let from = ids[&flow.from.thing];
    let mut endpoints = vec![Endpoint::new("from", from)];
    let mut attrs = pairs(&[
        ("from", flow.from.name.clone()),
        ("share", share_name(flow.share).to_string()),
    ]);
    for port in &flow.to {
        let node = ids[&port.thing];
        endpoints.push(Endpoint::new("to", node));
        attrs.insert(format!("to:{node}"), port.name.clone());
    }
    link(&kinds::flow(flow.quantity.as_str()), endpoints, attrs)
}

fn link(kind: &str, endpoints: Vec<Endpoint>, attrs: BTreeMap<String, String>) -> Edge {
    let new = NewEdge {
        kind: kind.to_string(),
        endpoints,
        attrs,
    };
    Edge {
        id: link_id(&new),
        kind: new.kind,
        endpoints: new.endpoints,
        attrs: new.attrs,
    }
}

fn pairs(items: &[(&str, String)]) -> BTreeMap<String, String> {
    items
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect()
}

fn q(len: Length) -> String {
    len.quanta().to_string()
}

fn bit(on: bool) -> String {
    if on { "true" } else { "false" }.to_string()
}

fn rewrite(
    model: &Model,
    ids: &BTreeMap<ThingId, NodeRef>,
    flows: &[Flow],
    root: Option<&ThingId>,
) -> SesResult<(Model, Vec<Flow>, Option<ThingId>)> {
    let show = |id: &ThingId| -> SesResult<ThingId> {
        ids.get(id)
            .copied()
            .map(thing_id)
            .ok_or_else(|| invalid(format!("{id} was not saved")))
    };
    let mut things = Vec::new();
    for thing in &model.things {
        let mut next = thing.clone();
        next.id = show(&thing.id)?;
        next.parent = thing.parent.as_ref().map(&show).transpose()?;
        if let Some(place) = &thing.place {
            next.place.as_mut().expect("cloned with the place").on = show(&place.on)?;
        }
        for (index, rel) in next.rels.iter_mut().enumerate() {
            rel.to = show(&thing.rels[index].to)?;
        }
        things.push(next);
    }
    let mut out_flows = Vec::new();
    for flow in flows {
        out_flows.push(Flow {
            quantity: flow.quantity.clone(),
            from: Port {
                thing: show(&flow.from.thing)?,
                name: flow.from.name.clone(),
            },
            to: flow
                .to
                .iter()
                .map(|port| {
                    Ok(Port {
                        thing: show(&port.thing)?,
                        name: port.name.clone(),
                    })
                })
                .collect::<SesResult<Vec<_>>>()?,
            share: flow.share,
        });
    }
    let root = root.map(show).transpose()?;
    Ok((Model { things }, out_flows, root))
}

fn read_thing(
    graph: &dyn Graph,
    node: NodeRef,
    found: &BTreeSet<NodeRef>,
) -> SesResult<(Thing, Vec<Flow>)> {
    let rec = graph
        .get_cbor::<ThingRec>(&node)?
        .ok_or_else(|| SesError::Internal(format!("{node} is in the project and has no record")))?;
    let mut thing = rec.into_thing(thing_id(node)).map_err(invalid)?;
    let mut parents = Vec::new();
    let mut places = Vec::new();
    let mut rels = Vec::new();
    let mut flows = Vec::new();
    for edge in graph.edges_at(&node, None)? {
        if edge.subject() != Some(node) || !managed(&edge.kind) {
            continue;
        }
        if edge.kind == kinds::IN {
            let parent = edge
                .role("parent")
                .ok_or_else(|| invalid(format!("{node} has a parent edge with no parent")))?;
            if !found.contains(&parent) {
                return Err(invalid(format!(
                    "{node} is inside a thing in another project"
                )));
            }
            parents.push(parent);
        } else if edge.kind == kinds::OF || edge.kind == kinds::HAS {
            // Membership. The record does not repeat it.
        } else if edge.kind.starts_with("flow.") {
            flows.push(read_flow(&edge)?);
        } else if edge.kind.starts_with("rel.") {
            if edge.attr("at0").is_some() {
                places.push(read_place(&edge, found)?);
            } else {
                rels.push(read_rel(&edge, found)?);
            }
        }
    }
    if parents.len() > 1 || places.len() > 1 {
        return Err(invalid(format!("{node} has two parents or two places")));
    }
    thing.parent = parents.first().copied().map(thing_id);
    thing.place = places.into_iter().next();
    rels.sort_by_key(rel_key);
    thing.rels = rels;
    Ok((thing, flows))
}

fn read_place(edge: &Edge, found: &BTreeSet<NodeRef>) -> SesResult<Place> {
    let on = edge
        .role("on")
        .ok_or_else(|| invalid("a place names no thing"))?;
    if !found.contains(&on) {
        return Err(invalid("a place names a thing in another project"));
    }
    Ok(Place {
        on: thing_id(on),
        face: need(edge, "face")?,
        at: [length(edge, "at0")?, length(edge, "at1")?],
        gap: length(edge, "gap")?,
        turn: need(edge, "turn")?
            .parse()
            .map_err(|_| invalid("a turn is not a whole number"))?,
        flip: flag(edge, "flip")?,
        locked: flag(edge, "locked")?,
    })
}

fn read_rel(edge: &Edge, found: &BTreeSet<NodeRef>) -> SesResult<Constraint> {
    let meaning = Meaning::from_id(&edge.kind).ok_or_else(|| invalid("unknown relationship"))?;
    let to = edge
        .role("to")
        .ok_or_else(|| invalid("a relationship names no thing"))?;
    if !found.contains(&to) {
        return Err(invalid("a relationship names a thing in another project"));
    }
    Ok(Constraint {
        meaning,
        own_face: need(edge, "own_face")?,
        to: thing_id(to),
        face: need(edge, "face")?,
        offset: length(edge, "offset")?,
        locked: flag(edge, "locked")?,
        said: edge
            .attrs
            .iter()
            .filter_map(|(key, value)| Some((key.strip_prefix(SAID)?.to_string(), value.clone())))
            .collect(),
    })
}

fn read_flow(edge: &Edge) -> SesResult<Flow> {
    let quantity = edge
        .kind
        .strip_prefix("flow.")
        .filter(|q| quantity_ok(q))
        .ok_or_else(|| invalid("a flow has no quantity"))?;
    let from = edge
        .role("from")
        .ok_or_else(|| invalid("a flow has no start"))?;
    let mut to = Vec::new();
    for end in &edge.endpoints {
        if end.role != "to" {
            continue;
        }
        let name = edge
            .attr(&format!("to:{}", end.node))
            .ok_or_else(|| invalid("a flow end has no port"))?
            .to_string();
        to.push(Port {
            thing: thing_id(end.node),
            name,
        });
    }
    Ok(Flow {
        quantity: Quantity::new(quantity),
        from: Port {
            thing: thing_id(from),
            name: need(edge, "from")?,
        },
        to,
        share: share_from(&need(edge, "share")?)?,
    })
}

fn need(edge: &Edge, key: &str) -> SesResult<String> {
    edge.attr(key)
        .map(str::to_string)
        .ok_or_else(|| invalid(format!("a {} edge is missing {key}", edge.kind)))
}

fn length(edge: &Edge, key: &str) -> SesResult<Length> {
    let text = need(edge, key)?;
    let quanta: i64 = text
        .parse()
        .map_err(|_| invalid("a length is not a whole number"))?;
    Ok(Length::from_quanta(quanta))
}

fn flag(edge: &Edge, key: &str) -> SesResult<bool> {
    match need(edge, key)?.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(invalid(format!("{key} is neither true nor false"))),
    }
}

pub(crate) fn share_name(share: Share) -> &'static str {
    match share {
        Share::Each => "each",
        Share::Tributary => "tributary",
        Share::Stiffness => "stiffness",
        Share::Equal => "equal",
        Share::Length => "length",
    }
}

fn share_from(name: &str) -> SesResult<Share> {
    match name {
        "each" => Ok(Share::Each),
        "tributary" => Ok(Share::Tributary),
        "stiffness" => Ok(Share::Stiffness),
        "equal" => Ok(Share::Equal),
        "length" => Ok(Share::Length),
        _ => Err(invalid("unknown share")),
    }
}

type RelKey = (
    Meaning,
    String,
    String,
    String,
    Length,
    BTreeMap<String, String>,
);

fn rel_key(rel: &Constraint) -> RelKey {
    (
        rel.meaning,
        rel.to.as_str().to_string(),
        rel.own_face.clone(),
        rel.face.clone(),
        rel.offset,
        rel.said.clone(),
    )
}

fn flow_key(flow: &Flow) -> (String, String, String) {
    (
        flow.quantity.as_str().to_string(),
        flow.from.thing.as_str().to_string(),
        flow.from.name.clone(),
    )
}

fn invalid(message: impl Into<String>) -> SesError {
    SesError::Invalid(message.into())
}

#[cfg(test)]
mod tests;

/// Everything a project's system was at one revision (ADR 0094): its
/// things and flows, every edge other suites hung on its things, and the
/// payloads of the nodes in `owned` spaces those edges reach (values kept
/// per thing). Restoring one puts all of it back, with the same node ids.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub root: Option<ThingId>,
    pub model: Model,
    pub flows: Vec<Flow>,
    pub revision: u64,
    pub edges: Vec<Edge>,
    pub nodes: Vec<(NodeRef, Vec<u8>)>,
}

impl<'a> Store<'a> {
    /// What the project's system is now; see [`Snapshot`].
    pub fn snapshot(&self, who: &Principal, project: NodeRef, owned: &[u16]) -> SesResult<Snapshot> {
        let saved = self.load(who, project)?;
        let (edges, nodes) = self.hung_on(&saved.model, owned)?;
        Ok(Snapshot {
            root: saved.root,
            model: saved.model,
            flows: saved.flows,
            revision: saved.revision,
            edges,
            nodes,
        })
    }

    fn hung_on(&self, model: &Model, owned: &[u16]) -> SesResult<(Vec<Edge>, Vec<(NodeRef, Vec<u8>)>)> {
        let mut edges: BTreeMap<EdgeId, Edge> = BTreeMap::new();
        let mut nodes: BTreeMap<NodeRef, Vec<u8>> = BTreeMap::new();
        for t in &model.things {
            let Ok(node) = t.id.as_str().parse::<NodeRef>() else { continue };
            for e in self.graph.edges_at(&node, None)? {
                if managed(&e.kind) || edges.contains_key(&e.id) {
                    continue;
                }
                for p in &e.endpoints {
                    if owned.contains(&p.node.space)
                        && !nodes.contains_key(&p.node)
                        && let Some(bytes) = self.graph.get(&p.node)?
                    {
                        nodes.insert(p.node, bytes);
                    }
                }
                edges.insert(e.id, e);
            }
        }
        Ok((edges.into_values().collect(), nodes.into_iter().collect()))
    }

    /// Put the project's system back to `to` (made from revision `base`):
    /// things it had come back with their old ids, things it did not have
    /// go, and the edges and owned nodes hung on them are as they were.
    /// Answers the new revision (a restore is a change like any other).
    pub fn restore(&self, who: &Principal, project: NodeRef, base: u64, to: &Snapshot, owned: &[u16]) -> SesResult<u64> {
        let now = self.load(who, project)?;
        let (now_edges, now_nodes) = self.hung_on(&now.model, owned)?;
        let revive: BTreeSet<NodeRef> = to.model.things.iter().filter_map(|t| t.id.as_str().parse().ok()).collect();
        let door = Store { graph: self.graph, trusted: self.trusted, revive };
        let saved = door.save(who, project, base, to.root.as_ref(), &to.model, &to.flows)?;
        // What is live after the save (deleting things unlinked theirs).
        let (live, _) = self.hung_on(&saved.model, owned)?;
        let live: BTreeMap<EdgeId, Edge> = live.into_iter().map(|e| (e.id, e)).collect();
        let want: BTreeSet<EdgeId> = to.edges.iter().map(|e| e.id).collect();
        let mut ops = Vec::new();
        for e in now_edges.iter().filter(|e| !want.contains(&e.id) && live.contains_key(&e.id)) {
            ops.push(Op::Unlink(e.id));
        }
        let keep: BTreeSet<NodeRef> = to.nodes.iter().map(|(n, _)| *n).collect();
        for (n, _) in now_nodes.iter().filter(|(n, _)| !keep.contains(n)) {
            if self.graph.get(n)?.is_some() {
                ops.push(Op::Delete { node: *n });
            }
        }
        for (n, bytes) in &to.nodes {
            if self.graph.get(n)?.as_ref() != Some(bytes) {
                ops.push(Op::Put { node: *n, payload: bytes.clone(), tags: Vec::new() });
            }
        }
        for e in &to.edges {
            if live.get(&e.id) != Some(e) {
                ops.push(Op::LinkAs(e.clone()));
            }
        }
        if ops.is_empty() {
            return Ok(saved.revision);
        }
        self.commit(who, project, saved.revision, ops)
    }
}

/// A thing's own properties as stored, without reading its project (for the
/// change feed: a design's `revision`). `None` for a node with no thing.
pub fn thing_props(graph: &dyn Graph, node: NodeRef) -> SesResult<Option<BTreeMap<String, String>>> {
    let Some(rec) = graph.get_cbor::<ThingRec>(&node)? else {
        return Ok(None);
    };
    Ok(Some(rec.into_thing(thing_id(node)).map_err(invalid)?.props))
}

/// What people call a thing, without reading its project: its name, or its
/// kind when it has none. `None` for a node with no thing.
pub fn thing_title(graph: &dyn Graph, node: NodeRef) -> SesResult<Option<String>> {
    if node.space != spaces::SYSTEM_THING.id {
        return Ok(None);
    }
    let Some(rec) = graph.get_cbor::<ThingRec>(&node)? else {
        return Ok(None);
    };
    let thing = rec.into_thing(thing_id(node)).map_err(invalid)?;
    Ok(Some(if thing.name.is_empty() { thing.kind.to_string() } else { thing.name }))
}

/// A project's system is one document, at its head's version (ADR 0120). A
/// thing names its project; a removed thing's last `has` edge touches the
/// project itself.
pub fn register_documents(docs: &ses_ports::Documents) {
    docs.register(spaces::SYSTEM_THING, |g, node, _| {
        let Ok(project) = project_of(g, *node) else {
            return Ok(Vec::new());
        };
        Ok(vec![ses_ports::Doc::project(project, keys::of_project(project), g.version(&head_node(project))?)])
    });
    docs.register(spaces::PROJECT, |g, project, _| {
        let head = head_node(*project);
        Ok(match g.version(&head)? {
            0 => Vec::new(),
            v => vec![ses_ports::Doc::project(*project, keys::of_project(project), v)],
        })
    });
}
