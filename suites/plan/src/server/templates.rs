use std::collections::BTreeSet;

use ses_ports::{ExpectVersion, NodeRef, Op, Principal, SesError, SesResult, Tag, now_ms, spaces};

use crate::dto::*;
use crate::kinds;
use crate::schedule::{make_key, problems};
use crate::starters;

use super::service::{PlanService, TemplateRec, can_edit_templates};
use super::store::{self, Persist};

/// Tidy what a person typed: trim, give unnamed keys a key from the name,
/// drop blank checklist lines and repeated dependencies.
pub(super) fn normalize(mut body: TemplateBody) -> TemplateBody {
    body.name = body.name.trim().to_string();
    body.description = body.description.trim().to_string();
    body.category = body.category.trim().to_string();

    let mut phase_keys = BTreeSet::new();
    for p in body.phases.iter_mut() {
        p.name = p.name.trim().to_string();
        p.key = p.key.trim().to_string();
        if p.key.is_empty() {
            p.key = make_key(&p.name, &phase_keys);
        }
        phase_keys.insert(p.key.clone());
    }
    let mut task_keys = BTreeSet::new();
    for t in body.tasks.iter_mut() {
        t.name = t.name.trim().to_string();
        t.description = t.description.trim().to_string();
        t.department = t.department.trim().to_string();
        t.key = t.key.trim().to_string();
        if t.key.is_empty() {
            t.key = make_key(&t.name, &task_keys);
        }
        task_keys.insert(t.key.clone());
        t.checklist = t
            .checklist
            .iter()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
        let mut seen = BTreeSet::new();
        t.depends_on.retain(|d| seen.insert(d.clone()));
    }
    body
}

fn validated(body: TemplateBody) -> SesResult<TemplateBody> {
    let body = normalize(body);
    let wrong = problems(&body);
    if !wrong.is_empty() {
        return Err(SesError::Invalid(wrong.join(" ")));
    }
    if body.name.chars().count() > 120 {
        return Err(SesError::Invalid("The template name is too long".into()));
    }
    Ok(body)
}

impl PlanService {
    pub(super) fn template_dto(
        &self,
        p: &Principal,
        id: NodeRef,
        rec: &TemplateRec,
    ) -> SesResult<TemplateDto> {
        Ok(TemplateDto {
            id,
            body: rec.body.clone(),
            starter: rec.starter.clone(),
            archived: rec.archived,
            // Counted from the plans, not stored: starting a job must not
            // change the template under someone editing it.
            used: self.plans_from(id)?.len() as u32,
            updated_at: rec.updated_at,
            revision: self.graph.version(&id)?,
            can_edit: can_edit_templates(p),
        })
    }

    /// The plans started from a template.
    pub(super) fn plans_from(&self, template: NodeRef) -> SesResult<BTreeSet<NodeRef>> {
        Ok(self
            .graph
            .edges_at(&template, Some(kinds::FROM_TEMPLATE))?
            .iter()
            .filter_map(|e| e.role("plan"))
            .collect())
    }

    fn require_editor(&self, p: &Principal) -> SesResult<()> {
        if can_edit_templates(p) {
            Ok(())
        } else {
            Err(SesError::Forbidden(
                "Only admins and engineers change templates".into(),
            ))
        }
    }

    /// Store the starter templates that are not stored yet, and bring
    /// stored starters nobody has touched up to the shipped version. Run at
    /// start-up; a starter someone edited, archived or renamed is left alone
    /// (its old department names still read as the new ones).
    pub fn seed_starters(&self) -> SesResult<usize> {
        let _lock = self.graph.command();
        let mut ops = Vec::new();
        for (key, body) in starters::all() {
            let stored = self
                .graph
                .find_tag(spaces::PLAN_TEMPLATE, Tag::text(store::tag::STARTER, key))?;
            if !stored.is_empty() {
                for id in stored {
                    let Some(mut rec) = TemplateRec::read(self.graph.as_ref(), id)? else {
                        continue;
                    };
                    // Untouched: seeded by the app (no author) and never saved
                    // since. Plans made from it keep their own copy.
                    let untouched = rec.created_by.is_none()
                        && rec.updated_at == rec.created_at
                        && !rec.archived;
                    if untouched && rec.body != body {
                        rec.body = body.clone();
                        ops.extend(store::template_ops(id, &rec)?);
                    }
                }
                continue;
            }
            let id = self.graph.alloc_node(spaces::PLAN_TEMPLATE)?;
            let now = now_ms();
            ops.extend(store::template_ops(
                id,
                &TemplateRec {
                    body,
                    starter: Some(key.to_string()),
                    archived: false,
                    used: 0,
                    created_by: None,
                    created_at: now,
                    updated_at: now,
                },
            )?);
        }
        let n = ops.len();
        if n > 0 {
            self.graph.apply(ops)?;
        }
        Ok(n)
    }

    /// Starters first (in their shipped order), then the rest by name.
    pub fn list_templates(&self, p: &Principal, archived: bool) -> SesResult<Vec<TemplateDto>> {
        let order: Vec<&str> = starters::all().iter().map(|(k, _)| *k).collect();
        let mut list: Vec<(NodeRef, TemplateRec)> = self
            .list_templates_raw()?
            .into_iter()
            .filter(|(_, r)| archived || !r.archived)
            .collect();
        list.sort_by_key(|(_, r)| {
            let rank = r
                .starter
                .as_deref()
                .and_then(|s| order.iter().position(|o| *o == s))
                .unwrap_or(order.len());
            (r.archived, rank, r.body.name.to_ascii_lowercase())
        });
        list.iter()
            .map(|(id, r)| self.template_dto(p, *id, r))
            .collect()
    }

