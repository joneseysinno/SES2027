//! The marks inside a filed PDF: brought in as SES's own, and SES's put into
//! a copy of it for other programs (ADR 0226).

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use ses_ports::migrate::content_id;
use ses_ports::{NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces};

use super::annots::{self, Found, Frame, Mark, Note, OnPage};
use super::markup::{MAX_WORDS, MarkNode, ReplyNode, ScalesNode, Sheet, ViewPart, check, worked};
use super::service::{LibraryService, invalid};
use super::store;
use crate::kinds;
use crate::markup::*;

/// PDFs kept as read. Each holds a copy of its file.
const KEEP: usize = 2;

/// One PDF, read for the marks in it.
pub(super) struct Pdf {
    pub(super) pages: Vec<OnPage>,
    /// The file without them.
    bare: Vec<u8>,
}

pub(super) type Cell = Arc<OnceLock<Result<Pdf, String>>>;

/// The PDFs looked at last, as reading one takes a while.
#[derive(Default)]
pub(super) struct InPdfs(Mutex<Vec<(NodeRef, Cell)>>);

impl InPdfs {
    fn cell(&self, blob: NodeRef) -> Cell {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let one = kept.iter().position(|(b, _)| *b == blob).map(|i| kept.remove(i)).unwrap_or_else(|| (blob, Cell::default()));
        let cell = one.1.clone();
        kept.insert(0, one);
        kept.truncate(KEEP);
        cell
    }
}

/// The id a found mark gets: the same each time, so bringing the marks in
/// twice makes each once.
pub(super) fn mark_id(sheet: Sheet, key: &str) -> NodeRef {
    let Sheet { filing, edition, page } = sheet;
    NodeRef::new(spaces::SHEET_MARK.id, content_id(&format!("library.mark/in-pdf/v1/{filing}/{edition}/{page}/{key}")))
}

/// The ids its replies get, the same each time too.
fn reply_ids(mark: NodeRef, found: &Found) -> Vec<NodeRef> {
    // Some programs copy a reply with its name.
    let id = |(n, r): (usize, &annots::Said)| NodeRef::new(spaces::SHEET_REPLY.id, content_id(&format!("library.reply/in-pdf/v1/{mark}/{n}/{}", r.key)));
    found.replies.iter().enumerate().map(id).collect()
}

impl LibraryService {
    /// Which of the marks found on a page are here, and which of their
    /// replies.
    fn here(&self, sheet: Sheet, on: &OnPage) -> SesResult<Vec<(NodeRef, bool, Vec<(NodeRef, bool)>)>> {
        let ids: Vec<NodeRef> = on.found.iter().map(|f| mark_id(sheet, &f.key)).collect();
        let mut out = Vec::new();
        for ((id, have), found) in ids.iter().zip(self.graph.get_many(&ids)?).zip(&on.found) {
            let said = reply_ids(*id, found);
            let there = self.graph.get_many(&said)?;
            out.push((*id, have.is_some(), said.into_iter().zip(there.iter().map(Option::is_some)).collect()));
        }
        Ok(out)
    }

