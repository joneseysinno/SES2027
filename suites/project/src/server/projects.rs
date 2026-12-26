use super::store::{Stored, refs};
use std::collections::BTreeSet;

use ses_ports::{
    Edge, Endpoint, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces,
};

use crate::dto::*;
use crate::kinds;

use super::service::{ClientRec, ProjectRec, ProjectService, TaskRec, clean, link};

impl ProjectService {
    pub(super) fn project_dto(&self, id: NodeRef, rec: &ProjectRec) -> SesResult<ProjectDto> {
        let client_name = ClientRec::read(self.graph.as_ref(), rec.client)?
            .map(|c| c.info.name)
            .unwrap_or_else(|| "(unknown client)".into());
        Ok(ProjectDto {
            id,
            code: rec.code.clone(),
            name: rec.name.clone(),
            description: rec.description.clone(),
            status: rec.status,
            client: rec.client,
            client_name,
            site: rec.site.clone(),
        })
    }

    pub fn list_projects(&self, p: &Principal) -> SesResult<Vec<ProjectDto>> {
        let mut recs: Vec<(NodeRef, ProjectRec)> = Vec::new();
        if p.sees_all_projects() {
            recs = ProjectRec::list(self.graph.as_ref())?;
        } else {
            let mut seen = BTreeSet::new();
            for edge in self.graph.edges_at(&p.person, Some(kinds::MEMBER))? {
                if let Some(project) = edge.role("project") {
                    if seen.insert(project) {
                        if let Some(rec) = ProjectRec::read(self.graph.as_ref(), project)? {
                            recs.push((project, rec));
                        }
                    }
                }
            }
        }
        recs.sort_by(|a, b| a.1.code.cmp(&b.1.code));
        recs.iter()
            .map(|(id, r)| self.project_dto(*id, r))
            .collect()
    }

