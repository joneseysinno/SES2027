//! Building drafting records: the company library and project drawings.
//!
//! The library has no project: every signed-in person reads it, the people
//! who draft (admins, engineers, drafters) add and change items, and
//! built-ins ship with SES and are copied to change them.
//!
//! A drawing is one node; each placed item is its own node (its library
//! item copy, parameter values and plan position), linked to the drawing by
//! `draft.placed_in`. What an item sits on is a `draft.sits_on` hyperedge
//! (upper, lower...), never a field, so the load path is in the graph.
//! Elevations, storeys and every view are derived.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_ports::{
    Endpoint, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces,
};

use super::DraftService;
use crate::drawing::{Drawing, Item, Placed, builtins, svg, views};
use crate::dto::*;
use crate::kinds;

#[derive(Serialize, Deserialize, Clone)]
struct LibraryRec {
    item: Item,
    revision: u32,
    #[serde(default)]
    created_by: Option<NodeRef>,
    #[serde(default)]
    updated_by: Option<NodeRef>,
    #[serde(default)]
    updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone)]
struct DrawingRec {
    /// Indexed: drawings are found by project.
    project: NodeRef,
    name: String,
    revision: u32,
    #[serde(default)]
    created_by: Option<NodeRef>,
    #[serde(default)]
    created_at: i64,
    #[serde(default)]
    updated_at: i64,
}

/// One placed item. `on` is not here: it is the `draft.sits_on` edge.
#[derive(Serialize, Deserialize, Clone)]
struct ItemRec {
    /// Indexed: items are found by drawing.
    drawing: NodeRef,
    id: String,
    name: String,
    item: Item,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    set: BTreeMap<String, String>,
    at: [f64; 2],
    #[serde(default)]
    z: f64,
    #[serde(default)]
    rot: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    source: String,
    /// Keeps the drawing's order.
    #[serde(default)]
    order: u32,
}

fn bad(e: String) -> SesError {
    SesError::Invalid(e)
}

impl DraftService {
    // --- library ----------------------------------------------------------

    pub fn library(&self, p: &Principal) -> SesResult<Vec<LibraryEntry>> {
        let can = crate::drafts(p);
        let mut out: Vec<LibraryEntry> = builtins::all()
            .into_iter()
            .map(|item| LibraryEntry {
                id: None,
                builtin: true,
                item,
                revision: 0,
                updated_at: 0,
                can_edit: false,
            })
            .collect();
        let mut own: Vec<LibraryEntry> = self
            .graph
            .list_json::<LibraryRec>(spaces::DRAFT_LIBRARY)?
            .into_iter()
            .map(|(id, r)| LibraryEntry {
                id: Some(id),
                builtin: false,
                item: r.item,
                revision: r.revision,
                updated_at: r.updated_at,
                can_edit: can,
            })
            .collect();
        own.sort_by(|a, b| {
            a.item
                .category
                .cmp(&b.item.category)
                .then(a.item.name.cmp(&b.item.name))
        });
        out.extend(own);
        Ok(out)
    }

    fn library_edit(p: &Principal) -> SesResult<()> {
        if crate::drafts(p) {
            Ok(())
        } else {
            Err(SesError::Forbidden(
                "Only admins, engineers and drafters change the company library".into(),
            ))
        }
    }

