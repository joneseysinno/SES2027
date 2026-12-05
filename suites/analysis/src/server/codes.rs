//! The code library's verify screen: browse the library as the database
//! holds it, and record checks against printed copies (ADR 0007).

use ses_ports::{NodeRef, Principal, SesError, SesResult};

use super::AnalysisService;
use crate::dto::*;

impl AnalysisService {
    pub fn code_library(&self) -> SesResult<LibrarySummary> {
        Ok(ses_codes::browse::library(self.graph.as_ref())?)
    }

    pub fn code_outline(&self, edition: &str) -> SesResult<Vec<OutlineRow>> {
        Ok(ses_codes::browse::outline(self.graph.as_ref(), edition)?)
    }

    pub fn code_item(&self, node: NodeRef) -> SesResult<ItemView> {
        if node.space != ses_codes::CODE_LIBRARY.id {
            return Err(SesError::NotFound("not a code library item".into()));
        }
        Ok(ses_codes::browse::item(self.graph.as_ref(), node)?)
    }

    pub fn code_flagged(&self, edition: Option<&str>) -> SesResult<Vec<FlaggedItem>> {
        Ok(ses_codes::browse::flagged(self.graph.as_ref(), edition)?)
    }

    /// Engineers record checks; everyone else can read.
    pub fn check_code_item(
        &self,
        p: &Principal,
        node: NodeRef,
        input: CheckInput,
    ) -> SesResult<CheckRec> {
        if !p.can_run_analysis() {
            return Err(SesError::Forbidden(
                "Only engineers can check the code library.".into(),
            ));
        }
        if node.space != ses_codes::CODE_LIBRARY.id {
            return Err(SesError::NotFound("not a code library item".into()));
        }
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Ok(ses_codes::checks::record_check(
            self.graph.as_ref(),
            node,
            &input,
            p.person,
            &p.name,
            at,
        )?)
    }
}
