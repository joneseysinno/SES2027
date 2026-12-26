//! The submittal of a project: the pages of the makers' documents its
//! calculations use, in one PDF behind a list of them (ADR 0228).

use std::collections::BTreeMap;

use ses_ports::cite::{Cite, CitingSheet};
use ses_ports::readings::Reading;
use ses_ports::{NodeRef, Principal, SesError, SesResult};

use super::annots::{self, Binder, Cover, Entry};
use super::cited::{find, holds};
use super::service::LibraryService;
use crate::dto::*;
use crate::filetype;

const TITLE: &str = "Product submittal";
/// A document named without a page goes in whole up to this. An evaluation
/// report does, a catalog does not.
const WHOLE: u32 = 30;
/// Calculations the list names for one product.
const NAMED: usize = 6;

/// A file of the project that can be cited.
struct Source {
    file: ProjectFile,
    parts: Vec<Cite>,
    /// `None`: not a PDF, not read yet, or not to be read.
    reading: Option<Reading>,
}

impl Source {
    /// Someone outside reads it, who would take SES's own count of editions
    /// for the maker's.
    fn name(&self) -> String {
        let (title, edition) = (&self.file.doc.title, &self.file.edition.name);
        if edition.is_empty() || title.contains(edition.as_str()) { title.clone() } else { format!("{title}, {edition}") }
    }

    /// The pages for a product, and what to look at. `Err` says why there
    /// are none.
    fn pages(&self, cite: &Cite, model: &str, all: bool) -> Result<(Vec<u32>, bool, String), String> {
        if self.file.edition.media != filetype::PDF {
            return Err(format!("{} is not a PDF.", self.file.edition.filename));
        }
        let Some(reading) = &self.reading else {
            let name = &self.file.edition.filename;
            return Err(if self.file.edition.read.waiting { format!("SES is still reading {name}. Look again in a minute.") } else { format!("SES could not read {name}.") });
        };
        let found = find(reading, self.parts.iter().find(|c| c.meets(cite)), cite, model);
        let named = found.naming.is_some();
        let pages = match (found.naming, found.span) {
            (Some(page), Some((from, to))) if all => (from.min(page)..=to.max(page)).collect(),
            (Some(page), _) => vec![page],
            (None, Some((from, to))) => (from..=to).collect(),
            (None, None) if reading.pages <= WHOLE => (1..=reading.pages).collect(),
            (None, None) => return Err("The calculation names no page, and SES did not find the product in the document.".into()),
        };
        let note = if !found.sure && !named {
            "SES could not check the page numbers in this PDF. Look at the pages."
        } else if !named && !model.is_empty() {
            "SES did not find the product's name on these pages. Look at them."
        } else {
            ""
        };
        Ok((pages, named, note.into()))
    }
}

impl LibraryService {
    pub fn submittal(&self, p: &Principal, project: NodeRef, all: bool) -> SesResult<SubmittalDto> {
        let list = self.files_of(p, project, "", "")?;
        let mut sources = Vec::new();
        for file in list.files {
            let parts = holds(&file.doc.title, &file.edition);
            if !parts.is_empty() {
                let reading = if file.edition.media == filetype::PDF { self.reading_of(&file.edition.sha256)? } else { None };
                sources.push(Source { file, parts, reading });
            }
        }
        // The same product from the same pages is one row.
        let mut asked: BTreeMap<(String, Cite), Vec<CitingSheet>> = BTreeMap::new();
        for sheet in self.citations.citing(project)? {
            for cite in &sheet.cites {
                asked.entry((sheet.model.clone(), cite.clone())).or_default().push(sheet.clone());
            }
        }
        let mut rows = Vec::new();
        for ((product, cite), sheets) in asked {
            let mut best: Option<(&Source, Vec<u32>, bool, String)> = None;
            let mut why = String::new();
            for source in sources.iter().filter(|s| s.parts.iter().any(|c| c.meets(&cite))) {
                match source.pages(&cite, &product, all) {
                    // Of a catalog and its parts, the one that names it.
                    Ok((pages, named, note)) if best.as_ref().is_none_or(|b| named && !b.2) => best = Some((source, pages, named, note)),
                    Ok(_) => {}
                    Err(e) => why = e,
                }
            }
            if best.is_none() && why.is_empty() {
                why = format!("This project's files have no {}.", cite.label());
            }
            let mut used: Vec<String> = sheets.iter().map(|s| s.title.clone()).collect();
            used.sort();
            used.dedup();
            let key = format!("{product}@{}", cite.label());
            let (filing, source, pages, note) = match best {
                Some((s, pages, _, note)) => (Some(s.file.filing), s.name(), pages, note),
                None => (None, String::new(), Vec::new(), why),
            };
            rows.push(SubmittalRow { key, product, used, sheet: sheets[0].sheet, cite, filing, source, pages, note });
        }
        Ok(SubmittalDto { rows, can_work: list.can_work })
    }

