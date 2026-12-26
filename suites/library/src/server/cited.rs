//! Calculations and the documents they take their numbers from (ADR 0227).

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use ses_ports::cite::{Cite, CitingSheet, named};
use ses_ports::readings::Reading;
use ses_ports::{NodeRef, Principal, SesResult};

use super::service::LibraryService;
use super::words;
use crate::dto::*;
use crate::filetype;

/// The documents this edition is, or the parts of them. Its own name says it
/// best: a title such as `ESR-1153` is every edition's.
pub(super) fn holds(title: &str, edition: &EditionDto) -> Vec<Cite> {
    let own = named(&edition.name);
    if own.is_empty() {
        return named(&format!("{title}\n{}", edition.filename));
    }
    // The name may leave out that the file is a part.
    let mut all = named(&format!("{}\n{}", edition.name, edition.filename));
    all.retain(|c| own.iter().any(|o| o.code == c.code));
    all
}

/// How many pages a PDF is ahead of the numbers printed on it: the cover and
/// the like. A page says many numbers, but only its own goes up with it.
fn ahead(reading: &Reading, part: Option<&Cite>) -> Option<i64> {
    if let Some((from, _)) = part.and_then(Cite::pages) {
        return Some(1 - from);
    }
    const FARTHEST: i64 = 60;
    let mut votes: BTreeMap<i64, usize> = BTreeMap::new();
    for (n, page) in reading.words.iter().enumerate() {
        let at = n as i64 + 1;
        let numbers: std::collections::BTreeSet<i64> = words::words(&page.words).filter_map(|(_, w)| w.parse().ok()).collect();
        for printed in numbers.range(at - FARTHEST..=at + FARTHEST) {
            *votes.entry(at - printed).or_default() += 1;
        }
    }
    let (by, votes) = votes.into_iter().max_by_key(|(by, votes)| (*votes, std::cmp::Reverse(by.abs())))?;
    (votes >= 3 && votes * 3 >= reading.words.len()).then_some(by)
}

/// Where a cited document is in one PDF.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Found {
    /// The pages it names, first and last, as the PDF counts them.
    pub span: Option<(u32, u32)>,
    /// The first of them, or of the whole PDF, that names the model.
    pub naming: Option<u32>,
    /// The PDF tells its printed numbers. Else the span is as counted.
    pub sure: bool,
}

impl Found {
    /// The page to open. 0 when nothing tells.
    fn page(&self) -> u32 {
        self.naming.or(self.span.map(|(from, _)| from)).unwrap_or(0)
    }
}

/// Find a printed page in a PDF, and there the model.
pub(super) fn find(reading: &Reading, part: Option<&Cite>, cite: &Cite, model: &str) -> Found {
    // `IUS2.56/9.5` in full, or else what begins like it.
    let whole: Vec<String> = words::words(model).map(|(_, w)| w).collect();
    let begins = &whole[..whole.len().min(1)];
    let last = reading.pages.max(1) as i64;
    let names = |at: i64, asked: &[String]| reading.words.get(at as usize - 1).is_some_and(|p| words::find(&p.words, asked).is_some_and(|hit| hit.together));
    let naming = |pages: RangeInclusive<i64>| pages.clone().find(|at| names(*at, &whole)).or_else(|| pages.clone().find(|at| names(*at, begins))).map(|at| at as u32);
    let by = ahead(reading, part);
    match cite.pages() {
        Some((from, to)) => {
            let at = |n: i64| (n + by.unwrap_or(0)).clamp(1, last);
            Found { span: Some((at(from) as u32, at(to) as u32)), naming: naming(at(from)..=at(to)), sure: by.is_some() }
        }
        None => Found { span: None, naming: naming(1..=last), sure: true },
    }
}

impl LibraryService {
    /// Where a document that a calculation names is: the project's file, or
    /// the library's. `printed` is the page as printed, `sheet` the
    /// calculation.
    pub fn cited(&self, p: &Principal, project: NodeRef, code: &str, printed: &str, sheet: Option<NodeRef>) -> SesResult<CitedDto> {
        let files = self.files_of(p, project, "", "")?.files;
        let cite = Cite { code: code.trim().to_uppercase(), page: printed.trim().to_string() };
        let is = |title: &str, e: &EditionDto| holds(title, e).iter().any(|c| c.meets(&cite));
        if let Some(file) = files.iter().find(|f| is(&f.doc.title, &f.edition)) {
            // Only what this project's own calculation says.
            let model = match sheet {
                Some(sheet) => self.citations.citing(project)?.into_iter().find(|s| s.sheet == sheet).map(|s| s.model).unwrap_or_default(),
                None => String::new(),
            };
            let page = match self.reading_of(&file.edition.sha256)? {
                Some(reading) if file.edition.media == filetype::PDF => {
                    let parts = holds(&file.doc.title, &file.edition);
                    find(&reading, parts.iter().find(|c| c.meets(&cite)), &cite, &model).page()
                }
                _ => 0,
            };
            return Ok(CitedDto { file: Some(file.clone()), page, ..Default::default() });
        }
        // The project may have it at another edition, or not at all.
        for file in files {
            if self.editions_of_filing(p, file.filing)?.iter().any(|e| is(&file.doc.title, e)) {
                return Ok(CitedDto { other: Some(file), ..Default::default() });
            }
        }
        for doc in self.docs(p, "")? {
            if is(&doc.title, &doc.edition) || self.editions(p, doc.id)?.iter().any(|e| is(&doc.title, e)) {
                return Ok(CitedDto { library: Some(doc), ..Default::default() });
            }
        }
        Ok(CitedDto::default())
    }

