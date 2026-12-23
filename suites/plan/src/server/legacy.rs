//! Planning records as they were stored before ADR 0036 (one JSON document
//! per template and per plan), kept only so `ses-server migrate` can convert
//! them. The old shapes are the serde form of [`TemplateRec`] and
//! [`PlanRec`]. A plan's cards become their own nodes; the task a card is
//! for, the tasks it waits for and a template's author become
//! relationships. Delete this module once every database has migrated.

use ses_ports::migrate::{Converted, Converter, DerivedNode};
use ses_ports::{NodeRef, Record, spaces};

use super::service::{ItemRec, PlanRec, TemplateRec};
use super::store::{ItemNode, PlanNode, TemplateNode, depends, edge, item_node, refs};

pub fn converters() -> Vec<Converter> {
    vec![
        Converter { space: spaces::PLAN_TEMPLATE, convert: template },
        Converter { space: spaces::PLAN, convert: plan },
    ]
}

fn parse<J: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<J, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

fn template(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    let old: TemplateRec = parse(bytes)?;
    let out = Converter::check::<TemplateRec, TemplateNode>(
        bytes,
        |j| TemplateNode::of(&j),
        |b| TemplateRec {
            body: b.body.clone(),
            starter: b.starter.clone(),
            archived: b.archived,
            used: b.used,
            created_by: old.created_by,
            created_at: b.created_at,
            updated_at: b.updated_at,
            version: 1,
            required: 0,
            owner: old.owner,
        },
    )?;
    Ok(match old.created_by {
        Some(person) => {
            out.with_link(edge(refs::TEMPLATE_BY, &[("template", node), ("person", person)]))
        }
        None => out,
    })
}

fn plan(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    // `project` is already the `plan.of` edge.
    let old: PlanRec = parse(bytes)?;
    let mut nodes = Vec::new();
    let mut links = Vec::new();
    let mut back_items: Vec<ItemRec> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (pos, item) in old.items.iter().enumerate() {
        let task = item.task.ok_or("a plan card names no task")?;
        if !seen.insert(task) {
            return Err(format!("task {task} is on the plan twice"));
        }
        let body = ItemNode::of(pos as u32, item);
        let payload = ses_ports::cbor::encode(&body).map_err(|e| e.to_string())?;
        let decoded: ItemNode = ses_ports::cbor::decode(&payload).map_err(|e| e.to_string())?;
        let id = item_node(node, task);
        nodes.push(DerivedNode { node: id, payload, tags: decoded.tags() });
        links.push(edge(refs::ITEM, &[("item", id), ("plan", node), ("task", task)]));
        let mut on = Vec::new();
        for d in &item.depends_on {
            if !on.contains(d) {
                links.push(depends(id, *d, on.len()));
                on.push(*d);
            }
        }
        if on.len() != item.depends_on.len() {
            return Err(format!("card for {task} lists a dependency twice"));
        }
        back_items.push(decoded.view(task, on));
    }
    let mut out = Converter::check::<PlanRec, PlanNode>(
        bytes,
        |j| PlanNode::of(&j),
        |b| PlanRec {
            project: old.project,
            templates: b.templates.clone(),
            start: b.start.clone(),
            phases: b.phases.clone(),
            items: back_items.clone(),
            runs: Vec::new(),
            leads: Vec::new(),
            updated_at: b.updated_at,
        },
    )?;
    out.nodes = nodes;
    out.links = links;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_cards_become_nodes_and_links() {
        let p = NodeRef::new(spaces::PLAN.id, 7);
        let t1 = NodeRef::new(spaces::TASK.id, 1);
        let t2 = NodeRef::new(spaces::TASK.id, 2);
        let json = serde_json::json!({
            "project": NodeRef::new(spaces::PROJECT.id, 3),
            "templates": ["House"], "start": "2027-01-04",
            "phases": [{ "key": "d", "name": "Design" }],
            "items": [
                { "task": t1, "phase": "d", "department": "Engineering", "hours": 4,
                  "checklist": [{ "key": "a", "text": "Loads", "done": true }] },
                { "task": t2, "phase": "d", "department": "Drafting", "stage": "doing",
                  "depends_on": [t1], "billable": false }
            ],
            "updated_at": 9
        });
        let out = plan(p, json.to_string().as_bytes()).unwrap();
        assert_eq!(out.nodes.len(), 2);
        assert_eq!(out.nodes[0].node, item_node(p, t1));
        // two plan.item + one plan.depends
        assert_eq!(out.links.len(), 3);
    }

    #[test]
    fn template_without_author_converts() {
        let json = serde_json::json!({ "name": "House", "starter": "house", "used": 2 });
        let out = template(NodeRef::new(spaces::PLAN_TEMPLATE.id, 1), json.to_string().as_bytes()).unwrap();
        assert!(out.links.is_empty());
        assert_eq!(out.tags.len(), 2);
    }
}
