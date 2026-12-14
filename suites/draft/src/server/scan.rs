//! Drawings read from a PDF, on the graph (ADR 0049).
//!
//! | node (space) | record | edges (this role, other role) |
//! |---|---|---|
//! | set (`scan`, 51) | name, when, pages, edits | `scan.of` (scan, project) |
//! | view (`scan_view`, 52) | sheet, title, scale, source, size, notes, lines | `scan.view` (view, scan) attr `order` |
//! | find (`scan_find`, 53) | key, confidence, why, shape, numbers, status | `scan.find` (find, view) attr `order`; `scan.is` (find, kind); `scan.proposed` (find, kind); `scan.in` (find, host); `scan.checked_by` (find, person); `scan.made` (find, thing) |
//!
//! A find's kind is never a field: it is the `scan.is` edge to the kind's
//! node in the kind library, so changing a find's kind is relinking it.
//! The set's version is the review's revision: every review save rewrites
//! the set's record, so one `?version=` guards all its finds.

use std::collections::BTreeMap;

use ses_ports::{
    Endpoint, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, spaces,
};
use ses_system::{Thing, ThingId};

use super::DraftService;
use crate::scan::{
    BuildFind, BuildView, FindDto, FindPick, FindShape, KindChoice, ReviewDto, ScanDto,
    ScanReview, ScanSummary, ScanViewDto, Status, USUAL_KINDS, build,
};

/// Edge kinds.
pub mod kinds {
    pub const OF: &str = "scan.of";
    pub const VIEW: &str = "scan.view";
    pub const FIND: &str = "scan.find";
    pub const IS: &str = "scan.is";
    pub const PROPOSED: &str = "scan.proposed";
    pub const IN: &str = "scan.in";
    pub const CHECKED_BY: &str = "scan.checked_by";
    pub const MADE: &str = "scan.made";
    /// The takeoff thing (role `thing`) a set built (role `scan`).
    pub const BUILT: &str = "scan.built";
}

