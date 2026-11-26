use std::collections::HashMap;

use ses_ports::{
    Endpoint, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces,
};

use super::money::{from_cents, to_cents};
use super::service::{InvoiceService, RateRec};
use crate::dto::*;
use crate::kinds;

impl InvoiceService {
    pub(super) fn latest_rate(&self, project: NodeRef) -> SesResult<Option<(NodeRef, RateRec)>> {
        let mut best: Option<(NodeRef, RateRec)> = None;
        for edge in self.graph.edges_at(&project, Some(kinds::RATE))? {
            let Some(node) = edge.role("rate") else {
                continue;
            };
            if let Some(rec) = self.graph.get_json::<RateRec>(&node)? {
                if best
                    .as_ref()
                    .map(|(n, b)| (rec.created_at, node) > (b.created_at, *n))
                    .unwrap_or(true)
                {
                    best = Some((node, rec));
                }
            }
        }
        Ok(best)
    }

    pub(super) fn rate_dto(rec: &RateRec) -> RateDto {
        RateDto {
            project: rec.project,
            hourly_rate: from_cents(rec.cents),
            set_at: rec.created_at,
            set_by: rec.set_by,
        }
    }

    pub fn get_rate(&self, p: &Principal, project: NodeRef) -> SesResult<Option<RateDto>> {
        Self::require_view(p)?;
        Ok(self.latest_rate(project)?.map(|(_, r)| Self::rate_dto(&r)))
    }

    /// The current rate for every project that has one.
    pub fn list_rates(&self, p: &Principal) -> SesResult<Vec<RateDto>> {
        Self::require_view(p)?;
        let mut latest: HashMap<NodeRef, (NodeRef, RateRec)> = HashMap::new();
        for (node, rec) in self.graph.list_json::<RateRec>(spaces::RATE)? {
            let newer = latest
                .get(&rec.project)
                .map(|(n, cur)| (rec.created_at, node) > (cur.created_at, *n))
                .unwrap_or(true);
            if newer {
                latest.insert(rec.project, (node, rec));
            }
        }
        let mut out: Vec<RateDto> = latest.values().map(|(_, r)| Self::rate_dto(r)).collect();
        out.sort_by_key(|r| r.project);
        Ok(out)
    }

    pub fn set_rate(&self, p: &Principal, project: NodeRef, body: SetRate) -> SesResult<RateDto> {
        Self::require_manage(p)?;
        let cents = to_cents(body.hourly_rate, "The rate")?;
        if cents <= 0 {
            return Err(SesError::Invalid("The rate must be more than zero.".into()));
        }
        if cents > 1_000_000 {
            return Err(SesError::Invalid(
                "That hourly rate is too high to be right.".into(),
            ));
        }
        self.projects.project_info(project)?;
        let node = self.graph.alloc_node(spaces::RATE)?;
        let rec = RateRec {
            project,
            cents,
            set_by: p.person,
            created_at: now_ms(),
        };
        self.graph.apply(vec![
            Op::put_json(node, &rec)?,
            Op::Link(NewEdge::new(
                kinds::RATE,
                vec![
                    Endpoint::new("rate", node),
                    Endpoint::new("project", project),
                ],
            )),
        ])?;
        Ok(Self::rate_dto(&rec))
    }
}
