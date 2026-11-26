use ses_ports::{NodeRef, Principal, SesError, SesResult};

use crate::kinds;

use super::service::ProjectService;

#[derive(Clone, Copy)]
pub(super) struct Access {
    pub(super) admin: bool,
    pub(super) member: bool,
    pub(super) manager: bool,
    pub(super) all_seer: bool,
}

impl Access {
    pub(super) fn can_read(&self) -> bool {
        self.admin || self.member || self.all_seer
    }
    pub(super) fn can_work(&self) -> bool {
        self.admin || self.member
    }
    pub(super) fn can_manage(&self) -> bool {
        self.admin || self.manager
    }
}

impl ProjectService {
    pub(super) fn access(&self, p: &Principal, project: NodeRef) -> SesResult<Access> {
        let membership = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .into_iter()
            .find(|e| e.role("person") == Some(p.person));
        Ok(Access {
            admin: p.is_admin(),
            member: membership.is_some(),
            manager: membership
                .as_ref()
                .is_some_and(|e| e.attr("manager") == Some("true")),
            all_seer: p.sees_all_projects(),
        })
    }

    pub(super) fn read_access(&self, p: &Principal, project: NodeRef) -> SesResult<Access> {
        let a = self.access(p, project)?;
        if a.can_read() {
            Ok(a)
        } else {
            Err(SesError::Forbidden("You are not on this project".into()))
        }
    }

    pub(super) fn work_access(&self, p: &Principal, project: NodeRef) -> SesResult<Access> {
        let a = self.access(p, project)?;
        if a.can_work() {
            Ok(a)
        } else {
            Err(SesError::Forbidden(
                "Only members of this project can do that".into(),
            ))
        }
    }

    pub(super) fn manage_access(&self, p: &Principal, project: NodeRef) -> SesResult<Access> {
        let a = self.access(p, project)?;
        if a.can_manage() {
            Ok(a)
        } else {
            Err(SesError::Forbidden(
                "Only a project manager can do that".into(),
            ))
        }
    }
}
