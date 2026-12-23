//! What a card is about (`work.about`), and noticing when it is gone.
//!
//! The link is an edge, so deleting a drafting item takes it away with the
//! item. The card keeps the name the link had; a name without a live link
//! is a lost link, shown until someone clears it.

use ses_ports::{Edge, NodeRef, Op, Prepared, Principal, SesResult, spaces};

use super::PlanService;
use super::service::{AboutNote, ItemRec};
use super::store::link_key;
use crate::dto::PlanDto;
use crate::kinds;

impl PlanService {
    pub(super) fn link_about(
        &self,
        p: &Principal,
        project: NodeRef,
        task: NodeRef,
        edge: Edge,
        to: NodeRef,
    ) -> SesResult<()> {
        let _lock = self.graph.command();
        self.work_access(p, project)?;
        let (node, mut rec) = self.plan_or_new(project)?;
        let key = link_key(edge.id);
        let name = self.title_of(to);
        let item = card(&mut rec.items, task);
        item.about.retain(|a| a.link != key);
        item.about.push(AboutNote { link: key, name });
        self.save(p, node, &mut rec, Prepared::default(), vec![Op::LinkAs(edge)], None)?;
        Ok(())
    }

    /// Take a link away, or clear one whose target was deleted.
    pub fn unlink_about(&self, p: &Principal, task: NodeRef, key: &str) -> SesResult<PlanDto> {
        let _lock = self.graph.command();
        let project = self.work.task(task)?.project;
        let access = self.work_access(p, project)?;
        let live: Vec<Op> = self
            .graph
            .edges_at(&task, Some(kinds::ABOUT))?
            .into_iter()
            .filter(|e| e.role("task") == Some(task) && link_key(e.id) == key)
            .map(|e| Op::Unlink(e.id))
            .collect();
        let (node, mut rec) = self.plan_or_new(project)?;
        let node = match node {
            Some(n) => n,
            None => self.graph.alloc_node(spaces::PLAN)?,
        };
        card(&mut rec.items, task).about.retain(|a| a.link != key);
        self.save(p, Some(node), &mut rec, Prepared::default(), live, None)?;
        self.dto(project, Some(node), &rec, access)
    }
}

/// `task`'s card, made when the task was added outside the plan.
pub(super) fn card(items: &mut Vec<ItemRec>, task: NodeRef) -> &mut ItemRec {
    let at = match items.iter().position(|i| i.id() == task) {
        Some(i) => i,
        None => {
            items.push(ItemRec { task: Some(task), ..Default::default() });
            items.len() - 1
        }
    };
    &mut items[at]
}
