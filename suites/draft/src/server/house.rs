//! A project's typed building, drawn in the 3D model (ADR 0210).
//!
//! The building's shape (floors, walls, roofs, beams, posts) is typed in
//! Analysis, for wind, snow and seismic. Before the model was drawn in 3D a
//! project could also frame it: a tree of elements placed by relationships
//! (ADR 0018). Nothing writes those records any more, and nothing deletes
//! them; [`DraftService::bring_house`] draws both once, when a person asks.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ses_ports::{Endpoint, NewEdge, Op};
use ses_ports::migrate::{Converter, keep_keyed};
use ses_ports::{Edge, NodeRef, Principal, SesError, SesResult, spaces};
use ses_system::{ProtoRef, ThingId};
use ses_system_store::protos::{self, Gesture};
use ses_units::Length;

use super::DraftService;
use super::store::{self, Ref, Stored, r};
use crate::drawn::{self, LEVEL};
use crate::dto::{BringHouse, DrawnDto, HouseDto, NewLevel};
#[cfg(test)]
use crate::framed::Source;
use crate::framed::{Face, FaceRef, Link, Node, Props, Rel, Tree, ValueNode};
use crate::house::{self, How};
use crate::kinds;

/// On a thing drawn from the typed building.
const HOUSE: &str = "typed.building";
/// Room left between it and what is drawn already, inches.
const CLEAR_IN: f64 = 120.0;

#[derive(Serialize, Deserialize, Clone)]
struct TreeRec {
    /// Indexed: one tree per project.
    project: NodeRef,
    revision: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    assembly: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    updated_by: Option<NodeRef>,
    #[serde(default)]
    updated_at: i64,
}

/// One node. Its parent is here as a name (it may be an assembly, which
/// lives in another suite); `draft.child_of` links it when the parent is
/// a tree node.
#[derive(Serialize, Deserialize, Clone)]
struct NodeRec {
    /// Indexed: nodes are found by tree.
    tree: NodeRef,
    #[serde(flatten)]
    node: Node,
    #[serde(default)]
    order: u32,
}

/// A function node of a tree.
#[derive(Serialize, Deserialize, Clone)]
struct ValueRec {
    /// Indexed: function nodes are found by tree.
    tree: NodeRef,
    #[serde(flatten)]
    value: ValueNode,
    #[serde(default)]
    order: u32,
}

const NODE_IN: Ref = r("tree", kinds::NODE_IN, "node", "tree", false);
const TREE_OF: Ref = r("project", kinds::TREE_OF, "tree", "project", false);

impl Stored for TreeRec {
    const SPACE: ses_ports::SpaceDecl = spaces::BUILDING_TREE;
    const REFS: &'static [Ref] = &[TREE_OF, store::UPDATED_BY];
}
impl Stored for NodeRec {
    const SPACE: ses_ports::SpaceDecl = spaces::TREE_NODE;
    const REFS: &'static [Ref] = &[NODE_IN];
}
impl Stored for ValueRec {
    const SPACE: ses_ports::SpaceDecl = spaces::TREE_VALUE;
    const REFS: &'static [Ref] = &[NODE_IN];
}

fn bad(e: impl Into<String>) -> SesError {
    SesError::Invalid(e.into())
}