    pub(super) fn read_pdf(&self, blob: NodeRef) -> SesResult<Cell> {
        let cell = self.in_pdfs.cell(blob);
        if cell.get().is_none() {
            let bytes = self.blob_bytes(blob)?;
            cell.get_or_init(|| {
                let fits = |s: &Shape| self.symbols_of([s]).is_ok_and(|known| check(s, &known).is_ok());
                // A broken PDF must not take the request with it.
                let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let doc = annots::open(&bytes)?;
                    let pages = annots::read(&doc, &fits);
                    let any = pages.iter().any(|p| !p.read.is_empty());
                    let bare = if any { annots::rewrite(bytes, doc, &pages, |_| true, vec![])? } else { bytes };
                    Ok(Pdf { pages, bare })
                }));
                read.unwrap_or_else(|_| Err("The PDF could not be read.".into()))
            });
        }
        Ok(cell)
    }

    pub(super) fn bare_bytes(&self, blob: NodeRef) -> SesResult<Vec<u8>> {
        let cell = self.read_pdf(blob)?;
        match cell.get() {
            Some(Ok(pdf)) => Ok(pdf.bare.clone()),
            _ => self.blob_bytes(blob),
        }
    }

    /// The marks other programs left in this PDF, and which are not in SES
    /// yet. A PDF SES cannot read for them has none to offer.
    pub fn in_pdf(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>) -> SesResult<InPdf> {
        let (sheet, _) = self.sheet(p, filing, edition, 1)?;
        let cell = self.read_pdf(self.blob_for(p, sheet.edition)?)?;
        let Some(Ok(pdf)) = cell.get() else { return Ok(InPdf::default()) };
        let mut out = InPdf::default();
        let mut left = std::collections::BTreeMap::<String, usize>::new();
        for on in &pdf.pages {
            let here = self.here(Sheet { page: on.page, ..sheet }, on)?;
            let waiting = here.iter().filter(|(_, mark, replies)| !mark || replies.iter().any(|(_, there)| !there)).count();
            if waiting > 0 {
                out.waiting.push((on.page, waiting));
            }
            for (name, n) in &on.left {
                *left.entry(name.clone()).or_default() += n;
            }
        }
        out.left = left.into_iter().collect();
        Ok(out)
    }

    /// Make the marks in the PDF marks of SES, all in one step. One that is
    /// here already stays as people have changed it.
    pub fn bring_in(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>) -> SesResult<InPdf> {
        let sheet = self.must_draw(p, filing, edition, 1)?;
        let cell = self.read_pdf(self.blob_for(p, sheet.edition)?)?;
        let pdf = match cell.get() {
            Some(Ok(pdf)) => pdf,
            Some(Err(why)) => return Err(SesError::Invalid(why.clone())),
            None => return Err(SesError::Internal("the PDF was not read".into())),
        };
        let lock = self.graph.command();
        let mut ops = Vec::new();
        for on in &pdf.pages {
            let sheet = Sheet { page: on.page, ..sheet };
            let here = self.here(sheet, on)?;
            for ((id, _, replies), found) in here.iter().zip(&on.found) {
                for ((reply, _), said) in replies.iter().zip(&found.replies).filter(|((_, there), _)| !there) {
                    let node = ReplyNode {
                        text: said.text.chars().take(MAX_WORDS).collect(),
                        made_ms: said.made_ms.or(found.made_ms).unwrap_or_else(now_ms),
                        removed: false,
                        came: Some(said.author.chars().take(120).collect()),
                    };
                    ops.extend(sheet.answer(*id, *reply, &node, p.person)?);
                }
            }
            if here.iter().all(|(_, have, _)| *have) {
                continue;
            }
            let mut views = self.scales(p, filing, Some(sheet.edition), on.page)?;
            // The scale the marks were measured at, for a sheet without one.
            let mut at = on.found.iter().filter_map(|f| f.ft_per_in);
            if views.version == 0
                && let Some(s) = at.next()
                && at.all(|t| (t / s - 1.0).abs() < 0.001)
            {
                let rect = [0.0, 0.0, on.size[0], on.size[1]];
                let node = sheet.scales(self.graph.as_ref())?;
                let part = ViewPart { name: "Whole sheet".into(), rect: rect.to_vec(), ft_per_in: s };
                views.scales.views.push(ScaleView { name: part.name.clone(), rect, ft_per_in: s });
                ops.extend([Op::Expect { node, version: 0 }, Op::put_record(node, &ScalesNode { views: vec![part] })?, Op::LinkAs(sheet.edge(kinds::SCALES_ON, "scales", node))]);
            }
            for (found, (id, have, _)) in on.found.iter().zip(here) {
                if have {
                    continue;
                }
                let mut shape = found.shape.clone();
                if shape.kind == MarkKind::Dimension
                    && let [a, b] = shape.points[..]
                    && let Some(here) = scale_at(&views.scales.views, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0])
                {
                    // SES reads the length itself, and says so where the PDF
                    // was measured at another scale.
                    let same = found.ft_per_in.is_some_and(|s| (s / here - 1.0).abs() < 0.001);
                    shape.text = if same || shape.text.is_empty() { String::new() } else { format!("(PDF says {})", shape.text) };
                }
                let mut node = MarkNode::of(&shape, found.made_ms.unwrap_or_else(now_ms));
                node.changed_ms = now_ms();
                node.set_status(found.status);
                node.came = Some(found.author.chars().take(120).collect());
                ops.extend([
                    Op::put_record(id, &node)?,
                    Op::LinkAs(sheet.edge(kinds::MARK_ON, "mark", id)),
                    Op::LinkAs(store::edge(kinds::MARK_BY, &[("mark", id), ("person", p.person)])),
                    Op::LinkAs(store::edge(kinds::MARK_LAST, &[("mark", id), ("person", p.person)])),
                ]);
            }
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        drop(lock);
        self.in_pdf(p, filing, Some(sheet.edition))
    }

    /// Who gave a mark the status it has, and when.
    fn status_set(&self, p: &Principal, filing: NodeRef, page: u32, mark: NodeRef) -> SesResult<Option<(NodeRef, i64)>> {
        let all = self.mark_history(p, filing, page, mark)?;
        let since = all.iter().rposition(|v| Some(v.status) != all.last().map(|l| l.status)).map_or(0, |i| i + 1);
        Ok(all.get(since).map(|v| (v.by, v.at_ms)))
    }

    /// The PDF with the marks on it as annotations, for other programs. A
    /// page whose own marks were brought in gets them as they are now.
    pub fn with_marks(&self, p: &Principal, filing: NodeRef, edition: Option<NodeRef>) -> SesResult<Vec<u8>> {
        let (sheet, _) = self.sheet(p, filing, edition, 1)?;
        let blob = self.blob_for(p, sheet.edition)?;
        let cell = self.read_pdf(blob)?;
        let pdf = match cell.get() {
            Some(Ok(pdf)) => pdf,
            Some(Err(why)) => return Err(SesError::Invalid(why.clone())),
            None => return Err(SesError::Internal("the PDF was not read".into())),
        };
        let bytes = self.blob_bytes(blob)?;
        let doc = annots::open(&bytes).map_err(invalid)?;
        let ids = doc.get_pages();
        let (mut brought, mut more) = (Vec::new(), Vec::new());
        for page in self.marked_pages(filing, sheet.edition)? {
            let Some(frame) = ids.get(&page).and_then(|id| Frame::of(&doc, *id)) else { continue };
            let on = self.marks(p, filing, Some(sheet.edition), page)?;
            if on.brought() {
                brought.push(page);
            }
            let views = self.scales(p, filing, Some(sheet.edition), page)?.scales.views;
            let known = crate::symbol::Symbols(on.symbols);
            let named = |came: &Option<Came>, person: &NodeRef| {
                let there = came.as_ref().map(|c| c.author.clone()).filter(|a| !a.is_empty());
                there.or_else(|| self.people.as_ref()?.display_name(person)).unwrap_or_default()
            };
            let mut groups = Vec::new();
            for m in on.marks.into_iter().filter(|m| !m.removed) {
                let status = match m.status {
                    Status::Plain => None,
                    s => self.status_set(p, filing, page, m.id)?.map(|(by, ms)| (s, named(&None, &by), ms)),
                };
                let dimension = m.shape.kind == MarkKind::Dimension;
                let at = m.shape.points.first().copied().unwrap_or_default();
                let mid = m.shape.points.get(1).map_or(at, |b| [(at[0] + b[0]) / 2.0, (at[1] + b[1]) / 2.0]);
                let here = scale_at(&views, if dimension { mid } else { at });
                let (sketch, label) = worked(&m.shape, &views, &known);
                let replies = m.replies.iter().filter(|r| !r.removed);
                let replies = replies.map(|r| Note { name: r.id.to_string(), text: r.text.clone(), author: named(&r.came, &r.by), made_ms: r.made_ms }).collect();
                groups.push(annots::group(
                    &Mark {
                        name: m.id.to_string(),
                        sketch,
                        label: if dimension && here.is_some() { label } else { String::new() },
                        ft_per_in: here.filter(|_| dimension),
                        shape: m.shape,
                        author: named(&m.came, &m.author),
                        replies,
                        status,
                        made_ms: m.made_ms,
                        changed_ms: m.changed_ms,
                    },
                    frame,
                ));
            }
            more.push((page, groups));
        }
        annots::rewrite(bytes, doc, &pdf.pages, |page| brought.contains(&page), more).map_err(SesError::Internal)
    }
}
