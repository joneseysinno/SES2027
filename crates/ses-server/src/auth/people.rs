use ses_ports::auth::{NewPerson, PersonDto, UpdatePerson};
use ses_ports::{NodeRef, Op, Principal, Role, SesError, SesResult, now_ms, spaces};

use super::password::{check_password, clean_email, clean_name, clean_roles, hash_password};
use super::{Auth, PersonRecord};

impl Auth {
    /// A person as they are now, for work done on their behalf; `None` once
    /// they are switched off.
    pub fn principal(&self, person: NodeRef) -> Option<Principal> {
        self.people.read().get(&person).filter(|p| p.active).map(|p| principal_of(person, p))
    }

    pub fn list_people(&self, actor: &Principal) -> Vec<PersonDto> {
        let mut out: Vec<PersonDto> = self
            .people
            .read()
            .iter()
            .filter(|(_, p)| p.active || actor.is_admin())
            .map(|(id, p)| dto_of(*id, p))
            .collect();
        out.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.id.cmp(&b.id))
        });
        out
    }

    pub fn create_person(&self, new: NewPerson) -> SesResult<PersonDto> {
        let name = clean_name(&new.name)?;
        let email = clean_email(&new.email)?;
        check_password(&new.password)?;
        let roles = clean_roles(new.roles)?;
        let password_hash = hash_password(&new.password)?;

        let _w = self.write.lock();
        if self.people.read().values().any(|p| p.email == email) {
            return Err(SesError::Conflict(
                "Someone already uses that email.".into(),
            ));
        }
        let node = self.graph.alloc_node(spaces::PERSON)?;
        let record = PersonRecord {
            name,
            email,
            password_hash,
            roles,
            active: true,
            created_ms: now_ms(),
        };
        self.graph.apply(vec![Op::put_record(node, &record)?])?;
        let dto = dto_of(node, &record);
        self.people.write().insert(node, record);
        Ok(dto)
    }

    pub fn update_person(&self, id: NodeRef, update: UpdatePerson) -> SesResult<PersonDto> {
        let _w = self.write.lock();
        let mut record = self
            .people
            .read()
            .get(&id)
            .cloned()
            .ok_or_else(|| SesError::NotFound("That person does not exist.".into()))?;
        let was_active = record.active;
        if let Some(name) = update.name {
            record.name = clean_name(&name)?;
        }
        if let Some(roles) = update.roles {
            record.roles = clean_roles(roles)?;
        }
        if let Some(active) = update.active {
            record.active = active;
        }

        // Never leave the system without an administrator who can sign in.
        let others = self
            .people
            .read()
            .iter()
            .any(|(other, p)| *other != id && p.active && p.roles.contains(&Role::Admin));
        if !others && !(record.active && record.roles.contains(&Role::Admin)) {
            return Err(SesError::Conflict(
                "At least one active administrator is required.".into(),
            ));
        }

        self.graph.apply(vec![Op::put_record(id, &record)?])?;
        let dto = dto_of(id, &record);
        self.people.write().insert(id, record.clone());
        if was_active && !record.active {
            self.revoke_sessions(id, None)?;
        }
        Ok(dto)
    }
}

impl ses_ports::PersonDirectory for Auth {
    fn display_name(&self, person: &NodeRef) -> Option<String> {
        self.people.read().get(person).map(|p| p.name.clone())
    }
}

pub(super) fn principal_of(id: NodeRef, p: &PersonRecord) -> Principal {
    Principal {
        person: id,
        name: p.name.clone(),
        email: p.email.clone(),
        roles: p.roles.clone(),
    }
}

pub(super) fn dto_of(id: NodeRef, p: &PersonRecord) -> PersonDto {
    PersonDto {
        id,
        name: p.name.clone(),
        email: p.email.clone(),
        roles: p.roles.clone(),
        active: p.active,
    }
}

pub fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}
