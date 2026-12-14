//! Types and roles in the graph (system-core plan, step 6).
//!
//! A type is one node (space `type_def`), content-addressed by its id, so
//! it keeps its node for life. Its version is the node's graph version: an
//! edit to the type or any of its roles moves it. Each role is a node
//! (space `type_role`, content-addressed by type and name) tied to its type
//! by `type.role`. A role's method is its `checked_by` field; the method is
//! not a node.
//!
//! Applying a type to a thing writes `type.applied` (thing → type, attr
//! `version`) and, for each thing that plays a role, `thing.plays` (thing →
//! role) and the thing's own `plays` field, in one write. A type edited
//! later never rewrites its users; [`out_of_date`] finds them.
//!
//! A role with a method is a check slot on every thing that plays it:
//! [`expected`] lists them. A slot appears when the type is applied, and a
//! check (`check.of` with that role) fills it.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::migrate::{content_id, link_id};
use ses_ports::{
    Edge, Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, spaces,
};
use ses_system::{Feed, KindRef, Role, ThingId, Type, Worst};

use crate::Store;

/// Edge kinds this module writes.
pub mod kinds {
    /// Type (role `type`) to one of its roles (role `role`).
    pub const ROLE: &str = "type.role";
    /// Thing (role `thing`) to the type applied to it (role `type`), attr
    /// `version`: the type's version when it was applied.
    pub const APPLIED: &str = "type.applied";
    /// Thing (role `thing`) to the role it plays (role `role`).
    pub const PLAYS: &str = "thing.plays";
}