#[cfg(test)]
fn face_name(f: Face) -> String {
    serde_json::to_value(f)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn face_of(s: &str) -> Option<Face> {
    serde_json::from_value(serde_json::Value::String(s.into())).ok()
}

#[cfg(test)]
fn source_name(s: Source) -> String {
    serde_json::to_value(s)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// A relationship as an edge: endpoint roles for tree nodes (and the tree
/// when it names no other node), `role` attrs
/// as `node@face` for every face (so part faces survive), numbers as attrs.
#[cfg(test)]
fn rel_edge(
    l: &Link,
    order: usize,
    node_of: &BTreeMap<String, NodeRef>,
    tree: NodeRef,
) -> Option<NewEdge> {
    let placed = *node_of.get(&l.node)?;
    let mut ends = vec![Endpoint::new("placed", placed)];
    let mut attrs: Vec<(String, String)> = Vec::new();
    let face =
        |role: &str, f: &FaceRef, attrs: &mut Vec<(String, String)>, ends: &mut Vec<Endpoint>| {
            if let Some(n) = node_of.get(&f.node) {
                ends.push(Endpoint::new(role, *n));
            }
            attrs.push((
                role.to_string(),
                format!("{}@{}", f.node, face_name(f.face)),
            ));
        };
    let kind = match &l.rel {
        Rel::Between {
            a,
            b,
            past_a,
            past_b,
        } => {
            face("a", a, &mut attrs, &mut ends);
            face("b", b, &mut attrs, &mut ends);
            attrs.push(("past_a".into(), past_a.clone()));
            attrs.push(("past_b".into(), past_b.clone()));
            "between"
        }
        Rel::Along {
            face: f,
            flush,
            offset,
        } => {
            face("face", f, &mut attrs, &mut ends);
            attrs.push(("flush".into(), face_name(*flush)));
            attrs.push(("offset".into(), offset.clone()));
            "along"
        }
        Rel::OffsetFrom {
            face: f,
            offset,
            own,
        } => {
            face("face", f, &mut attrs, &mut ends);
            attrs.push(("offset".into(), offset.clone()));
            attrs.push(("own".into(), face_name(*own)));
            "offset_from"
        }
        Rel::Repeats {
            from,
            spacing,
            up_to,
            first,
            range,
        } => {
            face("from", from, &mut attrs, &mut ends);
            face("up_to", up_to, &mut attrs, &mut ends);
            attrs.push(("spacing".into(), spacing.clone()));
            attrs.push(("first".into(), first.clone()));
            if let Some([lo, hi]) = range {
                attrs.push(("range".into(), format!("{lo}..{hi}")));
            }
            "repeats"
        }
        Rel::SitsOn { on } => {
            let joined: Vec<String> = on
                .iter()
                .map(|f| format!("{}@{}", f.node, face_name(f.face)))
                .collect();
            for f in on {
                if let Some(n) = node_of.get(&f.node) {
                    ends.push(Endpoint::new("on", *n));
                }
            }
            attrs.push(("on".into(), joined.join(" ")));
            "sits_on"
        }
        Rel::Flush { own, with, offset } => {
            face("with", with, &mut attrs, &mut ends);
            attrs.push(("own".into(), face_name(*own)));
            attrs.push(("offset".into(), offset.clone()));
            "flush"
        }
    };
    // Faces of the building's assemblies are not nodes here: such an edge
    // also ends at the tree, so it always joins two nodes.
    if ends.len() < 2 {
        ends.push(Endpoint::new("tree", tree));
    }
    let mut e = NewEdge::new(kinds::REL, ends)
        .attr("rel", kind)
        .attr("order", format!("{order:05}"));
    for (k, v) in attrs {
        if !v.is_empty() {
            e = e.attr(&k, v);
        }
    }
    if l.props.locked {
        e = e.attr("locked", "1");
    }
    if l.props.touches_only {
        e = e.attr("touches_only", "1");
    }
    if l.props.source != Source::default() {
        e = e.attr("source", source_name(l.props.source));
    }
    Some(e)
}

fn rel_of(e: &Edge, name_of: &BTreeMap<NodeRef, String>) -> Option<Link> {
    let placed = name_of.get(&e.role("placed")?)?.clone();
    let a = |k: &str| e.attr(k).unwrap_or("").to_string();
    let f = |k: &str| -> Option<FaceRef> {
        let v = e.attr(k)?;
        let (node, face) = v.rsplit_once('@')?;
        Some(FaceRef {
            node: node.to_string(),
            face: face_of(face)?,
        })
    };
    let rel = match e.attr("rel")? {
        "between" => Rel::Between {
            a: f("a")?,
            b: f("b")?,
            past_a: a("past_a"),
            past_b: a("past_b"),
        },
        "along" => Rel::Along {
            face: f("face")?,
            flush: face_of(&a("flush")).unwrap_or(Face::Outside),
            offset: a("offset"),
        },
        "offset_from" => Rel::OffsetFrom {
            face: f("face")?,
            offset: a("offset"),
            own: face_of(&a("own")).unwrap_or(Face::Axis),
        },
        "repeats" => Rel::Repeats {
            from: f("from")?,
            up_to: f("up_to")?,
            spacing: a("spacing"),
            first: a("first"),
            range: e.attr("range").and_then(|r| {
                let (lo, hi) = r.split_once("..")?;
                Some([lo.parse().ok()?, hi.parse().ok()?])
            }),
        },
        "sits_on" => Rel::SitsOn {
            on: a("on")
                .split_whitespace()
                .filter_map(|x| {
                    let (node, face) = x.rsplit_once('@')?;
                    Some(FaceRef {
                        node: node.into(),
                        face: face_of(face)?,
                    })
                })
                .collect(),
        },
        "flush" => Rel::Flush {
            own: face_of(&a("own")).unwrap_or(Face::Top),
            with: f("with")?,
            offset: a("offset"),
        },
        _ => return None,
    };
    let source = e
        .attr("source")
        .and_then(|s| serde_json::from_value(serde_json::Value::String(s.into())).ok())
        .unwrap_or_default();
    Some(Link {
        node: placed,
        rel,
        props: Props {
            locked: e.attr("locked") == Some("1"),
            source,
            touches_only: e.attr("touches_only") == Some("1"),
        },
    })
}

impl DraftService {
    /// The framing a project's building had, or none.
    fn framed(&self, project: NodeRef) -> SesResult<Option<Tree>> {
        let graph = self.graph.as_ref();
        let Some((id, rec)) = store::under::<TreeRec>(graph, project, &TREE_OF)?.into_iter().next() else { return Ok(None) };
        let mut nodes = store::under::<NodeRec>(graph, id, &NODE_IN)?;
        nodes.sort_by(|a, b| a.1.order.cmp(&b.1.order).then(a.1.node.id.cmp(&b.1.node.id)));
        // A parent edge to a building part names that part.
        let part_of: BTreeMap<NodeRef, String> = self.part_things(project)?.into_iter().map(|(mark, n)| (n, mark)).collect();
        for (n, r) in &mut nodes {
            for e in graph.edges_at(n, Some(kinds::CHILD_OF))? {
                if e.role("child") == Some(*n)
                    && let Some(mark) = e.role("parent").and_then(|p| part_of.get(&p))
                {
                    r.node.parent = mark.clone();
                }
            }
        }
        let name_of: BTreeMap<NodeRef, String> = nodes.iter().map(|(n, r)| (*n, r.node.id.clone())).collect();
        let mut seen = BTreeSet::new();
        let mut links: Vec<(String, Link)> = Vec::new();
        for (n, _) in &nodes {
            for e in graph.edges_at(n, Some(kinds::REL))? {
                if e.role("placed") != Some(*n) || !seen.insert(e.id) {
                    continue;
                }
                if let Some(l) = rel_of(&e, &name_of) {
                    links.push((e.attr("order").unwrap_or("").to_string(), l));
                }
            }
        }
        links.sort_by(|a, b| a.0.cmp(&b.0));
        let mut values = store::under::<ValueRec>(graph, id, &NODE_IN)?;
        values.sort_by_key(|v| v.1.order);
        Ok(Some(Tree {
            nodes: nodes.into_iter().map(|(_, r)| r.node).collect(),
            links: links.into_iter().map(|(_, l)| l).collect(),
            assembly: rec.assembly,
            values: values.into_iter().map(|(_, r)| r.value).collect(),
        }))
    }

    /// The building's parts by id, as things (empty before the project's
    /// criteria are in the system store).
    fn part_things(&self, project: NodeRef) -> SesResult<BTreeMap<String, NodeRef>> {
        use ses_criteria::parts::things;
        let saved = ses_system_store::Store::trusted(self.graph.as_ref())
            .load(&super::design::service_principal(), project)?;
        let Some(b) = saved
            .model
            .things
            .iter()
            .find(|t| t.kind.as_str() == things::KIND)
        else {
            return Ok(BTreeMap::new());
        };
        Ok(things::marks(&b.id, &saved.model)
            .into_iter()
            .filter_map(|(mark, id)| id.as_str().parse().ok().map(|n| (mark, n)))
            .collect())
    }

    /// The project's building, typed. Since system-core step 5 it is read
    /// from the system store (the criteria keep it there); a project whose
    /// criteria the server has not moved yet is read through the port.
    fn building_parts(
        &self,
        project: NodeRef,
    ) -> SesResult<Option<ses_criteria::parts::Structure>> {
        use ses_criteria::parts::things;
        let saved = ses_system_store::Store::trusted(self.graph.as_ref())
            .load(&super::design::service_principal(), project)?;
        if let Some(b) = saved
            .model
            .things
            .iter()
            .find(|t| t.kind.as_str() == things::KIND)
        {
            return things::from_things(&b.id, &saved.model)
                .map(Some)
                .map_err(SesError::Internal);
        }
        match self.building.building(project)? {
            Some(json) => serde_json::from_value(json)
                .map(Some)
                .map_err(|e| bad(format!("building: {e}"))),
            None => Ok(None),
        }
    }

    /// The typed building as things to draw; `None` when there is none.
    fn typed_house(&self, project: NodeRef) -> SesResult<Option<(house::House, bool)>> {
        let Some(s) = self.building_parts(project)?.filter(|s| !s.is_empty()) else { return Ok(None) };
        let tree = self.framed(project)?.unwrap_or_default();
        let h = house::of(&s, &tree);
        Ok((!h.pieces.is_empty()).then_some((h, !tree.nodes.is_empty())))
    }

    /// Whether the project has a typed building, and what it is.
    pub fn typed_building(&self, p: &Principal, project: NodeRef) -> SesResult<Option<HouseDto>> {
        self.access(p, project)?;
        let Some((h, framed)) = self.typed_house(project)? else { return Ok(None) };
        let saved = self.system().load(p, project)?;
        let in_model = saved.model.things.iter().any(|t| t.props.contains_key(HOUSE));
        Ok(Some(HouseDto { things: h.pieces.len(), framed, in_model }))
    }

    /// Draw the typed building in the 3D model, beside what is there. One
    /// edit: undo takes all of it back.
    pub fn bring_house(&self, p: &Principal, project: NodeRef, body: BringHouse) -> SesResult<DrawnDto> {
        let mut notes = Vec::new();
        let mut out = self.journaled(p, project, || {
            let (h, _) = self.typed_house(project)?.ok_or_else(|| bad("This project has no typed building"))?;
            let mut saved = self.system().load(p, project)?;
            if saved.revision != body.revision {
                return Err(SesError::Conflict("The model changed since you opened it. Reload.".into()));
            }
            if saved.model.things.iter().any(|t| t.props.contains_key(HOUSE)) {
                return Err(bad("The typed building is in the model already"));
            }
            notes = h.notes.clone();
            let (levels, shift) = self.levels_for(p, project, &h)?;
            let mut made: Vec<ThingId> = Vec::new();
            for x in &h.pieces {
                match self.put_piece(p, project, &levels, shift, x) {
                    Ok(ids) => made.extend(ids),
                    Err(SesError::Invalid(why)) => notes.push(format!("{} not drawn: {why}", x.name)),
                    Err(e) => return Err(e),
                }
            }
            if made.is_empty() {
                return Err(bad(format!("Nothing of it could be drawn. {}", notes.join(" "))));
            }
            saved = self.system().load(p, project)?;
            let saved = self.link_contacts(p, project, saved, &made)?;
            self.drawn_of(project, &saved)
        })?;
        out.notes.extend(notes);
        Ok(out)
    }

    /// A level at each height it stands on, the model's own where it has
    /// one, and how far it is moved to stand clear of what is drawn, inches.
    fn levels_for(&self, p: &Principal, project: NodeRef, h: &house::House) -> SesResult<(Vec<(ThingId, f64)>, [f64; 2])> {
        let mut saved = self.system().load(p, project)?;
        let b = h.bounds().map(|v| v * 12.0);
        // Its corner goes to the model's own, a footing's width in.
        let mut shift = [0, 1].map(|k| (-b[k] / 12.0).ceil() * 12.0);
        if let Some(model) = Self::model_id(&saved) {
            let sub = drawn::sub_model(&saved.model, &model);
            let solved = ses_system::solve(&sub, &self.kind_library());
            let boxed = |i: usize| drawn::world_box(&solved.poses[i], [0.0; 3], solved.bodies[i].sizes().map(|v| v.quanta() as f64));
            let east = sub.things.iter().enumerate().filter(|(_, t)| t.id != model && t.kind.as_str() != LEVEL).map(|(i, _)| boxed(i).1[0]).reduce(f64::max);
            if let Some(e) = east {
                shift[0] = ((e / ses_units::length::Q_PER_IN as f64 + CLEAR_IN - b[0]) / 12.0).ceil() * 12.0;
            }
        }
        let size = |k: usize| Length::feet((((b[k + 2] + shift[k]) / 12.0).ceil() as i64).max(10));
        let mut out = Vec::new();
        for (name, at) in &h.levels {
            let at = at * 12.0;
            let find = |s: &ses_system_store::Saved| s.model.things.iter().find(|t| t.kind.as_str() == LEVEL && (drawn::elevation_of(t).to_in_f64() - at).abs() < 0.5).map(|t| t.id.clone());
            let id = match find(&saved) {
                Some(id) => id,
                None => {
                    self.add_level_sized(p, project, NewLevel { revision: saved.revision, name: name.clone(), elevation_in: at }, size(0), size(1))?;
                    saved = self.system().load(p, project)?;
                    find(&saved).ok_or_else(|| SesError::Internal("the level was not saved".into()))?
                }
            };
            let real = saved.model.get(&id).map_or(at, |t| drawn::elevation_of(t).to_in_f64());
            out.push((id, real));
        }
        Ok((out, shift))
    }

    /// Draw one piece on the level under it, and say where it came from.
    fn put_piece(&self, p: &Principal, project: NodeRef, levels: &[(ThingId, f64)], shift: [f64; 2], x: &house::Piece) -> SesResult<Vec<ThingId>> {
        let graph = self.graph.as_ref();
        let bottom = x.bottom * 12.0;
        let (level, at) = levels.iter().rev().find(|l| l.1 <= bottom + 0.5).or(levels.first()).ok_or_else(|| bad("there is no level to draw on"))?;
        let own = self.own(project, x.proto)?;
        let r = protos::load_protos(graph)?.resolve(&ProtoRef::new(own.as_str())).map_err(bad)?;
        let set: Vec<(String, Option<String>)> = x.set.iter().filter(|(k, _)| r.param(k).is_some()).map(|(k, v)| (k.to_string(), Some(v.clone()))).collect();
        let point = |q: [f64; 2]| [0, 1].map(|k| Length::from_in_f64(((q[k] * 12.0 + shift[k]) * 16.0).round() / 16.0));
        let gesture = match &x.how {
            How::Run { a, b } => Gesture::Path(vec![point(*a), point(*b)]),
            How::Middle { a, b } => {
                // A run is drawn along its side: put its middle on the line.
                let texts: BTreeMap<String, String> = x.set.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
                let thick = ses_system::values_of(&r, &texts).iter().find(|v| v.name == "thickness").and_then(|v| v.number()).unwrap_or(0.0) / 24.0;
                let east = (b[0] - a[0]).abs() > (b[1] - a[1]).abs();
                let side = |q: &[f64; 2]| if east { [q[0], q[1] - thick] } else { [q[0] + thick, q[1]] };
                Gesture::Path(vec![point(side(a)), point(side(b))])
            }
            How::Point(a) => Gesture::Point(point(*a)),
            How::Outline([w, s, e, n]) => Gesture::Outline([[*w, *s], [*e, *s], [*e, *n], [*w, *n]].map(point).to_vec()),
        };
        let saved = self.system().load(p, project)?;
        let parent = saved.model.get(level).and_then(|t| t.parent.clone());
        let (mut rev, made) = protos::draw_at(&self.system(), graph, p, project, saved.revision, &own, level, "top", Length::from_in_f64(bottom - at), parent, &gesture)?;
        for t in &made {
            if !set.is_empty() {
                rev = protos::set_values_and_fit(&self.system(), graph, p, project, rev, t, &set)?;
            }
            if let Some(r) = protos::play_own_role(&self.system(), graph, p, project, rev, t, &own)? {
                rev = r;
            }
        }
        let saved = self.system().load(p, project)?;
        let mut model = saved.model.clone();
        for t in model.things.iter_mut().filter(|t| made.contains(&t.id)) {
            t.name = x.name.clone();
            t.props.insert(HOUSE.into(), "yes".into());
            t.props.extend(x.says.iter().map(|(k, v)| (k.to_string(), v.clone())));
        }
        self.system().save(p, project, rev, saved.root.as_ref(), &model, &saved.flows)?;
        Ok(made)
    }

    /// Keep framing the way it was kept, for a test to read.
    #[cfg(test)]
    pub(super) fn keep_framed(&self, project: NodeRef, t: &Tree) -> SesResult<()> {
        let tree = self.graph.alloc_node(spaces::BUILDING_TREE)?;
        let parts = self.part_things(project)?;
        let mut ops = vec![
            store::put(tree, &TreeRec { project, revision: 1, assembly: t.assembly.clone(), updated_by: None, updated_at: 0 })?,
            Op::Link(store::edge(&TREE_OF, tree, project)),
        ];
        let mut node_of = BTreeMap::new();
        for n in &t.nodes {
            node_of.insert(n.id.clone(), self.graph.alloc_node(spaces::TREE_NODE)?);
        }
        for (k, n) in t.nodes.iter().enumerate() {
            let at = node_of[&n.id];
            ops.push(store::put(at, &NodeRec { tree, node: n.clone(), order: k as u32 })?);
            ops.push(Op::Link(store::edge(&NODE_IN, at, tree)));
            if let Some(up) = node_of.get(&n.parent).or(parts.get(&n.parent)) {
                ops.push(Op::Link(NewEdge::new(kinds::CHILD_OF, vec![Endpoint::new("child", at), Endpoint::new("parent", *up)])));
            }
        }
        ops.extend(t.links.iter().enumerate().filter_map(|(k, l)| rel_edge(l, k, &node_of, tree)).map(Op::Link));
        self.graph.apply(ops)?;
        Ok(())
    }
}

pub(super) fn legacy_converters() -> Vec<Converter> {
    use super::legacy::of;
    let kept = |space| Converter { space, convert: keep_keyed };
    vec![
        of::<TreeRec>(),
        of::<NodeRec>(),
        of::<ValueRec>(),
        // Read by nothing since ADR 0210, and kept whole.
        kept(spaces::DRAFT_LIBRARY),
        kept(spaces::TREE_REGION),
        kept(spaces::TREE_DETAIL),
        kept(spaces::EDITOR_VIEW),
    ]
}
