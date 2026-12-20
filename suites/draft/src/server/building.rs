//! Building tree records (ADR 0018) and the company template library.
//!
//! A project has one building tree node (space `building_tree`: the
//! numbers set on its assemblies) linked to the project by
//! `draft.tree_of`. Each element, layer or part is its own node (space
//! `tree_node`), linked to the tree by `draft.node_in` and, when its parent
//! is another node, by `draft.child_of`. No node holds a position. Each
//! relationship is one `draft.rel` edge from the node it places to the
//! tree nodes whose faces it names; faces of the building's assemblies
//! (owned by the criteria) are named in the edge's attributes by part id.
//!
//! The building itself (the assemblies) is read through
//! `ses_ports::BuildingSource`; drafting never writes it.
//!
//! The library has no project: every signed-in person reads it, the people
//! who draft (admins, engineers, drafters) add and change templates, and
//! built-ins ship with SES and are copied to change them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ses_ports::{
    Edge, Endpoint, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces,
};

use super::DraftService;
use super::store::{self, Ref, Stored, r};
use crate::dto::*;
use crate::kinds;
use crate::tree::canvas::EditorView;
use crate::tree::{
    DetailNode, Face, FaceRef, Link, Node, Props, Region, Rel, Source, Template, Tree, ValueNode,
    builtins,
};

#[derive(Serialize, Deserialize, Clone)]
struct LibraryRec {
    /// Records from ADR 0017 (coordinate items) have none and are skipped.
    #[serde(default)]
    template: Option<Template>,
    revision: u32,
    #[serde(default)]
    created_by: Option<NodeRef>,
    #[serde(default)]
    updated_by: Option<NodeRef>,
    #[serde(default)]
    updated_at: i64,
}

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