    fn clean_item(&self, item: &mut Item, except: Option<NodeRef>) -> SesResult<()> {
        item.key = item.key.trim().to_lowercase().replace(' ', "-");
        item.name = item.name.trim().to_string();
        item.check().map_err(bad)?;
        if builtins::find(&item.key).is_some() {
            return Err(SesError::Invalid(format!(
                "{} is a built-in key; give the company item its own key",
                item.key
            )));
        }
        for id in self
            .graph
            .find(spaces::DRAFT_LIBRARY, "item.key", &item.key)?
        {
            if Some(id) != except {
                return Err(SesError::Conflict(format!(
                    "The library already has an item with key {}",
                    item.key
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
        let mut item = body.item;
        self.clean_item(&mut item, None)?;
        let now = now_ms();
        let rec = LibraryRec {
            item,
            revision: 1,
            created_by: Some(p.person),
            updated_by: Some(p.person),
            updated_at: now,
        };
        let id = self.graph.alloc_node(spaces::DRAFT_LIBRARY)?;
        self.graph.apply(vec![Op::put_json(id, &rec)?])?;
        self.changes.changed(crate::keys::LIBRARY, now as u64);
        Ok(LibraryEntry {
            id: Some(id),
            builtin: false,
            item: rec.item,
            revision: 1,
            updated_at: now,
            can_edit: true,
        })
    }

    fn load_library(&self, id: NodeRef) -> SesResult<LibraryRec> {
        if id.space != spaces::DRAFT_LIBRARY.id {
            return Err(SesError::Invalid("That is not a library item".into()));
        }
        self.graph
            .get_json(&id)?
            .ok_or_else(|| SesError::NotFound("Library item not found".into()))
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
                "Someone saved {} since you opened it (revision {} is newer than {}). Reload to see their changes.",
                rec.item.name, rec.revision, body.revision
            )));
        }
        let mut item = body.item;
        self.clean_item(&mut item, Some(id))?;
        rec.item = item;
        rec.revision += 1;
        rec.updated_by = Some(p.person);
        rec.updated_at = now_ms();
        self.graph.apply(vec![Op::put_json(id, &rec)?])?;
        self.changes
            .changed(crate::keys::LIBRARY, rec.updated_at as u64);
        Ok(LibraryEntry {
            id: Some(id),
            builtin: false,
            item: rec.item,
            revision: rec.revision,
            updated_at: rec.updated_at,
            can_edit: true,
        })
    }

    /// Remove a company item. Drawings keep their own copies; only the
    /// "placed from" links go.
    pub fn delete_library_item(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        Self::library_edit(p)?;
        let _guard = self.graph.command();
        self.load_library(id)?;
        let mut ops: Vec<Op> = self
            .graph
            .edges_at(&id, Some(kinds::PLACED_FROM))?
            .into_iter()
            .map(|e| Op::Unlink(e.id))
            .collect();
        ops.push(Op::Delete { node: id });
        self.graph.apply(ops)?;
        self.changes.changed(crate::keys::LIBRARY, now_ms() as u64);
        Ok(())
    }

    // --- drawings ---------------------------------------------------------

    fn load_drawing(&self, id: NodeRef) -> SesResult<DrawingRec> {
        if id.space != spaces::DRAWING.id {
            return Err(SesError::Invalid("That is not a drawing".into()));
        }
        self.graph
            .get_json(&id)?
            .ok_or_else(|| SesError::NotFound("Drawing not found".into()))
    }

    /// The placed items' nodes, in drawing order.
    fn item_nodes(&self, drawing: NodeRef) -> SesResult<Vec<(NodeRef, ItemRec)>> {
        let mut v = Vec::new();
        for n in self
            .graph
            .find(spaces::DRAWING_ITEM, "drawing", &drawing.to_string())?
        {
            if let Some(r) = self.graph.get_json::<ItemRec>(&n)?
                && r.drawing == drawing
            {
                v.push((n, r));
            }
        }
        v.sort_by(|a, b| a.1.order.cmp(&b.1.order).then(a.1.id.cmp(&b.1.id)));
        Ok(v)
    }

    /// Read a drawing back from its nodes and edges.
    fn assemble(
        &self,
        rec: &DrawingRec,
        id: NodeRef,
    ) -> SesResult<(Drawing, Vec<(NodeRef, ItemRec)>)> {
        let nodes = self.item_nodes(id)?;
        let by_node: BTreeMap<NodeRef, String> =
            nodes.iter().map(|(n, r)| (*n, r.id.clone())).collect();
        let mut items = Vec::new();
        for (n, r) in &nodes {
            let mut on = Vec::new();
            for e in self.graph.edges_at(n, Some(kinds::SITS_ON))? {
                if e.subject() != Some(*n) {
                    continue;
                }
                for ep in e.endpoints.iter().filter(|ep| ep.role == "lower") {
                    if let Some(x) = by_node.get(&ep.node) {
                        on.push(x.clone());
                    }
                }
            }
            items.push(Placed {
                id: r.id.clone(),
                name: r.name.clone(),
                item: r.item.clone(),
                set: r.set.clone(),
                at: r.at,
                z: r.z,
                rot: r.rot,
                on,
                source: r.source.clone(),
            });
        }
        Ok((
            Drawing {
                name: rec.name.clone(),
                items,
            },
            nodes,
        ))
    }

    fn drawing_dto(
        &self,
        p: &Principal,
        id: NodeRef,
        rec: DrawingRec,
        drawing: Drawing,
    ) -> SesResult<DrawingDto> {
        let a = self.access(p, rec.project)?;
        Ok(DrawingDto {
            summary: DrawingSummary {
                id,
                project: rec.project,
                name: rec.name,
                items: drawing.items.len(),
                revision: rec.revision,
                updated_at: rec.updated_at,
            },
            drawing,
            can_edit: Self::can_edit(p, a),
        })
    }

    pub fn drawings(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<DrawingSummary>> {
        self.access(p, project)?;
        let mut out = Vec::new();
        for id in self
            .graph
            .find(spaces::DRAWING, "project", &project.to_string())?
        {
            if let Some(r) = self.graph.get_json::<DrawingRec>(&id)?
                && r.project == project
            {
                let items = self
                    .graph
                    .find(spaces::DRAWING_ITEM, "drawing", &id.to_string())?
                    .len();
                out.push(DrawingSummary {
                    id,
                    project,
                    name: r.name,
                    items,
                    revision: r.revision,
                    updated_at: r.updated_at,
                });
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    pub fn get_drawing(&self, p: &Principal, id: NodeRef) -> SesResult<DrawingDto> {
        let rec = self.load_drawing(id)?;
        self.access(p, rec.project)?;
        let (d, _) = self.assemble(&rec, id)?;
        self.drawing_dto(p, id, rec, d)
    }

    pub fn create_drawing(
        &self,
        p: &Principal,
        project: NodeRef,
        body: NewDrawing,
    ) -> SesResult<DrawingDto> {
        self.edit_access(p, project)?;
        let _guard = self.graph.command();
        let mut drawing = if body.starter {
            builtins::sample_drawing()
        } else {
            Drawing::default()
        };
        let name = body.name.trim();
        if !name.is_empty() {
            drawing.name = name.to_string();
        }
        drawing.check().map_err(bad)?;
        let now = now_ms();
        let rec = DrawingRec {
            project,
            name: drawing.name.clone(),
            revision: 1,
            created_by: Some(p.person),
            created_at: now,
            updated_at: now,
        };
        let id = self.graph.alloc_node(spaces::DRAWING)?;
        let mut ops = vec![
            Op::put_json(id, &rec)?,
            Op::Link(NewEdge::new(
                kinds::DRAWING_OF,
                vec![
                    Endpoint::new("drawing", id),
                    Endpoint::new("project", project),
                ],
            )),
        ];
        ops.extend(self.write_items(id, &drawing, &[])?);
        self.graph.apply(ops)?;
        self.note(project, p, &format!("Added drawing {}", rec.name));
        let (d, _) = self.assemble(&rec, id)?;
        self.drawing_dto(p, id, rec, d)
    }

    /// The ops that make the stored items match `d`: put every item (reusing
    /// nodes by item id), delete the ones gone, and rewrite the edges.
    fn write_items(
        &self,
        drawing: NodeRef,
        d: &Drawing,
        old: &[(NodeRef, ItemRec)],
    ) -> SesResult<Vec<Op>> {
        let mut ops = Vec::new();
        let mut node_of: BTreeMap<String, NodeRef> = BTreeMap::new();
        let old_by_id: BTreeMap<&str, NodeRef> =
            old.iter().map(|(n, r)| (r.id.as_str(), *n)).collect();
        // Every edge the old items took part in goes; the new set is written.
        let mut unlinked = std::collections::BTreeSet::new();
        for (n, _) in old {
            for kind in [kinds::SITS_ON, kinds::PLACED_IN, kinds::PLACED_FROM] {
                for e in self.graph.edges_at(n, Some(kind))? {
                    if unlinked.insert(e.id) {
                        ops.push(Op::Unlink(e.id));
                    }
                }
            }
        }
        for (k, p) in d.items.iter().enumerate() {
            let n = match old_by_id.get(p.id.as_str()) {
                Some(n) => *n,
                None => self.graph.alloc_node(spaces::DRAWING_ITEM)?,
            };
            node_of.insert(p.id.clone(), n);
            let rec = ItemRec {
                drawing,
                id: p.id.clone(),
                name: p.name.clone(),
                item: p.item.clone(),
                set: p.set.clone(),
                at: p.at,
                z: p.z,
                rot: p.rot,
                source: p.source.clone(),
                order: k as u32,
            };
            ops.push(Op::put_json(n, &rec)?);
            ops.push(Op::Link(NewEdge::new(
                kinds::PLACED_IN,
                vec![Endpoint::new("item", n), Endpoint::new("drawing", drawing)],
            )));
            if let Some(lib) = p
                .source
                .strip_prefix("library:")
                .and_then(|s| s.parse::<NodeRef>().ok())
                && lib.space == spaces::DRAFT_LIBRARY.id
                && self.graph.get(&lib)?.is_some()
            {
                ops.push(Op::Link(NewEdge::new(
                    kinds::PLACED_FROM,
                    vec![Endpoint::new("item", n), Endpoint::new("library", lib)],
                )));
            }
        }
        for p in &d.items {
            if p.on.is_empty() {
                continue;
            }
            let mut ends = vec![Endpoint::new("upper", node_of[&p.id])];
            ends.extend(
                p.on.iter()
                    .filter_map(|o| node_of.get(o))
                    .map(|n| Endpoint::new("lower", *n)),
            );
            ops.push(Op::Link(NewEdge::new(kinds::SITS_ON, ends)));
        }
        for (n, r) in old {
            if !node_of.contains_key(&r.id) {
                ops.push(Op::Delete { node: *n });
            }
        }
        Ok(ops)
    }

    pub fn save_drawing(
        &self,
        p: &Principal,
        id: NodeRef,
        body: SaveDrawing,
    ) -> SesResult<DrawingDto> {
        let _guard = self.graph.command();
        let mut rec = self.load_drawing(id)?;
        self.edit_access(p, rec.project)?;
        if body.revision != rec.revision {
            return Err(SesError::Conflict(format!(
                "Someone saved this drawing since you opened it (revision {} is newer than {}). Reload to see their changes.",
                rec.revision, body.revision
            )));
        }
        let mut d = body.drawing;
        d.name = d.name.trim().to_string();
        d.check().map_err(bad)?;
        for p in &d.items {
            p.item
                .check()
                .map_err(|e| bad(format!("{}: {e}", p.name)))?;
        }
        let old = self.item_nodes(id)?;
        let mut ops = self.write_items(id, &d, &old)?;
        rec.name = d.name.clone();
        rec.revision += 1;
        rec.updated_at = now_ms();
        ops.push(Op::put_json(id, &rec)?);
        self.graph.apply(ops)?;
        self.changes
            .changed(&crate::keys::drawing(id), rec.revision as u64);
        let (d, _) = self.assemble(&rec, id)?;
        self.drawing_dto(p, id, rec, d)
    }

    pub fn delete_drawing(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        let _guard = self.graph.command();
        let rec = self.load_drawing(id)?;
        self.edit_access(p, rec.project)?;
        let old = self.item_nodes(id)?;
        let mut ops = self.write_items(
            id,
            &Drawing {
                name: rec.name.clone(),
                items: Vec::new(),
            },
            &old,
        )?;
        for e in self.graph.edges_at(&id, Some(kinds::DRAWING_OF))? {
            ops.push(Op::Unlink(e.id));
        }
        ops.push(Op::Delete { node: id });
        self.graph.apply(ops)?;
        self.note(rec.project, p, &format!("Removed drawing {}", rec.name));
        Ok(())
    }

    /// One view of a drawing as SVG text, for documents and export.
    pub fn drawing_svg(
        &self,
        p: &Principal,
        id: NodeRef,
        spec: views::ViewSpec,
    ) -> SesResult<String> {
        let dto = self.get_drawing(p, id)?;
        let m = dto.drawing.resolve();
        let sheet = views::sheet(&dto.drawing, &m, &spec).map_err(bad)?;
        Ok(svg::to_svg(&sheet, None))
    }
}
