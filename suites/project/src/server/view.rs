//! A project and its client, told beside the pages of the project (ADR 0228),
//! and its tasks' link to it. The tasks themselves are the plan's to describe.

use ses_ports::describe::{GraphPart, GraphSource, LinkDecl, NodeInfo, Tone};
use ses_ports::{NodeRef, Principal, SesResult};

use super::ProjectService;
use crate::dto::{ProjectStatus, TaskStatus};
use crate::kinds;

const SUITE: &str = "projects";
/// Contacts have pages of their own, outside any project.
const CONTACTS: &str = "contacts";

impl GraphSource for ProjectService {
    fn suite(&self) -> &'static str {
        SUITE
    }

    fn link_kinds(&self) -> Vec<LinkDecl> {
        vec![
            LinkDecl::new(kinds::CLIENT, SUITE, "Is for", "project", "client"),
            LinkDecl::new(kinds::TASK, SUITE, "Is work on", "task", "project"),
        ]
    }

    fn part(&self, p: &Principal, project: NodeRef) -> SesResult<GraphPart> {
        let detail = self.project_detail(p, project)?;
        let it = &detail.project;
        let open = detail.tasks.iter().filter(|t| t.status != TaskStatus::Done).count();
        let tone = if it.status == ProjectStatus::Active { Tone::Good } else { Tone::Neutral };
        let mut info = NodeInfo { subtitle: it.client_name.clone(), ..NodeInfo::new(format!("{} {}", it.code, it.name), SUITE) }
            .badge(it.status.label(), tone)
            .opens_at(format!("/projects/{project}"));
        for (label, value) in [
            ("Type", it.site.category.clone()),
            ("Place", it.site.one_line()),
            ("About", it.description.clone()),
            ("Team", detail.members.len().to_string()),
            ("Open tasks", open.to_string()),
        ] {
            if !value.trim().is_empty() {
                info = info.fact(label, value);
            }
        }
        let mut part = GraphPart::default();
        part.nodes.insert(project, info);
        let client = self.get_client(p, it.client)?;
        let mut told = NodeInfo { subtitle: client.info.role.label().into(), ..NodeInfo::new(client.info.name.clone(), CONTACTS) }
            .opens_at(format!("/contacts/{}", client.id));
        for (label, value) in [("Person", &client.info.contact_person), ("Phone", &client.info.phone), ("Email", &client.info.email)] {
            if !value.trim().is_empty() {
                told = told.fact(label, value.clone());
            }
        }
        part.nodes.insert(client.id, told);
        for kind in [kinds::CLIENT, kinds::TASK] {
            part.links.extend(self.graph.edges_at(&project, Some(kind))?);
        }
        Ok(part)
    }
}