/// A higraph region of a tree.
#[derive(Serialize, Deserialize, Clone)]
struct RegionRec {
    /// Indexed: regions are found by tree.
    tree: NodeRef,
    #[serde(flatten)]
    region: Region,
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

/// A detail node of a tree.
#[derive(Serialize, Deserialize, Clone)]
struct DetailRec {
    /// Indexed: detail nodes are found by tree.
    tree: NodeRef,
    #[serde(flatten)]
    detail: DetailNode,
    #[serde(default)]
    order: u32,
}

/// The node editor's view of a tree (canvas pins only).
#[derive(Serialize, Deserialize, Clone)]
struct ViewRec {
    /// Indexed: one view per tree.
    tree: NodeRef,
    #[serde(default)]
    view: EditorView,
}

const IN_TREE: Ref = r("tree", store::refs::IN_TREE, "node", "tree", true);
const NODE_IN: Ref = r("tree", kinds::NODE_IN, "node", "tree", false);
const TREE_OF: Ref = r("project", kinds::TREE_OF, "tree", "project", false);

impl Stored for LibraryRec {
    const SPACE: ses_ports::SpaceDecl = spaces::DRAFT_LIBRARY;
    const REFS: &'static [Ref] = &[store::CREATED_BY, store::UPDATED_BY];
}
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
impl Stored for RegionRec {
    const SPACE: ses_ports::SpaceDecl = spaces::TREE_REGION;
    const REFS: &'static [Ref] = &[IN_TREE];
}
impl Stored for DetailRec {
    const SPACE: ses_ports::SpaceDecl = spaces::TREE_DETAIL;
    const REFS: &'static [Ref] = &[IN_TREE];
}
impl Stored for ViewRec {
    const SPACE: ses_ports::SpaceDecl = spaces::EDITOR_VIEW;
    const REFS: &'static [Ref] = &[IN_TREE];
}

trait HasTree {
    fn tree(&self) -> NodeRef;
}
impl HasTree for RegionRec {
    fn tree(&self) -> NodeRef {
        self.tree
    }
}
impl HasTree for ValueRec {
    fn tree(&self) -> NodeRef {
        self.tree
    }
}
impl HasTree for DetailRec {
    fn tree(&self) -> NodeRef {
        self.tree
    }
}
impl HasTree for ViewRec {
    fn tree(&self) -> NodeRef {
        self.tree
    }
}

fn bad(e: String) -> SesError {
    SesError::Invalid(e)
}

fn face_name(f: Face) -> String {
    serde_json::to_value(f)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn face_of(s: &str) -> Option<Face> {
    serde_json::from_value(serde_json::Value::String(s.into())).ok()
}

fn source_name(s: Source) -> String {
    serde_json::to_value(s)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// A relationship as an edge: endpoint roles for tree nodes (and the tree
/// when it names no other node), `role` attrs
/// as `node@face` for every face (so part faces survive), numbers as attrs.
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
    // --- library ----------------------------------------------------------

    pub fn library(&self, p: &Principal) -> SesResult<Vec<LibraryEntry>> {
        let can = crate::drafts(p);
        let mut out: Vec<LibraryEntry> = builtins()
            .into_iter()
            .map(|template| LibraryEntry {
                id: None,
                builtin: true,
                template,
                revision: 0,
                updated_at: 0,
                can_edit: false,
            })
            .collect();
        let mut own: Vec<LibraryEntry> = self
            .library_recs()?
            .into_iter()
            .filter_map(|(id, r)| {
                Some(LibraryEntry {
                    id: Some(id),
                    builtin: false,
                    template: r.template?,
                    revision: r.revision,
                    updated_at: r.updated_at,
                    can_edit: can,
                })
            })
            .collect();
        own.sort_by(|a, b| {
            (a.template.applies_to as u8)
                .cmp(&(b.template.applies_to as u8))
                .then(a.template.name.cmp(&b.template.name))
        });
        out.extend(own);
        Ok(out)
    }

    pub(super) fn library_edit(p: &Principal) -> SesResult<()> {
        if crate::drafts(p) {
            Ok(())
        } else {
            Err(SesError::Forbidden(
                "Only admins, engineers and drafters change the company library".into(),
            ))
        }
    }

    fn clean_template(&self, t: &mut Template, except: Option<NodeRef>) -> SesResult<()> {
        t.key = t.key.trim().to_lowercase().replace(' ', "-");
        t.name = t.name.trim().to_string();
        t.check().map_err(bad)?;
        if crate::tree::library::builtin(&t.key).is_some() {
            return Err(SesError::Invalid(format!(
                "{} is a built-in key; give the company template its own key",
                t.key
            )));
        }
        for (id, r) in self.library_recs()? {
            if Some(id) != except && r.template.is_some_and(|x| x.key == t.key) {
                return Err(SesError::Conflict(format!(
                    "The library already has a template with key {}",
                    t.key
                )));
            }
        }
        Ok(())
    }

    pub fn add_library_item(
        &self,
        p: &Principal,
        body: SaveLibraryItem,
    ) -> SesResult<LibraryEntry> {
        Self::library_edit(p)?;
        let _guard = self.graph.command();
        let mut template = body.template;
        self.clean_template(&mut template, None)?;
        let now = now_ms();
        let rec = LibraryRec {
            template: Some(template.clone()),
            revision: 1,
            created_by: Some(p.person),
            updated_by: Some(p.person),
            updated_at: now,
        };
        let id = self.graph.alloc_node(spaces::DRAFT_LIBRARY)?;
        self.graph.apply(vec![
            store::put(id, &rec)?,
            Op::Link(store::edge(&store::CREATED_BY, id, p.person)),
            Op::Link(store::edge(&store::UPDATED_BY, id, p.person)),
        ])?;
        Ok(LibraryEntry {
            id: Some(id),
            builtin: false,
            template,
            revision: 1,
            updated_at: now,
            can_edit: true,
        })
    }

    fn load_library(&self, id: NodeRef) -> SesResult<LibraryRec> {
        if id.space != spaces::DRAFT_LIBRARY.id {
            return Err(SesError::Invalid("That is not a library template".into()));
        }
        store::read::<LibraryRec>(self.graph.as_ref(), id)?
            .ok_or_else(|| SesError::NotFound("Library template not found".into()))
    }

    pub fn save_library_item(
        &self,
        p: &Principal,
        id: NodeRef,
        body: SaveLibraryItem,
    ) -> SesResult<LibraryEntry> {
        Self::library_edit(p)?;
        let _guard = self.graph.command();
        let mut rec = self.load_library(id)?;
        if body.revision != rec.revision {
            return Err(SesError::Conflict(format!(
                "Someone saved this template since you opened it (revision {} is newer than {}). Reload to see their changes.",
                rec.revision, body.revision
            )));
        }
        let mut template = body.template;
        self.clean_template(&mut template, Some(id))?;
        rec.template = Some(template.clone());
        rec.revision += 1;
        rec.updated_by = Some(p.person);
        rec.updated_at = now_ms();
        let mut ops = vec![store::put(id, &rec)?];
        store::set(self.graph.as_ref(), &store::UPDATED_BY, id, Some(p.person), &mut ops)?;
        self.graph.apply(ops)?;
        Ok(LibraryEntry {
            id: Some(id),
            builtin: false,
            template,
            revision: rec.revision,
            updated_at: rec.updated_at,
            can_edit: true,
        })
    }

    /// Remove a company template. Trees keep what was made from it; only
    /// the "placed from" links go.
    pub fn delete_library_item(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        Self::library_edit(p)?;
        let _guard = self.graph.command();
        self.load_library(id)?;
        let mut ops: Vec<Op> = self
            .graph
            .edges_at(&id, None)?
            .into_iter()
            .map(|e| Op::Unlink(e.id))
            .collect();
        ops.push(Op::Delete { node: id });
        self.graph.apply(ops)?;
        Ok(())
    }

    // --- building tree ----------------------------------------------------

    fn tree_node(&self, project: NodeRef) -> SesResult<Option<(NodeRef, TreeRec)>> {
        Ok(store::under::<TreeRec>(self.graph.as_ref(), project, &TREE_OF)?
            .into_iter()
            .next())
    }

    fn node_recs(&self, tree: NodeRef) -> SesResult<Vec<(NodeRef, NodeRec)>> {
        let mut v = store::under::<NodeRec>(self.graph.as_ref(), tree, &NODE_IN)?;
        v.sort_by(|a, b| {
            a.1.order
                .cmp(&b.1.order)
                .then(a.1.node.id.cmp(&b.1.node.id))
        });
        Ok(v)
    }

    /// The records of one tree in a space (found by their `tree` field).
    fn recs<T: Stored + HasTree>(
        &self,
        space: ses_ports::SpaceDecl,
        tree: NodeRef,
    ) -> SesResult<Vec<T>> {
        Ok(self
            .rec_ids::<T>(space, tree)?
            .into_iter()
            .map(|(_, r)| r)
            .collect())
    }

    fn rec_ids<T: Stored + HasTree>(
        &self,
        space: ses_ports::SpaceDecl,
        tree: NodeRef,
    ) -> SesResult<Vec<(NodeRef, T)>> {
        debug_assert_eq!(space.id, T::SPACE.id);
        let by = T::REFS[0];
        Ok(store::under::<T>(self.graph.as_ref(), tree, &by)?
            .into_iter()
            .filter(|(_, r)| r.tree() == tree)
            .collect())
    }

    fn library_recs(&self) -> SesResult<Vec<(NodeRef, LibraryRec)>> {
        store::all(self.graph.as_ref())
    }

    fn view_of(&self, tree: NodeRef) -> SesResult<Option<(NodeRef, ViewRec)>> {
        Ok(self
            .rec_ids::<ViewRec>(spaces::EDITOR_VIEW, tree)?
            .into_iter()
            .next())
    }

    /// Read a tree back from its nodes and edges.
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

    fn read_tree(&self, id: NodeRef, rec: &TreeRec) -> SesResult<(Tree, Vec<(NodeRef, NodeRec)>)> {
        let mut nodes = self.node_recs(id)?;
        // A parent edge to a building part names that part.
        let part_of: BTreeMap<NodeRef, String> = self
            .part_things(rec.project)?
            .into_iter()
            .map(|(mark, n)| (n, mark))
            .collect();
        for (n, r) in &mut nodes {
            for e in self.graph.edges_at(n, Some(kinds::CHILD_OF))? {
                if e.role("child") == Some(*n)
                    && let Some(mark) = e.role("parent").and_then(|p| part_of.get(&p))
                {
                    r.node.parent = mark.clone();
                }
            }
        }
        let name_of: BTreeMap<NodeRef, String> =
            nodes.iter().map(|(n, r)| (*n, r.node.id.clone())).collect();
        let mut seen = BTreeSet::new();
        let mut links: Vec<(String, Link)> = Vec::new();
        for (n, _) in &nodes {
            for e in self.graph.edges_at(n, Some(kinds::REL))? {
                if e.role("placed") != Some(*n) || !seen.insert(e.id) {
                    continue;
                }
                if let Some(l) = rel_of(&e, &name_of) {
                    links.push((e.attr("order").unwrap_or("").to_string(), l));
                }
            }
        }
        links.sort_by(|a, b| a.0.cmp(&b.0));
        let mut regions: Vec<RegionRec> = self.recs(spaces::TREE_REGION, id)?;
        regions.sort_by(|a, b| a.order.cmp(&b.order));
        let mut values: Vec<ValueRec> = self.recs(spaces::TREE_VALUE, id)?;
        values.sort_by(|a, b| a.order.cmp(&b.order));
        let mut details: Vec<DetailRec> = self.recs(spaces::TREE_DETAIL, id)?;
        details.sort_by(|a, b| a.order.cmp(&b.order));
        let tree = Tree {
            nodes: nodes.iter().map(|(_, r)| r.node.clone()).collect(),
            links: links.into_iter().map(|(_, l)| l).collect(),
            assembly: rec.assembly.clone(),
            regions: regions.into_iter().map(|r| r.region).collect(),
            values: values.into_iter().map(|r| r.value).collect(),
            details: details.into_iter().map(|r| r.detail).collect(),
        };
        Ok((tree, nodes))
    }

    /// The project's building, typed. Since system-core step 5 it is read
    /// from the system store (the criteria keep it there); a project whose
    /// criteria the server has not moved yet is read through the port.
    pub(super) fn building_parts(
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

    pub fn get_tree(&self, p: &Principal, project: NodeRef) -> SesResult<TreeDto> {
        let a = self.access(p, project)?;
        let building = match self.building_parts(project)? {
            Some(s) => Some(serde_json::to_value(&s).map_err(|e| {
                SesError::Internal(format!("building did not serialize: {e}"))
            })?),
            None => None,
        };
        let (tree, view, revision, updated_at) = match self.tree_node(project)? {
            Some((id, rec)) => (
                self.read_tree(id, &rec)?.0,
                self.view_of(id)?.map(|(_, v)| v.view).unwrap_or_default(),
                rec.revision,
                rec.updated_at,
            ),
            None => (Tree::default(), EditorView::default(), 0, 0),
        };
        Ok(TreeDto {
            project,
            building,
            tree,
            view,
            revision,
            updated_at,
            can_edit: Self::can_edit(p, a),
        })
    }

    /// The ops that make the stored nodes and edges match `t`.
    fn write_tree(
        &self,
        tree: NodeRef,
        t: &Tree,
        old: &[(NodeRef, NodeRec)],
        parts: &BTreeMap<String, NodeRef>,
    ) -> SesResult<Vec<Op>> {
        let mut ops = Vec::new();
        let old_by_id: BTreeMap<&str, NodeRef> =
            old.iter().map(|(n, r)| (r.node.id.as_str(), *n)).collect();
        let mut unlinked = BTreeSet::new();
        for (n, _) in old {
            for kind in [kinds::REL, kinds::NODE_IN, kinds::CHILD_OF] {
                for e in self.graph.edges_at(n, Some(kind))? {
                    if unlinked.insert(e.id) {
                        ops.push(Op::Unlink(e.id));
                    }
                }
            }
        }
        let mut node_of: BTreeMap<String, NodeRef> = BTreeMap::new();
        for n in &t.nodes {
            let r = match old_by_id.get(n.id.as_str()) {
                Some(r) => *r,
                None => self.graph.alloc_node(spaces::TREE_NODE)?,
            };
            node_of.insert(n.id.clone(), r);
        }
        for (k, n) in t.nodes.iter().enumerate() {
            let r = node_of[&n.id];
            ops.push(store::put(
                r,
                &NodeRec {
                    tree,
                    node: n.clone(),
                    order: k as u32,
                },
            )?);
            ops.push(Op::Link(NewEdge::new(
                kinds::NODE_IN,
                vec![Endpoint::new("node", r), Endpoint::new("tree", tree)],
            )));
            // The parent is a node ref: another tree node, or a part of the
            // building (a thing in the system store, system-core step 5).
            // The name stays in the record for a parent that has gone.
            if let Some(parent) = node_of.get(&n.parent).or_else(|| parts.get(&n.parent)) {
                ops.push(Op::Link(NewEdge::new(
                    kinds::CHILD_OF,
                    vec![Endpoint::new("child", r), Endpoint::new("parent", *parent)],
                )));
            }
        }
        for (i, l) in t.links.iter().enumerate() {
            if let Some(e) = rel_edge(l, i, &node_of, tree) {
                ops.push(Op::Link(e));
            }
        }
        // Function nodes, by id.
        let old_values = self.rec_ids::<ValueRec>(spaces::TREE_VALUE, tree)?;
        for (n, _) in &old_values {
            for kind in [kinds::READS, kinds::NODE_IN] {
                for e in self.graph.edges_at(n, Some(kind))? {
                    if unlinked.insert(e.id) {
                        ops.push(Op::Unlink(e.id));
                    }
                }
            }
        }
        let mut value_of: BTreeMap<String, NodeRef> = BTreeMap::new();
        for (k, v) in t.values.iter().enumerate() {
            let r = match old_values.iter().find(|(_, o)| o.value.id == v.id) {
                Some((n, _)) => *n,
                None => self.graph.alloc_node(spaces::TREE_VALUE)?,
            };
            value_of.insert(v.id.clone(), r);
            ops.push(store::put(
                r,
                &ValueRec {
                    tree,
                    value: v.clone(),
                    order: k as u32,
                },
            )?);
            ops.push(Op::Link(NewEdge::new(
                kinds::NODE_IN,
                vec![Endpoint::new("node", r), Endpoint::new("tree", tree)],
            )));
        }
        for (n, o) in &old_values {
            if !value_of.contains_key(&o.value.id) {
                ops.push(Op::Delete { node: *n });
            }
        }
        // Value links, from the formulas (the formulas are the record).
        let target = |name: &str| -> Option<NodeRef> {
            if let Some(r) = value_of.get(name) {
                return Some(*r);
            }
            let (id, _) = name.rsplit_once('.')?;
            node_of.get(id).copied()
        };
        let mut reads: Vec<(NodeRef, String, String)> = Vec::new();
        for n in &t.nodes {
            for (k, f) in Tree::fields(n) {
                for nm in Tree::names_in(&f) {
                    reads.push((node_of[&n.id], k.clone(), nm));
                }
            }
        }
        for v in &t.values {
            for nm in Tree::names_in(&v.formula) {
                reads.push((value_of[&v.id], "out".into(), nm));
            }
        }
        for (reader, key, nm) in reads {
            if let Some(src) = target(&nm)
                && src != reader
            {
                ops.push(Op::Link(
                    NewEdge::new(
                        kinds::READS,
                        vec![
                            Endpoint::new("reader", reader),
                            Endpoint::new("source", src),
                        ],
                    )
                    .attr("key", key)
                    .attr("name", nm),
                ));
            }
        }
        // Regions: one record each, and one hyperedge to its members.
        let old_regions = self.rec_ids::<RegionRec>(spaces::TREE_REGION, tree)?;
        for (n, _) in &old_regions {
            for e in self.graph.edges_at(n, Some(store::refs::IN_TREE))? {
                if unlinked.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
            for e in self.graph.edges_at(n, Some(kinds::REGION))? {
                if unlinked.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
        }
        let mut region_of: BTreeSet<String> = BTreeSet::new();
        for (k, g) in t.regions.iter().enumerate() {
            let r = match old_regions.iter().find(|(_, o)| o.region.id == g.id) {
                Some((n, _)) => *n,
                None => self.graph.alloc_node(spaces::TREE_REGION)?,
            };
            region_of.insert(g.id.clone());
            ops.push(store::put(
                r,
                &RegionRec {
                    tree,
                    region: g.clone(),
                    order: k as u32,
                },
            )?);
            ops.push(Op::Link(store::edge(&IN_TREE, r, tree)));
            let mut ends = vec![Endpoint::new("region", r)];
            for m in &g.members {
                if let Some(n) = node_of.get(m) {
                    ends.push(Endpoint::new("member", *n));
                }
            }
            ends.push(Endpoint::new("tree", tree));
            ops.push(Op::Link(
                NewEdge::new(kinds::REGION, ends).attr("members", g.members.join(" ")),
            ));
        }
        for (n, o) in &old_regions {
            if !region_of.contains(&o.region.id) {
                ops.push(Op::Delete { node: *n });
            }
        }
        // Detail nodes: one record each, and one hyperedge to the members.
        let old_details = self.rec_ids::<DetailRec>(spaces::TREE_DETAIL, tree)?;
        for (n, _) in &old_details {
            for e in self.graph.edges_at(n, Some(store::refs::IN_TREE))? {
                if unlinked.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
            for e in self.graph.edges_at(n, Some(kinds::DETAIL_AT))? {
                if unlinked.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
        }
        let mut detail_of: BTreeSet<String> = BTreeSet::new();
        for (k, d) in t.details.iter().enumerate() {
            let r = match old_details.iter().find(|(_, o)| o.detail.id == d.id) {
                Some((n, _)) => *n,
                None => self.graph.alloc_node(spaces::TREE_DETAIL)?,
            };
            detail_of.insert(d.id.clone());
            ops.push(store::put(
                r,
                &DetailRec {
                    tree,
                    detail: d.clone(),
                    order: k as u32,
                },
            )?);
            ops.push(Op::Link(store::edge(&IN_TREE, r, tree)));
            let mut ends = vec![Endpoint::new("detail", r)];
            for m in &d.at {
                if let Some(n) = node_of.get(m) {
                    ends.push(Endpoint::new("member", *n));
                }
            }
            ends.push(Endpoint::new("tree", tree));
            ops.push(Op::Link(
                NewEdge::new(kinds::DETAIL_AT, ends).attr("at", d.at.join(" ")),
            ));
        }
        for (n, o) in &old_details {
            if !detail_of.contains(&o.detail.id) {
                ops.push(Op::Delete { node: *n });
            }
        }
        for (n, r) in old {
            if !node_of.contains_key(&r.node.id) {
                ops.push(Op::Delete { node: *n });
            }
        }
        Ok(ops)
    }

    /// Change a number of the building from the drawing view. The building
    /// belongs to the criteria, so the change goes through
    /// `BuildingSource::set_building` and its rules; then the tree's
    /// revision moves so every window redraws.
    pub fn edit_building(
        &self,
        p: &Principal,
        project: NodeRef,
        body: BuildingEdit,
    ) -> SesResult<TreeDto> {
        self.edit_access(p, project)?;
        let mut s = self
            .building_parts(project)?
            .ok_or_else(|| bad("This project has no building yet".into()))?;
        crate::tree::draw::edit(&mut s, &body.part, &body.key, body.value).map_err(bad)?;
        let parts = serde_json::to_value(&s)
            .map_err(|e| SesError::Internal(format!("building did not serialize: {e}")))?;
        self.building.set_building(p, project, parts)?;
        let (tree, revision) = match self.tree_node(project)? {
            Some((id, rec)) => (self.read_tree(id, &rec)?.0, rec.revision),
            None => (Tree::default(), 0),
        };
        self.save_tree(
            p,
            project,
            SaveTree {
                revision,
                tree,
                view: None,
            },
        )
    }

    pub fn save_tree(&self, p: &Principal, project: NodeRef, body: SaveTree) -> SesResult<TreeDto> {
        self.edit_access(p, project)?;
        let _guard = self.graph.command();
        let mut t = body.tree;
        let mut ids = BTreeSet::new();
        for n in &mut t.nodes {
            n.id = n.id.trim().to_string();
            if n.id.is_empty() || n.id.contains(char::is_whitespace) || n.id.contains('@') {
                return Err(bad(format!(
                    "\"{}\" cannot be a node id (no spaces or @)",
                    n.id
                )));
            }
            if !ids.insert(n.id.clone()) {
                return Err(bad(format!("Node id {} is used twice", n.id)));
            }
        }
        for v in &mut t.values {
            v.id = v.id.trim().to_string();
            if v.id.is_empty() || v.id.contains(char::is_whitespace) || v.id.contains('@') {
                return Err(bad(format!(
                    "\"{}\" cannot be a function node id (no spaces or @)",
                    v.id
                )));
            }
            if !ids.insert(v.id.clone()) {
                return Err(bad(format!("Id {} is used twice", v.id)));
            }
        }
        for d in &mut t.details {
            d.id = d.id.trim().to_string();
            if d.id.is_empty() || d.id.contains(char::is_whitespace) || d.id.contains('@') {
                return Err(bad(format!(
                    "\"{}\" cannot be a detail node id (no spaces or @)",
                    d.id
                )));
            }
            if !ids.insert(d.id.clone()) {
                return Err(bad(format!("Id {} is used twice", d.id)));
            }
        }
        let mut rids = BTreeSet::new();
        for g in &mut t.regions {
            g.id = g.id.trim().to_string();
            g.name = g.name.trim().to_string();
            if g.id.is_empty() || !rids.insert(g.id.clone()) {
                return Err(bad(format!(
                    "Region id \"{}\" is empty or used twice",
                    g.id
                )));
            }
        }
        // Incomplete trees save: what cannot be placed is flagged on read.
        let now = now_ms();
        let (id, mut rec, old, mut ops) = match self.tree_node(project)? {
            Some((id, rec)) => {
                if body.revision != rec.revision {
                    return Err(SesError::Conflict(format!(
                        "Someone saved this building since you opened it (revision {} is newer than {}). Reload to see their changes.",
                        rec.revision, body.revision
                    )));
                }
                let old = self.node_recs(id)?;
                (id, rec, old, Vec::new())
            }
            None => {
                let id = self.graph.alloc_node(spaces::BUILDING_TREE)?;
                let rec = TreeRec {
                    project,
                    revision: 0,
                    assembly: BTreeMap::new(),
                    updated_by: None,
                    updated_at: now,
                };
                let link = Op::Link(NewEdge::new(
                    kinds::TREE_OF,
                    vec![Endpoint::new("tree", id), Endpoint::new("project", project)],
                ));
                (id, rec, Vec::new(), vec![link])
            }
        };
        let parts = self.part_things(project)?;
        ops.extend(self.write_tree(id, &t, &old, &parts)?);
        if let Some(view) = body.view {
            let at = match self.view_of(id)? {
                Some((n, _)) => n,
                None => {
                    let n = self.graph.alloc_node(spaces::EDITOR_VIEW)?;
                    ops.push(Op::Link(store::edge(&IN_TREE, n, id)));
                    n
                }
            };
            ops.push(store::put(at, &ViewRec { tree: id, view })?);
        }
        rec.assembly = t.assembly.clone();
        rec.revision += 1;
        rec.updated_by = Some(p.person);
        rec.updated_at = now;
        ops.push(store::put(id, &rec)?);
        store::set(self.graph.as_ref(), &store::UPDATED_BY, id, Some(p.person), &mut ops)?;
        self.graph.apply(ops)?;
        if rec.revision == 1 {
            self.note(project, p, "Started the building tree");
        }
        self.get_tree(p, project)
    }

    /// The building as the drafting window draws it (ADR 0026): its
    /// assemblies and every placed element, worked out for this revision.
    pub fn building_scene(&self, p: &Principal, project: NodeRef) -> SesResult<ses_view::Scene> {
        let dto = self.get_tree(p, project)?;
        let Some(b) = dto.building else {
            return Err(SesError::NotFound(
                "This project has no building yet: add it on the criteria geometry screen".into(),
            ));
        };
        let s: ses_criteria::parts::Structure = serde_json::from_value(b)
            .map_err(|e| SesError::Internal(format!("building did not read: {e}")))?;
        let solved = dto.tree.solve(&s);
        let name = self
            .work
            .summary(project)
            .map(|x| x.name)
            .unwrap_or_default();
        let ids = self.scene_ids(project)?;
        Ok(crate::scene::from_building(&name, &dto.tree, &solved, &ids))
    }

    /// The graph node behind each scene key: the building and its parts are
    /// things (by mark), elements are tree nodes (by id). The right-click
    /// card asks the graph about these.
    fn scene_ids(&self, project: NodeRef) -> SesResult<BTreeMap<String, String>> {
        use ses_criteria::parts::things;
        let mut ids: BTreeMap<String, String> = self
            .part_things(project)?
            .into_iter()
            .map(|(mark, n)| (mark, n.to_string()))
            .collect();
        let saved = ses_system_store::Store::trusted(self.graph.as_ref())
            .load(&super::design::service_principal(), project)?;
        if let Some(b) = saved
            .model
            .things
            .iter()
            .find(|t| t.kind.as_str() == things::KIND)
        {
            ids.insert("building".into(), b.id.to_string());
        }
        if let Some((tree, _)) = self.tree_node(project)? {
            for (n, rec) in self.node_recs(tree)? {
                ids.insert(rec.node.id.clone(), n.to_string());
            }
        }
        Ok(ids)
    }

    /// One sheet of the project's set as SVG.
    pub fn sheet_svg(&self, p: &Principal, project: NodeRef, number: &str) -> SesResult<String> {
        let dto = self.get_tree(p, project)?;
        let Some(b) = dto.building else {
            return Err(SesError::NotFound(
                "This project has no building yet: add it on the criteria geometry screen".into(),
            ));
        };
        let s: ses_criteria::parts::Structure = serde_json::from_value(b)
            .map_err(|e| SesError::Internal(format!("building did not read: {e}")))?;
        let solved = dto.tree.solve(&s);
        let name = self
            .work
            .summary(project)
            .map(|x| x.name)
            .unwrap_or_default();
        let pages = crate::tree::sheet::sheet_set(&dto.tree, &solved, &name);
        let page = pages
            .iter()
            .find(|x| x.number.eq_ignore_ascii_case(number))
            .ok_or_else(|| SesError::NotFound(format!("No sheet {number}")))?;
        Ok(crate::tree::svg::page_svg(page, None))
    }
}

pub(super) fn legacy_converters() -> Vec<ses_ports::migrate::Converter> {
    use super::legacy::of;
    vec![
        of::<LibraryRec>(),
        of::<TreeRec>(),
        of::<NodeRec>(),
        of::<ValueRec>(),
        of::<RegionRec>(),
        of::<DetailRec>(),
        of::<ViewRec>(),
    ]
}

pub(super) fn register_documents(docs: &ses_ports::Documents) {
    // Every tree save rewrites the tree record with its new revision.
    docs.register(spaces::BUILDING_TREE, |g, node, _| {
        Ok(store::read::<TreeRec>(g, *node)
            .map_err(|e| ses_ports::GraphError::Codec(e.to_string()))?
            .map(|rec| ses_ports::Doc::project(rec.project, crate::keys::tree(rec.project), rec.revision as u64))
            .into_iter()
            .collect())
    });
    // The library has no revision of its own: the commit time.
    docs.register(spaces::DRAFT_LIBRARY, |_, _, at| Ok(vec![ses_ports::Doc::office(crate::keys::LIBRARY.to_string(), at)]));
}
