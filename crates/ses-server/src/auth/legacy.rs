//! People and sessions as they were stored before ADR 0036 (JSON), kept
//! only so `ses-server migrate` can convert them. Delete this module once
//! every database has migrated.

use serde::{Deserialize, Serialize};
use ses_ports::migrate::{Converted, Converter};
use ses_ports::{Endpoint, NewEdge, NodeRef, Role, spaces};

use super::{PersonRecord, SESSION_OF, SessionRecord};

#[derive(Serialize, Deserialize)]
struct PersonJson {
    name: String,
    email: String,
    password_hash: String,
    roles: Vec<Role>,
    active: bool,
    created_ms: i64,
}

#[derive(Serialize, Deserialize)]
struct SessionJson {
    person: NodeRef,
    secret_hash: String,
    created_ms: i64,
    expires_ms: i64,
    revoked: bool,
}

pub(super) fn converters() -> Vec<Converter> {
    vec![
        Converter {
            space: spaces::PERSON,
            convert: person,
        },
        Converter {
            space: spaces::SESSION,
            convert: session,
        },
    ]
}

fn person(_: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    Converter::check::<PersonJson, PersonRecord>(
        bytes,
        |j| PersonRecord {
            name: j.name,
            email: j.email,
            password_hash: j.password_hash,
            roles: j.roles,
            active: j.active,
            created_ms: j.created_ms,
        },
        |r| PersonJson {
            name: r.name.clone(),
            email: r.email.clone(),
            password_hash: r.password_hash.clone(),
            roles: r.roles.clone(),
            active: r.active,
            created_ms: r.created_ms,
        },
    )
}

fn session(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    let old: SessionJson = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let person = old.person;
    // The person moves from a field to the `session.of` edge; `back` puts it
    // back from there so the check covers it too.
    Ok(Converter::check::<SessionJson, SessionRecord>(
        bytes,
        |j| SessionRecord {
            secret_hash: j.secret_hash,
            created_ms: j.created_ms,
            expires_ms: j.expires_ms,
            revoked: j.revoked,
        },
        |r| SessionJson {
            person,
            secret_hash: r.secret_hash.clone(),
            created_ms: r.created_ms,
            expires_ms: r.expires_ms,
            revoked: r.revoked,
        },
    )?
    .with_link(NewEdge::new(
        SESSION_OF,
        vec![
            Endpoint::new("session", node),
            Endpoint::new("person", person),
        ],
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_converts_without_loss_and_gets_tags() {
        let json = br#"{"name":"Pat","email":"pat@x.co","password_hash":"$argon2id$x","roles":["admin","engineer"],"active":true,"created_ms":5}"#;
        let out = person(NodeRef::new(1, 1), json).unwrap();
        let rec: PersonRecord = ses_ports::cbor::decode(&out.payload).unwrap();
        assert_eq!(rec.roles, vec![Role::Admin, Role::Engineer]);
        assert!(out.payload.len() < json.len());
        assert_eq!(out.tags.len(), 2);
    }

    #[test]
    fn a_session_moves_its_person_onto_an_edge() {
        let p = NodeRef::new(1, 7);
        let json = format!(
            r#"{{"person":"{p}","secret_hash":"h","created_ms":1,"expires_ms":2,"revoked":false}}"#
        );
        let s = NodeRef::new(2, 9);
        let out = session(s, json.as_bytes()).unwrap();
        assert_eq!(out.links.len(), 1);
        assert_eq!(out.links[0].kind, SESSION_OF);
        assert_eq!(out.links[0].endpoints[1].node, p);
        let raw = String::from_utf8_lossy(&out.payload);
        assert!(!raw.contains("person"));
    }
}
