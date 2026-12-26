//! Makers' documents that a calculation names, such as `C-C-2026 p. 77`
//! (ADR 0227). A calculator writes them in its text; this finds them there,
//! so no calculator has to say it a second time.

use serde::{Deserialize, Serialize};

use crate::{NodeRef, SesResult};

/// A document and the printed page.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Cite {
    /// The maker's number for it, such as `C-C-2026` or `ESR-1153`.
    pub code: String,
    /// `77` or `158-164`, as printed. May be blank.
    pub page: String,
}

impl Cite {
    /// The first and last page, as numbers.
    pub fn pages(&self) -> Option<(i64, i64)> {
        let (from, to) = self.page.split_once('-').unwrap_or((&self.page, &self.page));
        let from = from.parse().ok()?;
        Some((from, to.parse().unwrap_or(from).max(from)))
    }

    /// Whether they can be about one page. Without a page it is the whole
    /// document.
    pub fn meets(&self, other: &Cite) -> bool {
        let apart = match (self.pages(), other.pages()) {
            (Some(a), Some(b)) => a.1 < b.0 || b.1 < a.0,
            _ => false,
        };
        self.code == other.code && !apart
    }

    /// As a person reads it.
    pub fn label(&self) -> String {
        if self.page.is_empty() { self.code.clone() } else { format!("{} p. {}", self.code, self.page) }
    }
}

/// Capital letters, then a number of three to five digits: `C-C-2026`,
/// `TJ-9020`. A model such as `LUS28-2` is none, and neither is `DF-L`.
fn is_code(token: &str) -> bool {
    let Some((maker, number)) = token.rsplit_once('-') else { return false };
    (3..=5).contains(&number.len())
        && number.bytes().all(|b| b.is_ascii_digit())
        && maker.split('-').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_uppercase()))
}

/// A maker gives out parts of a catalog under names such as
/// `C-C-2026-p114-118`: the number, and the pages.
fn part(token: &str) -> Option<(&str, &str)> {
    let at = token.find("-p").or_else(|| token.find("-P"))?;
    let (code, pages) = (&token[..at], &token[at + 2..]);
    let fine = pages.starts_with(|c: char| c.is_ascii_digit()) && pages.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    (is_code(code) && fine).then_some((code, pages))
}

/// `p. 158-164` or `pp. 60` at the start of `rest`.
fn page(rest: &str) -> Option<String> {
    let rest = rest.trim_start().strip_prefix('p')?;
    let rest = rest.strip_prefix('p').unwrap_or(rest).strip_prefix('.')?.trim_start();
    let end = rest.find(|c: char| !c.is_ascii_digit() && c != '-').unwrap_or(rest.len());
    let page = rest[..end].trim_matches('-');
    (!page.is_empty()).then(|| page.to_string())
}

/// Every document a text names, each with its page, once and in order.
pub fn cites(text: &str) -> Vec<Cite> {
    let mut out: Vec<Cite> = Vec::new();
    let mut at = 0;
    while let Some(from) = text[at..].find(|c: char| c.is_alphanumeric()).map(|n| at + n) {
        let end = text[from..].find(|c: char| !c.is_alphanumeric() && c != '-').map_or(text.len(), |n| from + n);
        at = end;
        let token = text[from..end].trim_end_matches('-');
        let cite = match part(token) {
            Some((code, pages)) => Cite { code: code.to_string(), page: pages.to_string() },
            None if is_code(token) => Cite { code: token.to_string(), page: page(&text[end..]).unwrap_or_default() },
            None => continue,
        };
        if !out.contains(&cite) {
            out.push(cite);
        }
    }
    // Named without a page beside the same with one says nothing more.
    let paged: Vec<String> = out.iter().filter(|c| !c.page.is_empty()).map(|c| c.code.clone()).collect();
    out.retain(|c| !c.page.is_empty() || !paged.contains(&c.code));
    out
}

/// The documents in a name someone typed, capitals or not. A page says that
/// it is that part of the document only.
pub fn named(name: &str) -> Vec<Cite> {
    cites(&name.to_uppercase())
}

/// A calculation that names makers' documents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitingSheet {
    pub sheet: NodeRef,
    pub title: String,
    pub method: String,
    pub issued: bool,
    /// The connector it is sized with, when it names one.
    pub model: String,
    pub cites: Vec<Cite>,
}

/// The calculations of a project that name a document. Callers check who is
/// asking first.
pub trait Citations: Send + Sync {
    fn citing(&self, project: NodeRef) -> SesResult<Vec<CitingSheet>>;
}

/// No calculations (tests, or a server without them).
pub struct NoCitations;

impl Citations for NoCitations {
    fn citing(&self, _project: NodeRef) -> SesResult<Vec<CitingSheet>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Vec<String> {
        cites(text).iter().map(Cite::label).collect()
    }

    #[test]
    fn a_text_says_which_documents_it_is_from() {
        assert_eq!(said("1 × 950 lb = 950 lb  (floor live; Simpson Strong-Tie C-C-2026 p. 158-164)"), ["C-C-2026 p. 158-164"]);
        assert_eq!(said("the guide (Weyerhaeuser TJ-9020), March 2024. ICC-ES ESR-1153 (May 2025)"), ["TJ-9020", "ESR-1153"]);
        assert_eq!(said("C-C-2026 pp. 60-61, C-C-2026, C-C-2026 pp. 60-61 and p. 77"), ["C-C-2026 p. 60-61"]);
        assert_eq!(said("LUS28-2, HDU5-SDS2.5, DF-L, ASCE 7-22, ACI 318-19, 2-2024, -C-, é-1234"), Vec::<String>::new());
    }

    #[test]
    fn a_file_name_tells_its_document() {
        let names = |name: &str| named(name).iter().map(Cite::label).collect::<Vec<_>>();
        assert_eq!(names("c-c-2026.pdf"), ["C-C-2026"]);
        assert_eq!(names("ESR-1153_May 2025.pdf"), ["ESR-1153"]);
        assert_eq!(names("C-C-2026-p066-068.pdf"), ["C-C-2026 p. 066-068"]);
        assert!(names("Wood catalog 2026").is_empty());
    }

    #[test]
    fn a_part_of_a_catalog_has_only_its_pages() {
        let cite = |page: &str| Cite { code: "C-C-2026".into(), page: page.into() };
        assert!(cite("066-068").meets(&cite("67")) && cite("").meets(&cite("67")) && cite("114-118").meets(&cite("118-123")));
        assert!(!cite("066-068").meets(&cite("77")));
        assert!(!cite("").meets(&Cite { code: "C-C-2028".into(), page: String::new() }));
    }
}
