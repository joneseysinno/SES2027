use std::time::Instant;

use ses_ports::auth::{LoginResponse, TokenPair};
use ses_ports::{Endpoint, GraphExt, NewEdge, NodeRef, Op, SesError, SesResult, now_ms, spaces};
use subtle::ConstantTimeEq;

use super::password::{hash_secret, random_token, verify_password};
use super::people::{normalize_email, principal_of};
use super::{ACCESS_TTL, AccessEntry, Auth, Authed, SESSION_OF, SESSION_TTL_MS, SessionRecord};

impl Auth {
    pub fn login(&self, email: &str, password: &str) -> SesResult<LoginResponse> {
        let email = normalize_email(email);
        self.check_lockout(&email)?;

        let found = self
            .people
            .read()
            .iter()
            .find(|(_, p)| p.email == email)
            .map(|(id, p)| (*id, p.clone()));
        let hash = found
            .as_ref()
            .map(|(_, p)| p.password_hash.as_str())
            .unwrap_or(&self.dummy_hash);
        let ok = verify_password(hash, password);

        let person = match found {
            Some((id, record)) if ok && record.active => (id, record),
            _ => {
                self.record_failure(&email);
                return Err(SesError::Unauthorized(
                    "Incorrect email or password.".into(),
                ));
            }
        };
        self.attempts.lock().remove(&email);

        let _w = self.write.lock();
        let node = self.graph.alloc_node(spaces::SESSION)?;
        let secret = random_token(32);
        let now = now_ms();
        let record = SessionRecord {
            secret_hash: hash_secret(&secret),
            created_ms: now,
            expires_ms: now + SESSION_TTL_MS,
            revoked: false,
        };
        self.graph.apply(vec![
            Op::put_record(node, &record)?,
            Op::Link(NewEdge::new(
                SESSION_OF,
                vec![
                    Endpoint::new("session", node),
                    Endpoint::new("person", person.0),
                ],
            )),
        ])?;
        let tokens = self.issue(person.0, node, &secret);
        Ok(LoginResponse {
            tokens,
            principal: principal_of(person.0, &person.1),
        })
    }

    pub fn refresh(&self, token: &str) -> SesResult<TokenPair> {
        let invalid = || SesError::Unauthorized("Please sign in again.".into());
        let (session_text, secret) = token.rsplit_once('.').ok_or_else(invalid)?;
        let session: NodeRef = session_text.parse().map_err(|_| invalid())?;
        if session.space != spaces::SESSION.id {
            return Err(invalid());
        }

        let _w = self.write.lock();
        let mut record: SessionRecord = self.graph.get_record(&session)?.ok_or_else(invalid)?;
        if record.revoked || record.expires_ms <= now_ms() {
            return Err(invalid());
        }
        let person = self
            .graph
            .follow(&session, SESSION_OF, "person")?
            .ok_or_else(invalid)?;
        let active = self
            .people
            .read()
            .get(&person)
            .map(|p| p.active)
            .unwrap_or(false);
        if !active {
            return Err(invalid());
        }
        let presented = hash_secret(secret);
        if !bool::from(presented.as_bytes().ct_eq(record.secret_hash.as_bytes())) {
            // A rotated-out secret was replayed: assume it leaked.
            record.revoked = true;
            self.graph.apply(vec![Op::put_record(session, &record)?])?;
            self.drop_access_for_sessions(&[session]);
            tracing::warn!(%session, "stale refresh token presented; session revoked");
            return Err(invalid());
        }

        let fresh = random_token(32);
        record.secret_hash = hash_secret(&fresh);
        record.expires_ms = now_ms() + SESSION_TTL_MS;
        self.graph.apply(vec![Op::put_record(session, &record)?])?;
        Ok(self.issue(person, session, &fresh))
    }

    pub fn logout(&self, session: NodeRef) -> SesResult<()> {
        let _w = self.write.lock();
        if session.space == spaces::SESSION.id
            && let Some(mut record) = self.graph.get_record::<SessionRecord>(&session)?
        {
            record.revoked = true;
            self.graph.apply(vec![Op::put_record(session, &record)?])?;
        }
        self.drop_access_for_sessions(&[session]);
        Ok(())
    }

    /// Resolve a bearer token. Roles come from the live directory, so a role
    /// change or deactivation applies to the very next request.
    pub fn authenticate(&self, token: &str) -> Option<Authed> {
        let key = hash_secret(token);
        let (person, session) = {
            let mut access = self.access.lock();
            let entry = access.get(&key)?;
            if entry.expires <= Instant::now() {
                access.remove(&key);
                return None;
            }
            (entry.person, entry.session)
        };
        let people = self.people.read();
        let record = people.get(&person).filter(|p| p.active)?;
        Some(Authed {
            principal: principal_of(person, record),
            session,
        })
    }

    pub(super) fn issue(&self, person: NodeRef, session: NodeRef, secret: &str) -> TokenPair {
        let access_token = random_token(32);
        let now = Instant::now();
        let mut access = self.access.lock();
        access.retain(|_, e| e.expires > now);
        access.insert(
            hash_secret(&access_token),
            AccessEntry {
                person,
                session,
                expires: now + ACCESS_TTL,
            },
        );
        TokenPair {
            access: access_token,
            refresh: format!("{session}.{secret}"),
            access_expires_in_secs: ACCESS_TTL.as_secs(),
        }
    }

    pub(super) fn drop_access_for_sessions(&self, sessions: &[NodeRef]) {
        self.access
            .lock()
            .retain(|_, e| !sessions.contains(&e.session));
    }

    /// Caller holds the write lock.
    pub(super) fn revoke_sessions(
        &self,
        person: NodeRef,
        except: Option<NodeRef>,
    ) -> SesResult<()> {
        let mut ops = Vec::new();
        let mut revoked = Vec::new();
        // A person's sessions are the ones linked to them.
        for edge in self.graph.edges_at(&person, Some(SESSION_OF))? {
            let Some(node) = edge.role("session") else {
                continue;
            };
            if Some(node) == except {
                continue;
            }
            if let Some(mut record) = self.graph.get_record::<SessionRecord>(&node)?
                && !record.revoked
            {
                record.revoked = true;
                ops.push(Op::put_record(node, &record)?);
                revoked.push(node);
            }
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        self.drop_access_for_sessions(&revoked);
        Ok(())
    }

    pub(super) fn purge_dead_sessions(&self) -> SesResult<()> {
        let now = now_ms();
        let mut dead: Vec<Op> = Vec::new();
        for (node, s) in self.graph.list_records::<SessionRecord>(spaces::SESSION)? {
            if s.revoked || s.expires_ms <= now {
                for edge in self.graph.edges_at(&node, Some(SESSION_OF))? {
                    dead.push(Op::Unlink(edge.id));
                }
                dead.push(Op::Delete { node });
            }
        }
        if !dead.is_empty() {
            tracing::info!(count = dead.len(), "removing expired sessions");
            self.graph.apply(dead)?;
        }
        Ok(())
    }
}
