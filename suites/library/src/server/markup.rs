//! Marks on a filed PDF: who may draw, and one record a mark (ADR 0199).

use std::collections::BTreeMap;

use ses_ports::migrate::content_id;
use ses_ports::{Edge, Graph, GraphExt, GraphResult, NodeRef, Op, Principal, Record, SesError, SesResult, now_ms, spaces};

use super::service::LibraryService;
use super::store;
use crate::kinds;
use crate::markup::*;
use crate::symbol::{Placed, Symbols};

pub(super) const MAX_POINTS: usize = 5000;
const MAX_WORDS: usize = 2000;
const MAX_CHANGES: usize = 500;
const MAX_VIEWS: usize = 60;
const MAX_PAGES: u32 = 10_000;
/// Farther from the corner than any sheet reaches, points.
const FAR: f64 = 100_000.0;
const PAGE: &str = "page";

/// A mark. Taken off, it stays with `removed` set: it can be put back, and
/// the page's revision never goes down. The ledger keeps every version;
/// `mark.last` in the same commit says whose each one is.
#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
struct MarkNode {
    #[n(0)]
    kind: u8,
    /// x, y, x, y...
    #[n(1)]
    points: Vec<f64>,
    #[n(2)]
    text: String,
    #[n(3)]
    color: String,
    #[n(4)]
    width: f64,
    #[n(5)]
    made_ms: i64,
    #[n(6)]
    removed: bool,
    /// When this version was stored.
    #[n(7)]
    changed_ms: i64,
    #[n(8)]
    symbol: Option<PlacedPart>,
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
struct PlacedPart {
    #[n(0)]
    id: String,
    #[n(1)]
    version: u32,
    #[n(2)]
    values: BTreeMap<String, String>,
}

impl Record for MarkNode {}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
struct ViewPart {
    #[n(0)]
    name: String,
    #[n(1)]
    rect: Vec<f64>,
    #[n(2)]
    ft_per_in: f64,
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
struct ScalesNode {
    #[n(0)]
    views: Vec<ViewPart>,
}

impl Record for ScalesNode {}

/// Stored numbers: add at the end, never change one.
const KINDS: [MarkKind; 7] = [MarkKind::Pen, MarkKind::Highlight, MarkKind::Cloud, MarkKind::Arrow, MarkKind::Text, MarkKind::Dimension, MarkKind::Symbol];

impl MarkNode {
    fn of(shape: &Shape, made_ms: i64) -> Self {
        let mut node = Self { kind: 0, points: vec![], text: String::new(), color: String::new(), width: 0.0, made_ms, removed: false, changed_ms: made_ms, symbol: None };
        node.set(shape);
        node
    }

    fn set(&mut self, s: &Shape) {
        self.kind = KINDS.iter().position(|k| *k == s.kind).unwrap_or(0) as u8;
        self.points = s.points.iter().flatten().copied().collect();
        self.text.clone_from(&s.text);
        self.color.clone_from(&s.color);
        self.width = s.width;
        self.symbol = s.symbol.as_ref().map(|p| PlacedPart { id: p.id.clone(), version: p.version, values: p.values.clone() });
    }

