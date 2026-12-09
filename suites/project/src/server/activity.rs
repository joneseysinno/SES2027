use super::store::Stored;
use ses_ports::{ActivityLog, NodeRef, Principal, SesResult};

use crate::dto::*;
use crate::kinds;

use super::service::{ActivityRec, ProjectService};

impl ProjectService {
    pub(super) fn note(&self, project: NodeRef, actor: NodeRef, summary: &str) {
        if let Err(e) = ActivityLog::record(self, project, actor, summary) {
            tracing::warn!("activity entry not recorded: {e}");
        }
    }

    pub fn project_activity(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<ActivityDto>> {
        self.read_access(p, project)?;
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::ACTIVITY_ON))? {
            if let Some(node) = edge.role("activity") {
                if let Some(rec) = ActivityRec::read(self.graph.as_ref(), node)? {
                    out.push(ActivityDto {
                        id: node,
                        actor: rec.actor,
                        summary: rec.summary,
                        at: rec.at,
                    });
                }
            }
        }
        out.sort_by(|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
        out.truncate(200);
        Ok(out)
    }
}