    /// The calculations of a project that take numbers from a document it
    /// has, at any edition.
    pub fn uses_of_filing(&self, p: &Principal, filing: NodeRef) -> SesResult<Vec<UseDto>> {
        let file = self.filing(p, filing)?;
        let editions = self.editions_of_filing(p, filing)?;
        let project = self.filing_project(filing)?;
        self.uses_in(project, &file.doc.title, &editions, Some(&file.edition))
    }

    /// The same on every project the person may read.
    pub fn uses_of_doc(&self, p: &Principal, doc: NodeRef) -> SesResult<Vec<UseDto>> {
        let title = self.doc(p, doc)?.title;
        let editions = self.editions(p, doc)?;
        let mut out = Vec::new();
        for project in self.work.projects()? {
            if self.read_project(p, project.id).is_ok() {
                out.extend(self.uses_in(project.id, &title, &editions, editions.iter().max_by_key(|e| e.number))?);
            }
        }
        Ok(out)
    }

    /// `at`: the edition whose numbers would be right.
    fn uses_in(&self, project: NodeRef, title: &str, editions: &[EditionDto], at: Option<&EditionDto>) -> SesResult<Vec<UseDto>> {
        let all: Vec<Cite> = editions.iter().flat_map(|e| holds(title, e)).collect();
        if all.is_empty() {
            return Ok(Vec::new());
        }
        let right = at.map(|e| holds(title, e)).unwrap_or_default();
        let about = self.work.summary(project)?;
        let mut out = Vec::new();
        for CitingSheet { sheet, title, method, issued, cites, .. } in self.citations.citing(project)? {
            let cites: Vec<Cite> = cites.into_iter().filter(|c| all.iter().any(|a| a.meets(c))).collect();
            if !cites.is_empty() {
                // An edition without a number says nothing about it.
                let other = !right.is_empty() && cites.iter().any(|c| !right.iter().any(|r| r.code == c.code));
                out.push(UseDto { project, project_name: format!("{} {}", about.code, about.name).trim().to_string(), sheet, title, method, issued, cites, other });
            }
        }
        out.sort_by_key(|u| (!u.other, u.title.to_lowercase()));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use ses_ports::readings::PageWords;

    use super::*;

    fn catalog() -> Reading {
        // Four pages before page 1, and numbers of every sort on each.
        let words = (1..=40i64).map(|at| {
            let printed = at - 4;
            let model = if printed == 23 { "LUS28 hanger 1165" } else { "strap 12 16" };
            let model = if printed == 24 { "LUS2.56/9.5 at 1165" } else if printed == 22 { "LUS2 and 9 of 5 at 56" } else { model };
            PageWords { name: String::new(), words: if printed > 0 { format!("{model} 10 950 lb\n{printed}") } else { "Cover 2026".into() } }
        });
        Reading { pages: 40, words: words.collect(), ..Default::default() }
    }

    #[test]
    fn a_printed_page_is_found_behind_the_cover() {
        let catalog = catalog();
        assert_eq!(ahead(&catalog, None), Some(4));
        let of = |page: &str| Cite { code: "C-C-2026".into(), page: page.into() };
        let pdf_page = |reading: &Reading, page: &str, model: &str| find(reading, None, &of(page), model).page();
        assert_eq!(pdf_page(&catalog, "7", ""), 11);
        assert_eq!(pdf_page(&catalog, "20-25", "LUS28"), 27, "the one that names the model");
        assert_eq!(pdf_page(&catalog, "20-25", "LUS2.56/9.5"), 28, "not the one that has its numbers apart");
        assert_eq!(pdf_page(&catalog, "20-25", "HUC410"), 24);
        assert_eq!(pdf_page(&catalog, "", "LUS28"), 27);
        assert_eq!(pdf_page(&catalog, "", ""), 0);
        assert_eq!(pdf_page(&catalog, "900", ""), 40);
        let scan = Reading { pages: 9, words: vec![PageWords::default(); 9], ..Default::default() };
        assert_eq!(pdf_page(&scan, "7", "LUS28"), 7, "nothing to go by but the number");
        let part = Reading { pages: 5, words: vec![PageWords::default(); 5], ..Default::default() };
        assert_eq!(find(&part, Some(&of("114-118")), &of("116"), "").page(), 3);
        assert_eq!(find(&part, Some(&of("114-118")), &of("118-123"), "").page(), 5);
    }
}