    fn shape(&self) -> Shape {
        Shape {
            kind: KINDS.get(usize::from(self.kind)).copied().unwrap_or(MarkKind::Pen),
            points: self.points.chunks_exact(2).map(|p| [p[0], p[1]]).collect(),
            text: self.text.clone(),
            color: self.color.clone(),
            width: self.width,
            symbol: self.symbol.as_ref().map(|p| Placed { id: p.id.clone(), version: p.version, values: p.values.clone() }),
        }
    }
}

fn scales_id(filing: NodeRef, page: u32) -> NodeRef {
    NodeRef::new(spaces::SHEET_SCALES.id, content_id(&format!("library.scales/v1/{filing}/{page}")))
}

/// The marks of a page, removed ones too.
fn marks_on(g: &dyn Graph, filing: NodeRef, page: u32) -> GraphResult<Vec<NodeRef>> {
    let page = page.to_string();
    Ok(g.edges_at(&filing, Some(kinds::MARK_ON))?.iter().filter(|e| e.attr(PAGE) == Some(&page)).filter_map(|e| e.role("mark")).collect())
}

/// Every store of a mark adds one to its version and none is ever deleted,
/// so the sum only goes up.
fn page_revision(g: &dyn Graph, marks: &[NodeRef]) -> GraphResult<u64> {
    marks.iter().map(|m| g.version(m)).sum()
}

fn placed(g: &dyn Graph, node: &NodeRef, kind: &str) -> GraphResult<Option<(NodeRef, u32)>> {
    let edges = g.edges_at(node, Some(kind))?;
    Ok(edges.iter().find_map(|e: &Edge| Some((e.role("filing")?, e.attr(PAGE)?.parse().ok()?))))
}

pub(super) fn register_documents(docs: &ses_ports::Documents) {
    docs.register(spaces::SHEET_MARK, |g, mark, _| {
        let Some((filing, page)) = placed(g, mark, kinds::MARK_ON)? else { return Ok(vec![]) };
        let Some(project) = g.follow(&filing, kinds::FILED, "project")? else { return Ok(vec![]) };
        let revision = page_revision(g, &marks_on(g, filing, page)?)?;
        Ok(vec![ses_ports::Doc::project(project, crate::keys::marks(filing, page), revision)])
    });
    docs.register(spaces::SHEET_SCALES, |g, node, _| {
        let Some((filing, page)) = placed(g, node, kinds::SCALES_ON)? else { return Ok(vec![]) };
        let Some(project) = g.follow(&filing, kinds::FILED, "project")? else { return Ok(vec![]) };
        Ok(vec![ses_ports::Doc::project(project, crate::keys::scales(filing, page), g.version(node)?)])
    });
}

pub(super) fn on_sheet(points: &[[f64; 2]]) -> bool {
    points.iter().flatten().all(|v| v.is_finite() && v.abs() <= FAR)
}

pub(super) fn is_color(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn check(s: &Shape, known: &Symbols) -> Result<(), String> {
    let n = s.points.len();
    let fits = match s.kind {
        MarkKind::Pen | MarkKind::Highlight => (2..=MAX_POINTS).contains(&n),
        MarkKind::Cloud | MarkKind::Arrow | MarkKind::Dimension => n == 2,
        MarkKind::Text | MarkKind::Symbol => n == 1 || n == 2,
    };
    match &s.symbol {
        Some(p) if s.kind == MarkKind::Symbol => p.check(known)?,
        None if s.kind != MarkKind::Symbol => {}
        _ => return Err("A symbol says which one it is".into()),
    }
    if !fits {
        return Err(format!("A {} cannot have {n} points", s.kind.label().to_lowercase()));
    }
    if !on_sheet(&s.points) {
        return Err("The mark is off the sheet".into());
    }
    if s.text.chars().count() > MAX_WORDS {
        return Err(format!("A note can be at most {MAX_WORDS} characters"));
    }
    if !is_color(&s.color) {
        return Err("That is not a color".into());
    }
    if !(0.1..=100.0).contains(&s.width) {
        return Err("That line width does not fit a sheet".into());
    }
    Ok(())
}

impl LibraryService {
    /// Whether the caller may draw on this filing; an error when they may
    /// not even see it.
    pub(super) fn may_draw(&self, p: &Principal, filing: NodeRef, page: u32) -> SesResult<bool> {
        if !(1..=MAX_PAGES).contains(&page) {
            return Err(SesError::NotFound("No such page".into()));
        }
        let project = self.filing_project(filing)?;
        Ok(self.read_project(p, project)?.work)
    }

    fn must_draw(&self, p: &Principal, filing: NodeRef, page: u32) -> SesResult<()> {
        if self.may_draw(p, filing, page)? {
            Ok(())
        } else {
            Err(SesError::Forbidden("Only members of this project can mark its sheets".into()))
        }
    }

    pub fn marks(&self, p: &Principal, filing: NodeRef, page: u32) -> SesResult<PageMarks> {
        let can_work = self.may_draw(p, filing, page)?;
        let g = self.graph.pinned()?;
        let ids = marks_on(g.as_ref(), filing, page)?;
        let mut marks = Vec::new();
        for (id, bytes) in ids.iter().zip(g.get_many(&ids)?) {
            let Some(bytes) = bytes else { continue };
            let node: MarkNode = ses_ports::cbor::decode(&bytes)?;
            let author = g.follow(id, kinds::MARK_BY, "person")?.unwrap_or(p.person);
            let changed_by = g.follow(id, kinds::MARK_LAST, "person")?.unwrap_or(author);
            marks.push(MarkDto { id: *id, shape: node.shape(), author, made_ms: node.made_ms, changed_by, changed_ms: node.changed_ms, removed: node.removed });
        }
        marks.sort_by_key(|m| (m.made_ms, m.id));
        let symbols = self.symbols_of(marks.iter().map(|m: &MarkDto| &m.shape))?.0;
        Ok(PageMarks { revision: page_revision(g.as_ref(), &ids)?, can_work, marks, symbols })
    }

    /// Take a list of changes, in order. One that is refused does not hold
    /// up the others, and a change sent again after a lost answer changes
    /// nothing more.
    pub fn change_marks(&self, p: &Principal, filing: NodeRef, page: u32, changes: &[Change]) -> SesResult<Changed> {
        self.must_draw(p, filing, page)?;
        if changes.len() > MAX_CHANGES {
            return Err(SesError::Invalid(format!("At most {MAX_CHANGES} changes at a time")));
        }
        let _lock = self.graph.command();
        let mut refused = Vec::with_capacity(changes.len());
        for c in changes {
            refused.push(match self.change_mark(p, filing, page, c) {
                Ok(()) => None,
                // The ledger could not write: nothing wrong with the change,
                // so the sender keeps it and tries again.
                Err(e @ SesError::Internal(_)) => return Err(e),
                Err(e) => Some(e.to_string()),
            });
        }
        let ids = marks_on(self.graph.as_ref(), filing, page)?;
        Ok(Changed { revision: page_revision(self.graph.as_ref(), &ids)?, refused })
    }

    fn change_mark(&self, p: &Principal, filing: NodeRef, page: u32, c: &Change) -> SesResult<()> {
        if c.mark.space != spaces::SHEET_MARK.id {
            return Err(SesError::Invalid("That is not a mark".into()));
        }
        let stored: Option<MarkNode> = self.graph.get_record(&c.mark)?;
        let here = stored.is_some() && placed(self.graph.as_ref(), &c.mark, kinds::MARK_ON)? == Some((filing, page));
        if let What::Add(shape) = &c.what {
            let author = self.graph.follow(&c.mark, kinds::MARK_BY, "person")?;
            return match stored {
                Some(_) if here && author == Some(p.person) => Ok(()),
                Some(_) => Err(SesError::Conflict("Another mark has that id".into())),
                None => {
                    check(shape, &self.symbols_of([shape])?).map_err(SesError::Invalid)?;
                    let on = store::edge_attr(kinds::MARK_ON, &[("mark", c.mark), ("filing", filing)], PAGE, &page.to_string());
                    let by = store::edge(kinds::MARK_BY, &[("mark", c.mark), ("person", p.person)]);
                    let last = store::edge(kinds::MARK_LAST, &[("mark", c.mark), ("person", p.person)]);
                    self.graph.apply(vec![Op::put_record(c.mark, &MarkNode::of(shape, now_ms()))?, Op::LinkAs(on), Op::LinkAs(by), Op::LinkAs(last)])?;
                    Ok(())
                }
            };
        }
        let Some(mut node) = stored.filter(|_| here) else {
            return Err(SesError::NotFound("That mark is not on this sheet".into()));
        };
        let before = node.clone();
        match &c.what {
            What::Edit(e) => {
                let mut shape = node.shape();
                e.change(&mut shape);
                check(&shape, &self.symbols_of([&shape])?).map_err(SesError::Invalid)?;
                node.set(&shape);
            }
            What::Remove => node.removed = true,
            What::Restore => node.removed = false,
            What::Add(_) => {}
        }
        if node != before {
            node.changed_ms = now_ms();
            let mut ops = vec![Op::put_record(c.mark, &node)?];
            let last = store::edge(kinds::MARK_LAST, &[("mark", c.mark), ("person", p.person)]);
            ops.extend(store::relink(&self.graph.edges_at(&c.mark, Some(kinds::MARK_LAST))?, last));
            self.graph.apply(ops)?;
        }
        Ok(())
    }

    /// Every version of a mark, oldest first.
    pub fn mark_history(&self, p: &Principal, filing: NodeRef, page: u32, mark: NodeRef) -> SesResult<Vec<MarkVersion>> {
        self.may_draw(p, filing, page)?;
        if mark.space != spaces::SHEET_MARK.id || placed(self.graph.as_ref(), &mark, kinds::MARK_ON)? != Some((filing, page)) {
            return Err(SesError::NotFound("That mark is not on this sheet".into()));
        }
        let mut out = Vec::new();
        for copy in self.graph.history_claims(&mark)? {
            let node: MarkNode = ses_ports::cbor::decode(&copy.payload)?;
            let by = self.graph.as_of(&copy)?.follow(&mark, kinds::MARK_LAST, "person")?;
            let by = by.ok_or_else(|| SesError::Internal(format!("{mark}: a version with no author")))?;
            out.push(MarkVersion { shape: node.shape(), removed: node.removed, by, at_ms: node.changed_ms });
        }
        Ok(out)
    }

    /// Pages with marks, and how many each has.
    pub fn mark_counts(&self, p: &Principal, filing: NodeRef) -> SesResult<Vec<(u32, usize)>> {
        self.may_draw(p, filing, 1)?;
        self.counts(filing)
    }

    fn counts(&self, filing: NodeRef) -> SesResult<Vec<(u32, usize)>> {
        let on: Vec<(NodeRef, u32)> = self
            .graph
            .edges_at(&filing, Some(kinds::MARK_ON))?
            .iter()
            .filter_map(|e| Some((e.role("mark")?, e.attr(PAGE)?.parse().ok()?)))
            .collect();
        let ids: Vec<NodeRef> = on.iter().map(|(m, _)| *m).collect();
        let mut counts = BTreeMap::new();
        for ((_, page), bytes) in on.iter().zip(self.graph.get_many(&ids)?) {
            if let Some(b) = bytes
                && !ses_ports::cbor::decode::<MarkNode>(&b)?.removed
            {
                *counts.entry(*page).or_insert(0) += 1;
            }
        }
        Ok(counts.into_iter().collect())
    }

    /// Whether anyone's marks would lose their sheet with this filing.
    pub(super) fn has_marks(&self, filing: NodeRef) -> SesResult<bool> {
        Ok(!self.counts(filing)?.is_empty())
    }

    pub fn scales(&self, p: &Principal, filing: NodeRef, page: u32) -> SesResult<ScalesDto> {
        self.may_draw(p, filing, page)?;
        let stored = self.graph.get_record_versioned::<ScalesNode>(&scales_id(filing, page))?;
        let (views, version) = stored.map_or((vec![], 0), |(n, v)| (n.views, v));
        let views = views
            .into_iter()
            .filter_map(|v| Some(ScaleView { rect: v.rect.try_into().ok()?, name: v.name, ft_per_in: v.ft_per_in }))
            .collect();
        Ok(ScalesDto { version, scales: SheetScales { views } })
    }

    pub fn save_scales(&self, p: &Principal, filing: NodeRef, page: u32, version: u64, new: &SheetScales) -> SesResult<ScalesDto> {
        self.must_draw(p, filing, page)?;
        if new.views.len() > MAX_VIEWS {
            return Err(SesError::Invalid(format!("A sheet can have at most {MAX_VIEWS} views")));
        }
        let mut views = Vec::new();
        for v in &new.views {
            let r = v.rect;
            if r.iter().any(|x| !x.is_finite() || x.abs() > FAR) || r[2] <= r[0] || r[3] <= r[1] {
                return Err(SesError::Invalid("A view needs an area on the sheet".into()));
            }
            if !(v.ft_per_in.is_finite() && v.ft_per_in > 0.0) {
                return Err(SesError::Invalid("A scale must be more than zero".into()));
            }
            views.push(ViewPart { name: v.name.trim().chars().take(80).collect(), rect: r.to_vec(), ft_per_in: v.ft_per_in });
        }
        let node = scales_id(filing, page);
        self.graph.apply(vec![
            Op::Expect { node, version },
            Op::put_record(node, &ScalesNode { views })?,
            Op::LinkAs(store::edge_attr(kinds::SCALES_ON, &[("scales", node), ("filing", filing)], PAGE, &page.to_string())),
        ])?;
        self.scales(p, filing, page)
    }

    /// The scales written on a page, feet to the inch, each once.
    pub fn written_scales(&self, p: &Principal, filing: NodeRef, page: u32) -> SesResult<Vec<f64>> {
        self.may_draw(p, filing, page)?;
        let doc = self.graph.follow(&filing, kinds::FILED, "doc")?.ok_or_else(|| SesError::NotFound("No such document".into()))?;
        let sheet = ses_plan_read::read_page(&self.blob_bytes(self.blob_of(doc)?)?, page).map_err(SesError::Invalid)?;
        let mut out: Vec<f64> = sheet.texts.iter().filter_map(|t| ses_plan_read::parse_scale(&t.text)).map(|ft_per_pt| ft_per_pt * 72.0).collect();
        out.retain(|s| s.is_finite() && *s > 0.0);
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        Ok(out)
    }
}