    pub fn get_template(&self, p: &Principal, id: NodeRef) -> SesResult<TemplateDto> {
        let rec: TemplateRec = self.load(id, spaces::PLAN_TEMPLATE, "template")?;
        self.template_dto(p, id, &rec)
    }

    pub fn create_template(&self, p: &Principal, body: TemplateBody) -> SesResult<TemplateDto> {
        self.require_editor(p)?;
        let body = validated(body)?;
        let _lock = self.graph.command();
        self.store_new_template(p, body)
    }

    pub(super) fn store_new_template(
        &self,
        p: &Principal,
        body: TemplateBody,
    ) -> SesResult<TemplateDto> {
        let now = now_ms();
        let rec = TemplateRec {
            body,
            starter: None,
            archived: false,
            used: 0,
            created_by: Some(p.person),
            created_at: now,
            updated_at: now,
        };
        let id = self.graph.alloc_node(spaces::PLAN_TEMPLATE)?;
        let mut ops = store::template_ops(id, &rec)?;
        ops.push(Op::Link(store::edge(
            store::refs::TEMPLATE_BY,
            &[("template", id), ("person", p.person)],
        )));
        self.graph.apply(ops)?;
        self.template_dto(p, id, &rec)
    }

    fn list_templates_raw(&self) -> SesResult<Vec<(NodeRef, TemplateRec)>> {
        TemplateRec::list(&*self.graph)
    }

    pub fn update_template(
        &self,
        p: &Principal,
        id: NodeRef,
        body: TemplateBody,
    ) -> SesResult<TemplateDto> {
        self.update_template_at(p, id, body, ExpectVersion::default())
    }

    /// Refused with a conflict when someone saved after `expect`.
    pub fn update_template_at(
        &self,
        p: &Principal,
        id: NodeRef,
        body: TemplateBody,
        expect: ExpectVersion,
    ) -> SesResult<TemplateDto> {
        self.require_editor(p)?;
        let body = validated(body)?;
        let _lock = self.graph.command();
        let mut rec: TemplateRec = self.load(id, spaces::PLAN_TEMPLATE, "template")?;
        rec.body = body;
        rec.updated_at = now_ms();
        let mut ops: Vec<Op> = expect.op(id).into_iter().collect();
        ops.extend(store::template_ops(id, &rec)?);
        self.graph.apply(ops)?;
        self.template_dto(p, id, &rec)
    }

    /// A new, independent copy. Plans already started from the original are
    /// not affected by later edits to either one.
    pub fn duplicate_template(
        &self,
        p: &Principal,
        id: NodeRef,
        name: Option<String>,
    ) -> SesResult<TemplateDto> {
        self.require_editor(p)?;
        let _lock = self.graph.command();
        let rec: TemplateRec = self.load(id, spaces::PLAN_TEMPLATE, "template")?;
        let mut body = rec.body;
        body.name = match name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
            Some(n) => n,
            None => self.free_copy_name(&body.name)?,
        };
        let body = validated(body)?;
        self.store_new_template(p, body)
    }

    /// `Copy of X`, then `Copy of X (2)` ...
    fn free_copy_name(&self, name: &str) -> SesResult<String> {
        let taken: BTreeSet<String> = self
            .list_templates_raw()?
            .into_iter()
            .map(|(_, r)| r.body.name.to_ascii_lowercase())
            .collect();
        let base = format!("Copy of {name}");
        if !taken.contains(&base.to_ascii_lowercase()) {
            return Ok(base);
        }
        Ok((2..)
            .map(|n| format!("{base} ({n})"))
            .find(|c| !taken.contains(&c.to_ascii_lowercase()))
            .expect("some number is free"))
    }

    pub fn archive_template(
        &self,
        p: &Principal,
        id: NodeRef,
        archived: bool,
    ) -> SesResult<TemplateDto> {
        self.require_editor(p)?;
        let _lock = self.graph.command();
        let mut rec: TemplateRec = self.load(id, spaces::PLAN_TEMPLATE, "template")?;
        if rec.archived != archived {
            rec.archived = archived;
            rec.updated_at = now_ms();
            self.graph.apply(store::template_ops(id, &rec)?)?;
        }
        self.template_dto(p, id, &rec)
    }

    /// Delete a template. Plans keep their own copy, so nothing else changes.
    /// Starters are archived instead, or start-up would bring them back.
    pub fn delete_template(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        self.require_editor(p)?;
        let _lock = self.graph.command();
        let rec: TemplateRec = self.load(id, spaces::PLAN_TEMPLATE, "template")?;
        if rec.starter.is_some() {
            return Err(SesError::Conflict(
                "Starter templates can be archived but not deleted".into(),
            ));
        }
        let mut ops: Vec<Op> = self
            .graph
            .edges_at(&id, None)?
            .into_iter()
            .map(|e| Op::Unlink(e.id))
            .collect();
        ops.push(Op::Delete { node: id });
        self.graph.apply(ops)?;
        Ok(())
    }
}
