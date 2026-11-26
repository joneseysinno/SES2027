use ses_ports::{GraphExt, Op, Principal, SesError, SesResult, now_ms, spaces};

use crate::dto::*;

use super::service::{ClientRec, ProjectService, clean};

impl ProjectService {
    pub fn list_clients(&self, _p: &Principal) -> SesResult<Vec<ClientDto>> {
        let mut out: Vec<ClientDto> = self
            .graph
            .list_json::<ClientRec>(spaces::CLIENT)?
            .into_iter()
            .map(|(id, c)| ClientDto {
                id,
                name: c.name,
                email: c.email,
                notes: c.notes,
            })
            .collect();
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(out)
    }

    pub fn create_client(&self, p: &Principal, new: NewClient) -> SesResult<ClientDto> {
        if !(p.can_create_projects() || p.can_view_billing()) {
            return Err(SesError::Forbidden("You cannot add clients".into()));
        }
        let name = clean("Client name", &new.name, 200)?;
        let _lock = self.graph.command();
        let exists = self
            .graph
            .list_json::<ClientRec>(spaces::CLIENT)?
            .iter()
            .any(|(_, c)| c.name.eq_ignore_ascii_case(&name));
        if exists {
            return Err(SesError::Conflict(
                "A client with that name already exists".into(),
            ));
        }
        let rec = ClientRec {
            name: name.clone(),
            email: new.email.trim().to_string(),
            notes: new.notes.trim().to_string(),
            created_at: now_ms(),
        };
        let id = self.graph.alloc_node(spaces::CLIENT)?;
        self.graph.apply(vec![Op::put_json(id, &rec)?])?;
        Ok(ClientDto {
            id,
            name,
            email: rec.email,
            notes: rec.notes,
        })
    }
}