    pub fn submittal_pdf(&self, p: &Principal, project: NodeRef, ask: &SubmittalAsk) -> SesResult<Vec<u8>> {
        let leave: Vec<&str> = ask.leave.lines().collect();
        let mut rows = self.submittal(p, project, ask.all)?.rows;
        rows.retain(|r| r.filing.is_some() && !leave.contains(&r.key.as_str()));
        if rows.is_empty() {
            return Err(SesError::Invalid("There are no pages to put in a submittal.".into()));
        }
        // Each document once, its pages in their own order.
        rows.sort_by(|a, b| (&a.source, a.filing, &a.pages, &a.product).cmp(&(&b.source, b.filing, &b.pages, &b.product)));
        let mut wanted: Vec<(NodeRef, Vec<u32>)> = Vec::new();
        for row in &rows {
            let filing = row.filing.unwrap_or(project);
            if wanted.last().is_none_or(|(f, _)| *f != filing) {
                wanted.push((filing, Vec::new()));
            }
            if let Some((_, pages)) = wanted.last_mut() {
                pages.extend(&row.pages);
            }
        }
        let mut binder = Binder::new();
        let mut at: BTreeMap<(NodeRef, u32), usize> = BTreeMap::new();
        for (filing, mut pages) in wanted {
            pages.sort_unstable();
            pages.dedup();
            let edition = self.filing(p, filing)?.edition;
            let bytes = self.blob_bytes(self.blob_for(p, edition.id)?)?;
            // A broken PDF must not take the request with it.
            let taken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| binder.take(&annots::open(&bytes)?, &pages)));
            let taken = taken.unwrap_or_else(|_| Err("The PDF could not be read.".into()));
            let taken = taken.map_err(|e| SesError::Invalid(format!("{}: {e} Leave it out, and add its pages by hand.", edition.filename)))?;
            at.extend(pages.into_iter().zip(taken).map(|(n, i)| ((filing, n), i)));
        }
        let about = self.work.summary(project)?;
        let mut lines = vec![format!("{} {}", about.code, about.name).trim().to_string()];
        lines.extend([self.firm.trim().to_string(), ask.date.trim().chars().take(20).collect()]);
        lines.retain(|l| !l.is_empty());
        let entries = rows.iter().map(|r| {
            let more = r.used.len().saturating_sub(NAMED);
            let mut used = r.used.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ");
            if more > 0 {
                used.push_str(&format!(" and {more} more"));
            }
            Entry {
                product: if r.product.is_empty() { r.cite.code.clone() } else { r.product.clone() },
                used,
                source: if r.cite.page.is_empty() { r.source.clone() } else { format!("{}, p. {}", r.source, r.cite.page) },
                pages: r.pages.iter().filter_map(|n| at.get(&(r.filing?, *n)).copied()).collect(),
            }
        });
        binder.finish(&Cover { title: TITLE.into(), about: lines, entries: entries.collect() }).map_err(SesError::Internal)
    }

    /// Make it and file it: the next edition of the one that is there, unless
    /// that one is frozen.
    pub fn keep_submittal(&self, p: &Principal, project: NodeRef, ask: &SubmittalAsk) -> SesResult<ProjectFile> {
        self.work_project(p, project)?;
        let pdf = self.submittal_pdf(p, project, ask)?;
        let filename = format!("{TITLE}.pdf");
        let there = self.files_of(p, project, "", "")?.files.into_iter().find(|f| f.doc.title == TITLE && !f.doc.shared && f.frozen.is_none());
        let Some(there) = there else {
            let meta = UploadMeta { filename, title: TITLE.into(), folder: "Submittals".into(), edition: ask.date.clone(), ..Default::default() };
            return self.upload_to_project(p, project, &meta, pdf);
        };
        let next = NewEdition { filename, name: ask.date.clone(), issued: String::new(), from: Some(there.edition.id), copy_products: false };
        Ok(self.save_edition(p, there.filing, &next, pdf)?.file)
    }
}