    pub fn create_project(&self, p: &Principal, new: NewProject) -> SesResult<ProjectDto> {
        if !p.can_create_projects() {
            return Err(SesError::Forbidden("You cannot start projects".into()));
        }
        let code = clean("Project code", &new.code, 40)?;
        let name = clean("Project name", &new.name, 200)?;
        let _lock = self.graph.command();
        let mut client: ClientRec = self.load(new.client, spaces::CLIENT, "client")?;
        let taken = self
            .graph
            .find_tag(spaces::PROJECT, ses_ports::Tag::text(super::store::tag::CODE, &code))?
            .into_iter()
            .filter_map(|id| ProjectRec::read(self.graph.as_ref(), id).ok().flatten())
            .any(|r| r.code.eq_ignore_ascii_case(&code));
        if taken {
            return Err(SesError::Conflict(format!(
                "Project code {code} is already used"
            )));
        }
        let site = ProjectSite {
            category: new.site.category.trim().to_string(),
            address: new.site.address.trim().to_string(),
            city: new.site.city.trim().to_string(),
            state: new.site.state.trim().to_string(),
        };
        let rec = ProjectRec {
            code,
            name,
            description: new.description.trim().to_string(),
            status: ProjectStatus::Active,
            client: new.client,
            created_at: now_ms(),
            site,
        };
        // A contact without a client code takes the one this project was
        // numbered from (`HARC101` -> `HARC`), so its next project is offered
        // `HARC102`.
        let mut remember = Vec::new();
        if client.info.code.is_empty() {
            let prefix: String = rec
                .code
                .chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .collect();
            let rest = &rec.code[prefix.len()..];
            if !prefix.is_empty() && !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                client.info.code = crate::contacts::tidy_code(&prefix);
                client.updated_at = now_ms();
                remember.push(client.body_op(new.client)?);
            }
        }
        let id = self.graph.alloc_node(spaces::PROJECT)?;
        let mut ops = vec![
            rec.body_op(id)?,
            Op::Link(
                NewEdge::new(
                    kinds::MEMBER,
                    vec![
                        Endpoint::new("person", p.person),
                        Endpoint::new("project", id),
                    ],
                )
                .attr("manager", "true"),
            ),
            link(kinds::CLIENT, "project", id, "client", new.client),
            link(refs::CREATED_BY, "project", id, "person", p.person),
        ];
        ops.extend(remember);
        ops.extend(ses_ports::office::start_ops(self.graph.as_ref(), id)?);
        self.graph.apply(ops)?;
        self.note(
            id,
            p.person,
            &format!("started project {} {}", rec.code, rec.name),
        );
        self.project_dto(id, &rec)
    }

    pub fn project_detail(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectDetail> {
        let access = self.read_access(p, project)?;
        let rec: ProjectRec = self.load(project, spaces::PROJECT, "project")?;
        let members = self.members_of(project)?;
        let mut tasks = Vec::new();
        for node in self.task_nodes(project)? {
            if let Some(t) = TaskRec::read(self.graph.as_ref(), node)? {
                tasks.push(self.task_dto(node, &t)?);
            }
        }
        tasks.sort_by(|a, b| {
            (a.status == TaskStatus::Done, &a.name).cmp(&(b.status == TaskStatus::Done, &b.name))
        });
        Ok(ProjectDetail {
            project: self.project_dto(project, &rec)?,
            members,
            tasks,
            can_manage: access.can_manage(),
            can_work: access.can_work(),
        })
    }

    pub(super) fn members_of(&self, project: NodeRef) -> SesResult<Vec<MemberDto>> {
        let mut members: Vec<MemberDto> = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .iter()
            .filter_map(|e| {
                e.role("person").map(|person| MemberDto {
                    person,
                    manager: e.attr("manager") == Some("true"),
                })
            })
            .collect();
        members.sort_by_key(|m| (!m.manager, m.person));
        Ok(members)
    }

    pub fn set_project_status(
        &self,
        p: &Principal,
        project: NodeRef,
        status: ProjectStatus,
    ) -> SesResult<ProjectDto> {
        let _lock = self.graph.command();
        self.manage_access(p, project)?;
        let mut rec: ProjectRec = self.load(project, spaces::PROJECT, "project")?;
        if rec.status != status {
            rec.status = status;
            self.graph.apply(vec![rec.body_op(project)?])?;
            let what = match status {
                ProjectStatus::Active => "reopened the project",
                ProjectStatus::Closed => "closed the project",
            };
            self.note(project, p.person, what);
        }
        self.project_dto(project, &rec)
    }

    pub fn add_member(
        &self,
        p: &Principal,
        project: NodeRef,
        new: NewMember,
    ) -> SesResult<Vec<MemberDto>> {
        let _lock = self.graph.command();
        self.manage_access(p, project)?;
        self.load::<ProjectRec>(project, spaces::PROJECT, "project")?;
        if new.person.space != spaces::PERSON.id || self.graph.get(&new.person)?.is_none() {
            return Err(SesError::NotFound("That person does not exist".into()));
        }
        let existing = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .into_iter()
            .find(|e| e.role("person") == Some(new.person));
        let manager = if new.manager { "true" } else { "false" };
        match existing {
            Some(mut edge) => {
                edge.attrs.insert("manager".into(), manager.into());
                self.guard_last_manager(project, &edge, new.manager)?;
                self.graph.apply(vec![Op::UpdateEdge(edge)])?;
            }
            None => {
                self.graph.apply(vec![Op::Link(
                    NewEdge::new(
                        kinds::MEMBER,
                        vec![
                            Endpoint::new("person", new.person),
                            Endpoint::new("project", project),
                        ],
                    )
                    .attr("manager", manager),
                )])?;
                self.note(project, p.person, "added a team member");
            }
        }
        self.members_of(project)
    }

    /// A project must keep at least one manager.
    fn guard_last_manager(
        &self,
        project: NodeRef,
        edge: &Edge,
        still_manager: bool,
    ) -> SesResult<()> {
        if still_manager {
            return Ok(());
        }
        let others = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .iter()
            .filter(|e| e.id != edge.id && e.attr("manager") == Some("true"))
            .count();
        if others == 0 {
            return Err(SesError::Conflict(
                "A project needs at least one manager".into(),
            ));
        }
        Ok(())
    }

    pub fn remove_member(
        &self,
        p: &Principal,
        project: NodeRef,
        person: NodeRef,
    ) -> SesResult<Vec<MemberDto>> {
        let _lock = self.graph.command();
        self.manage_access(p, project)?;
        let edge = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .into_iter()
            .find(|e| e.role("person") == Some(person))
            .ok_or_else(|| SesError::NotFound("That person is not on the project".into()))?;
        self.guard_last_manager(project, &edge, false)?;
        self.graph.apply(vec![Op::Unlink(edge.id)])?;
        self.note(project, p.person, "removed a team member");
        self.members_of(project)
    }
}
