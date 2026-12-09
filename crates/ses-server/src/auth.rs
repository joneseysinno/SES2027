//! People, sessions, and sign-in.
//!
//! People and sessions are nodes in the graph (spaces `person` and `session`),
//! stored as CBOR records; a session belongs to its person by a `session.of`
//! edge. Passwords are Argon2id hashes in the person record. A sign-in gives the
//! client a short-lived access token (held only in server memory) and a
//! long-lived refresh token (`"<session ref>.<secret>"`). Only a hash of the
//! secret is stored. Every refresh rotates the secret, and presenting a stale
//! secret revokes the whole session because that means the token was copied.

mod legacy;
mod lockout;
mod password;
mod people;
mod prefs;
mod session;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use ses_ports::auth::{LoginResponse, NewPerson};
use ses_ports::{Graph, GraphExt, NodeRef, Principal, Role, SesResult, spaces};

use password::{hash_password, random_token};
use people::principal_of;

pub use password::MIN_PASSWORD_LEN;
pub use people::normalize_email;

pub const ACCESS_TTL: Duration = Duration::from_secs(15 * 60);
pub const SESSION_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const MAX_FAILURES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);

/// A person (space `person`), stored as numbered-field CBOR. Field numbers
/// are forever.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub struct PersonRecord {
    #[n(0)]
    pub name: String,
    #[n(1)]
    pub email: String,
    #[n(2)]
    pub password_hash: String,
    #[n(3)]
    pub roles: Vec<Role>,
    #[n(4)]
    pub active: bool,
    #[n(5)]
    pub created_ms: i64,
}

/// Tag keys on person nodes.
pub const TAG_EMAIL: u32 = ses_ports::Tag::FIRST_KEY;
pub const TAG_ACTIVE: u32 = ses_ports::Tag::FIRST_KEY + 1;

impl ses_ports::Record for PersonRecord {
    fn tags(&self) -> Vec<ses_ports::Tag> {
        vec![
            ses_ports::Tag::text(TAG_EMAIL, &self.email),
            ses_ports::Tag::flag(TAG_ACTIVE, self.active),
        ]
    }
}

/// A sign-in session (space `session`). Whose it is is the `session.of`
/// edge (`session` → `person`), not a field.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct SessionRecord {
    #[n(0)]
    pub(super) secret_hash: String,
    #[n(1)]
    pub(super) created_ms: i64,
    #[n(2)]
    pub(super) expires_ms: i64,
    #[n(3)]
    pub(super) revoked: bool,
}

impl ses_ports::Record for SessionRecord {}

/// Edge kind tying a session to its person.
pub const SESSION_OF: &str = "session.of";

/// How people and sessions stored as JSON are converted (ADR 0036).
pub fn converters() -> Vec<ses_ports::migrate::Converter> {
    legacy::converters()
}

pub(super) struct AccessEntry {
    pub(super) person: NodeRef,
    pub(super) session: NodeRef,
    pub(super) expires: Instant,
}

#[derive(Default)]
pub(super) struct Attempts {
    pub(super) failures: u32,
    pub(super) locked_until: Option<Instant>,
}

/// Who a request is from, as the auth layer resolved it.
#[derive(Debug, Clone)]
pub struct Authed {
    pub principal: Principal,
    pub session: NodeRef,
}

pub struct Bootstrap {
    pub email: String,
    /// Set only when the password was generated here and must be shown once.
    pub generated_password: Option<String>,
}

pub struct Auth {
    pub(super) graph: Arc<dyn Graph>,
    pub(super) people: RwLock<HashMap<NodeRef, PersonRecord>>,
    pub(super) access: Mutex<HashMap<String, AccessEntry>>,
    pub(super) attempts: Mutex<HashMap<String, Attempts>>,
    /// Serializes every write to people and sessions.
    pub(super) write: Mutex<()>,
    pub(super) dummy_hash: String,
    /// Development only: admit every request as the first administrator.
    pub(super) dev_bypass: bool,
    /// Where saves of a person's prefs are announced.
    pub(super) changes: Arc<dyn ses_ports::ChangeLog>,
}

impl Auth {
    pub fn new(graph: Arc<dyn Graph>) -> SesResult<Self> {
        let loaded = graph.list_records::<PersonRecord>(spaces::PERSON)?;
        let people = loaded.into_iter().collect::<HashMap<_, _>>();
        let auth = Self {
            graph,
            people: RwLock::new(people),
            access: Mutex::new(HashMap::new()),
            attempts: Mutex::new(HashMap::new()),
            write: Mutex::new(()),
            // Verified against when an email is unknown, so the response time
            // does not reveal whether an account exists.
            dummy_hash: hash_password(&random_token(16))?,
            dev_bypass: false,
            changes: Arc::new(ses_ports::changes::NoChanges),
        };
        auth.purge_dead_sessions()?;
        Ok(auth)
    }

    /// Create the first administrator when the directory is empty.
    pub fn ensure_admin(
        &self,
        email: &str,
        password: Option<String>,
    ) -> SesResult<Option<Bootstrap>> {
        if !self.people.read().is_empty() {
            return Ok(None);
        }
        let generated = password.is_none().then(|| random_token(15));
        let password = password.or_else(|| generated.clone()).unwrap_or_default();
        self.create_person(NewPerson {
            name: "Administrator".into(),
            email: email.into(),
            password,
            roles: vec![Role::Admin],
        })?;
        Ok(Some(Bootstrap {
            email: normalize_email(email),
            generated_password: generated,
        }))
    }

    /// Announce prefs saves on the change feed.
    pub fn with_changes(mut self, changes: Arc<dyn ses_ports::ChangeLog>) -> Self {
        self.changes = changes;
        self
    }

    /// Turn the development bypass on or off. See `SES_AUTH_DISABLED`.
    pub fn with_dev_bypass(mut self, on: bool) -> Self {
        self.dev_bypass = on;
        self
    }

    pub fn dev_bypass(&self) -> bool {
        self.dev_bypass
    }

    /// Under the development bypass: the first active administrator, signed in
    /// with placeholder tokens that the bypass accepts.
    pub fn dev_login(&self) -> Option<LoginResponse> {
        let people = self.people.read();
        let (id, record) = people
            .iter()
            .filter(|(_, p)| p.active && p.roles.contains(&Role::Admin))
            .min_by_key(|(id, _)| **id)?;
        Some(LoginResponse {
            tokens: ses_ports::auth::TokenPair {
                access: "dev-bypass".into(),
                refresh: "dev-bypass".into(),
                access_expires_in_secs: ACCESS_TTL.as_secs(),
            },
            principal: principal_of(*id, record),
        })
    }
}
