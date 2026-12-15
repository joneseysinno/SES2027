//! The audit textbook: each calculator's commentary, read from the graph,
//! and the verification marks engineers record on it (ADR 0066).

use ses_ports::{Principal, SesError, SesResult};

use super::AnalysisService;
use crate::dto::*;

impl AnalysisService {
    pub fn books(&self) -> SesResult<Vec<BookSummary>> {
        Ok(ses_book::books(self.graph.as_ref())?)
    }

    pub fn book(&self, method: &str) -> SesResult<BookView> {
        ses_book::book_view(self.graph.as_ref(), method)?
            .ok_or_else(|| SesError::NotFound(format!("no textbook for {method} yet")))
    }

    /// Engineers record marks; everyone else can read. Answers the book
    /// with the new mark in it.
    pub fn mark_book(&self, p: &Principal, method: &str, input: MarkInput) -> SesResult<BookView> {
        if !p.can_run_analysis() {
            return Err(SesError::Forbidden("Only engineers can verify the textbook.".into()));
        }
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        ses_book::record_mark(self.graph.as_ref(), &input, p.person, &p.name, at)?;
        self.book(method)
    }
}
