use ses_ports::{
    ActivityLog, BillableLine, BillableTime, Draw, GraphError, GraphExt, NodeRef, Op, SesError,
    SesResult, now_ms, spaces,
};

use crate::dto::*;
use crate::kinds;

use super::service::{ActivityRec, ClientRec, ProjectRec, ProjectService, link};

impl ActivityLog for ProjectService {
    fn record(&self, project: NodeRef, actor: NodeRef, summary: &str) -> SesResult<()> {
        let node = self.graph.alloc_node(spaces::ACTIVITY)?;
        let rec = ActivityRec {
            project,
            actor,
            summary: summary.to_string(),
            at: now_ms(),
        };
        let ops = vec![
            Op::put_json(node, &rec)?,
            link(kinds::ACTIVITY_ON, "activity", node, "project", project),
        ];
        match self.graph.apply(ops) {
            Ok(_) => Ok(()),
            // A record can touch at most 16384 relationships. A project with
            // that many feed entries keeps working; the feed just stops growing.
            Err(GraphError::Capacity(m)) => {
                tracing::warn!("activity feed is full for {project}: {m}");
                Ok(())
            }
            Err(e) => Err(e.into()),
        }
    }
}

impl ses_ports::ProjectLookup for ProjectService {
    fn project_info(&self, project: NodeRef) -> SesResult<ses_ports::ProjectInfo> {
        let rec: ProjectRec = self.load(project, spaces::PROJECT, "project")?;
        let client = self.graph.get_json::<ClientRec>(&rec.client)?;
        Ok(ses_ports::ProjectInfo {
            project,
            code: rec.code,
            name: rec.name,
            client_name: client
                .as_ref()
                .map(|c| c.info.name.clone())
                .unwrap_or_else(|| "(unknown client)".into()),
            client_email: client.map(|c| c.info.email).unwrap_or_default(),
            closed: rec.status == ProjectStatus::Closed,
        })
    }
}

impl BillableTime for ProjectService {
    fn approved_unbilled(&self, project: NodeRef) -> SesResult<Vec<BillableLine>> {
        let mut lines: Vec<BillableLine> = self
            .entries_of_project(project)?
            .into_iter()
            .filter(|(_, r)| r.status == TimeStatus::Approved && r.billable && r.drawn.is_none())
            .map(|(entry, r)| BillableLine {
                entry,
                person: r.person,
                task: r.task,
                project: r.project,
                date: r.date,
                minutes: r.minutes,
                note: r.note,
                rate_class: r.tag.rate_class,
                item_label: r.tag.item_label,
            })
            .collect();
        lines.sort_by(|a, b| a.date.cmp(&b.date).then(a.entry.cmp(&b.entry)));
        Ok(lines)
    }

    fn mark_drawn(&self, draws: &[Draw]) -> SesResult<()> {
        let _lock = self.graph.command();
        let mut ops = Vec::with_capacity(draws.len());
        for draw in draws {
            let mut rec = self.load_entry(draw.entry)?;
            if rec.status != TimeStatus::Approved || !rec.billable || rec.drawn.is_some() {
                return Err(SesError::Conflict(format!(
                    "Time entry {} is not available to bill",
                    draw.entry
                )));
            }
            rec.drawn = Some(draw.line);
            rec.updated_at = now_ms();
            ops.push(Op::put_json(draw.entry, &rec)?);
        }
        self.graph.apply(ops)?;
        Ok(())
    }

    fn release(&self, entries: &[NodeRef]) -> SesResult<()> {
        let _lock = self.graph.command();
        let mut ops = Vec::new();
        for entry in entries {
            let mut rec = self.load_entry(*entry)?;
            if rec.drawn.is_some() {
                rec.drawn = None;
                rec.updated_at = now_ms();
                ops.push(Op::put_json(*entry, &rec)?);
            }
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        Ok(())
    }
}
