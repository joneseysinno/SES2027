//! What a workflow may wait for from the project's time (ADR 0131).

use ses_ports::{NodeRef, SesError, SesResult, SignalDecl, SignalSource, SignalState};

use super::service::ProjectService;
use crate::dto::TimeStatus;

const APPROVED: &str = "time.approved";

impl SignalSource for ProjectService {
    fn signals(&self) -> Vec<SignalDecl> {
        vec![SignalDecl::new(APPROVED, "Time", "all time on the project is approved")]
    }

    /// Counts only, and no proof: who worked when is not the plan's to show.
    fn read(&self, project: NodeRef, signal: &str, _: &str) -> SesResult<SignalState> {
        if signal != APPROVED {
            return Err(SesError::Invalid(format!("Time does not answer \"{signal}\"")));
        }
        let all = self.entries_of_project(project)?;
        let open = all.iter().filter(|(_, t)| t.status != TimeStatus::Approved).count();
        Ok(SignalState {
            met: !all.is_empty() && open == 0,
            says: match (all.len(), open) {
                (0, _) => "no time recorded yet".into(),
                (_, 0) => "all approved".into(),
                (_, n) => format!("{n} entries not approved yet"),
            },
            proof: Vec::new(),
        })
    }
}