#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
struct TypeRec {
    #[n(0)]
    id: String,
    #[n(1)]
    name: String,
    #[n(2)]
    stand_ins: Vec<String>,
    #[n(3)]
    checked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
struct FeedRec {
    #[n(0)]
    input: String,
    #[n(1)]
    source: String,
    /// `Some(true)` when a smaller number is harder on the check. Older
    /// records have no entry: bigger is harder.
    #[n(2)]
    low: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
struct RoleRec {
    #[n(0)]
    name: String,
    #[n(1)]
    kind: String,
    #[n(2)]
    makes: String,
    /// Empty when no method checks it yet.
    #[n(3)]
    checked_by: String,
    #[n(4)]
    feeds: Vec<FeedRec>,
    /// Position in the type.
    #[n(5)]
    order: u32,
}

/// The node of type `id`.
pub fn type_node(id: &str) -> NodeRef {
    NodeRef::new(spaces::TYPE_DEF.id, content_id(&format!("type|{id}")))
}

/// The node of role `name` in type `id`.
pub fn role_node(id: &str, name: &str) -> NodeRef {
    NodeRef::new(
        spaces::TYPE_ROLE.id,
        content_id(&format!("role|{id}|{name}")),
    )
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

/// Write `t`. Unchanged records are not put again, so an unchanged type
/// keeps its version. A role taken out is unlinked; things that played it
/// keep their `thing.plays` edge to the old role node and show up in
/// [`out_of_date`]. Answers the type's version.
pub fn save_type(graph: &dyn Graph, t: &Type) -> SesResult<u64> {
    graph.declare(crate::SPACES)?;
    if t.id.trim().is_empty() {
        return Err(invalid("a type needs an id"));
    }
    let mut names = BTreeSet::new();
    for r in &t.roles {
        if r.name.trim().is_empty() || !names.insert(r.name.as_str()) {
            return Err(invalid(format!(
                "role \"{}\" is empty or used twice",
                r.name
            )));
        }
        if r.kind.as_str().is_empty() {
            return Err(invalid(format!("role {} needs a kind", r.name)));
        }
    }
    let _lock = graph.command();
    let node = type_node(&t.id);
    let mut ops = Vec::new();
    let rec = TypeRec {
        id: t.id.clone(),
        name: t.name.clone(),
        stand_ins: t.stand_ins.clone(),
        checked: t.checked,
    };
    let type_changed = graph.get_cbor::<TypeRec>(&node)?.as_ref() != Some(&rec);
    let mut roles_changed = false;
    let mut want = BTreeSet::new();
    for (k, r) in t.roles.iter().enumerate() {
        let rn = role_node(&t.id, &r.name);
        let rr = RoleRec {
            name: r.name.clone(),
            kind: r.kind.as_str().to_string(),
            makes: r.makes.clone(),
            checked_by: r.checked_by.clone().unwrap_or_default(),
            feeds: r
                .feeds
                .iter()
                .map(|f| FeedRec {
                    input: f.input.clone(),
                    source: f.source.clone(),
                    low: (f.worst == Worst::Low).then_some(true),
                })
                .collect(),
            order: k as u32,
        };
        if graph.get_cbor::<RoleRec>(&rn)?.as_ref() != Some(&rr) {
            ops.push(Op::put_cbor(rn, &rr)?);
            roles_changed = true;
        }
        let e = edge(
            kinds::ROLE,
            vec![Endpoint::new("type", node), Endpoint::new("role", rn)],
            &[],
        );
        want.insert(e.id);
        if graph
            .edges_at(&node, Some(kinds::ROLE))?
            .iter()
            .all(|x| x.id != e.id)
        {
            ops.push(Op::LinkAs(e));
        }
    }
    for e in graph.edges_at(&node, Some(kinds::ROLE))? {
        if !want.contains(&e.id) {
            ops.push(Op::Unlink(e.id));
            roles_changed = true;
        }
    }
    // The type's own node carries the version: any change moves it.
    if type_changed || roles_changed {
        ops.push(Op::put_cbor(node, &rec)?);
    }
    if !ops.is_empty() {
        graph.apply(ops)?;
    }
    Ok(graph.version(&node)?)
}

/// Type `id` and its version, or `None` when there is no such type.
pub fn load_type(graph: &dyn Graph, id: &str) -> SesResult<Option<(Type, u64)>> {
    graph.declare(crate::SPACES)?;
    let node = type_node(id);
    let Some(rec) = graph.get_cbor::<TypeRec>(&node)? else {
        return Ok(None);
    };
    let mut roles = Vec::new();
    for e in graph.edges_at(&node, Some(kinds::ROLE))? {
        let Some(rn) = e.role("role") else { continue };
        if let Some(r) = graph.get_cbor::<RoleRec>(&rn)? {
            roles.push(r);
        }
    }
    roles.sort_by_key(|r| r.order);
    let t = Type {
        id: rec.id,
        name: rec.name,
        stand_ins: rec.stand_ins,
        checked: rec.checked,
        roles: roles
            .into_iter()
            .map(|r| Role {
                name: r.name,
                kind: KindRef::new(r.kind),
                makes: r.makes,
                checked_by: (!r.checked_by.is_empty()).then_some(r.checked_by),
                feeds: r
                    .feeds
                    .into_iter()
                    .map(|f| Feed {
                        input: f.input,
                        source: f.source,
                        worst: if f.low == Some(true) { Worst::Low } else { Worst::High },
                    })
                    .collect(),
            })
            .collect(),
    };
    Ok(Some((t, graph.version(&node)?)))
}

/// Apply type `type_id` to thing `to` in `project`, made from system
/// revision `base`. `plays` names, for each thing that fills a role, the
/// role. Each thing's kind must be (or descend from) its role's kind. One
/// write: the things' `plays` fields, `type.applied` at the current
/// version, and `thing.plays` edges. Answers the system's new revision.
#[allow(clippy::too_many_arguments)]
pub fn apply(
    store: &Store<'_>,
    graph: &dyn Graph,
    who: &Principal,
    project: NodeRef,
    base: u64,
    type_id: &str,
    to: &ThingId,
    plays: &[(ThingId, String)],
) -> SesResult<u64> {
    let (t, version) = load_type(graph, type_id)?
        .ok_or_else(|| SesError::NotFound(format!("no type {type_id}")))?;
    let library = ses_system::load(graph)?;
    let saved = store.load(who, project)?;
    let mut model = saved.model.clone();
    if model.get(to).is_none() {
        return Err(invalid(format!("{to} is not in this system")));
    }
    let mut roles: BTreeMap<&ThingId, &Role> = BTreeMap::new();
    for (thing, name) in plays {
        let role = t
            .roles
            .iter()
            .find(|r| &r.name == name)
            .ok_or_else(|| invalid(format!("{} has no role {name}", t.id)))?;
        let found = model
            .things
            .iter_mut()
            .find(|x| &x.id == thing)
            .ok_or_else(|| invalid(format!("{thing} is not in this system")))?;
        if library.get(&role.kind).is_some() && !library.is_a(&found.kind, &role.kind) {
            return Err(invalid(format!(
                "{thing} is a {}, and {name} needs a {}",
                found.kind.as_str(),
                role.kind.as_str()
            )));
        }
        found.plays = Some(name.clone());
        roles.insert(thing, role);
    }
    let tn = type_node(type_id);
    let done = store.save_then(
        who,
        project,
        base,
        saved.root.as_ref(),
        &model,
        &saved.flows,
        |ids| {
            let mut ops = Vec::new();
            let target = ids[to];
            for e in graph.edges_at(&target, Some(kinds::APPLIED))? {
                if e.role("thing") == Some(target) && e.role("type") == Some(tn) {
                    ops.push(Op::Unlink(e.id));
                }
            }
            ops.push(Op::LinkAs(edge(
                kinds::APPLIED,
                vec![Endpoint::new("thing", target), Endpoint::new("type", tn)],
                &[("version", version.to_string())],
            )));
            for (thing, role) in &roles {
                let n = ids[*thing];
                for e in graph.edges_at(&n, Some(kinds::PLAYS))? {
                    if e.role("thing") == Some(n) {
                        ops.push(Op::Unlink(e.id));
                    }
                }
                ops.push(Op::LinkAs(edge(
                    kinds::PLAYS,
                    vec![
                        Endpoint::new("thing", n),
                        Endpoint::new("role", role_node(type_id, &role.name)),
                    ],
                    &[],
                )));
            }
            Ok(ops)
        },
    )?;
    Ok(done.revision)
}

/// A thing whose type has changed since it was applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutOfDate {
    pub thing: NodeRef,
    pub applied: u64,
    pub now: u64,
}

/// The users of type `id` applied at an older version than its current one.
pub fn out_of_date(graph: &dyn Graph, id: &str) -> SesResult<Vec<OutOfDate>> {
    let node = type_node(id);
    let now = graph.version(&node)?;
    let mut out = Vec::new();
    for e in graph.edges_at(&node, Some(kinds::APPLIED))? {
        let (Some(thing), Some(applied)) = (
            e.role("thing"),
            e.attr("version").and_then(|v| v.parse::<u64>().ok()),
        ) else {
            continue;
        };
        if applied != now {
            out.push(OutOfDate {
                thing,
                applied,
                now,
            });
        }
    }
    out.sort_by_key(|o| o.thing);
    Ok(out)
}

/// A check slot: `thing` plays `role`, which `method` checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expected {
    pub thing: NodeRef,
    pub role: String,
    pub method: String,
    /// How the role's check is fed, as the type says.
    pub feeds: Vec<Feed>,
}

/// Every check slot in `project`: each thing that plays a role with a
/// method.
pub fn expected(graph: &dyn Graph, project: NodeRef) -> SesResult<Vec<Expected>> {
    let mut out = Vec::new();
    for e in graph.edges_at(&project, Some(crate::kinds::HAS))? {
        let Some(thing) = e
            .role("thing")
            .filter(|_| e.role("project") == Some(project))
        else {
            continue;
        };
        for p in graph.edges_at(&thing, Some(kinds::PLAYS))? {
            if p.role("thing") != Some(thing) {
                continue;
            }
            let Some(rn) = p.role("role") else { continue };
            if let Some(r) = graph.get_cbor::<RoleRec>(&rn)?
                && !r.checked_by.is_empty()
            {
                out.push(Expected {
                    thing,
                    role: r.name,
                    method: r.checked_by,
                    feeds: r
                        .feeds
                        .into_iter()
                        .map(|f| Feed {
                            input: f.input,
                            source: f.source,
                            worst: if f.low == Some(true) { Worst::Low } else { Worst::High },
                        })
                        .collect(),
                });
            }
        }
    }
    out.sort_by(|a, b| (a.thing, &a.role).cmp(&(b.thing, &b.role)));
    Ok(out)
}

/// Write each shipped type that the graph does not have yet. A type that is
/// already there is left alone: an engineer may have checked or changed
/// it. Answers how many were written.
pub fn seed(graph: &dyn Graph) -> SesResult<usize> {
    let types = ses_system::builtin_types().map_err(SesError::Internal)?;
    let mut n = 0;
    for t in &types {
        if load_type(graph, &t.id)?.is_none() {
            save_type(graph, t)?;
            n += 1;
        }
    }
    Ok(n)
}