/// The largest PDF accepted, bytes.
pub const MAX_PDF: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct ScanRec {
    #[n(0)]
    name: String,
    /// Unix seconds.
    #[n(1)]
    at: i64,
    #[n(2)]
    pages: u32,
    /// Bumped by every review save and build, so the set's version is the
    /// review's revision.
    #[n(3)]
    edits: u64,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct ViewRec {
    #[n(0)]
    sheet: String,
    #[n(1)]
    page: u32,
    #[n(2)]
    title: String,
    #[n(3)]
    scale_text: String,
    #[n(4)]
    source: String,
    #[n(5)]
    size: [f64; 2],
    #[n(6)]
    notes: Vec<String>,
    /// The picture's lines, eighths of an inch, four numbers a line.
    #[n(7)]
    lines: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct Prop {
    #[n(0)]
    key: String,
    #[n(1)]
    value: String,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct FindRec {
    #[n(0)]
    key: String,
    /// Thousandths.
    #[n(1)]
    confidence: u16,
    #[n(2)]
    why: String,
    /// 0 line (a, b, width), 1 rect (x0, y0, x1, y1).
    #[n(3)]
    shape: u8,
    #[n(4)]
    numbers: Vec<f64>,
    #[n(5)]
    props: Vec<Prop>,
    #[n(6)]
    status: u8,
}

impl FindRec {
    fn shape(&self) -> FindShape {
        let v = |i: usize| self.numbers.get(i).copied().unwrap_or(0.0);
        if self.shape == 0 {
            FindShape::Line { a: [v(0), v(1)], b: [v(2), v(3)], width: v(4) }
        } else {
            FindShape::Rect { x0: v(0), y0: v(1), x1: v(2), y1: v(3) }
        }
    }
}

fn edge(kind: &str, a: (&str, NodeRef), b: (&str, NodeRef)) -> NewEdge {
    NewEdge::new(kind, vec![Endpoint::new(a.0, a.1), Endpoint::new(b.0, b.1)])
}

fn bad(m: impl Into<String>) -> SesError {
    SesError::Invalid(m.into())
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl DraftService {
    fn declare_scan(&self) -> SesResult<()> {
        self.graph.declare(&[spaces::SCAN, spaces::SCAN_VIEW, spaces::SCAN_FIND, spaces::KIND_LIBRARY])?;
        Ok(())
    }

    /// The other end of this node's `kind` edges where it plays `me`.
    fn others(&self, node: NodeRef, kind: &str, me: &str, other: &str) -> SesResult<Vec<(NodeRef, ses_ports::Edge)>> {
        Ok(self
            .graph
            .edges_at(&node, Some(kind))?
            .into_iter()
            .filter(|e| e.role(me) == Some(node))
            .filter_map(|e| e.role(other).map(|o| (o, e)))
            .collect())
    }

    fn scan_project(&self, id: NodeRef) -> SesResult<NodeRef> {
        if id.space != spaces::SCAN.id {
            return Err(bad("That is not a scanned set"));
        }
        self.others(id, kinds::OF, "scan", "project")?.first().map(|(p, _)| *p).ok_or_else(|| SesError::NotFound("Scanned set not found".into()))
    }

    /// The kind paths of the library, by node.
    fn kind_paths(&self) -> BTreeMap<NodeRef, (String, String)> {
        let lib = ses_system::load(self.graph.as_ref()).ok().filter(|l| !l.kinds.is_empty()).or_else(|| ses_system::builtin().ok()).unwrap_or_else(|| ses_system::Library::new(Vec::new()));
        lib.kinds.into_iter().map(|k| (ses_system::kind_node(k.id.as_str()), (k.id.as_str().to_string(), k.name))).collect()
    }

    pub fn scan_kinds(&self) -> Vec<KindChoice> {
        let paths = self.kind_paths();
        let mut all: Vec<KindChoice> = paths.into_values().map(|(path, name)| KindChoice { name: if name.is_empty() { path.clone() } else { name }, path }).collect();
        all.sort_by_key(|k| (USUAL_KINDS.iter().position(|u| *u == k.path).unwrap_or(usize::MAX), k.name.clone()));
        all
    }

    /// Read a PDF and keep what it shows as a new set of finds.
    pub fn create_scan(&self, p: &Principal, project: NodeRef, name: &str, bytes: &[u8]) -> SesResult<ScanDto> {
        self.edit_access(p, project)?;
        if bytes.len() > MAX_PDF {
            return Err(bad(format!("That PDF is {} MB; the most SES reads is {} MB.", bytes.len() / 1_048_576, MAX_PDF / 1_048_576)));
        }
        let pages = ses_plan_read::page_count(bytes).map_err(bad)?;
        let views = ses_plan_read::read_takeoff(bytes).map_err(bad)?;
        if views.is_empty() {
            return Err(bad("No plan views were found in this PDF. SES reads floor, foundation, framing and roof plans, from CAD exports or scans at 150 dpi or more."));
        }
        self.declare_scan()?;
        let scan = self.graph.alloc_node(spaces::SCAN)?;
        let name = if name.trim().is_empty() { "Drawing set" } else { name.trim() };
        let mut ops = vec![Op::put_cbor(scan, &ScanRec { name: name.to_string(), at: now(), pages, edits: 0 })?, Op::Link(edge(kinds::OF, ("scan", scan), ("project", project)))];
        for (vi, v) in views.iter().enumerate() {
            let vn = self.graph.alloc_node(spaces::SCAN_VIEW)?;
            let eighth = |x: f32| (x * 96.0).round() as i32;
            let rec = ViewRec {
                sheet: v.sheet.clone(),
                page: v.page,
                title: v.title.clone(),
                scale_text: v.scale_text.clone(),
                source: v.source.id().to_string(),
                size: v.size,
                notes: v.notes.clone(),
                lines: v.lines.iter().flat_map(|l| l.iter().map(|x| eighth(*x))).collect(),
            };
            ops.push(Op::put_cbor(vn, &rec)?);
            ops.push(Op::Link(edge(kinds::VIEW, ("view", vn), ("scan", scan)).attr("order", format!("{vi:04}"))));
            let mut by_key: BTreeMap<&str, NodeRef> = BTreeMap::new();
            let mut nodes = Vec::new();
            for f in &v.finds {
                let fnode = self.graph.alloc_node(spaces::SCAN_FIND)?;
                by_key.insert(f.key.as_str(), fnode);
                nodes.push(fnode);
            }
            for (fi, (f, fnode)) in v.finds.iter().zip(&nodes).enumerate() {
                let (shape, numbers) = match &f.shape {
                    ses_plan_read::Shape::Line { a, b, width } => (0, vec![a[0], a[1], b[0], b[1], *width]),
                    ses_plan_read::Shape::Rect { x0, y0, x1, y1 } => (1, vec![*x0, *y0, *x1, *y1]),
                };
                let rec = FindRec {
                    key: f.key.clone(),
                    confidence: (f.confidence.clamp(0.0, 1.0) * 1000.0).round() as u16,
                    why: f.why.clone(),
                    shape,
                    numbers,
                    props: f.props.iter().map(|(k, v)| Prop { key: k.clone(), value: v.clone() }).collect(),
                    status: Status::Unchecked.code(),
                };
                ops.push(Op::put_cbor(*fnode, &rec)?);
                ops.push(Op::Link(edge(kinds::FIND, ("find", *fnode), ("view", vn)).attr("order", format!("{fi:04}"))));
                let kind = ses_system::kind_node(&f.kind);
                ops.push(Op::Link(edge(kinds::IS, ("find", *fnode), ("kind", kind))));
                ops.push(Op::Link(edge(kinds::PROPOSED, ("find", *fnode), ("kind", kind))));
                if let Some(h) = f.host.as_deref().and_then(|h| by_key.get(h)) {
                    ops.push(Op::Link(edge(kinds::IN, ("find", *fnode), ("host", *h))));
                }
            }
        }
        self.graph.apply(ops)?;
        let version = self.graph.version(&scan)?;
        self.changes.changed(&crate::keys::scan(scan), version);
        self.note(project, p, &format!("Read drawing set \"{name}\": {} plan views", views.len()));
        self.get_scan(p, scan)
    }

    pub fn list_scans(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<ScanSummary>> {
        self.access(p, project)?;
        self.declare_scan()?;
        let mut out = Vec::new();
        for (scan, _) in self.others(project, kinds::OF, "project", "scan")? {
            out.push(self.summary(scan)?);
        }
        out.sort_by(|a, b| b.at.cmp(&a.at));
        Ok(out)
    }

    fn scan_rec(&self, id: NodeRef) -> SesResult<ScanRec> {
        self.graph.get_cbor::<ScanRec>(&id)?.ok_or_else(|| SesError::NotFound("Scanned set not found".into()))
    }

    /// The set's views in order, each with its finds in order.
    fn scan_tree(&self, id: NodeRef) -> SesResult<Vec<(NodeRef, ViewRec, Vec<(NodeRef, FindRec)>)>> {
        let mut views: Vec<(String, NodeRef)> = self.others(id, kinds::VIEW, "scan", "view")?.into_iter().map(|(v, e)| (e.attr("order").unwrap_or("").to_string(), v)).collect();
        views.sort();
        let mut out = Vec::new();
        for (_, v) in views {
            let Some(rec) = self.graph.get_cbor::<ViewRec>(&v)? else { continue };
            let mut finds: Vec<(String, NodeRef)> = self.others(v, kinds::FIND, "view", "find")?.into_iter().map(|(f, e)| (e.attr("order").unwrap_or("").to_string(), f)).collect();
            finds.sort();
            let mut fs = Vec::new();
            for (_, f) in finds {
                if let Some(r) = self.graph.get_cbor::<FindRec>(&f)? {
                    fs.push((f, r));
                }
            }
            out.push((v, rec, fs));
        }
        Ok(out)
    }

    fn summary(&self, id: NodeRef) -> SesResult<ScanSummary> {
        let rec = self.scan_rec(id)?;
        let tree = self.scan_tree(id)?;
        let finds: Vec<&FindRec> = tree.iter().flat_map(|(_, _, f)| f.iter().map(|(_, r)| r)).collect();
        Ok(ScanSummary {
            id,
            name: rec.name,
            at: rec.at,
            views: tree.len(),
            finds: finds.len(),
            confirmed: finds.iter().filter(|f| Status::from_code(f.status) == Status::Confirmed).count(),
            unchecked: finds.iter().filter(|f| Status::from_code(f.status) == Status::Unchecked).count(),
        })
    }

    fn kind_of(&self, find: NodeRef, edge_kind: &str, paths: &BTreeMap<NodeRef, (String, String)>) -> SesResult<String> {
        Ok(self.others(find, edge_kind, "find", "kind")?.first().map(|(k, _)| paths.get(k).map(|(p, _)| p.clone()).unwrap_or_else(|| "unknown".into())).unwrap_or_default())
    }

    pub fn get_scan(&self, p: &Principal, id: NodeRef) -> SesResult<ScanDto> {
        let project = self.scan_project(id)?;
        let a = self.access(p, project)?;
        let paths = self.kind_paths();
        let mut views = Vec::new();
        for (v, rec, finds) in self.scan_tree(id)? {
            let mut fs = Vec::new();
            for (f, r) in finds {
                fs.push(FindDto {
                    id: f,
                    key: r.key.clone(),
                    proposed: self.kind_of(f, kinds::PROPOSED, &paths)?,
                    confidence: r.confidence as f64 / 1000.0,
                    why: r.why.clone(),
                    shape: r.shape(),
                    host: self.others(f, kinds::IN, "find", "host")?.first().map(|(h, _)| *h),
                    props: r.props.iter().map(|p| (p.key.clone(), p.value.clone())).collect(),
                    made: self.others(f, kinds::MADE, "find", "thing")?.first().map(|(t, _)| t.to_string()),
                });
            }
            views.push(ScanViewDto {
                id: v,
                sheet: rec.sheet,
                page: rec.page,
                title: rec.title,
                scale_text: rec.scale_text,
                source: rec.source,
                size: rec.size,
                notes: rec.notes,
                lines: rec.lines.chunks_exact(4).map(|c| [c[0] as f32 / 96.0, c[1] as f32 / 96.0, c[2] as f32 / 96.0, c[3] as f32 / 96.0]).collect(),
                finds: fs,
            });
        }
        let built = self.others(id, kinds::BUILT, "scan", "thing")?.first().map(|(t, _)| t.to_string());
        Ok(ScanDto { summary: self.summary(id)?, views, built, can_edit: Self::can_edit(p, a) })
    }

    pub fn get_review(&self, p: &Principal, id: NodeRef) -> SesResult<ReviewDto> {
        let project = self.scan_project(id)?;
        self.access(p, project)?;
        self.review_of(id)
    }

    fn review_of(&self, id: NodeRef) -> SesResult<ReviewDto> {
        let paths = self.kind_paths();
        let mut finds = Vec::new();
        for (_, _, fs) in self.scan_tree(id)? {
            for (f, r) in fs {
                finds.push(FindPick { id: f, status: Status::from_code(r.status), kind: self.kind_of(f, kinds::IS, &paths)? });
            }
        }
        Ok(ReviewDto { revision: self.graph.version(&id)?, review: ScanReview { finds } })
    }

    /// Store what a person decided. Only finds that changed are written.
    pub fn save_review(&self, p: &Principal, id: NodeRef, version: Option<u64>, body: ScanReview) -> SesResult<ReviewDto> {
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let _lock = self.graph.command();
        let now = self.graph.version(&id)?;
        if let Some(v) = version
            && v != now
        {
            return Err(SesError::Conflict(format!("Someone changed this review since you opened it (revision {now}, yours {v}).")));
        }
        let paths = self.kind_paths();
        let known: BTreeMap<&str, NodeRef> = paths.iter().map(|(n, (p, _))| (p.as_str(), *n)).collect();
        let current = self.review_of(id)?.review;
        let was: BTreeMap<NodeRef, &FindPick> = current.finds.iter().map(|f| (f.id, f)).collect();
        let mut ops = vec![Op::Expect { node: id, version: now }];
        let mut changed = 0;
        for pick in &body.finds {
            let Some(old) = was.get(&pick.id) else {
                return Err(bad("That find is not in this set."));
            };
            if *old == pick {
                continue;
            }
            changed += 1;
            if old.status != pick.status {
                let mut rec = self.graph.get_cbor::<FindRec>(&pick.id)?.ok_or_else(|| SesError::NotFound("Find not found".into()))?;
                rec.status = pick.status.code();
                ops.push(Op::put_cbor(pick.id, &rec)?);
            }
            if old.kind != pick.kind {
                let Some(kind) = known.get(pick.kind.as_str()) else {
                    return Err(bad(format!("\"{}\" is not a kind in the library.", pick.kind)));
                };
                for (_, e) in self.others(pick.id, kinds::IS, "find", "kind")? {
                    ops.push(Op::Unlink(e.id));
                }
                ops.push(Op::Link(edge(kinds::IS, ("find", pick.id), ("kind", *kind))));
            }
            for (_, e) in self.others(pick.id, kinds::CHECKED_BY, "find", "person")? {
                ops.push(Op::Unlink(e.id));
            }
            if pick.status != Status::Unchecked {
                ops.push(Op::Link(edge(kinds::CHECKED_BY, ("find", pick.id), ("person", p.person))));
            }
        }
        if changed == 0 {
            return self.review_of(id);
        }
        let mut rec = self.scan_rec(id)?;
        rec.edits += 1;
        ops.push(Op::put_cbor(id, &rec)?);
        self.graph.apply(ops)?;
        drop(_lock);
        let out = self.review_of(id)?;
        self.changes.changed(&crate::keys::scan(id), out.revision);
        Ok(out)
    }

    /// Make (or remake) the takeoff from the checked finds.
    pub fn build_scan(&self, p: &Principal, id: NodeRef, version: Option<u64>) -> SesResult<(ReviewDto, Vec<String>)> {
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        if let Some(v) = version {
            let now = self.graph.version(&id)?;
            if v != now {
                return Err(SesError::Conflict(format!("Someone changed this review since you opened it (revision {now}, yours {v}).")));
            }
        }
        let rec = self.scan_rec(id)?;
        let paths = self.kind_paths();
        let mut tries = 0;
        loop {
            tries += 1;
            let saved = self.system().load(p, project)?;
            let mut model = saved.model.clone();
            let mut root = saved.root.clone();
            if root.is_none() {
                let mut top = Thing::new("new:project", super::design::PROJECT_ROOT, ses_system::Level::System);
                top.body = ses_system::Body::new_box(ses_units::Length::ZERO, ses_units::Length::ZERO, ses_units::Length::ZERO);
                model.things.push(top);
                root = Some(ThingId::new("new:project"));
            }
            let root = root.expect("made above");
            let exists = |t: &str| model.things.iter().any(|x| x.id.as_str() == t);
            let takeoff = self.others(id, kinds::BUILT, "scan", "thing")?.first().map(|(t, _)| ThingId::new(t.to_string())).filter(|t| exists(t.as_str())).unwrap_or_else(|| ThingId::new(format!("new:takeoff:{id}")));
            let mut views = Vec::new();
            for (_, v, finds) in self.scan_tree(id)? {
                let mut bf = Vec::new();
                for (f, r) in finds {
                    if Status::from_code(r.status) != Status::Confirmed {
                        continue;
                    }
                    bf.push(BuildFind {
                        id: f,
                        key: r.key.clone(),
                        kind: self.kind_of(f, kinds::IS, &paths)?,
                        shape: r.shape(),
                        host: self.others(f, kinds::IN, "find", "host")?.first().map(|(h, _)| *h),
                        props: r.props.iter().map(|p| (p.key.clone(), p.value.clone())).collect(),
                        made: self.others(f, kinds::MADE, "find", "thing")?.first().map(|(t, _)| ThingId::new(t.to_string())).filter(|t| exists(t.as_str())),
                    });
                }
                views.push(BuildView { title: v.title.clone(), sheet: v.sheet.clone(), size: v.size, finds: bf });
            }
            if views.iter().all(|v| v.finds.is_empty()) {
                return Err(bad("Check at least one find first: only checked finds are built."));
            }
            let built = build(&rec.name, takeoff.clone(), &root, &views);
            // The last takeoff of this set goes; the new one takes its place
            // (things keep their ids where their finds made them before).
            if exists(takeoff.as_str()) {
                let old = takeoff.clone();
                let snapshot = model.clone();
                model.things.retain(|t| !snapshot.within(&t.id, &old));
            }
            model.things.extend(built.things.clone());
            let made = built.made.clone();
            let takeoff_id = takeoff.clone();
            let graph = self.graph.clone();
            let result = self.system().save_then(p, project, saved.revision, Some(&root), &model, &saved.flows, move |ids| {
                let mut ops = Vec::new();
                for (find, _) in &made {
                    for e in graph.edges_at(find, Some(kinds::MADE))? {
                        ops.push(Op::Unlink(e.id));
                    }
                }
                for e in graph.edges_at(&id, Some(kinds::BUILT))? {
                    ops.push(Op::Unlink(e.id));
                }
                for (find, thing) in &made {
                    if let Some(node) = ids.get(thing) {
                        ops.push(Op::Link(edge(kinds::MADE, ("find", *find), ("thing", *node))));
                    }
                }
                if let Some(node) = ids.get(&takeoff_id) {
                    ops.push(Op::Link(edge(kinds::BUILT, ("scan", id), ("thing", *node))));
                }
                Ok(ops)
            });
            match result {
                Ok(_) => {
                    let mut rec = self.scan_rec(id)?;
                    rec.edits += 1;
                    self.graph.apply(vec![Op::put_cbor(id, &rec)?])?;
                    let out = self.review_of(id)?;
                    self.changes.changed(&crate::keys::scan(id), out.revision);
                    let n = built.things.len().saturating_sub(1);
                    self.note(project, p, &format!("Built {n} things from drawing set \"{}\"", rec.name));
                    let mut notes = built.notes;
                    notes.insert(0, format!("Built {n} things in the takeoff \"{}\".", rec.name));
                    return Ok((out, notes));
                }
                Err(SesError::Conflict(_)) if tries < 4 => continue,
                Err(e) => return Err(e),
            }
        }
    }

    pub fn delete_scan(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        let project = self.scan_project(id)?;
        self.edit_access(p, project)?;
        let mut nodes = Vec::new();
        for (v, _, finds) in self.scan_tree(id)? {
            nodes.extend(finds.into_iter().map(|(f, _)| f));
            nodes.push(v);
        }
        nodes.push(id);
        // The things it built stay: they are the project's now.
        let mut ops = Vec::new();
        let mut gone = std::collections::BTreeSet::new();
        for n in &nodes {
            for e in self.graph.edges_at(n, None)? {
                if gone.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
        }
        ops.extend(nodes.into_iter().map(|node| Op::Delete { node }));
        self.graph.apply(ops)?;
        self.changes.changed(&crate::keys::scan(id), 0);
        Ok(())
    }
}
